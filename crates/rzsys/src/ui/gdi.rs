//! GDI surfaces. A plain DC is an opaque Windows handle; a DIB's DC is
//! deliberately unavailable as a plain DC while its pixels are exposed.
//! These thread-affine GDI tokens cannot become HWNDs or posting capabilities;
//! no window-message registry stores them. DIB views remain borrow-scoped to
//! their owner (and drawing canvases cannot cross threads), so window teardown
//! never extends the lifetime of a Rust pixel view or sends it as a payload.

use std::cell::Cell;
use std::marker::PhantomData;
use std::mem::size_of;
use std::ptr::null_mut;
use std::rc::Rc;

use super::window::Hwnd;
use windows_sys::Win32::Foundation::{POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BeginPath, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection,
    CreateFontW, CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, EndPath,
    FillPath, FillRect, GdiAlphaBlend, GdiFlush, GetStockObject, GetTextExtentPoint32W,
    GetTextFaceW, IntersectClipRect, InvalidateRect, LineTo, MoveToEx, PolyBezierTo, SelectClipRgn,
    SelectObject, SetBkMode, SetDCBrushColor, SetTextColor, StrokeAndFillPath, StrokePath,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    CLEARTYPE_QUALITY, DEFAULT_CHARSET, DIB_RGB_COLORS, DRAW_TEXT_FORMAT, HBITMAP, HDC, HGDIOBJ,
    PAINTSTRUCT, PS_SOLID, SRCCOPY,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

/// A GDI DC that has no Rust-visible pixel storage. It is a Windows handle,
/// not a dereferenceable Rust pointer. Windows rejects stale or wrong handles.
#[derive(Clone, Copy)]
pub struct Dc(HDC, PhantomData<Rc<()>>);

impl Dc {
    pub fn null() -> Self {
        Self(null_mut(), PhantomData)
    }

    pub fn is_null(self) -> bool {
        self.0.is_null()
    }

    pub fn compatible(like: Option<Dc>) -> Self {
        // SAFETY: A null DC requests the default display format; any other
        // value came from rzsys and Windows validates a stale handle.
        Self(
            unsafe { CreateCompatibleDC(like.map_or(null_mut(), |dc| dc.0)) },
            PhantomData,
        )
    }

    pub fn delete(self) {
        // SAFETY: Windows validates the handle; deleting a stale DC fails.
        unsafe { DeleteDC(self.0) };
    }

    pub fn screen() -> Self {
        // SAFETY: A null window requests the screen DC; no Rust pointer is used.
        Self(
            unsafe { windows_sys::Win32::Graphics::Gdi::GetDC(null_mut()) },
            PhantomData,
        )
    }

    pub fn release_screen(self) {
        // SAFETY: Windows validates the DC; this pairs the screen GetDC call.
        unsafe { windows_sys::Win32::Graphics::Gdi::ReleaseDC(null_mut(), self.0) };
    }
}

/// A compatible bitmap owned until explicitly deleted or dropped.
pub struct Bitmap(HBITMAP);

/// A borrowed GDI object handle. Ownership cannot be forged from this token.
#[derive(Clone, Copy)]
pub struct Object(HGDIOBJ);

impl Object {
    pub fn message_result(self) -> isize {
        self.0 as isize
    }
    pub fn is_null(self) -> bool {
        self.0.is_null()
    }
}

/// An owned font, brush or pen, or a non-owning stock object.
pub struct GdiObject {
    object: Object,
    owned: bool,
}

/// An owned font has the same one-handle representation as the painter's
/// old cached HFONT. Stock objects never enter this ownership type.
pub struct Font(Object);
impl Font {
    pub fn handle(&self) -> Object {
        self.0
    }
    pub fn is_null(&self) -> bool {
        self.0.is_null()
    }
    pub(crate) fn raw(&self) -> HGDIOBJ {
        self.0 .0
    }
    pub fn delete_now(&mut self) {
        if !self.is_null() {
            // SAFETY: Only CreateFontW constructs this owned font handle.
            unsafe { DeleteObject(self.0 .0) };
            self.0 = Object(null_mut());
        }
    }
}
impl Drop for Font {
    fn drop(&mut self) {
        self.delete_now();
    }
}

impl GdiObject {
    pub fn handle(&self) -> Object {
        self.object
    }
    pub fn delete_now(&mut self) {
        if self.owned {
            // SAFETY: This object owns only a GDI-created font, brush or pen.
            unsafe { DeleteObject(self.object.0) };
            self.owned = false;
        }
    }
    pub fn is_null(&self) -> bool {
        self.object.is_null()
    }
}

impl Drop for GdiObject {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: Only GDI creation functions construct owned objects;
            // borrowed handles can never be promoted into ownership.
            unsafe { DeleteObject(self.object.0) };
        }
    }
}

