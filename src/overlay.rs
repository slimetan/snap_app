//! Cửa sổ phủ kín màn hình: chọn vùng, vẽ, và các nút.

use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::bitmap::{Bitmap, grab};
use crate::draw::{Font, Gdiplus, Kind, Shape, caret, draw_shapes, mosaic_cell};
use crate::geom::{Rect, place_bars, place_text_bar};
use crate::ui::*;
use crate::{SAVE_FAILED, alert, config, from_wide, notify, output, tr, wide};

const CLASS: *const u16 = w!("snap_app_overlay");

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Tool(Kind),
    Color,
    Undo,
    FontFace,
    FontSize(i32),
    FontStyle(i32),
    Print,
    Copy,
    Save,
    SaveTo,
    Close,
}

/// (nút, ký tự trong font Segoe MDL2 Assets, chú thích). Ký tự rỗng: icon tự vẽ.
const SIDE: [(Button, &str, [&str; 2]); 9] = [
    (Button::Tool(Kind::Pen), "\u{E70F}", ["Bút", "Pen"]),
    (Button::Tool(Kind::Line), "", ["Đường thẳng", "Line"]),
    (Button::Tool(Kind::Arrow), "", ["Mũi tên", "Arrow"]),
    (Button::Tool(Kind::Box), "", ["Khung chữ nhật", "Rectangle"]),
    (Button::Tool(Kind::Marker), "\u{E7E6}", ["Bút dạ", "Marker"]),
    (Button::Tool(Kind::Mosaic), "", ["Che ô vuông (lăn chuột đổi cỡ ô)", "Pixelate (scroll to resize blocks)"]),
    (Button::Tool(Kind::Text), "\u{E8D2}", ["Chữ", "Text"]),
    (Button::Color, "", ["Màu", "Color"]),
    (Button::Undo, "\u{E7A7}", ["Hoàn tác (Ctrl+Z), làm lại (Ctrl+Shift+Z)", "Undo (Ctrl+Z), redo (Ctrl+Shift+Z)"]),
];
const BAR: [(Button, &str, [&str; 2]); 5] = [
    (Button::Print, "\u{E749}", ["In (Ctrl+P)", "Print (Ctrl+P)"]),
    (Button::Copy, "\u{E8C8}", ["Sao chép (Ctrl+C)", "Copy (Ctrl+C)"]),
    (Button::Save, "\u{E74E}", ["Lưu (Ctrl+S)", "Save (Ctrl+S)"]),
    (Button::SaveTo, "\u{E792}", ["Lưu, chọn chỗ lưu (Ctrl+Shift+S)", "Save, choose where (Ctrl+Shift+S)"]),
    (Button::Close, "\u{E711}", ["Đóng (Esc)", "Close (Esc)"]),
];

/// Thanh chỉnh chữ, chỉ hiện khi cầm công cụ Chữ. Nút đầu rộng `FONT_UNITS` nút, ghi tên font và cỡ.
const TEXT: [(Button, &str, [&str; 2]); 7] = [
    (Button::FontFace, "", ["Chọn font chữ", "Choose font"]),
    (Button::FontSize(-1), "\u{E738}", ["Chữ nhỏ hơn (lăn chuột)", "Smaller text (scroll)"]),
    (Button::FontSize(1), "\u{E710}", ["Chữ to hơn (lăn chuột)", "Larger text (scroll)"]),
    (Button::FontStyle(Font::BOLD), "B", ["Đậm", "Bold"]),
    (Button::FontStyle(Font::UNDERLINE), "U", ["Gạch chân", "Underline"]),
    (Button::FontStyle(Font::ITALIC), "I", ["Nghiêng", "Italic"]),
    (Button::FontStyle(Font::STRIKE), "S", ["Gạch ngang", "Strikethrough"]),
];
const FONT_UNITS: i32 = 6;

/// Cỡ chữ của nhãn kích thước vùng chọn.
const LABEL_PX: i32 = 18;

enum Drag {
    None,
    Select((i32, i32)),
    Move((i32, i32), Rect),
    Resize(i32, i32, Rect),
    Draw,
}

/// Thứ nhớ lại cho lần chụp sau.
#[derive(Clone, Copy)]
struct Last {
    sel: Option<Rect>,
    color: u32,
    width: i32,
}

