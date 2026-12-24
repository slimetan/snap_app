//! Ảnh 32 bit trong bộ nhớ và chụp màn hình.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct Bitmap {
    pub dc: HDC,
    handle: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub w: i32,
    pub h: i32,
}

impl Bitmap {
    pub fn new(w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // âm = dòng đầu là dòng trên cùng
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits = null_mut();
            let dc = CreateCompatibleDC(null_mut());
            let handle = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if handle.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, handle);
            Some(Self { dc, handle, old, bits: bits.cast(), w, h })
        }
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        unsafe {
            GdiFlush(); // chờ GDI vẽ xong trước khi đọc / ghi thẳng
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.handle);
            DeleteDC(self.dc);
        }
    }
}

/// Chụp tất cả màn hình. Trả ảnh và toạ độ góc trên trái (âm khi có màn hình phụ bên trái / bên trên).
pub fn grab_screen(with_cursor: bool) -> Option<(Bitmap, i32, i32)> {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let shot = Bitmap::new(GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))?;
        let screen = GetDC(null_mut());
        let ok = BitBlt(shot.dc, 0, 0, shot.w, shot.h, screen, x, y, SRCCOPY | CAPTUREBLT);
        ReleaseDC(null_mut(), screen);
        if ok == 0 {
            return None;
        }
        if with_cursor {
            draw_cursor(&shot, x, y);
        }
        Some((shot, x, y))
    }
}

unsafe fn draw_cursor(shot: &Bitmap, x: i32, y: i32) {
    let mut ci = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..std::mem::zeroed() };
    if GetCursorInfo(&mut ci) == 0 || ci.flags & CURSOR_SHOWING == 0 {
        return;
    }
    let mut info: ICONINFO = std::mem::zeroed();
    if GetIconInfo(ci.hCursor, &mut info) == 0 {
        return;
    }
    DeleteObject(info.hbmMask);
    if !info.hbmColor.is_null() {
        DeleteObject(info.hbmColor);
    }
    let (px, py) = (ci.ptScreenPos.x - info.xHotspot as i32 - x, ci.ptScreenPos.y - info.yHotspot as i32 - y);
    DrawIconEx(shot.dc, px, py, ci.hCursor, 0, 0, 0, null::<u8>() as _, DI_NORMAL);
}
