//! High-speed 4× downsampled two-pass box blur approximating Gaussian σ ≈ 10px for SnapshotBlur.
//!
//! Operates directly on BGRA buffers (matching Win32 `GetDIBits` 32bpp top-down layout) and emits
//! an uncompressed 32-bit BMP so WebView2 decodes and hardware-upscales it with zero PNG/base64 cost.

/// Downsample factor applied before box blur (4× reduces pixel count by 16×).
pub const SNAPSHOT_DOWNSAMPLE: u32 = 4;
/// Radius in 4×-downsampled pixel space for three-pass box blur (approximates translucent frosted glass σ ≈ 18px at 1×).
pub const SNAPSHOT_BLUR_RADIUS: u32 = 4;

/// Downsamples a 32bpp BGRA image by `factor` using exact box averaging.
#[must_use]
pub fn downsample_bgra(src: &[u8], width: u32, height: u32, factor: u32) -> (Vec<u8>, u32, u32) {
    let f = factor.max(1) as usize;
    let src_w = width as usize;
    let src_h = height as usize;
    if src_w == 0 || src_h == 0 || src.len() < src_w.saturating_mul(src_h).saturating_mul(4) {
        return (Vec::new(), 0, 0);
    }

    let dst_w = src_w.div_ceil(f);
    let dst_h = src_h.div_ceil(f);
    let mut dst = vec![0u8; dst_w * dst_h * 4];

    for dy in 0..dst_h {
        let y0 = dy * f;
        let y1 = (y0 + f).min(src_h);
        for dx in 0..dst_w {
            let x0 = dx * f;
            let x1 = (x0 + f).min(src_w);
            let mut b_sum = 0u32;
            let mut g_sum = 0u32;
            let mut r_sum = 0u32;
            let mut count = 0u32;

            for sy in y0..y1 {
                let row = sy * src_w * 4;
                for sx in x0..x1 {
                    let idx = row + sx * 4;
                    b_sum += u32::from(src[idx]);
                    g_sum += u32::from(src[idx + 1]);
                    r_sum += u32::from(src[idx + 2]);
                    count += 1;
                }
            }

            let out_idx = (dy * dst_w + dx) * 4;
            let denom = count.max(1);
            dst[out_idx] = (b_sum / denom) as u8;
            dst[out_idx + 1] = (g_sum / denom) as u8;
            dst[out_idx + 2] = (r_sum / denom) as u8;
            dst[out_idx + 3] = 255;
        }
    }

    (
        dst,
        u32::try_from(dst_w).unwrap_or(0),
        u32::try_from(dst_h).unwrap_or(0),
    )
}

/// Performs two-pass separable O(1)-per-pixel sliding-window box blur on a BGRA buffer in place.
pub fn box_blur_two_pass_bgra(buf: &mut [u8], width: u32, height: u32, radius: u32) {
    let w = width as usize;
    let h = height as usize;
    let r = radius as usize;
    if w == 0 || h == 0 || r == 0 || buf.len() < w.saturating_mul(h).saturating_mul(4) {
        return;
    }

    let mut scratch = vec![0u8; w * h * 4];
    for _ in 0..2 {
        blur_horizontal(buf, &mut scratch, w, h, r);
        blur_vertical(&scratch, buf, w, h, r);
    }
}

fn blur_horizontal(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let window = (r * 2 + 1) as u32;
    let recip = ((1u32 << 16) + window / 2) / window;
    let r_isize = isize::try_from(r).unwrap_or(0);
    let max_x = isize::try_from(w.saturating_sub(1)).unwrap_or(0);

    for y in 0..h {
        let row = y * w * 4;
        let mut b_acc = 0u32;
        let mut g_acc = 0u32;
        let mut r_acc = 0u32;

        for offset in -r_isize..=r_isize {
            let sx = usize::try_from(offset.clamp(0, max_x)).unwrap_or(0);
            let idx = row + sx * 4;
            b_acc += u32::from(src[idx]);
            g_acc += u32::from(src[idx + 1]);
            r_acc += u32::from(src[idx + 2]);
        }

        for x in 0..w {
            let out = row + x * 4;
            dst[out] = ((b_acc * recip) >> 16) as u8;
            dst[out + 1] = ((g_acc * recip) >> 16) as u8;
            dst[out + 2] = ((r_acc * recip) >> 16) as u8;
            dst[out + 3] = 255;

            let xi = isize::try_from(x).unwrap_or(0);
            let remove_x = usize::try_from((xi - r_isize).clamp(0, max_x)).unwrap_or(0);
            let add_x = usize::try_from((xi + r_isize + 1).clamp(0, max_x)).unwrap_or(0);
            let rem_idx = row + remove_x * 4;
            let add_idx = row + add_x * 4;

            b_acc = b_acc + u32::from(src[add_idx]) - u32::from(src[rem_idx]);
            g_acc = g_acc + u32::from(src[add_idx + 1]) - u32::from(src[rem_idx + 1]);
            r_acc = r_acc + u32::from(src[add_idx + 2]) - u32::from(src[rem_idx + 2]);
        }
    }
}