thread_local! {
    static LAST: Cell<Last> = const { Cell::new(Last { sel: None, color: 0xFF0000, width: 3 }) };
    static PALETTE: Cell<[COLORREF; 16]> = const { Cell::new([0xFFFFFF; 16]) };
    static IS_OPEN: Cell<bool> = const { Cell::new(false) };
}

struct Overlay {
    hwnd: HWND,
    shot: Bitmap,
    back: Bitmap,
    origin: (i32, i32),
    sel: Option<Rect>,
    drag: Drag,
    tool: Option<Kind>,
    color: u32,
    width: i32,
    font: Font,
    /// Tên file theo lúc chụp.
    name: String,
    shapes: Vec<Shape>,
    /// Hình vừa hoàn tác, chờ làm lại; vẽ hình mới thì bỏ.
    undone: Vec<Shape>,
    typing: bool,
    hover: Option<Button>,
    _gdip: Gdiplus,
}

/// Vị trí nút quanh vùng chọn, tính theo màn hình chứa góc dưới phải của vùng.
struct Layout {
    side: Rect,
    bar: Rect,
    text: Option<Rect>,
    btn: i32,
    mon: Rect,
}

pub fn is_open() -> bool {
    IS_OPEN.get()
}

pub fn register() {
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: CLASS,
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
    }
}

pub fn open() {
    if IS_OPEN.get() {
        return;
    }
    let cfg = config::get();
    let Rect { l: x, t: y, .. } = virtual_screen();
    let Some(shot) = grab(virtual_screen(), cfg.cursor != 0) else {
        return alert(tr(["Không chụp được màn hình.", "Could not capture the screen."]));
    };
    let name = output::time_name();
    let Some(back) = Bitmap::new(shot.w, shot.h) else {
        return alert(tr(["Không đủ bộ nhớ để chụp màn hình.", "Not enough memory to capture the screen."]));
    };
    let (w, h, last) = (shot.w, shot.h, LAST.get());
    let area = Rect::new(0, 0, w, h);
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW, CLASS, w!("snap_app"), WS_POPUP,
            x, y, w, h, null_mut(), null_mut(), GetModuleHandleW(null()), null(),
        );
        if hwnd.is_null() {
            return alert(tr(["Không mở được cửa sổ chụp.", "Could not open the capture window."]));
        }
        let state = Box::new(Overlay {
            hwnd,
            shot,
            back,
            origin: (x, y),
            // màn hình có thể đã đổi độ phân giải từ lần trước
            sel: last.sel.filter(|s| cfg.keep_region != 0 && s.intersect(&area) == *s),
            drag: Drag::None,
            tool: None,
            color: last.color,
            width: last.width,
            font: cfg.font,
            name,
            shapes: Vec::new(),
            undone: Vec::new(),
            typing: false,
            hover: None,
            _gdip: Gdiplus::start(),
        });
        IS_OPEN.set(true);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        UpdateWindow(hwnd);
    }
}

impl Overlay {
    fn area(&self) -> Rect {
        Rect::new(0, 0, self.shot.w, self.shot.h)
    }

    fn layout(&self, sel: Rect) -> Layout {
        let (m, dpi) = monitor_at((sel.r - 1 + self.origin.0, sel.b - 1 + self.origin.1));
        let mon = Rect::new(m.l - self.origin.0, m.t - self.origin.1, m.w(), m.h());
        let btn = 28 * dpi / 96;
        let (side, bar) = place_bars(sel, mon, btn, btn / 5, SIDE.len() as i32, BAR.len() as i32);
        let units = FONT_UNITS + TEXT.len() as i32 - 1;
        let text = (self.tool == Some(Kind::Text)).then(|| place_text_bar(sel, side, bar, mon, units * btn, btn, btn / 5));
        Layout { side, bar, text, btn, mon }
    }

