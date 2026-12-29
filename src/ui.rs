//! Hàm vẽ GDI và thông tin màn hình dùng chung cho lớp chụp và khung nổi.

use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::{self as gp, FillModeAlternate, SmoothingModeAntiAlias, UnitWorld};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::draw::Font;
use crate::geom::Rect;
use crate::{config, wide};

pub const ICONS: &str = "Segoe MDL2 Assets";

pub fn to_win(r: Rect) -> RECT {
    RECT { left: r.l, top: r.t, right: r.r, bottom: r.b }
}

pub fn from_win(r: RECT) -> Rect {
    Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }
}

/// GDI dùng 0xBBGGRR, GDI+ dùng 0xRRGGBB.
pub const fn swap_rb(c: u32) -> u32 {
    (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF
}

/// Vùng (toạ độ màn hình) và DPI của màn hình gần điểm đó nhất.
pub fn monitor_at(p: (i32, i32)) -> (Rect, i32) {
    let mut dpi = (96, 96);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..unsafe { std::mem::zeroed() } };
    unsafe {
        let mon = MonitorFromPoint(POINT { x: p.0, y: p.1 }, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(mon, &mut info);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi.0, &mut dpi.1);
    }
    (from_win(info.rcMonitor), dpi.0 as i32)
}

/// Vùng bao tất cả màn hình.
pub fn virtual_screen() -> Rect {
    let m = |i| unsafe { GetSystemMetrics(i) };
    Rect::new(m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN))
}

pub fn fill(dc: HDC, r: Rect, color: COLORREF) {
    unsafe {
        SetDCBrushColor(dc, color);
        FillRect(dc, &to_win(r), GetStockObject(DC_BRUSH));
    }
}

/// Chữ giao diện: dày hơn chữ thường, mỏng hơn chữ đậm. `res/pages.rc` ghi cùng tên này.
pub const UI_FONT: &str = "Segoe UI Semibold";

/// `style`: các cờ `Font::BOLD`...
pub fn with_font<T>(dc: HDC, face: &str, px: i32, style: i32, f: impl FnOnce() -> T) -> T {
    let has = |flag: i32| (style & flag != 0) as u32;
    let weight = if style & Font::BOLD != 0 { 700 } else { 400 };
    unsafe {
        let font = CreateFontW(
            -px, 0, 0, 0, weight, has(Font::ITALIC), has(Font::UNDERLINE), has(Font::STRIKE),
            DEFAULT_CHARSET as _, 0, 0, ANTIALIASED_QUALITY as _, 0, wide(face).as_ptr(),
        );
        let old = SelectObject(dc, font);
        let out = f();
        SelectObject(dc, old);
        DeleteObject(font);
        out
    }
}

pub fn text(dc: HDC, s: &str, r: Rect, face: &str, px: i32, style: i32, color: COLORREF) {
    let s = wide(s);
    with_font(dc, face, px, style, || unsafe {
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        DrawTextW(dc, s.as_ptr(), -1, &mut to_win(r), DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
    })
}

pub fn text_size(dc: HDC, s: &str, px: i32) -> (i32, i32) {
    let s = wide(s);
    let mut size = SIZE { cx: 0, cy: 0 };
    with_font(dc, UI_FONT, px, 0, || unsafe { GetTextExtentPoint32W(dc, s.as_ptr(), s.len() as i32 - 1, &mut size) });
    (size.cx, size.cy)
}

/// Nhãn nhỏ đè lên màn hình.
pub fn tag(dc: HDC, r: Rect, s: &str, px: i32) {
    let t = theme();
    panel(dc, r, r.h() / 2, t.surface, t.outline);
    text(dc, s, r, UI_FONT, px, 0, t.text);
}

/// Bảng màu giao diện, dạng màu của GDI.
pub struct Theme {
    pub background: COLORREF,
    pub surface: COLORREF,
    pub outline: COLORREF,
    pub text: COLORREF,
    /// Chữ phụ và icon thường.
    pub text_dim: COLORREF,
    pub primary: COLORREF,
    pub on_primary: COLORREF,
    /// Nền và chữ của mục đang chọn.
    pub picked: COLORREF,
    pub on_picked: COLORREF,
}

const DARK: Theme = Theme {
    background: swap_rb(0x141414),
    surface: swap_rb(0x222222),
    outline: swap_rb(0x2E2E2E),
    text: swap_rb(0xE8E8E8),
    text_dim: swap_rb(0x9FA3A6),
    primary: swap_rb(0x8FB420),
    on_primary: swap_rb(0x141414),
    picked: swap_rb(0x2A3318),
    on_picked: swap_rb(0x8FB420),
};

const LIGHT: Theme = Theme {
    background: swap_rb(0xF5F6F7),
    surface: swap_rb(0xFFFFFF),
    outline: swap_rb(0xE6EBED),
    text: swap_rb(0x3D4449),
    text_dim: swap_rb(0x5F6A72),
    primary: swap_rb(0x43A047),
    on_primary: swap_rb(0x0B2E0D),
    picked: swap_rb(0xE8F5E9),
    on_picked: swap_rb(0x2E7D32),
};

pub fn theme() -> &'static Theme {
    if config::get().light != 0 { &LIGHT } else { &DARK }
}

