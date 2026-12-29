//! Các hình vẽ lên ảnh: nét bằng GDI+ cho mượt, chữ bằng GDI để dùng được mọi font đã cài.

use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;

use crate::bitmap::Bitmap;
use crate::geom::Rect;
use crate::ui::{fill, swap_rb, with_font};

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
    /// Che bằng ô vuông.
    Mosaic,
    Text,
}

/// Kiểu chữ của công cụ Chữ.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Font {
    pub face: String,
    pub pt: i32,
    pub style: i32,
}

impl Font {
    pub const BOLD: i32 = 1;
    pub const ITALIC: i32 = 2;
    pub const UNDERLINE: i32 = 4;
    pub const STRIKE: i32 = 8;
    pub const MIN_PT: i32 = 6;
    pub const MAX_PT: i32 = 200;

    pub fn px(&self) -> i32 {
        self.pt * unsafe { GetDpiForSystem() } as i32 / 72
    }
}

pub struct Shape {
    pub kind: Kind,
    /// 0xRRGGBB
    pub color: u32,
    pub width: i32,
    /// Bút / bút dạ: cả nét. Chữ: 1 điểm góc trên trái. Còn lại: điểm đầu và điểm cuối.
    pub pts: Vec<(i32, i32)>,
    pub text: Vec<u16>,
    pub font: Font,
}

impl Shape {
    pub fn new(kind: Kind, color: u32, width: i32, at: (i32, i32)) -> Self {
        let pts = if matches!(kind, Kind::Line | Kind::Arrow | Kind::Box | Kind::Mosaic) { vec![at, at] } else { vec![at] };
        Self { kind, color, width, pts, text: Vec::new(), font: Font::default() }
    }

    pub fn drag_to(&mut self, p: (i32, i32)) {
        match self.kind {
            Kind::Pen | Kind::Marker => {
                if self.pts.last() != Some(&p) {
                    self.pts.push(p);
                }
            }
            Kind::Line | Kind::Arrow | Kind::Box | Kind::Mosaic => self.pts[1] = p,
            Kind::Text => self.pts[0] = p,
        }
    }
}

/// Cạnh ô vuông che ảnh theo độ dày nét đang chọn; nhỏ hơn nữa thì chữ thường còn đoán ra được.
pub fn mosaic_cell(width: i32) -> i32 {
    8 + width * 2
}

/// Vẽ các hình lên `dc`, chỉ trong `clip`; điểm `origin` của màn hình nằm ở (0, 0) của `dc`.
/// `shot`: ảnh gốc, cho hình che ô vuông.
pub fn draw_shapes<'a>(dc: HDC, shot: &Bitmap, shapes: impl IntoIterator<Item = &'a Shape>, clip: Rect, origin: (i32, i32)) {
    if clip.is_empty() {
        return;
    }
    for s in shapes {
        if s.kind == Kind::Text {
            unsafe { draw_text(dc, s, clip, origin) };
            continue;
        }
        if s.kind == Kind::Mosaic {
            draw_mosaic(dc, shot, s, clip, origin);
            continue;
        }
        unsafe {
            // GDI+ gom lệnh vẽ, nên đóng nó sau từng hình để không lẫn thứ tự với chữ của GDI
            let mut g = null_mut();
            if GdipCreateFromHDC(dc, &mut g) != Ok {
                return;
            }
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipTranslateWorldTransform(g, -origin.0 as f32, -origin.1 as f32, MatrixOrderPrepend);
            GdipSetClipRectI(g, clip.l, clip.t, clip.w(), clip.h(), CombineModeReplace);
            draw_one(g, s);
            GdipDeleteGraphics(g);
        }
    }
}

/// Màu ô lấy từ ảnh gốc chứ không từ `dc`, nên vẽ lại một phần vẫn ra đúng ô cũ.
fn draw_mosaic(dc: HDC, shot: &Bitmap, s: &Shape, clip: Rect, origin: (i32, i32)) {
    let area = Rect::from_points(s.pts[0], s.pts[1]).intersect(&Rect::new(0, 0, shot.w, shot.h));
    let cell = mosaic_cell(s.width);
    for y in (area.t..area.b).step_by(cell as usize) {
        for x in (area.l..area.r).step_by(cell as usize) {
            let block = Rect::new(x, y, cell, cell).intersect(&area);
            let r = block.intersect(&clip);
            if !r.is_empty() {
                fill(dc, Rect::new(r.l - origin.0, r.t - origin.1, r.w(), r.h()), swap_rb(shot.average(block)));
            }
        }
    }
}