impl Bitmap {
    pub fn compatible(like: Dc, w: i32, h: i32) -> Self {
        // SAFETY: Windows validates the DC and dimensions, returning a null
        // handle on failure. No caller memory is passed.
        Self(unsafe { CreateCompatibleBitmap(like.0, w, h) })
    }

    pub fn is_null(&self) -> bool {
        self.0.is_null()
    }

    /// Delete at the same point as the old code, leaving Drop inert.
    pub fn delete_now(&mut self) {
        if !self.0.is_null() {
            // SAFETY: This bitmap handle came from GDI; Windows rejects a
            // stale handle. The handle is cleared to avoid a second delete.
            unsafe { DeleteObject(self.0) };
            self.0 = null_mut();
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        self.delete_now();
    }
}

#[inline]
pub fn select_bitmap(dc: Dc, bitmap: &Bitmap) -> Object {
    // SAFETY: The bitmap remains owned through selection; GDI validates both
    // handles and returns the previous object.
    Object(unsafe { SelectObject(dc.0, bitmap.0) })
}

#[inline]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn restore_object(dc: Dc, old: Object) {
    // SAFETY: GDI validates the object and DC handles. A stale old object
    // fails selection; no Rust memory is dereferenced.
    unsafe { SelectObject(dc.0, old.0) };
}

mod sealed {
    use windows_sys::Win32::Graphics::Gdi::HDC;
    pub struct RawDc(pub(super) HDC);
    pub trait Raw {
        fn raw(&self) -> RawDc;
    }
}

/// A destination for GDI calls. Only rzsys creates implementations.
pub trait Surface: sealed::Raw {}

impl sealed::Raw for Dc {
    fn raw(&self) -> sealed::RawDc {
        sealed::RawDc(self.0)
    }
}
impl Surface for Dc {}

/// A borrow of a DIB as a GDI destination. It cannot coexist with a pixel slice.
pub struct DibCanvas<'a> {
    dib: &'a mut Dib,
}

impl sealed::Raw for DibCanvas<'_> {
    fn raw(&self) -> sealed::RawDc {
        sealed::RawDc(self.dib.dc)
    }
}
impl Surface for DibCanvas<'_> {}

/// A top-down, 32-bit DIB and its selected memory DC. The only way to draw
/// on it takes a mutable borrow, so drawing cannot overlap a pixel slice.
pub struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    len: usize,
    drawn: Cell<bool>,
    _thread: PhantomData<Rc<()>>,
}

impl Dib {
    /// The same creation and failure order as the painter's scratch DIB.
    pub fn new(w: i32, h: i32) -> Option<Self> {
        let len = usize::try_from(w)
            .ok()?
            .checked_mul(usize::try_from(h).ok()?)?;
        if len == 0 || len > isize::MAX as usize / size_of::<u32>() || h == i32::MIN {
            return None;
        }
        // SAFETY: GDI receives a fully initialized bitmap description and
        // returns handles and a mapped pixel pointer owned by this DIB.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            if old.is_null() {
                // Not selected: drawing on dc would not reach its pixels.
                DeleteObject(bitmap);
                DeleteDC(dc);
                return None;
            }
            // The public pixel slice may be read before the first drawing.
            // Initialize the mapping rather than expose uninitialized u32s.
            std::ptr::write_bytes(bits.cast::<u32>(), 0, len);
            Some(Self {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                len,
                drawn: Cell::new(false),
                _thread: PhantomData,
            })
        }
    }

    pub fn canvas(&mut self) -> DibCanvas<'_> {
        self.drawn.set(true);
        DibCanvas { dib: self }
    }

    /// Flushes pending GDI work after drawing, as the path painter does.
    pub fn flush(&self) {
        // SAFETY: GdiFlush synchronizes the current thread's GDI batch.
        unsafe { GdiFlush() };
        self.drawn.set(false);
    }

    /// The DIB's pixels, top row first. This borrow excludes a destination
    /// canvas; a prior destination draw is flushed before Rust touches them.
    pub fn pixels(&mut self) -> &mut [u32] {
        if self.drawn.get() {
            self.flush();
        }
        // SAFETY: CreateDIBSection provided at least len 32-bit pixels; the
        // selected bitmap remains owned here and no canvas borrow overlaps.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: These are the selected DC and bitmap from Dib::new. Restore
        // the old object before deleting the bitmap, then delete the DC.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// A DIB used by the headless demo as a screen. It gives out only a plain
/// DC and copied readback data, never a borrowed pixel slice. This permits
/// its painter to keep a Copy DC without aliasing Rust-visible memory.
pub struct ReadbackDib {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *const u8,
    len: usize,
    _thread: PhantomData<Rc<()>>,
}

impl ReadbackDib {
    pub fn new(w: i32, h: i32) -> Option<Self> {
        let len = usize::try_from(w)
            .ok()?
            .checked_mul(usize::try_from(h).ok()?)?
            .checked_mul(4)?;
        if len == 0 || len > isize::MAX as usize || h == i32::MIN {
            return None;
        }
        // SAFETY: The initialized bitmap description is valid for the call;
        // the returned mapping is owned until Drop. Each handle is either a
        // GDI handle or null on failure, as in the original demo Screen.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // top row first
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let old = SelectObject(dc, bitmap);
            if !bits.is_null() {
                std::ptr::write_bytes(bits.cast::<u8>(), 0, len);
            }
            Some(Self {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                len,
                _thread: PhantomData,
            })
        }
    }

    pub fn dc(&self) -> Dc {
        Dc(self.dc, PhantomData)
    }

    pub fn snapshot(&self) -> Vec<u8> {
        if self.bits.is_null() {
            return Vec::new();
        }
        // SAFETY: The mapping has len bytes, remains owned here and cannot
        // be accessed on another thread. Flush completes queued GDI writes.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, self.len).to_vec()
        }
    }

    pub fn digest(&self) -> u64 {
        if self.bits.is_null() {
            return 0xcbf2_9ce4_8422_2325;
        }
        // SAFETY: As for snapshot, the flush makes the mapping stable for
        // this synchronous read. No borrowed slice escapes this function.
        let bytes = unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, self.len)
        };
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|px| &px[..3])
            .fold(0xcbf2_9ce4_8422_2325, |h, b| {
                (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
            })
    }
}