/// Menu của Windows theo giao diện đang chọn.
/// shortcut: hàm số 135, 136 của uxtheme không có tài liệu, Windows bỏ chúng thì menu về màu sáng.
pub fn theme_menus() {
    unsafe {
        let dll = LoadLibraryW(w!("uxtheme.dll"));
        let ordinal = |n: usize| GetProcAddress(dll, std::ptr::without_provenance(n));
        if let (Some(set_mode), Some(flush)) = (ordinal(135), ordinal(136)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            set_mode(if config::get().light != 0 { 3 } else { 2 });
            flush();
        }
    }
}

/// Ô bo góc có viền 1 điểm ảnh. Cần GDI+ đang chạy.
pub fn panel(dc: HDC, r: Rect, radius: i32, body: COLORREF, edge: COLORREF) {
    let argb = |c| 0xFF00_0000 | swap_rb(c);
    let d = (radius * 2).min(r.w() - 1).min(r.h() - 1).max(1);
    let (right, bottom) = (r.r - 1 - d, r.b - 1 - d);
    unsafe {
        let (mut g, mut path, mut pen) = (null_mut(), null_mut(), null_mut());
        let mut brush: *mut gp::GpSolidFill = null_mut();
        gp::GdipCreateFromHDC(dc, &mut g);
        gp::GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        gp::GdipCreatePath(FillModeAlternate, &mut path);
        for (x, y, from) in [(r.l, r.t, 180.), (right, r.t, 270.), (right, bottom, 0.), (r.l, bottom, 90.)] {
            gp::GdipAddPathArcI(path, x, y, d, d, from, 90.);
        }
        gp::GdipClosePathFigure(path);
        gp::GdipCreateSolidFill(argb(body), &mut brush);
        gp::GdipCreatePen1(argb(edge), 1., UnitWorld, &mut pen);
        gp::GdipFillPath(g, brush.cast(), path);
        gp::GdipDrawPath(g, pen, path);
        gp::GdipDeletePen(pen);
        gp::GdipDeleteBrush(brush.cast());
        gp::GdipDeletePath(path);
        gp::GdipDeleteGraphics(g);
    }
}

pub fn set_cursor(id: *const u16) {
    unsafe { SetCursor(LoadCursorW(null_mut(), id)) };
}

/// Con trỏ cho cạnh / góc (hx, hy) đang kéo giãn.
pub fn resize_cursor(hx: i32, hy: i32) -> *const u16 {
    match (hx, hy) {
        (0, _) => IDC_SIZENS,
        (_, 0) => IDC_SIZEWE,
        _ if hx == hy => IDC_SIZENWSE,
        _ => IDC_SIZENESW,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tỉ lệ tương phản theo WCAG.
    fn contrast(a: COLORREF, b: COLORREF) -> f64 {
        let light = |c: COLORREF| {
            let part = |shift: u32| {
                let v = (c >> shift & 0xFF) as f64 / 255.;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(0) + 0.7152 * part(8) + 0.0722 * part(16)
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable_in_both_themes() {
        for t in [DARK, LIGHT] {
            for (name, text, behind) in [
                ("chữ / nền", t.text, t.background),
                ("chữ / thẻ", t.text, t.surface),
                ("chữ phụ / thẻ", t.text_dim, t.surface),
                ("chữ phụ / nền", t.text_dim, t.background),
                ("chữ phụ / rê chuột", t.text_dim, t.outline),
                ("chữ / nút chính", t.on_primary, t.primary),
                ("chữ / mục chọn", t.on_picked, t.picked),
            ] {
                assert!(contrast(text, behind) >= 4.5, "{name}: {:.2}", contrast(text, behind));
            }
        }
    }
}