    /// Các nút đang hiện: ô, nút, ký tự, chú thích.
    fn buttons(l: &Layout) -> impl Iterator<Item = (Rect, Button, &'static str, [&'static str; 2])> {
        let (side, bar, n) = (l.side, l.bar, l.btn);
        let a = SIDE.iter().enumerate().map(move |(i, b)| (Rect::new(side.l, side.t + i as i32 * n, n, n), b.0, b.1, b.2));
        let b = BAR.iter().enumerate().map(move |(i, b)| (Rect::new(bar.l + i as i32 * n, bar.t, n, n), b.0, b.1, b.2));
        let c = l.text.into_iter().flat_map(move |t| {
            TEXT.iter().enumerate().map(move |(i, b)| {
                let (x, w) = if i == 0 { (0, FONT_UNITS) } else { (FONT_UNITS + i as i32 - 1, 1) };
                (Rect::new(t.l + x * n, t.t, w * n, n), b.0, b.1, b.2)
            })
        });
        a.chain(b).chain(c)
    }

    fn button_at(&self, p: (i32, i32)) -> Option<Button> {
        let l = self.layout(self.sel?);
        Self::buttons(&l).find(|b| b.0.contains(p)).map(|b| b.1)
    }

    fn handle_at(&self, p: (i32, i32)) -> Option<(i32, i32)> {
        self.sel?.handles(11).find(|h| h.2.contains(p)).map(|h| (h.0, h.1))
    }

    /// Vẽ lại vùng chọn cùng nhãn, nút và chú thích quanh nó.
    fn refresh(&self) {
        let Some(sel) = self.sel else { return };
        let l = self.layout(sel);
        // chú thích của nút nằm cách thanh nút không quá 7 nút
        let mut r = sel.inflate(l.btn * 2).union(&l.side.inflate(l.btn * 7)).union(&l.bar.inflate(l.btn * 7));
        if let Some(t) = l.text {
            r = r.union(&t.inflate(l.btn * 7));
        }
        unsafe { InvalidateRect(self.hwnd, &to_win(r), 0) };
    }

    fn set_sel(&mut self, sel: Option<Rect>) {
        self.refresh();
        self.sel = sel;
        self.refresh();
    }

    /// Kết thúc ô chữ đang gõ; chữ trống thì bỏ.
    fn end_typing(&mut self) {
        if std::mem::take(&mut self.typing) && self.shapes.last().is_some_and(|s| s.text.is_empty()) {
            self.shapes.pop();
        }
        self.refresh();
    }

    /// Trả nút được bấm, nếu có.
    fn mouse_down(&mut self, p: (i32, i32)) -> Option<Button> {
        if let Some(b) = self.button_at(p) {
            // chỉnh kiểu chữ thì áp vào ô đang gõ, bấm nút khác thì chốt ô đó
            if !matches!(b, Button::FontFace | Button::FontSize(_) | Button::FontStyle(_) | Button::Color) {
                self.end_typing();
            }
            return Some(b);
        }
        self.end_typing();
        unsafe { SetCapture(self.hwnd) };
        match (self.sel, self.handle_at(p)) {
            (Some(sel), Some((hx, hy))) => self.drag = Drag::Resize(hx, hy, sel),
            (Some(sel), None) if sel.contains(p) => match self.tool {
                Some(kind) => {
                    let mut shape = Shape::new(kind, self.color, self.width, p);
                    shape.font = self.font.clone();
                    self.shapes.push(shape);
                    self.undone.clear();
                    self.typing = kind == Kind::Text;
                    self.drag = Drag::Draw;
                }
                None => self.drag = Drag::Move(p, sel),
            },
            // đang cầm bút mà bấm trượt ra ngoài thì không làm mất vùng đã chọn
            (Some(_), None) if self.tool.is_some() => {}
            _ => {
                self.drag = Drag::Select(p);
                self.set_sel(None);
            }
        }
        self.refresh();
        None
    }

    fn mouse_move(&mut self, p: (i32, i32)) {
        let p = (p.0.clamp(0, self.shot.w - 1), p.1.clamp(0, self.shot.h - 1));
        match self.drag {
            Drag::Select(from) => self.set_sel(Some(Rect::from_points(from, p))),
            Drag::Move(from, sel) => self.set_sel(Some(sel.moved(p.0 - from.0, p.1 - from.1, &self.area()))),
            Drag::Resize(hx, hy, sel) => self.set_sel(Some(sel.resized(hx, hy, p))),
            Drag::Draw => {
                if let Some(s) = self.shapes.last_mut() {
                    s.drag_to(p);
                }
                self.refresh();
            }
            Drag::None => {
                let hover = self.button_at(p);
                if hover != self.hover {
                    self.hover = hover;
                    self.refresh();
                }
            }
        }
    }

    fn mouse_up(&mut self) {
        self.drag = Drag::None;
        unsafe { ReleaseCapture() };
        if self.sel.is_some_and(|s| s.w() < 3 || s.h() < 3) {
            self.set_sel(None); // bấm nhầm, không phải kéo
        }
        self.refresh();
    }

    fn wheel(&mut self, up: bool) {
        let step = if up { 1 } else { -1 };
        if self.tool == Some(Kind::Text) {
            return self.resize_font(step);
        }
        self.width = (self.width + step).clamp(1, 30);
        if matches!(self.drag, Drag::Draw) && let Some(s) = self.shapes.last_mut() {
            s.width = self.width;
        }
        self.refresh();
    }

    fn resize_font(&mut self, step: i32) {
        self.font.pt = (self.font.pt + step).clamp(Font::MIN_PT, Font::MAX_PT);
        self.apply_text_look();
    }

    /// Áp font và màu hiện tại vào ô chữ đang gõ.
    fn apply_text_look(&mut self) {
        if self.typing && let Some(s) = self.shapes.last_mut() {
            s.font = self.font.clone();
            s.color = self.color;
        }
        self.refresh();
    }

    fn undo(&mut self) {
        self.typing = false;
        if matches!(self.drag, Drag::Draw) {
            self.drag = Drag::None; // không thì chuột đang giữ kéo tiếp hình trước đó
        }
        self.undone.extend(self.shapes.pop().filter(|s| s.kind != Kind::Text || !s.text.is_empty()));
        self.refresh();
    }

    fn redo(&mut self) {
        self.shapes.extend(self.undone.pop());
        self.refresh();
    }

    fn char_typed(&mut self, c: u16) {
        let Some(s) = self.shapes.last_mut().filter(|_| self.typing) else { return };
        match c {
            8 => {
                // ký tự ngoài BMP (emoji) chiếm 2 đơn vị UTF-16
                if s.text.pop().is_some_and(|c| (0xDC00..0xE000).contains(&c)) {
                    s.text.pop();
                }
            }
            13 => s.text.push(10),
            32.. if c != 127 => s.text.push(c),
            _ => return,
        }
        self.refresh();
    }

    fn cursor(&self, p: (i32, i32)) -> *const u16 {
        if self.button_at(p).is_some() {
            return IDC_ARROW;
        }
        match self.handle_at(p) {
            Some((hx, hy)) => resize_cursor(hx, hy),
            None => match (self.tool, self.sel) {
                (Some(Kind::Text), Some(s)) if s.contains(p) => IDC_IBEAM,
                (None, Some(s)) if s.contains(p) => IDC_SIZEALL,
                _ => IDC_CROSS,
            },
        }
    }

    /// Ảnh kết quả: vùng chọn cùng các hình đã vẽ.
    fn result(&mut self) -> Option<Bitmap> {
        self.end_typing();
        let sel = self.sel?;
        let mut img = Bitmap::new(sel.w(), sel.h())?;
        unsafe { BitBlt(img.dc, 0, 0, img.w, img.h, self.shot.dc, sel.l, sel.t, SRCCOPY) };
        draw_shapes(img.dc, &self.shot, &self.shapes, sel, (sel.l, sel.t));
        // có app đọc byte alpha trong clipboard, để 0 thì ảnh thành trong suốt
        img.pixels().iter_mut().for_each(|p| *p |= 0xFF00_0000);
        Some(img)
    }

    fn paint(&mut self, hdc: HDC, dirty: Rect) {
        let dirty = dirty.intersect(&self.area());
        if dirty.is_empty() {
            return;
        }
        let (dc, d) = (self.back.dc, dirty);
        unsafe { BitBlt(dc, d.l, d.t, d.w(), d.h(), self.shot.dc, d.l, d.t, SRCCOPY) };
        let sel = self.sel.unwrap_or_default();
        draw_shapes(dc, &self.shot, &self.shapes, sel.intersect(&dirty), (0, 0));
        self.dim_outside(sel, dirty);
        if self.sel.is_some() {
            self.paint_controls(sel);
        }
        unsafe { BitBlt(hdc, d.l, d.t, d.w(), d.h(), dc, d.l, d.t, SRCCOPY) };
    }

    fn dim_outside(&mut self, sel: Rect, d: Rect) {
        let w = self.back.w as usize;
        let hole = sel.intersect(&d);
        let dim = |row: &mut [u32]| row.iter_mut().for_each(|p| *p = (*p >> 1) & 0x7F7F7F);
        for (y, row) in (d.t..d.b).zip(self.back.pixels().chunks_exact_mut(w).skip(d.t as usize)) {
            if !hole.is_empty() && y >= hole.t && y < hole.b {
                dim(&mut row[d.l as usize..hole.l as usize]);
                dim(&mut row[hole.r as usize..d.r as usize]);
            } else {
                dim(&mut row[d.l as usize..d.r as usize]);
            }
        }
    }

    fn paint_controls(&self, sel: Rect) {
        let (dc, l) = (self.back.dc, self.layout(sel));
        let dpi_px = |n: i32| n * l.btn / 28;
        unsafe {
            if self.typing && let Some(s) = self.shapes.last() {
                fill(dc, caret(dc, s).intersect(&sel), swap_rb(s.color));
            }
            let brush = CreateHatchBrush(HS_BDIAGONAL, 0);
            SetBkColor(dc, 0xFFFFFF);
            FrameRect(dc, &to_win(sel.inflate(1)), brush);
            DeleteObject(brush);
            for (_, _, r) in sel.handles(dpi_px(8) | 1) {
                fill(dc, r, 0xFFFFFF);
                fill(dc, r.inflate(-1), theme().primary);
            }
        }

        let mut label = format!("{}x{}", sel.w(), sel.h());
        match self.tool {
            None | Some(Kind::Text) => {}
            Some(Kind::Mosaic) => label += &format!("  {} {}", tr(["ô", "block"]), mosaic_cell(self.width)),
            Some(_) => label += &format!("  {} {}", tr(["nét", "width"]), self.width),
        }
        let size = text_size(dc, &label, dpi_px(LABEL_PX));
        let (w, h) = (size.0 + dpi_px(20), size.1 + dpi_px(4));
        let y = if sel.t - h - dpi_px(5) >= l.mon.t { sel.t - h - dpi_px(5) } else { sel.t + dpi_px(5) };
        tag(dc, Rect::new(sel.l.min(l.mon.r - w).max(l.mon.l), y, w, h), &label, dpi_px(LABEL_PX));

        if !matches!(self.drag, Drag::None) {
            return;
        }
        let t = theme();
        for bar in [Some(l.side), Some(l.bar), l.text].into_iter().flatten() {
            panel(dc, bar, l.btn / 2, t.surface, t.outline);
        }
        for (r, button, glyph, _) in Self::buttons(&l) {
            let on = match button {
                Button::Tool(k) => Some(k) == self.tool,
                Button::FontStyle(flag) => self.font.style & flag != 0,
                _ => false,
            };
            if on || self.hover == Some(button) {
                let body = if on { t.picked } else { t.outline };
                panel(dc, r.inflate(-dpi_px(2)), l.btn / 2, body, body);
            }
            let ink = if on { t.on_picked } else { t.text_dim };
            let (a, z) = ((r.l + r.w() * 3 / 10, r.b - r.h() * 3 / 10), (r.r - r.w() * 3 / 10, r.t + r.h() * 3 / 10));
            match button {
                Button::Tool(k @ (Kind::Line | Kind::Arrow | Kind::Box)) => {
                    let mut icon = Shape::new(k, swap_rb(ink), dpi_px(if k == Kind::Arrow { 1 } else { 2 }), a);
                    icon.drag_to(z);
                    draw_shapes(dc, &self.shot, [&icon], r, (0, 0));
                }
                Button::Tool(Kind::Mosaic) => {
                    let (n, c) = (dpi_px(4), ((r.l + r.r) / 2, (r.t + r.b) / 2));
                    for (x, y) in [(-1, -1), (1, -1), (0, 0), (-1, 1), (1, 1)] {
                        fill(dc, Rect::new(c.0 + x * n - n / 2, c.1 + y * n - n / 2, n, n), ink);
                    }
                }
                Button::Color => {
                    let c = Rect::from_points(a, z);
                    fill(dc, c.inflate(dpi_px(2)), t.text_dim);
                    fill(dc, c.inflate(dpi_px(1)), swap_rb(self.color));
                }
                Button::FontFace => {
                    let label = format!("{}  {}", self.font.face, self.font.pt);
                    text(dc, &label, r.inflate(-dpi_px(4)), UI_FONT, dpi_px(13), 0, t.text);
                }
                Button::FontStyle(flag) => text(dc, glyph, r, UI_FONT, dpi_px(16), flag, ink),
                _ => text(dc, glyph, r, ICONS, dpi_px(15), 0, ink),
            }
        }
        if let Some((r, _, _, hint)) = Self::buttons(&l).find(|b| Some(b.1) == self.hover) {
            let hint = tr(hint);
            let size = text_size(dc, hint, dpi_px(13));
            let (w, h) = (size.0 + dpi_px(20), size.1 + dpi_px(8));
            let gap = dpi_px(6);
            let (x, y) = if r.l == l.side.l && r.b <= l.side.b && r.t >= l.side.t {
                (if r.l - gap - w >= l.mon.l { r.l - gap - w } else { r.r + gap }, r.t + (r.h() - h) / 2)
            } else {
                (r.l.min(l.mon.r - w), if r.b + gap + h <= l.mon.b { r.b + gap } else { r.t - gap - h })
            };
            tag(dc, Rect::new(x, y, w, h), hint, dpi_px(13));
        }
    }
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key as i32) < 0 }
}