impl Drop for ReadbackDib {
    fn drop(&mut self) {
        // SAFETY: These are the original Screen's restore/delete calls in
        // the same order; Windows checks null or stale GDI handles.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// The same premultiplied alpha blend used by the painter's scratch bitmap.
const BLEND: BLENDFUNCTION = BLENDFUNCTION {
    BlendOp: AC_SRC_OVER as u8,
    BlendFlags: 0,
    SourceConstantAlpha: 255,
    AlphaFormat: AC_SRC_ALPHA as u8,
};

/// Blend a DIB into a plain destination. The DIB is borrowed as a source,
/// so a mutable pixel slice cannot coexist with this call.
#[inline]
pub fn alpha_blend(dst: Dc, x: i32, y: i32, w: i32, h: i32, src: &Dib) -> bool {
    // SAFETY: Both DCs are GDI handles supplied by rzsys; the source DIB
    // remains alive through the call and its pixels cannot be mutably borrowed.
    unsafe { GdiAlphaBlend(dst.0, x, y, w, h, src.dc, 0, 0, w, h, BLEND) != 0 }
}

/// A selected GDI object. The prior object is restored before this object
/// is deleted, matching the painter's existing selection guard.
pub struct Selected {
    dc: HDC,
    old: HGDIOBJ,
    owned: Option<Object>,
}

impl Selected {
    /// `owned` is a newly created object; a stock or cached object is passed
    /// without ownership. Invalid handles fail selection rather than UB.
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    pub fn new(dst: &impl Surface, mut object: GdiObject) -> Self {
        let mut selected = Self::borrowed(dst, object.handle());
        selected.owned = object.owned.then_some(object.handle());
        object.owned = false;
        selected
    }

    pub fn borrowed(dst: &impl Surface, object: Object) -> Self {
        // SAFETY: SelectObject validates both GDI handles and retains no Rust
        // pointers. The guard restores the old object before deleting owned.
        let old = unsafe { SelectObject(dst.raw().0, object.0) };
        Self {
            dc: dst.raw().0,
            old,
            owned: None,
        }
    }

    pub fn ok(&self) -> bool {
        !self.old.is_null()
    }
}

impl Drop for Selected {
    fn drop(&mut self) {
        // SAFETY: The DC and objects are GDI handles; Windows rejects stale
        // handles, and this matches the original restore/delete order.
        unsafe {
            if self.ok() {
                SelectObject(self.dc, self.old);
            }
            if let Some(object) = self.owned {
                DeleteObject(object.0);
            }
        }
    }
}

/// Start a GDI path on a borrowed surface.
#[inline]
pub fn begin_path(dst: &impl Surface) -> bool {
    // SAFETY: The surface provides a GDI DC; no caller memory is retained.
    unsafe { BeginPath(dst.raw().0) != 0 }
}

#[inline]
pub fn move_to(dst: &impl Surface, x: i32, y: i32) -> bool {
    // SAFETY: A numeric point and a GDI DC contain no caller pointers.
    unsafe { MoveToEx(dst.raw().0, x, y, null_mut()) != 0 }
}

#[inline]
pub fn line_to(dst: &impl Surface, x: i32, y: i32) -> bool {
    // SAFETY: A numeric point and a GDI DC contain no caller pointers.
    unsafe { LineTo(dst.raw().0, x, y) != 0 }
}

#[inline]
pub fn poly_bezier_to(dst: &impl Surface, points: &[POINT]) -> bool {
    // SAFETY: The count is derived from the slice, which remains alive for
    // this synchronous GDI call.
    unsafe { PolyBezierTo(dst.raw().0, points.as_ptr(), points.len() as u32) != 0 }
}

#[inline]
pub fn end_path(dst: &impl Surface) -> bool {
    // SAFETY: The surface provides a GDI DC; no caller memory is retained.
    unsafe { EndPath(dst.raw().0) != 0 }
}

#[inline]
pub fn draw_path(dst: &impl Surface, fill: bool, stroke: bool) -> bool {
    // SAFETY: The surface provides a GDI DC; these calls have no raw data
    // pointers and Windows validates the DC.
    unsafe {
        (match (fill, stroke) {
            (true, true) => StrokeAndFillPath(dst.raw().0),
            (true, false) => FillPath(dst.raw().0),
            _ => StrokePath(dst.raw().0),
        }) != 0
    }
}

#[inline]
pub fn brush(color: u32) -> GdiObject {
    // SAFETY: GDI returns an owned handle; an invalid color only changes
    // drawing, not memory safety.
    let object = Object(unsafe { CreateSolidBrush(color) });
    GdiObject {
        object,
        owned: true,
    }
}

#[inline]
pub fn pen(width: i32, color: u32) -> GdiObject {
    // SAFETY: GDI returns an owned handle; the numeric parameters are
    // validated by Windows.
    let object = Object(unsafe { CreatePen(PS_SOLID, width, color) });
    GdiObject {
        object,
        owned: true,
    }
}

#[inline]
pub fn stock_object(kind: i32) -> GdiObject {
    // SAFETY: An unsupported stock object number returns a null handle.
    let object = Object(unsafe { GetStockObject(kind) });
    GdiObject {
        object,
        owned: false,
    }
}

#[inline]
pub fn select_clip_none(dst: &impl Surface) -> i32 {
    // SAFETY: A null region removes the clip; no Rust pointer is passed.
    unsafe { SelectClipRgn(dst.raw().0, null_mut()) }
}

#[inline]
pub fn intersect_clip_rect(dst: &impl Surface, r: RECT) -> i32 {
    // SAFETY: GDI receives only four numeric coordinates and its own DC.
    unsafe { IntersectClipRect(dst.raw().0, r.left, r.top, r.right, r.bottom) }
}

#[inline]
pub fn set_bk_mode(dst: &impl Surface, mode: i32) -> i32 {
    // SAFETY: GDI validates the DC and numeric mode.
    unsafe { SetBkMode(dst.raw().0, mode) }
}

#[inline]
pub fn set_text_color(dst: &impl Surface, color: u32) -> u32 {
    // SAFETY: GDI validates the DC and numeric color.
    unsafe { SetTextColor(dst.raw().0, color) }
}

#[inline]
pub fn set_dc_brush_color(dst: &impl Surface, color: u32) -> u32 {
    // SAFETY: GDI validates the DC and numeric color.
    unsafe { SetDCBrushColor(dst.raw().0, color) }
}

#[inline]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn fill_rect(dst: &impl Surface, r: RECT, brush: Object) -> bool {
    // SAFETY: The rectangle is stack-owned through the synchronous call;
    // GDI validates the brush handle.
    unsafe { FillRect(dst.raw().0, &r, brush.0) != 0 }
}

#[inline]
pub fn draw_text(
    dst: &impl Surface,
    units: &mut [u16],
    r: &mut RECT,
    flags: DRAW_TEXT_FORMAT,
) -> i32 {
    if units.is_empty() || flags & windows_sys::Win32::Graphics::Gdi::DT_MODIFYSTRING != 0 {
        return 0;
    }
    let Ok(len) = i32::try_from(units.len()) else {
        return 0;
    };
    // SAFETY: The text length is computed from the live slice; DrawTextW
    // receives a mutable RECT and retains neither pointer.
    unsafe { DrawTextW(dst.raw().0, units.as_mut_ptr(), len, r, flags) }
}

#[inline]
pub fn text_extent(dst: &impl Surface, units: &[u16], size: &mut SIZE) -> bool {
    let Ok(len) = i32::try_from(units.len()) else {
        return false;
    };
    // SAFETY: The length is bounded by the slice; GDI writes only to size.
    unsafe { GetTextExtentPoint32W(dst.raw().0, units.as_ptr(), len, size) != 0 }
}

#[inline]
pub fn bit_blt(dst: &impl Surface, src: Dc, r: RECT) -> bool {
    // SAFETY: The numeric rectangle and two GDI DCs contain no Rust data
    // pointers. Windows validates stale handles.
    unsafe {
        BitBlt(
            dst.raw().0,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            src.0,
            r.left,
            r.top,
            SRCCOPY,
        ) != 0
    }
}

/// A font created for the requested face. The caller selects it through a
/// guard and owns the returned handle until it is deleted.
pub fn create_font(height: i32, weight: i32, cleartype: bool, face: &str) -> Font {
    let name = crate::wide(face);
    // SAFETY: The face is NUL-terminated and lives for the synchronous
    // call; all other parameters are numeric and match the original font.
    let object = Object(unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            if cleartype {
                CLEARTYPE_QUALITY as u32
            } else {
                0
            },
            0,
            name.as_ptr(),
        )
    });
    Font(object)
}

