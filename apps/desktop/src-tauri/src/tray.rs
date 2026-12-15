//! System tray icon, localized menu, dark/light monochrome switching, and clean removal.
//!
//! Note on Explorer restart recovery: Tauri 2's bundled `tray-icon 0.27.0` Windows backend
//! registers `RegisterWindowMessageA("TaskbarCreated")` and allows it through UIPI to recreate
//! the tray icon automatically whenever `explorer.exe` restarts.

use anyhow::Context;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::app_state::AppState;

/// Stable identifier of Glaykuku's system tray icon.
pub const TRAY_ICON_ID: &str = "glaykuku-tray";

const MENU_SHOW_ID: &str = "tray_show";
const MENU_SETTINGS_ID: &str = "tray_settings";
const MENU_AUTOSTART_ID: &str = "tray_autostart";
const MENU_PAUSE_CLIPBOARD_ID: &str = "tray_pause_clipboard";
const MENU_ABOUT_ID: &str = "tray_about";
const MENU_QUIT_ID: &str = "tray_quit";

const TRAY_ICON_FOR_DARK_TASKBAR: &[u8] = include_bytes!("../icons/tray-dark.png");
const TRAY_ICON_FOR_LIGHT_TASKBAR: &[u8] = include_bytes!("../icons/tray-light.png");

/// Localized labels for system tray menu items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayStrings {
    pub show: &'static str,
    pub settings: &'static str,
    pub autostart: &'static str,
    pub pause_clipboard: &'static str,
    pub about: &'static str,
    pub quit: &'static str,
}

impl TrayStrings {
    /// Selects localized strings for `locale` (`"zh-CN"` default, `"en"` fallback).
    #[must_use]
    pub fn for_locale(locale: &str) -> Self {
        if locale.trim().to_ascii_lowercase().starts_with("en") {
            Self {
                show: "Show Glaykuku",
                settings: "Settings",
                autostart: "Launch at Startup",
                pause_clipboard: "Pause Clipboard History (Soon)",
                about: "About Glaykuku",
                quit: "Quit",
            }
        } else {
            Self {
                show: "显示 Glaykuku",
                settings: "设置",
                autostart: "开机自启",
                pause_clipboard: "暂停剪贴板记录（即将支持）",
                about: "关于 Glaykuku",
                quit: "退出",
            }
        }
    }
}

/// Returns the monochrome icon bytes matching the current taskbar theme.
#[must_use]
pub fn tray_icon_bytes(taskbar_is_light: bool) -> &'static [u8] {
    if taskbar_is_light {
        TRAY_ICON_FOR_LIGHT_TASKBAR
    } else {
        TRAY_ICON_FOR_DARK_TASKBAR
    }
}