/// Hộp thoại font của Windows: font, cỡ, đậm, nghiêng. Gạch chân, gạch ngang và màu giữ theo nút trên thanh.
unsafe fn pick_font(owner: HWND, now: &Font) -> Option<Font> {
    let has = |flag: i32| (now.style & flag != 0) as u8;
    let mut log = LOGFONTW {
        lfHeight: -now.px(),
        lfWeight: if has(Font::BOLD) != 0 { 700 } else { 400 },
        lfItalic: has(Font::ITALIC),
        lfCharSet: DEFAULT_CHARSET as _,
        ..std::mem::zeroed()
    };
    let last = log.lfFaceName.len() - 1;
    log.lfFaceName.iter_mut().zip(now.face.encode_utf16().take(last)).for_each(|(a, b)| *a = b);
    let mut dlg = CHOOSEFONTW {
        lStructSize: size_of::<CHOOSEFONTW>() as u32,
        hwndOwner: owner,
        lpLogFont: &mut log,
        Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_SCALABLEONLY | CF_NOVERTFONTS,
        ..Default::default()
    };
    if ChooseFontW(&mut dlg) == 0 {
        return None;
    }
    let mut style = now.style & (Font::UNDERLINE | Font::STRIKE);
    if log.lfWeight >= 600 {
        style |= Font::BOLD;
    }
    if log.lfItalic != 0 {
        style |= Font::ITALIC;
    }
    Some(Font { face: from_wide(&log.lfFaceName), pt: (dlg.iPointSize / 10).clamp(Font::MIN_PT, Font::MAX_PT), style })
}