pub fn text_face(dst: &impl Surface) -> String {
    let mut got = [0u16; 64];
    // SAFETY: GDI writes at most the array length and returns its count.
    let n = unsafe { GetTextFaceW(dst.raw().0, got.len() as i32, got.as_mut_ptr()) };
    String::from_utf16_lossy(&got[..(n.max(1) - 1) as usize])
}

/// Font availability is probed once, with the original unconditional
/// restore even when selection failed. Keep that special case out of the
/// selection guard used by every text paint.
pub fn selected_text_face(dst: Dc, font: Object) -> String {
    // SAFETY: Both are GDI handles; selection validates them and retains no
    // Rust pointers. Restoration precedes deletion by the font's owner.
    let old = unsafe { SelectObject(dst.0, font.0) };
    let face = text_face(&dst);
    // SAFETY: The original probe always restored the returned GDI object.
    unsafe { SelectObject(dst.0, old) };
    face
}

/// A paint session pairs BeginPaint with EndPaint even on early return.
pub struct PaintSession {
    hwnd: Hwnd,
    ps: PAINTSTRUCT,
    dc: Dc,
    _thread: PhantomData<Rc<()>>,
}

impl PaintSession {
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    pub fn begin(hwnd: impl Into<Hwnd>) -> Self {
        let hwnd = hwnd.into();
        // SAFETY: Windows validates hwnd and initializes the paint struct;
        // the matching EndPaint runs in Drop on the same thread.
        let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
        // SAFETY: ps is writable and the OS validates hwnd.
        let dc = Dc(unsafe { BeginPaint(hwnd.raw(), &mut ps) }, PhantomData);
        Self {
            hwnd,
            ps,
            dc,
            _thread: PhantomData,
        }
    }

