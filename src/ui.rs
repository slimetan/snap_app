//! Hàm vẽ GDI và thông tin màn hình dùng chung cho lớp chụp và khung nổi.

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::draw::Font;
use crate::geom::Rect;
use crate::wide;

pub const ICONS: &str = "Segoe MDL2 Assets";

pub fn to_win(r: Rect) -> RECT {
    RECT { left: r.l, top: r.t, right: r.r, bottom: r.b }
}

pub fn from_win(r: RECT) -> Rect {
    Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }
}

/// GDI dùng 0xBBGGRR, GDI+ dùng 0xRRGGBB.
pub fn swap_rb(c: u32) -> u32 {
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
    with_font(dc, "Segoe UI", px, 0, || unsafe { GetTextExtentPoint32W(dc, s.as_ptr(), s.len() as i32 - 1, &mut size) });
    (size.cx, size.cy)
}

/// Nhãn chữ trắng nền đen.
pub fn tag(dc: HDC, r: Rect, s: &str, px: i32) {
    fill(dc, r, 0x202020);
    text(dc, s, r, "Segoe UI", px, 0, 0xFFFFFF);
}

pub fn set_cursor(id: *const u16) {
    unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), id)) };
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
