//! Native Win32 executable/shortcut icon extractor + zero-dependency 32-bit RGBA PNG cache
//! served to WebView2 via the custom `gk-icon://` URI scheme.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::RwLock;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

/// Custom URI scheme registered with Tauri for serving extracted native Windows application icons.
pub const ICON_PROTOCOL_SCHEME: &str = "gk-icon";

const MAX_CACHED_ICONS: usize = 512;

/// Thread-safe in-memory registry mapping application paths to `gk-icon://` URLs and cached PNGs.
#[derive(Debug, Default)]
pub struct IconCache {
    path_by_id: RwLock<HashMap<String, String>>,
    png_by_id: RwLock<HashMap<String, Vec<u8>>>,
}

impl IconCache {
    /// Creates an empty icon cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `path` and returns its stable `gk-icon` asset URL.
    #[must_use]
    pub fn register_path(&self, path: &str) -> String {
        let id = hash_path_id(path);
        {
            let mut map = self
                .path_by_id
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if map.len() >= MAX_CACHED_ICONS * 2 {
                map.clear();
            }
            map.entry(id.clone()).or_insert_with(|| path.to_owned());
        }
        format_icon_url(&id)
    }

    /// Returns cached PNG bytes for `icon_id`, lazily extracting the native Win32 icon on first miss.
    #[must_use]
    pub fn get_or_extract_png(&self, icon_id: &str) -> Option<Vec<u8>> {
        if let Some(hit) = self
            .png_by_id
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(icon_id)
            .cloned()
        {
            return Some(hit);
        }

        let path = self
            .path_by_id
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(icon_id)
            .cloned()?;

        let png = extract_file_icon_png(&path)?;
        let mut cache = self
            .png_by_id
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.len() >= MAX_CACHED_ICONS {
            cache.clear();
        }
        cache.insert(icon_id.to_owned(), png.clone());
        Some(png)
    }
}

/// Formats the WebView2-compatible icon URL (`http://gk-icon.localhost/icon/<id>.png`).
#[must_use]
pub fn format_icon_url(icon_id: &str) -> String {
    format!("http://{ICON_PROTOCOL_SCHEME}.localhost/icon/{icon_id}.png")
}

/// Parses `<id>` from a request URI path (`/icon/<id>.png`).
#[must_use]
pub fn parse_icon_id_from_path(path: &str) -> Option<&str> {
    let trimmed = path.trim_start_matches('/');
    let rest = trimmed.strip_prefix("icon/")?;
    let id = rest.strip_suffix(".png").unwrap_or(rest);
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(id)
    } else {
        None
    }
}

