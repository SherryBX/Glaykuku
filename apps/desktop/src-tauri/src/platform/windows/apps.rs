//! Native Windows application discovery via Win32 Shell `FOLDERID_AppsFolder`,
//! Registry `App Paths`, Registry `Uninstall`, and `.lnk` `IShellLinkW` target resolution.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use gk_providers::local_windows::{
    should_skip_app_name, should_skip_exe_stem, AppCatalogScanner, DiscoveredApp,
};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, MAX_PATH, PROPERTYKEY, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2, IShellLinkW,
    SHGetKnownFolderItem, ShellLink, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY, SLGP_RAWPATH,
};

/// `PKEY_AppUserModel_ID` (`{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}`, pid `5`).
const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_u128(0x9F4C_2855_9F79_4B39_A8D0_E1D4_2DE1_D5F3),
    pid: 5,
};

/// RAII guard ensuring `CoUninitialize` is paired only when this thread initialized COM.
struct ComApartmentGuard {
    should_uninit: bool,
}

impl ComApartmentGuard {
    fn init() -> Self {
        // SAFETY: Initializes COM STA on the current worker thread for Shell/Link APIs.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let should_uninit = hr.is_ok() && hr != RPC_E_CHANGED_MODE;
        Self { should_uninit }
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Paired strictly with a successful `CoInitializeEx` on the same thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn read_pwstr_and_free(ptr: PWSTR) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` is a valid COM task-allocated UTF-16 null-terminated string returned by Shell APIs.
    let result = unsafe { ptr.to_string().ok() };
    // SAFETY: Shell APIs allocate `PWSTR` results with `CoTaskMemAlloc`, freed once via `CoTaskMemFree`.
    unsafe {
        CoTaskMemFree(Some(ptr.0.cast()));
    }
    result
}

/// Native Windows 10/11 application catalog scanner using pure Win32 Shell & Registry APIs.
#[derive(Debug, Default)]
pub struct NativeWindowsAppScanner;

impl NativeWindowsAppScanner {
    /// Creates a new native Windows application scanner.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl AppCatalogScanner for NativeWindowsAppScanner {
    fn scan_extra_apps(&self) -> Vec<DiscoveredApp> {
        let _com = ComApartmentGuard::init();
        let mut out = Vec::with_capacity(256);
        scan_apps_folder(&mut out);
        scan_app_paths_hive(HKEY_CURRENT_USER, &mut out);
        scan_app_paths_hive(HKEY_LOCAL_MACHINE, &mut out);
        scan_uninstall_hive(
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            &mut out,
        );
        scan_uninstall_hive(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            &mut out,
        );
        scan_uninstall_hive(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            &mut out,
        );
        out
    }

    fn resolve_shortcut_target(&self, lnk_path: &Path) -> Option<String> {
        self.resolve_shortcut_info(lnk_path).map(|(path, _)| path)
    }

    fn resolve_shortcut_info(&self, lnk_path: &Path) -> Option<(String, bool)> {
        if !lnk_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            return None;
        }
        let _com = ComApartmentGuard::init();
        let path_str = lnk_path.to_str()?;
        let wide_path = to_wide_null(path_str);

        // SAFETY: COM apartment is initialized on this thread; `ShellLink` is a standard Windows class.
        let link: IShellLinkW =
            unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()? };
        let persist: IPersistFile = link.cast().ok()?;
        // SAFETY: `wide_path` is null-terminated UTF-16 and lives for the duration of `Load`.
        unsafe {
            persist.Load(PCWSTR(wide_path.as_ptr()), STGM_READ).ok()?;
        }
        let mut buf = [0u16; MAX_PATH as usize];
        // SAFETY: `buf` is a writable UTF-16 buffer of `MAX_PATH` code units; `GetPath` null-terminates it.
        unsafe {
            link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .ok()?;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        if len == 0 {
            return None;
        }
        let raw = String::from_utf16_lossy(&buf[..len]);
        let expanded = expand_windows_env_vars(&raw);
        if expanded.trim().is_empty() {
            return None;
        }
        let mut args_buf = [0u16; 260];
        // SAFETY: `args_buf` is a writable UTF-16 buffer receiving null-terminated shortcut arguments.
        let has_args = unsafe { link.GetArguments(&mut args_buf).is_ok() } && {
            let alen = args_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(args_buf.len());
            !String::from_utf16_lossy(&args_buf[..alen])
                .trim()
                .is_empty()
        };
        Some((expanded, has_args))
    }
}

/// Enumerates all UWP, MSIX, Store, Electron AUMID, and Win32 applications registered in `shell:AppsFolder`.
fn scan_apps_folder(out: &mut Vec<DiscoveredApp>) {
    // SAFETY: `SHGetKnownFolderItem` is invoked with initialized COM STA and static `FOLDERID_AppsFolder`.
    let folder: IShellItem =
        match unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) } {
            Ok(item) => item,
            Err(err) => {
                tracing::debug!(%err, "failed to open FOLDERID_AppsFolder");
                return;
            }
        };

    // SAFETY: `BindToHandler` binds the standard `BHID_EnumItems` enumerator for the AppsFolder container.
    let enumerator: IEnumShellItems = match unsafe { folder.BindToHandler(None, &BHID_EnumItems) } {
        Ok(e) => e,
        Err(err) => {
            tracing::debug!(%err, "failed to enumerate FOLDERID_AppsFolder");
            return;
        }
    };

    loop {
        let mut slot: [Option<IShellItem>; 1] = [None];
        let mut fetched = 0u32;
        // SAFETY: `slot` is a 1-element array matching `IEnumShellItems::Next` output contract.
        let hr = unsafe { enumerator.Next(&mut slot, Some(&mut fetched)) };
        if hr.is_err() || fetched == 0 {
            break;
        }
        let Some(item) = slot[0].take() else {
            break;
        };

        // SAFETY: `GetDisplayName` returns a `CoTaskMemAlloc`-allocated `PWSTR` freed via `read_pwstr_and_free`.
        let name = unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY).ok() }
            .and_then(read_pwstr_and_free)
            .unwrap_or_default();
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() || should_skip_app_name(trimmed_name) {
            continue;
        }

        let Ok(item2) = item.cast::<IShellItem2>() else {
            continue;
        };
        // SAFETY: `GetString` returns a `CoTaskMemAlloc`-allocated `PWSTR` freed via `read_pwstr_and_free`.
        let aumid = unsafe { item2.GetString(&PKEY_APP_USER_MODEL_ID).ok() }
            .and_then(read_pwstr_and_free)
            .unwrap_or_default();
        let aumid_trimmed = aumid.trim();
        if aumid_trimmed.is_empty() {
            continue;
        }

        let lower_id = aumid_trimmed.to_lowercase();
        // Skip documentation, web links, CHM help files, and plain text release notes inside Start Menu.
        if lower_id.starts_with("http://")
            || lower_id.starts_with("https://")
            || lower_id.ends_with(".chm")
            || lower_id.ends_with(".txt")
            || lower_id.ends_with(".url")
            || lower_id.ends_with(".html")
            || lower_id.ends_with(".htm")
            || lower_id.ends_with(".pdf")
            || lower_id.ends_with(".msc")
        {
            continue;
        }

        let maybe_path = Path::new(aumid_trimmed);
        if maybe_path.is_absolute() && maybe_path.exists() {
            let is_exe = maybe_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
            if !is_exe {
                continue;
            }
            let stem = maybe_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            if should_skip_exe_stem(stem) {
                continue;
            }
            out.push(DiscoveredApp {
                title: trimmed_name.to_owned(),
                subtitle: "应用".to_owned(),
                launch_target: aumid_trimmed.to_owned(),
                reveal_path: Some(aumid_trimmed.to_owned()),
                icon_path: Some(aumid_trimmed.to_owned()),
                aliases: Vec::new(),
                keywords: vec![stem.to_lowercase()],
                priority: 0.97,
                can_elevate: true,
            });
        } else {
            // Store / UWP / MSIX / Electron AUMID (e.g. `com.electron.Feishu`, `Microsoft.Paint_...`)
            if lower_id.contains("uninstall") || lower_id.contains("autogenerated") {
                // Skip anonymous auto-generated helper links unless it's a clearly named real app.
                if lower_id.contains("uninstall") {
                    continue;
                }
            }
            let mut keywords = Vec::new();
            if let Some(token) = extract_aumid_keyword(aumid_trimmed) {
                keywords.push(token);
            }
            out.push(DiscoveredApp {
                title: trimmed_name.to_owned(),
                subtitle: "Store 应用".to_owned(),
                launch_target: format!("shell:AppsFolder\\{aumid_trimmed}"),
                reveal_path: None,
                icon_path: None,
                aliases: Vec::new(),
                keywords,
                priority: 0.96,
                can_elevate: false,
            });
        }
    }
}

/// Extracts a human-meaningful English keyword token from an AUMID (e.g. `com.electron.Feishu` -> `feishu`).
fn extract_aumid_keyword(aumid: &str) -> Option<String> {
    if aumid.contains("AutoGenerated") || aumid.starts_with('{') {
        return None;
    }
    let before_bang = aumid.split('!').next().unwrap_or(aumid);
    let before_pkg = before_bang.split('_').next().unwrap_or(before_bang);
    let tail = before_pkg.rsplit('.').next().unwrap_or(before_pkg);
    let cleaned = tail
        .strip_prefix("Microsoft")
        .or_else(|| tail.strip_prefix("Windows"))
        .unwrap_or(tail)
        .trim();
    if cleaned.len() >= 3 && cleaned.chars().all(|c| c.is_ascii_alphanumeric()) {
        Some(cleaned.to_lowercase())
    } else {
        None
    }
}

fn scan_app_paths_hive(hive: HKEY, out: &mut Vec<DiscoveredApp>) {
    let subkey = to_wide_null(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths");
    let mut root_key = HKEY::default();
    // SAFETY: Read-only registry open on standard Windows App Paths key.
    if unsafe {
        RegOpenKeyExW(
            hive,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut root_key,
        )
    } != ERROR_SUCCESS
    {
        return;
    }

    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 260];
        let mut name_len = u32::try_from(name_buf.len()).unwrap_or(260);
        // SAFETY: `root_key` is open; `name_buf` receives null-terminated UTF-16 subkey name.
        let status = unsafe {
            RegEnumKeyExW(
                root_key,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        idx += 1;

        let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let sub_wide = to_wide_null(&sub_name);
        let mut item_key = HKEY::default();
        // SAFETY: Opens enumerated App Paths child subkey read-only.
        if unsafe {
            RegOpenKeyExW(
                root_key,
                PCWSTR(sub_wide.as_ptr()),
                Some(0),
                KEY_READ,
                &mut item_key,
            )
        } != ERROR_SUCCESS
        {
            continue;
        }
        let raw_exe = read_reg_string(item_key, "");
        // SAFETY: Closes opened child handle unconditionally.
        unsafe {
            let _ = RegCloseKey(item_key);
        }

        let Some(raw_exe) = raw_exe else {
            continue;
        };
        let Some(exe_path) = clean_exe_path(&raw_exe) else {
            continue;
        };
        let path_obj = Path::new(&exe_path);
        if !path_obj.exists() {
            continue;
        }
        let stem = path_obj
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if should_skip_exe_stem(stem) || should_skip_app_name(stem) {
            continue;
        }
        let alias_key = sub_name
            .strip_suffix(".exe")
            .or_else(|| sub_name.strip_suffix(".EXE"))
            .unwrap_or(&sub_name);
        let mut keywords = vec![stem.to_lowercase()];
        if !alias_key.eq_ignore_ascii_case(stem) && !alias_key.is_empty() {
            keywords.push(alias_key.to_lowercase());
        }
        out.push(DiscoveredApp {
            title: stem.to_owned(),
            subtitle: "应用".to_owned(),
            launch_target: exe_path.clone(),
            reveal_path: Some(exe_path.clone()),
            icon_path: Some(exe_path),
            aliases: Vec::new(),
            keywords,
            priority: 0.95,
            can_elevate: true,
        });
    }

    // SAFETY: Closes opened root key handle.
    unsafe {
        let _ = RegCloseKey(root_key);
    }
}

fn scan_uninstall_hive(hive: HKEY, subkey_path: &str, out: &mut Vec<DiscoveredApp>) {
    let subkey = to_wide_null(subkey_path);
    let mut root_key = HKEY::default();
    // SAFETY: Read-only registry open on standard Uninstall registry key.
    if unsafe {
        RegOpenKeyExW(
            hive,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut root_key,
        )
    } != ERROR_SUCCESS
    {
        return;
    }

    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 260];
        let mut name_len = u32::try_from(name_buf.len()).unwrap_or(260);
        // SAFETY: `root_key` is open; `name_buf` receives subkey name.
        let status = unsafe {
            RegEnumKeyExW(
                root_key,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        idx += 1;

        let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let sub_wide = to_wide_null(&sub_name);
        let mut item_key = HKEY::default();
        // SAFETY: Opens enumerated Uninstall child subkey read-only.
        if unsafe {
            RegOpenKeyExW(
                root_key,
                PCWSTR(sub_wide.as_ptr()),
                Some(0),
                KEY_READ,
                &mut item_key,
            )
        } != ERROR_SUCCESS
        {
            continue;
        }

        let is_system_component = read_reg_dword(item_key, "SystemComponent") == Some(1);
        let display_name = if is_system_component {
            None
        } else {
            read_reg_string(item_key, "DisplayName")
        };
        let display_icon = if display_name.is_some() {
            read_reg_string(item_key, "DisplayIcon")
        } else {
            None
        };
        let install_location = if display_name.is_some() {
            read_reg_string(item_key, "InstallLocation")
        } else {
            None
        };
        // SAFETY: Closes opened child handle unconditionally.
        unsafe {
            let _ = RegCloseKey(item_key);
        }

        let Some(name) = display_name else {
            continue;
        };
        if should_skip_app_name(&name) {
            continue;
        }
        let exe_path = display_icon
            .as_deref()
            .and_then(clean_exe_path)
            .filter(|p| Path::new(p).exists())
            .or_else(|| {
                install_location
                    .as_deref()
                    .and_then(|loc| find_main_exe_in_dir(Path::new(loc), &name))
            });
        let Some(exe_path) = exe_path else {
            continue;
        };
        let path_obj = Path::new(&exe_path);
        let stem = path_obj
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if should_skip_exe_stem(stem) {
            continue;
        }
        let stem_kw = stem.to_lowercase();
        out.push(DiscoveredApp {
            title: name,
            subtitle: "应用".to_owned(),
            launch_target: exe_path.clone(),
            reveal_path: Some(exe_path.clone()),
            icon_path: Some(exe_path),
            aliases: Vec::new(),
            keywords: vec![stem_kw],
            priority: 0.94,
            can_elevate: true,
        });
    }

    // SAFETY: Closes opened root key handle.
    unsafe {
        let _ = RegCloseKey(root_key);
    }
}

fn read_reg_string(key: HKEY, value_name: &str) -> Option<String> {
    let val_wide = to_wide_null(value_name);
    let mut reg_type = REG_VALUE_TYPE(0);
    let mut bytes_len = 0u32;
    // SAFETY: Queries required buffer size for UTF-16 registry string value.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(val_wide.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut bytes_len),
        )
    };
    if status != ERROR_SUCCESS
        || bytes_len == 0
        || bytes_len > 4096
        || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ)
    {
        return None;
    }

    let u16_len = (bytes_len as usize).div_ceil(2);
    let mut buf = vec![0u16; u16_len];
    let mut actual_bytes = bytes_len;
    // SAFETY: `buf` has byte capacity `>= bytes_len` and receives UTF-16 string data.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(val_wide.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut actual_bytes),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let valid_u16 = (actual_bytes as usize / 2).min(buf.len());
    let slice = &buf[..valid_u16];
    let trimmed_len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let s = String::from_utf16_lossy(&slice[..trimmed_len]);
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn read_reg_dword(key: HKEY, value_name: &str) -> Option<u32> {
    let val_wide = to_wide_null(value_name);
    let mut reg_type = REG_VALUE_TYPE(0);
    let mut val = 0u32;
    let mut len = u32::try_from(std::mem::size_of::<u32>()).unwrap_or(4);
    // SAFETY: Queries 4-byte `REG_DWORD` value into stack `val`.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(val_wide.as_ptr()),
            None,
            Some(&mut reg_type),
            Some((&mut val as *mut u32).cast::<u8>()),
            Some(&mut len),
        )
    };
    if status == ERROR_SUCCESS && reg_type == REG_DWORD {
        Some(val)
    } else {
        None
    }
}

fn expand_windows_env_vars(input: &str) -> String {
    let mut out = input.to_owned();
    for var in [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "LOCALAPPDATA",
        "APPDATA",
        "USERPROFILE",
        "SystemRoot",
        "WINDIR",
    ] {
        let token = format!("%{var}%");
        if out
            .to_ascii_lowercase()
            .contains(&token.to_ascii_lowercase())
        {
            if let Ok(val) = std::env::var(var) {
                let lower_out = out.to_ascii_lowercase();
                let lower_tok = token.to_ascii_lowercase();
                if let Some(pos) = lower_out.find(&lower_tok) {
                    out.replace_range(pos..pos + token.len(), &val);
                }
            }
        }
    }
    out
}

/// Normalizes a Registry `App Paths` / `DisplayIcon` string (strips quotes & `,0` icon index) into an `.exe` path.
fn clean_exe_path(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    if let Some(stripped) = s.strip_prefix('"') {
        s = stripped.split('"').next().unwrap_or(stripped);
    } else if let Some((head, tail)) = s.rsplit_once(',') {
        let idx_part = tail.trim().trim_start_matches('-');
        if !idx_part.is_empty() && idx_part.chars().all(|c| c.is_ascii_digit()) {
            s = head;
        }
    }
    let cleaned = expand_windows_env_vars(s.trim().trim_matches('"'));
    if cleaned.to_ascii_lowercase().ends_with(".exe") {
        let is_unc = cleaned.starts_with(r"\\");
        let body = if is_unc { &cleaned[2..] } else { &cleaned };
        let mut normalized = String::with_capacity(cleaned.len());
        if is_unc {
            normalized.push_str(r"\\");
        }
        let mut prev_sep = false;
        for ch in body.chars() {
            if ch == '\\' {
                if !prev_sep {
                    normalized.push('\\');
                    prev_sep = true;
                }
            } else {
                normalized.push(ch);
                prev_sep = false;
            }
        }
        Some(normalized)
    } else {
        None
    }
}

/// Searches 1 level inside an Uninstall `InstallLocation` directory for the primary application `.exe`.
fn find_main_exe_in_dir(dir: &Path, display_name: &str) -> Option<String> {
    if !dir.is_dir() {
        return None;
    }
    let name_lower = display_name.to_lowercase();
    let mut fallback: Option<String> = None;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return None;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file()
            || !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if should_skip_exe_stem(stem) {
            continue;
        }
        let path_str = path.to_string_lossy().into_owned();
        if name_lower.contains(&stem.to_lowercase()) {
            return Some(path_str);
        }
        if fallback.is_none() {
            fallback = Some(path_str);
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_registry_icon_and_app_paths() {
        assert_eq!(
            clean_exe_path(r#""D:\Clash\Clash Verge\clash-verge.exe""#),
            Some(r"D:\Clash\Clash Verge\clash-verge.exe".to_owned())
        );
        assert_eq!(
            clean_exe_path(r"D:\PicGo\PicGo.exe,0"),
            Some(r"D:\PicGo\PicGo.exe".to_owned())
        );
        assert_eq!(
            clean_exe_path(r"D:\\QQMusic\QQMusic.exe"),
            Some(r"D:\QQMusic\QQMusic.exe".to_owned())
        );
        assert_eq!(clean_exe_path(r"D:\ZCode\uninstallerIcon.ico"), None);
    }

    #[test]
    fn native_scanner_discovers_installed_windows_apps() {
        let scanner = NativeWindowsAppScanner::new();
        let apps = scanner.scan_extra_apps();
        assert!(
            apps.len() >= 10,
            "expected native Windows scanner to discover installed apps, got {}",
            apps.len()
        );
    }
}
