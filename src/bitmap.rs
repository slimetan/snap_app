//! Ảnh 32 bit trong bộ nhớ và chụp màn hình.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::geom::Rect;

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

    /// Màu trung bình 0xRRGGBB của một vùng, `area` phải nằm trong ảnh và không rỗng.
    pub fn average(&self, area: Rect) -> u32 {
        assert!(!area.is_empty() && area.intersect(&Rect::new(0, 0, self.w, self.h)) == area);
        let pixels = unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, (self.w * self.h) as usize)
        };
        let mut sum = [0u64; 3];
        for row in pixels.chunks_exact(self.w as usize).take(area.b as usize).skip(area.t as usize) {
            for p in &row[area.l as usize..area.r as usize] {
                for (i, s) in sum.iter_mut().enumerate() {
                    *s += (p >> (16 - 8 * i) & 0xFF) as u64;
                }
            }
        }
        sum.iter().fold(0, |c, s| c << 8 | (s / (area.w() as u64 * area.h() as u64)) as u32)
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

/// Chụp một vùng, toạ độ màn hình (âm khi có màn hình phụ bên trái / bên trên).
pub fn grab(area: Rect, with_cursor: bool) -> Option<Bitmap> {
    unsafe {
        let shot = Bitmap::new(area.w(), area.h())?;
        let screen = GetDC(null_mut());
        let ok = BitBlt(shot.dc, 0, 0, shot.w, shot.h, screen, area.l, area.t, SRCCOPY | CAPTUREBLT);
        ReleaseDC(null_mut(), screen);
        if ok == 0 {
            return None;
        }
        if with_cursor {
            draw_cursor(&shot, area.l, area.t);
        }
        Some(shot)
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