    pub fn dc(&self) -> Dc {
        self.dc
    }
    pub fn part(&self) -> RECT {
        self.ps.rcPaint
    }
}

impl Drop for PaintSession {
    fn drop(&mut self) {
        // SAFETY: This is the hwnd and initialized PAINTSTRUCT from BeginPaint.
        unsafe { EndPaint(self.hwnd.raw(), &self.ps) };
    }
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn client_rect(hwnd: impl Into<Hwnd>) -> RECT {
    // SAFETY: RECT consists solely of integer coordinates.
    let mut r: RECT = unsafe { std::mem::zeroed() };
    // SAFETY: Windows validates hwnd; r is writable through the call.
    unsafe { GetClientRect(hwnd.into().raw(), &mut r) };
    r
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn window_dpi(hwnd: impl Into<Hwnd>) -> u32 {
    // SAFETY: Windows validates hwnd and returns zero on failure.
    unsafe { GetDpiForWindow(hwnd.into().raw()) }
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn invalidate(hwnd: impl Into<Hwnd>) {
    // SAFETY: A null rectangle invalidates the whole client area; Windows
    // validates hwnd and retains no caller pointer.
    unsafe { InvalidateRect(hwnd.into().raw(), null_mut(), 0) };
}

pub fn flush() {
    // SAFETY: Flush synchronizes only the current thread's GDI batch.
    unsafe { GdiFlush() };
}
