//! Owned icon construction used by the tray and title bars.
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DrawIconEx, DI_NORMAL, HICON, ICONINFO,
};

/// An icon created or loaded by rzsys, never a caller-supplied raw handle.
#[derive(Clone, Copy)]
pub struct Icon(HICON);
impl Icon {
    pub const NONE: Self = Self(null_mut());
    pub fn is_null(self) -> bool {
        self.0.is_null()
    }
    pub(crate) fn raw(self) -> HICON {
        self.0
    }
    pub(crate) fn from_native(raw: HICON) -> Self {
        Self(raw)
    }
}
fn checked_pixels(size: i32) -> Option<usize> {
    let n = usize::try_from(size).ok()?.checked_mul(size as usize)?;
    (n > 0 && n <= isize::MAX as usize / 4).then_some(n)
}

/// Render an icon onto a solid DIB for the existing pixel regression test.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn render(icon: Icon, size: i32, background: u32) -> Option<Vec<u32>> {
    let count = checked_pixels(size)?;
    // SAFETY: Dimensions and all slice lengths are checked. The DIB mapping
    // is kept live until after the copy; GdiFlush completes DrawIconEx before
    // Rust reads pixels. No borrowed mapping escapes this function.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            DeleteObject(bitmap);
            DeleteDC(dc);
            return None;
        }
        std::slice::from_raw_parts_mut(bits.cast::<u32>(), count).fill(background);
        let old = SelectObject(dc, bitmap);
        let drawn = DrawIconEx(dc, 0, 0, icon.0, size, size, 0, null_mut(), DI_NORMAL) != 0;
        GdiFlush();
        let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), count).to_vec();
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        drawn.then_some(pixels)
    }
}
pub fn badge(
    text: &str,
    bg: u32,
    fg: u32,
    size: i32,
    make_font: impl FnOnce(i32, i32) -> super::gdi::Font,
) -> Icon {
    let Some(count) = checked_pixels(size) else {
        return Icon::NONE;
    };
    // SAFETY: Dimensions are checked; all GDI handles and the DIB mapping
    // remain owned here. SelectObject returning the old bitmap synchronizes
    // prior batched drawing before Rust changes the pixel alpha.
    unsafe {
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let color = if dc.is_null() {
            null_mut()
        } else {
            CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0)
        };
        if color.is_null() || bits.is_null() {
            // Out of GDI resources: no icon, and nothing left behind.
            if !color.is_null() {
                DeleteObject(color);
            }
            if !dc.is_null() {
                DeleteDC(dc);
            }
            ReleaseDC(null_mut(), screen);
            return Icon::NONE;
        }
        // Even if a later GDI drawing call fails, the alpha pass must read
        // initialized pixels. This does not add a GDI call or affect a
        // successfully filled badge.
        std::ptr::write_bytes(bits.cast::<u32>(), 0, count);
        let old_bitmap = SelectObject(dc, color);

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: size,
            bottom: size,
        };
        let brush = CreateSolidBrush(bg);
        FillRect(dc, &rect, brush);
        DeleteObject(brush);

        let height = if text.chars().count() >= 3 {
            size * 11 / 20
        } else {
            size * 3 / 4
        };
        // The face for text of this size on a 16-pixel icon, whatever the DPI.
        let font = make_font(height, height * 16 / size.max(1));
        let old_font = SelectObject(dc, font.raw());
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, fg);
        let mut w: Vec<u16> = text.encode_utf16().collect();
        let mut empty = 0u16;
        DrawTextW(
            dc,
            if w.is_empty() {
                &mut empty
            } else {
                w.as_mut_ptr()
            },
            w.len().min(i32::MAX as usize) as i32,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(dc, old_font);
        drop(font);
        SelectObject(dc, old_bitmap);

        // GDI leaves alpha at 0; make every pixel opaque.
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), count);
        for p in pixels {
            *p |= 0xff00_0000;
        }

        let mask = CreateBitmap(size, size, 1, 1, null());
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask);
        DeleteObject(color);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        Icon(icon)
    }
}

pub fn from_pixels(pixels: &[u32], size: i32) -> Icon {
    let Some(count) = checked_pixels(size) else {
        return Icon::NONE;
    };
    // SAFETY: The DIB has count pixels; the input slice is checked before
    // copying. The mask allocation includes GDI row padding. All resources
    // remain owned through CreateIconIndirect, which copies their contents.
    unsafe {
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let color = CreateDIBSection(null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if color.is_null() || bits.is_null() || pixels.len() != count {
            if !color.is_null() {
                DeleteObject(color);
            }
            return Icon::NONE;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
        // The alpha channel decides what shows; the mask is all "opaque".
        // Its rows are padded to 16 bits.
        let mask_bits = vec![0u8; (size as usize).div_ceil(16) * 2 * size as usize];
        let mask = CreateBitmap(size, size, 1, 1, mask_bits.as_ptr().cast());
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask);
        DeleteObject(color);
        Icon(icon)
    }
}