/// Làm việc của một nút. Hộp thoại mở vòng lặp tin nhắn riêng và gọi lại `wnd_proc`,
/// nên không được giữ `&mut Overlay` trong lúc hộp thoại đang mở.
unsafe fn perform(hwnd: HWND, state: *mut Overlay, button: Button) {
    match button {
        Button::Tool(k) => {
            (*state).refresh(); // xoá thanh chỉnh chữ trước khi nó đổi chỗ / biến mất
            (*state).tool = if (*state).tool == Some(k) { None } else { Some(k) };
            (*state).refresh();
        }
        Button::Undo => (*state).undo(),
        Button::Color => {
            let mut palette = PALETTE.get();
            let mut dlg = CHOOSECOLORW {
                lStructSize: size_of::<CHOOSECOLORW>() as u32,
                hwndOwner: hwnd,
                rgbResult: swap_rb((*state).color),
                lpCustColors: palette.as_mut_ptr(),
                Flags: CC_RGBINIT | CC_FULLOPEN,
                ..Default::default()
            };
            if ChooseColorW(&mut dlg) != 0 {
                (*state).color = swap_rb(dlg.rgbResult);
            }
            PALETTE.set(palette);
            (*state).apply_text_look();
        }
        Button::FontSize(step) => (*state).resize_font(step),
        Button::FontStyle(flag) => {
            (*state).font.style ^= flag;
            (*state).apply_text_look();
        }
        Button::FontFace => {
            let font = (*state).font.clone();
            if let Some(font) = pick_font(hwnd, &font) {
                (*state).font = font;
                (*state).apply_text_look();
            }
        }
        Button::Close => {
            DestroyWindow(hwnd);
        }
        Button::Copy | Button::Save | Button::SaveTo | Button::Print => {
            let Some(mut img) = (*state).result() else { return };
            let done = match button {
                Button::Copy => output::copy(hwnd, &mut img)
                    .then(|| tr(["Đã sao chép ảnh.", "Image copied."]).to_string())
                    .ok_or(["Không ghi được vào clipboard, app khác đang giữ.", "Could not write to the clipboard, another app is using it."]),
                Button::Save | Button::SaveTo => {
                    let (cfg, name) = (config::get(), (*state).name.clone());
                    let saved = if button == Button::Save && cfg.save_direct != 0 {
                        output::save_quick(&mut img, &name)
                    } else {
                        let Some(path) = output::ask_path(hwnd, &name) else { return };
                        output::encode(&path, &mut img, cfg.quality).then_some(path)
                    };
                    saved.map(|path| format!("{} {}", tr(["Đã lưu", "Saved"]), path.display())).ok_or(SAVE_FAILED)
                }
                _ => {
                    let Some(ok) = output::print(hwnd, &mut img) else { return };
                    ok.then(|| tr(["Đã gửi ảnh tới máy in.", "Image sent to the printer."]).to_string()).ok_or(["Không in được.", "Printing failed."])
                }
            };
            match done {
                Result::Ok(message) => {
                    DestroyWindow(hwnd);
                    notify(&message);
                }
                Err(message) => {
                    MessageBoxW(hwnd, wide(tr(message)).as_ptr(), w!("snap_app"), MB_ICONERROR);
                }
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Overlay;
    if state.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let point = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    match msg {
        WM_PAINT => {
            let mut ps = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let r = ps.rcPaint;
            (*state).paint(hdc, Rect { l: r.left, t: r.top, r: r.right, b: r.bottom });
            EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_LBUTTONDOWN => {
            let button = (*state).mouse_down(point);
            if let Some(b) = button {
                perform(hwnd, state, b);
            }
        }
        WM_MOUSEMOVE => (*state).mouse_move(point),
        WM_LBUTTONUP => (*state).mouse_up(),
        WM_MOUSEWHEEL => (*state).wheel((wp >> 16) as i16 > 0),
        WM_SETCURSOR => {
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            ScreenToClient(hwnd, &mut p);
            set_cursor((*state).cursor((p.x, p.y)));
            return 1;
        }
        WM_CHAR => (*state).char_typed(wp as u16),
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            if (*state).typing {
                (*state).undo();
            } else {
                perform(hwnd, state, Button::Close);
            }
        }
        WM_KEYDOWN if is_down(VK_CONTROL) => match wp as u8 {
            b'S' if is_down(VK_SHIFT) => perform(hwnd, state, Button::SaveTo),
            b'Z' if is_down(VK_SHIFT) => (*state).redo(),
            b'C' => perform(hwnd, state, Button::Copy),
            b'S' => perform(hwnd, state, Button::Save),
            b'P' => perform(hwnd, state, Button::Print),
            b'Z' => perform(hwnd, state, Button::Undo),
            b'A' => {
                let area = (*state).area();
                (*state).set_sel(Some(area));
            }
            _ => {}
        },
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let s = Box::from_raw(state);
            LAST.set(Last { sel: s.sel, color: s.color, width: s.width });
            IS_OPEN.set(false);
            config::update(|c| c.font = s.font.clone());
            drop(s);
            // hộp thoại lưu / in kéo theo nhiều DLL của Explorer, trả RAM đó lại cho máy
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