fn blur_vertical(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let window = (r * 2 + 1) as u32;
    let recip = ((1u32 << 16) + window / 2) / window;
    let r_isize = isize::try_from(r).unwrap_or(0);
    let max_y = isize::try_from(h.saturating_sub(1)).unwrap_or(0);

    for x in 0..w {
        let mut b_acc = 0u32;
        let mut g_acc = 0u32;
        let mut r_acc = 0u32;

        for offset in -r_isize..=r_isize {
            let sy = usize::try_from(offset.clamp(0, max_y)).unwrap_or(0);
            let idx = (sy * w + x) * 4;
            b_acc += u32::from(src[idx]);
            g_acc += u32::from(src[idx + 1]);
            r_acc += u32::from(src[idx + 2]);
        }

        for y in 0..h {
            let out = (y * w + x) * 4;
            dst[out] = ((b_acc * recip) >> 16) as u8;
            dst[out + 1] = ((g_acc * recip) >> 16) as u8;
            dst[out + 2] = ((r_acc * recip) >> 16) as u8;
            dst[out + 3] = 255;

            let yi = isize::try_from(y).unwrap_or(0);
            let remove_y = usize::try_from((yi - r_isize).clamp(0, max_y)).unwrap_or(0);
            let add_y = usize::try_from((yi + r_isize + 1).clamp(0, max_y)).unwrap_or(0);
            let rem_idx = (remove_y * w + x) * 4;
            let add_idx = (add_y * w + x) * 4;

            b_acc = b_acc + u32::from(src[add_idx]) - u32::from(src[rem_idx]);
            g_acc = g_acc + u32::from(src[add_idx + 1]) - u32::from(src[rem_idx + 1]);
            r_acc = r_acc + u32::from(src[add_idx + 2]) - u32::from(src[rem_idx + 2]);
        }
    }
}

/// Encodes a top-down 32bpp BGRA buffer as an uncompressed Windows BMP image (54-byte header).
#[must_use]
pub fn encode_bgra_as_bmp(bgra: &[u8], width: u32, height: u32) -> Vec<u8> {
    let expected = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if width == 0 || height == 0 || bgra.len() < expected {
        return Vec::new();
    }

    let file_size = 54u32.saturating_add(u32::try_from(expected).unwrap_or(0));
    let mut out = Vec::with_capacity(54 + expected);

    // BITMAPFILEHEADER (14 bytes)
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());

    // BITMAPINFOHEADER (40 bytes) — negative biHeight encodes top-down scanline order.
    let neg_height = -(i32::try_from(height).unwrap_or(1));
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&i32::try_from(width).unwrap_or(1).to_le_bytes());
    out.extend_from_slice(&neg_height.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel (BGRA)
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB uncompressed
    out.extend_from_slice(&u32::try_from(expected).unwrap_or(0).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes()); // 72 DPI
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    out.extend_from_slice(&bgra[..expected]);
    out
}

/// Runs the complete SnapshotBlur CPU pipeline: adaptive downsample → three-pass box blur → 32bpp BMP.
#[must_use]
pub fn snapshot_blur_to_bmp(src_bgra: &[u8], width: u32, height: u32) -> Vec<u8> {
    // Use 5× downsample (radius 3, σ ≈ 18px) for tall full-canvas captures so real desktop shapes
    // remain softly recognizable behind the translucent frosted glass while staying super fast
    // (~15ms debug / <0.6ms release) even during live window drag updates.
    let (factor, radius) = if height > 240 {
        (5, 3)
    } else {
        (SNAPSHOT_DOWNSAMPLE, SNAPSHOT_BLUR_RADIUS)
    };
    let (mut small, sw, sh) = downsample_bgra(src_bgra, width, height, factor);
    if small.is_empty() {
        return Vec::new();
    }
    box_blur_two_pass_bgra(&mut small, sw, sh, radius);
    encode_bgra_as_bmp(&small, sw, sh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn snapshot_blur_pipeline_outputs_valid_bmp_and_smooths_edges() {
        let w = 800u32;
        let h = 200u32;
        let mut src = vec![0u8; (w * h * 4) as usize];
        // Left half black, right half white
        for y in 0..h {
            for x in (w / 2)..w {
                let idx = ((y * w + x) * 4) as usize;
                src[idx] = 240;
                src[idx + 1] = 240;
                src[idx + 2] = 240;
                src[idx + 3] = 255;
            }
        }

        let started = Instant::now();
        let bmp = snapshot_blur_to_bmp(&src, w, h);
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;

        assert!(bmp.starts_with(b"BM"));
        assert_eq!(bmp.len(), 54 + (200 * 50 * 4));
        // Midpoint pixel at x=100, y=25 should be smoothly blurred between 0 and 240
        let mid_idx = 54 + (25 * 200 + 100) * 4;
        assert!(bmp[mid_idx] > 40 && bmp[mid_idx] < 200);
        assert!(
            elapsed_ms < 12.0,
            "snapshot_blur_to_bmp 800x200 exceeded 12ms budget: {elapsed_ms:.2}ms"
        );
    }
}