fn current_taskbar_is_light() -> bool {
    #[cfg(windows)]
    {
        crate::platform::windows::theme::is_taskbar_light_theme()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Initializes Glaykuku's system tray icon and context menu.
///
/// # Errors
/// Returns an error if icon decoding, menu construction, or tray creation fails.
pub fn setup_tray(app: &AppHandle, locale: &str) -> anyhow::Result<()> {
    let strings = TrayStrings::for_locale(locale);

    let show_item = MenuItem::with_id(app, MENU_SHOW_ID, strings.show, true, None::<&str>)?;
    let settings_item =
        MenuItem::with_id(app, MENU_SETTINGS_ID, strings.settings, true, None::<&str>)?;
    let autostart_checked = crate::autostart::is_enabled(app);
    let autostart_item = CheckMenuItem::with_id(
        app,
        MENU_AUTOSTART_ID,
        strings.autostart,
        true,
        autostart_checked,
        None::<&str>,
    )?;
    let pause_clip_item = MenuItem::with_id(
        app,
        MENU_PAUSE_CLIPBOARD_ID,
        strings.pause_clipboard,
        false,
        None::<&str>,
    )?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let about_item = MenuItem::with_id(app, MENU_ABOUT_ID, strings.about, true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT_ID, strings.quit, true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &show_item,
            &settings_item,
            &autostart_item,
            &pause_clip_item,
            &sep1,
            &about_item,
            &sep2,
            &quit_item,
        ],
    )?;

    let state = app.state::<AppState>();
    let tooltip = match state.hotkey.take_fallback_notice() {
        Some(notice) => format!("Glaykuku — {notice}"),
        None => match state.hotkey.active_shortcut() {
            Some(shortcut) => format!("Glaykuku ({shortcut})"),
            None => "Glaykuku".to_owned(),
        },
    };

    let icon = Image::from_bytes(tray_icon_bytes(current_taskbar_is_light()))
        .context("failed to decode embedded monochrome tray icon")?;

    TrayIconBuilder::with_id(TRAY_ICON_ID)
        .icon(icon)
        .tooltip(&tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app_handle, event| {
            let state = app_handle.state::<AppState>();
            match event.id().as_ref() {
                MENU_SHOW_ID => {
                    if let Err(err) = state.bar.toggle(app_handle) {
                        tracing::warn!(%err, "failed to toggle bar from tray menu");
                    }
                }
                MENU_SETTINGS_ID => {
                    if let Err(err) =
                        crate::window::settings::open_settings_window(app_handle, None)
                    {
                        tracing::warn!(%err, "failed to open settings window from tray menu");
                    }
                }
                MENU_AUTOSTART_ID => {
                    if let Err(err) = crate::autostart::toggle(app_handle) {
                        tracing::warn!(%err, "failed to toggle per-user autostart from tray");
                    }
                }
                MENU_ABOUT_ID => {
                    if let Err(err) =
                        crate::window::settings::open_settings_window(app_handle, Some("about"))
                    {
                        tracing::warn!(%err, "failed to open about settings tab from tray menu");
                    }
                }
                MENU_QUIT_ID => {
                    tracing::info!("quit requested from tray menu");
                    crate::shutdown(app_handle);
                    app_handle.exit(0);
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app_handle = tray.app_handle();
                let state = app_handle.state::<AppState>();
                if let Err(err) = state.bar.toggle(app_handle) {
                    tracing::warn!(%err, "failed to toggle bar from tray left click");
                }
            }
        })
        .build(app)
        .context("failed to build system tray icon")?;

    tracing::info!(%tooltip, "system tray initialized");
    Ok(())
}

/// Refreshes the tray monochrome icon when the Windows taskbar theme changes.
pub fn refresh_tray_icon_for_theme(app: &AppHandle, taskbar_is_light: bool) {
    let Some(tray) = app.tray_by_id(TRAY_ICON_ID) else {
        return;
    };
    if let Ok(icon) = Image::from_bytes(tray_icon_bytes(taskbar_is_light)) {
        if let Err(err) = tray.set_icon(Some(icon)) {
            tracing::warn!(%err, "failed to update tray icon after theme change");
        }
    }
}

/// Refreshes the tray tooltip after rebinding the global hotkey at runtime.
pub fn refresh_tray_tooltip(app: &AppHandle, hotkey: &str) {
    let Some(tray) = app.tray_by_id(TRAY_ICON_ID) else {
        return;
    };
    let tooltip = format!("Glaykuku ({hotkey})");
    if let Err(err) = tray.set_tooltip(Some(&tooltip)) {
        tracing::debug!(%err, "failed to refresh tray tooltip");
    }
}

/// Removes the tray icon cleanly during process shutdown.
pub fn remove_tray(app: &AppHandle) {
    if let Some(tray) = app.remove_tray_by_id(TRAY_ICON_ID) {
        let _ = tray.set_visible(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_localized_tray_labels_for_zh_and_en() {
        let zh = TrayStrings::for_locale("zh-CN");
        assert_eq!(zh.show, "显示 Glaykuku");
        assert_eq!(zh.quit, "退出");

        let en = TrayStrings::for_locale("en-US");
        assert_eq!(en.show, "Show Glaykuku");
        assert_eq!(en.quit, "Quit");
    }

    #[test]
    fn embedded_monochrome_tray_icons_are_valid_pngs() {
        let dark = tray_icon_bytes(false);
        let light = tray_icon_bytes(true);
        assert!(dark.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(light.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_ne!(dark, light);
    }
}
