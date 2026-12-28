//! Compose the entire popup into one premultiplied BGRA bitmap. Native
//! child buttons keep their hit testing, keyboard and accessibility behavior.
use super::*;
use windows_sys::Win32::Foundation::{POINT, SIZE};

// Higher DPI already provides more physical samples per logical pixel.
// Bound the temporary bitmap while retaining at least 2x antialiasing.
pub(super) fn samples(dpi: i32) -> i32 {
    match dpi {
        ..=120 => 4,
        121..=191 => 3,
        _ => 2,
    }
}

struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
}

impl Dib {
    unsafe fn new(width: i32, height: i32) -> io::Result<Self> {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err(io::Error::last_os_error());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let previous = if bitmap.is_null() {
            null_mut()
        } else {
            SelectObject(dc, bitmap)
        };
        if previous.is_null() {
            let error = io::Error::last_os_error();
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            DeleteDC(dc);
            return Err(error);
        }
        Ok(Self {
            dc,
            bitmap,
            previous,
            bits: bits.cast(),
        })
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

// GDI leaves alpha undefined. Restore opaque content, and use fractional
// coverage for the outside edge rather than a binary window region.
fn finish(pixels: &mut [u32], width: usize, radius: usize, stroke: i32, border: COLORREF) {
    let height = pixels.len() / width;
    let r = radius.min(width / 2).min(height / 2);
    let border = border.swap_bytes() >> 8;
    for pixel in pixels.iter_mut() {
        *pixel |= 0xff000000;
    }
    for y in 0..r {
        for x in 0..r {
            let dx = (r - x) as f32 - 0.5;
            let dy = (r - y) as f32 - 0.5;
            let d = r as f32 + 0.5 - (dx * dx + dy * dy).sqrt();
            if d >= stroke as f32 + 1.0 {
                continue;
            }
            let alpha = (255.0 * d.clamp(0.0, 1.0)).round() as u32;
            let inner = (255.0 * (d - stroke as f32).clamp(0.0, 1.0)).round() as u32;
            for row in [y, height - 1 - y] {
                for col in [x, width - 1 - x] {
                    let p = &mut pixels[row * width + col];
                    let mut out = alpha << 24;
                    for shift in [0, 8, 16] {
                        let value = ((*p >> shift) & 255) * inner
                            + ((border >> shift) & 255) * (alpha - inner);
                        out |= ((value + 127) / 255) << shift;
                    }
                    *p = out;
                }
            }
        }
    }
}

// Layout and painting must agree on glyph advances and line breaks.
pub(super) unsafe fn set_scale(dc: HDC, dpi: i32) {
    let factor = samples(dpi);
    SetMapMode(dc, MM_ANISOTROPIC);
    SetWindowExtEx(dc, 1, 1, null_mut());
    SetViewportExtEx(dc, factor, factor, null_mut());
}

impl CardWindow {
    pub(super) unsafe fn render(&self, hwnd: HWND, print: Option<HDC>) -> io::Result<()> {
        let (w, h) = (self.bounds.right, self.bounds.bottom);
        let surface = Dib::new(w, h)?;
        let factor = samples(self.dpi);
        let large = Dib::new(w * factor, h * factor)?;
        set_scale(large.dc, self.dpi);
        self.draw(large.dc, hwnd);
        SetMapMode(large.dc, MM_TEXT);
        SetStretchBltMode(surface.dc, HALFTONE);
        SetBrushOrgEx(surface.dc, 0, 0, null_mut());
        if StretchBlt(
            surface.dc,
            0,
            0,
            w,
            h,
            large.dc,
            0,
            0,
            w * factor,
            h * factor,
            SRCCOPY,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(surface.bits, w as usize * h as usize);
        finish(
            pixels,
            w as usize,
            scale(super::appearance::RADIUS, self.dpi) as usize,
            scale(1, self.dpi),
            self.palette.get().border,
        );
        if let Some(dc) = print {
            BitBlt(dc, 0, 0, w, h, surface.dc, 0, 0, SRCCOPY);
            return Ok(());
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        if UpdateLayeredWindow(
            hwnd,
            null_mut(),
            std::ptr::null(),
            &SIZE { cx: w, cy: h },
            surface.dc,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[test]
fn corners_have_symmetric_partial_alpha_and_opaque_interior() {
    let mut pixels = vec![0x00ffffff; 80 * 40];
    finish(&mut pixels, 80, 14, 1, 0xffffff);
    assert_eq!(pixels[0], 0);
    assert_eq!(pixels[80 * 20 + 40], 0xffffffff);
    assert!(pixels.iter().any(|p| (1..255).contains(&(p >> 24))));
    for (i, &p) in pixels.iter().enumerate() {
        assert_eq!(p, pixels[pixels.len() - 1 - i]);
        assert_eq!(p & 255, p >> 24);
    }
}
