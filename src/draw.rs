//! Các hình vẽ lên ảnh, vẽ bằng GDI+ cho nét mượt.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::w;

use crate::geom::Rect;

/// GDI+ chỉ được nạp trong lúc giá trị này còn sống.
pub struct Gdiplus(usize);

impl Gdiplus {
    pub fn start() -> Self {
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        let mut token = 0;
        unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
        Self(token)
    }
}

impl Drop for Gdiplus {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.0) };
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Pen,
    Line,
    Arrow,
    Box,
    Marker,
    Text,
}

pub struct Shape {
    pub kind: Kind,
    /// 0xRRGGBB
    pub color: u32,
    pub width: i32,
    /// Bút / bút dạ: cả nét. Chữ: 1 điểm góc trên trái. Còn lại: điểm đầu và điểm cuối.
    pub pts: Vec<(i32, i32)>,
    pub text: Vec<u16>,
}

impl Shape {
    pub fn new(kind: Kind, color: u32, width: i32, at: (i32, i32)) -> Self {
        let pts = if matches!(kind, Kind::Line | Kind::Arrow | Kind::Box) { vec![at, at] } else { vec![at] };
        Self { kind, color, width, pts, text: Vec::new() }
    }

    pub fn drag_to(&mut self, p: (i32, i32)) {
        match self.kind {
            Kind::Pen | Kind::Marker => {
                if self.pts.last() != Some(&p) {
                    self.pts.push(p);
                }
            }
            Kind::Line | Kind::Arrow | Kind::Box => self.pts[1] = p,
            Kind::Text => self.pts[0] = p,
        }
    }

    pub fn font_px(&self) -> f32 {
        (10 + self.width * 3) as f32
    }
}

/// Vẽ các hình lên `dc`, chỉ trong `clip`; điểm `origin` của màn hình nằm ở (0, 0) của `dc`.
pub fn draw_shapes<'a>(dc: HDC, shapes: impl IntoIterator<Item = &'a Shape>, clip: Rect, origin: (i32, i32)) {
    unsafe {
        let mut g = null_mut();
        if GdipCreateFromHDC(dc, &mut g) != Ok {
            return;
        }
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
        GdipTranslateWorldTransform(g, -origin.0 as f32, -origin.1 as f32, MatrixOrderPrepend);
        GdipSetClipRectI(g, clip.l, clip.t, clip.w(), clip.h(), CombineModeReplace);
        for s in shapes {
            draw_one(g, s);
        }
        GdipDeleteGraphics(g);
    }
}

unsafe fn draw_one(g: *mut GpGraphics, s: &Shape) {
    let marker = s.kind == Kind::Marker;
    let color = s.color | if marker { 0x7000_0000 } else { 0xFF00_0000 };
    let width = (if marker { s.width * 6 } else { s.width }) as f32;
    let mut brush: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(color, &mut brush);
    let mut pen = null_mut();
    GdipCreatePen1(color, width, UnitWorld, &mut pen);
    if s.kind != Kind::Box {
        GdipSetPenStartCap(pen, LineCapRound);
        GdipSetPenEndCap(pen, LineCapRound);
        GdipSetPenLineJoin(pen, LineJoinRound);
    }

    let (p, q) = (s.pts[0], *s.pts.last().unwrap());
    match s.kind {
        Kind::Pen | Kind::Marker if s.pts.len() == 1 => {
            GdipFillEllipse(g, brush.cast(), p.0 as f32 - width / 2., p.1 as f32 - width / 2., width, width);
        }
        Kind::Pen | Kind::Marker | Kind::Line => {
            let pts: Vec<Point> = s.pts.iter().map(|p| Point { X: p.0, Y: p.1 }).collect();
            GdipDrawLinesI(g, pen, pts.as_ptr(), pts.len() as i32);
        }
        Kind::Box => {
            let r = Rect::from_points(p, q);
            GdipDrawRectangleI(g, pen, r.l, r.t, r.w() - 1, r.h() - 1);
        }
        Kind::Arrow if p != q => {
            let (dx, dy) = ((q.0 - p.0) as f32, (q.1 - p.1) as f32);
            let len = dx.hypot(dy);
            let (ux, uy) = (dx / len, dy / len);
            let head = (width * 3. + 6.).min(len);
            let (bx, by) = (q.0 as f32 - ux * head, q.1 as f32 - uy * head);
            let half = head * 0.45;
            let shaft = [Point { X: p.0, Y: p.1 }, Point { X: bx.round() as i32, Y: by.round() as i32 }];
            GdipDrawLinesI(g, pen, shaft.as_ptr(), 2);
            let tip = [
                PointF { X: q.0 as f32, Y: q.1 as f32 },
                PointF { X: bx - uy * half, Y: by + ux * half },
                PointF { X: bx + uy * half, Y: by - ux * half },
            ];
            GdipFillPolygon(g, brush.cast(), tip.as_ptr(), 3, FillModeAlternate);
        }
        Kind::Arrow => {}
        Kind::Text => {
            let (mut family, mut font) = (null_mut(), null_mut());
            GdipCreateFontFamilyFromName(w!("Segoe UI"), null_mut(), &mut family);
            GdipCreateFont(family, s.font_px(), FontStyleRegular, UnitWorld, &mut font);
            let at = RectF { X: p.0 as f32, Y: p.1 as f32, Width: 0., Height: 0. };
            GdipDrawString(g, s.text.as_ptr(), s.text.len() as i32, font, &at, null(), brush.cast());
            GdipDeleteFont(font);
            GdipDeleteFontFamily(family);
        }
    }
    GdipDeletePen(pen);
    GdipDeleteBrush(brush.cast());
}