unsafe fn draw_text(dc: HDC, s: &Shape, clip: Rect, origin: (i32, i32)) {
    // con trỏ của chuỗi rỗng không trỏ vào đâu, GDI vẫn đọc nó và sập
    if s.text.is_empty() {
        return;
    }
    let saved = SaveDC(dc);
    IntersectClipRect(dc, clip.l - origin.0, clip.t - origin.1, clip.r - origin.0, clip.b - origin.1);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, swap_rb(s.color));
    let mut at = RECT { left: s.pts[0].0 - origin.0, top: s.pts[0].1 - origin.1, right: 0, bottom: 0 };
    with_font(dc, &s.font.face, s.font.px(), s.font.style, || {
        DrawTextW(dc, s.text.as_ptr(), s.text.len() as i32, &mut at, DT_NOCLIP | DT_NOPREFIX)
    });
    RestoreDC(dc, saved);
}

/// Chỗ đặt dấu nháy ở cuối ô chữ.
pub fn caret(dc: HDC, s: &Shape) -> Rect {
    let line = s.text.rsplit(|c| *c == 10).next().unwrap();
    let rows = s.text.iter().filter(|c| **c == 10).count() as i32;
    let mut size = SIZE { cx: 0, cy: 0 };
    let mut metrics = unsafe { std::mem::zeroed::<TEXTMETRICW>() };
    with_font(dc, &s.font.face, s.font.px(), s.font.style, || unsafe {
        if !line.is_empty() {
            GetTextExtentPoint32W(dc, line.as_ptr(), line.len() as i32, &mut size);
        }
        GetTextMetricsW(dc, &mut metrics);
    });
    let h = metrics.tmHeight;
    Rect::new(s.pts[0].0 + size.cx + 1, s.pts[0].1 + rows * h, (h / 14).max(1), h)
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
        Kind::Arrow | Kind::Mosaic | Kind::Text => {}
    }
    GdipDeletePen(pen);
    GdipDeleteBrush(brush.cast());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_shape(s: &str, style: i32) -> Shape {
        let mut shape = Shape::new(Kind::Text, 0xFF0000, 3, (10, 10));
        shape.font = Font { face: "Segoe UI".into(), pt: 14, style };
        shape.text = s.encode_utf16().collect();
        shape
    }

    #[test]
    fn caret_follows_the_text_and_empty_text_is_fine() {
        let img = Bitmap::new(300, 200).unwrap();
        let (empty, one, two) = (text_shape("", 0), text_shape("Chữ", 0), text_shape("Chữ\nb", 0));
        draw_shapes(img.dc, &img, [&empty], Rect::new(0, 0, 300, 200), (0, 0));
        let at = [&empty, &one, &two].map(|s| caret(img.dc, s));
        assert_eq!((at[0].l, at[0].t), (11, 10));
        assert!(at[1].l > at[0].l && at[1].t == 10);
        assert!(at[2].l < at[1].l && at[2].t == 10 + at[0].h());
    }

    #[test]
    fn mosaic_hides_details_and_repaints_the_same() {
        let (w, h) = (90, 70);
        let full = Rect::new(0, 0, w, h);
        let mut shot = Bitmap::new(w, h).unwrap();
        shot.pixels().iter_mut().enumerate().for_each(|(i, p)| *p = (i as u32).wrapping_mul(0x9E37_79B1) & 0xFF_FFFF);
        let mut shape = Shape::new(Kind::Mosaic, 0, 3, (75, 60)); // kéo ngược lên trên
        shape.drag_to((10, 5));
        let paint = |clips: &[Rect]| {
            let mut out = Bitmap::new(w, h).unwrap();
            unsafe { BitBlt(out.dc, 0, 0, w, h, shot.dc, 0, 0, SRCCOPY) };
            clips.iter().for_each(|c| draw_shapes(out.dc, &shot, [&shape], *c, (0, 0)));
            out.pixels().iter().map(|p| p & 0xFF_FFFF).collect::<Vec<_>>()
        };
        let whole = paint(&[full]);
        assert_eq!(whole, paint(&[Rect::new(0, 0, 33, h), Rect::new(33, 0, w - 33, 41), Rect::new(33, 41, w - 33, h - 41)]));
        let at = |x: i32, y: i32| whole[(y * w + x) as usize];
        let cell = mosaic_cell(3);
        assert!((0..cell).all(|i| at(10 + i, 5) == at(10, 5) && at(10, 5 + i) == at(10, 5)));
        assert_ne!(at(10, 5), at(10 + cell, 5));
        // ngoài hình giữ nguyên ảnh gốc
        assert_eq!(at(9, 5), (5 * w as u32 + 9).wrapping_mul(0x9E37_79B1) & 0xFF_FFFF);
        assert_eq!(shot.average(Rect::new(4, 4, 1, 1)), at(4, 4));
    }

    #[test]
    fn every_style_changes_the_pixels() {
        let mut seen = Vec::new();
        for style in [0, Font::BOLD, Font::ITALIC, Font::UNDERLINE, Font::STRIKE] {
            let mut img = Bitmap::new(300, 60).unwrap();
            draw_shapes(img.dc, &img, [&text_shape("Chữ mẫu", style)], Rect::new(0, 0, 300, 60), (0, 0));
            let pixels = img.pixels().to_vec();
            assert!(!seen.contains(&pixels), "kiểu {style}");
            seen.push(pixels);
        }
    }
}
