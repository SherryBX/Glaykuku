//! Win32 desktop region capture (`BitBlt` + `GetDIBits`) and capture-exclusion window affinity.

use std::ffi::c_void;

use anyhow::{bail, Context};
use gk_core::geometry::PhysicalRect;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE};

/// Marks `hwnd` with `WDA_EXCLUDEFROMCAPTURE` (Windows 10 2004+) so desktop snapshots never
/// capture the Glaykuku bar itself.
#[must_use]
pub fn exclude_window_from_capture(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    // SAFETY: `hwnd` is our own valid Tauri window handle and `WDA_EXCLUDEFROMCAPTURE` is a valid flag.
    let res = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };
    if let Err(err) = res {
        tracing::debug!(%err, "SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE) unavailable");
        return false;
    }
    true
}

struct ScreenDcGuard(HDC);
impl Drop for ScreenDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Releases the screen DC acquired via `GetDC(None)`.
            let _ = unsafe { ReleaseDC(None, self.0) };
        }
    }
}

struct MemDcGuard(HDC);
impl Drop for MemDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Deletes the compatible memory DC created via `CreateCompatibleDC`.
            let _ = unsafe { DeleteDC(self.0) };
        }
    }
}

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Deletes the GDI bitmap created via `CreateCompatibleBitmap` after deselection.
            let _ = unsafe { DeleteObject(HGDIOBJ(self.0 .0)) };
        }
    }
}

/// Captures `rect` (virtual-screen physical coordinates) from the Windows desktop into a top-down
/// 32bpp BGRA byte buffer. All GDI handles are RAII-guarded against leaks.
///
/// # Errors
/// Returns an error if dimensions are zero or any Win32 GDI call fails.
pub fn capture_screen_region_bgra(rect: PhysicalRect) -> anyhow::Result<Vec<u8>> {
    if rect.width == 0 || rect.height == 0 {
        bail!("cannot capture empty screen region");
    }
    let w = i32::try_from(rect.width).context("capture width overflows i32")?;
    let h = i32::try_from(rect.height).context("capture height overflows i32")?;

    // SAFETY: `GetDC(None)` acquires the virtual desktop screen DC.
    let screen_dc = ScreenDcGuard(unsafe { GetDC(None) });
    if screen_dc.0.is_invalid() {
        bail!("GetDC(None) returned null screen DC");
    }

    // SAFETY: `screen_dc.0` is valid.
    let mem_dc = MemDcGuard(unsafe { CreateCompatibleDC(Some(screen_dc.0)) });
    if mem_dc.0.is_invalid() {
        bail!("CreateCompatibleDC failed");
    }

    // SAFETY: `screen_dc.0` is valid and `w`/`h` are positive.
    let bitmap = BitmapGuard(unsafe { CreateCompatibleBitmap(screen_dc.0, w, h) });
    if bitmap.0.is_invalid() {
        bail!("CreateCompatibleBitmap failed");
    }

    // SAFETY: Selects our newly created bitmap into `mem_dc`.
    let old_obj = unsafe { SelectObject(mem_dc.0, HGDIOBJ(bitmap.0 .0)) };
    if old_obj.is_invalid() {
        bail!("SelectObject failed for capture bitmap");
    }

    // SAFETY: Copies desktop pixels from virtual coordinates `(rect.x, rect.y)` into `mem_dc`.
    let blit_res = unsafe {
        BitBlt(
            mem_dc.0,
            0,
            0,
            w,
            h,
            Some(screen_dc.0),
            rect.x,
            rect.y,
            SRCCOPY,
        )
    };

    // Always restore original GDI object before calling `GetDIBits` / dropping `bitmap`.
    // SAFETY: Restores the previous GDI object saved from `SelectObject`.
    let _ = unsafe { SelectObject(mem_dc.0, old_obj) };

    blit_res.context("BitBlt screen capture failed")?;

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap_or(40),
            biWidth: w,
            biHeight: -h, // top-down scanline order
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let byte_len = (rect.width as usize)
        .saturating_mul(rect.height as usize)
        .saturating_mul(4);
    let mut pixels = vec![0u8; byte_len];

    // SAFETY: `pixels` holds exact `width * height * 4` bytes matching 32bpp `bmi`.
    let scanlines = unsafe {
        GetDIBits(
            mem_dc.0,
            bitmap.0,
            0,
            rect.height,
            Some(pixels.as_mut_ptr().cast()),
            &raw mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if scanlines == 0 {
        bail!("GetDIBits returned 0 scanlines");
    }

    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_small_desktop_region_without_gdi_errors() {
        let pixels = capture_screen_region_bgra(PhysicalRect {
            x: 0,
            y: 0,
            width: 32,
            height: 16,
        })
        .expect("live BitBlt desktop capture should succeed");
        assert_eq!(pixels.len(), 32 * 16 * 4);
    }
}