fn hash_path_id(path: &str) -> String {
    // Stable 64-bit FNV-1a hash of lowercased path.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.to_lowercase().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Extracts the large (32×32) shell icon of a `.exe`, `.lnk`, or file as a 32-bit RGBA PNG.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn extract_file_icon_png(path: &str) -> Option<Vec<u8>> {
    let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
    let mut shfi = SHFILEINFOW::default();

    // SAFETY: `wide` is null-terminated UTF-16; `SHGetFileInfoW` writes a valid `HICON` into `shfi`.
    let res = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shfi),
            u32::try_from(std::mem::size_of::<SHFILEINFOW>()).unwrap_or(0),
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if res == 0 || shfi.hIcon.is_invalid() {
        return None;
    }

    let hicon = shfi.hIcon;
    let mut icon_info = ICONINFO::default();
    // SAFETY: `hicon` is a valid handle from `SHGetFileInfoW`; `GetIconInfo` populates owned `HBITMAP`s.
    let info_ok = unsafe { GetIconInfo(hicon, &mut icon_info).is_ok() };
    if !info_ok {
        // SAFETY: Always destroy `hicon` returned by `SHGetFileInfoW`.
        unsafe {
            let _ = DestroyIcon(hicon);
        }
        return None;
    }

    let png = read_icon_bitmaps_as_png(&icon_info);

    // SAFETY: Release `GetIconInfo` GDI bitmap handles and `SHGetFileInfoW` icon handle unconditionally.
    unsafe {
        if !icon_info.hbmColor.is_invalid() {
            let _ = DeleteObject(icon_info.hbmColor.into());
        }
        if !icon_info.hbmMask.is_invalid() {
            let _ = DeleteObject(icon_info.hbmMask.into());
        }
        let _ = DestroyIcon(hicon);
    }

    png
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn read_icon_bitmaps_as_png(icon_info: &ICONINFO) -> Option<Vec<u8>> {
    if icon_info.hbmColor.is_invalid() {
        return None;
    }
    let mut bmp = BITMAP::default();
    // SAFETY: `hbmColor` is valid; queries `BITMAP` dimensions into stack struct.
    let got = unsafe {
        GetObjectW(
            icon_info.hbmColor.into(),
            i32::try_from(std::mem::size_of::<BITMAP>()).unwrap_or(0),
            Some((&mut bmp as *mut BITMAP).cast()),
        )
    };
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 || bmp.bmWidth > 256 || bmp.bmHeight > 256
    {
        return None;
    }

    let width = bmp.bmWidth as u32;
    let height = bmp.bmHeight as u32;
    let pixel_bytes = (width as usize) * (height as usize) * 4;

    // SAFETY: Creates a memory DC compatible with screen for `GetDIBits`.
    let hdc = unsafe { CreateCompatibleDC(None) };
    if hdc.is_invalid() {
        return None;
    }

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap_or(40),
            biWidth: bmp.bmWidth,
            biHeight: -bmp.bmHeight, // top-down scanlines
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bgra = vec![0u8; pixel_bytes];
    // SAFETY: `bgra` has exact size `width * height * 4` for 32bpp top-down DIB copy.
    let lines = unsafe {
        GetDIBits(
            hdc,
            icon_info.hbmColor,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        // SAFETY: Always delete created memory DC.
        unsafe {
            let _ = DeleteDC(hdc);
        }
        return None;
    }

    // Legacy 24bpp icons leave alpha=0 across all pixels; recover transparency from `hbmMask`.
    let has_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    if !has_alpha && !icon_info.hbmMask.is_invalid() {
        let mut mask_bgra = vec![0u8; pixel_bytes];
        // SAFETY: `mask_bgra` has exact size `width * height * 4` for 32bpp mask copy.
        let mask_lines = unsafe {
            GetDIBits(
                hdc,
                icon_info.hbmMask,
                0,
                height,
                Some(mask_bgra.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if mask_lines > 0 {
            for (px, mpx) in bgra
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(mask_bgra.as_chunks::<4>().0)
            {
                px[3] = if mpx[0] == 0 { 255 } else { 0 };
            }
        } else {
            for px in bgra.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
    }

    // SAFETY: Release memory DC.
    unsafe {
        let _ = DeleteDC(hdc);
    }

    // Convert BGRA -> RGBA for PNG encoding.
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }

    Some(encode_rgba_as_png(&bgra, width, height))
}

/// Zero-dependency 32-bit RGBA PNG encoder using uncompressed zlib stored blocks (fast, ~4 KB for 32×32).
#[must_use]
pub fn encode_rgba_as_png(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let row_bytes = (width as usize) * 4;
    let raw_len = (row_bytes + 1) * (height as usize);
    let mut raw = Vec::with_capacity(raw_len);
    for y in 0..(height as usize) {
        raw.push(0); // PNG filter type 0 (None)
        let start = y * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }

    // Wrap raw scanlines in valid RFC 1950 zlib stream with uncompressed RFC 1951 stored blocks.
    let mut zlib = Vec::with_capacity(raw.len() + 32);
    zlib.push(0x78); // CMF: deflate, 32K window
    zlib.push(0x01); // FLG: no dict, check bits valid (0x7801 % 31 == 0)
    let mut offset = 0usize;
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65_535);
        let is_final = offset + chunk_len == raw.len();
        zlib.push(u8::from(is_final));
        let len_u16 = u16::try_from(chunk_len).unwrap_or(u16::MAX);
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // color type RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_png_chunk(&mut out, *b"IHDR", &ihdr);
    write_png_chunk(&mut out, *b"IDAT", &zlib);
    write_png_chunk(&mut out, *b"IEND", &[]);
    out
}

fn write_png_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).unwrap_or(0);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let mut crc = 0xffff_ffffu32;
    crc = crc32_update(crc, &kind);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xedb8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

fn adler32(bytes: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in bytes {
        a = (a + u32::from(byte)) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_rgba_png_and_extracts_real_windows_icon() {
        let rgba = vec![255u8; 4 * 4 * 4];
        let png = encode_rgba_as_png(&rgba, 4, 4);
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.ends_with(b"IEND\xaeB`\x82"));

        let notepad = r"C:\Windows\System32\notepad.exe";
        if std::path::Path::new(notepad).exists() {
            let extracted = extract_file_icon_png(notepad).expect("extracts notepad icon");
            assert!(extracted.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(extracted.len() > 200);
        }
    }
}
