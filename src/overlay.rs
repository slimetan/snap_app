//! Cửa sổ phủ kín màn hình: chọn vùng, vẽ, và các nút.

use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::bitmap::{Bitmap, grab_screen};
use crate::draw::{Gdiplus, Kind, Shape, draw_shapes};
use crate::geom::{Rect, place_bars};
use crate::{alert, config, notify, output, wide};

const CLASS: *const u16 = w!("snap_app_overlay");

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Tool(Kind),
    Color,
    Undo,
    Print,
    Copy,
    Save,
    Close,
}

/// (nút, ký tự trong font Segoe MDL2 Assets, chú thích). Ký tự rỗng: icon tự vẽ.
const SIDE: [(Button, &str, &str); 8] = [
    (Button::Tool(Kind::Pen), "\u{E70F}", "Bút"),
    (Button::Tool(Kind::Line), "", "Đường thẳng"),
    (Button::Tool(Kind::Arrow), "", "Mũi tên"),
    (Button::Tool(Kind::Box), "", "Khung chữ nhật"),
    (Button::Tool(Kind::Marker), "\u{E7E6}", "Bút dạ"),
    (Button::Tool(Kind::Text), "\u{E8D2}", "Chữ"),
    (Button::Color, "", "Màu"),
    (Button::Undo, "\u{E7A7}", "Hoàn tác (Ctrl+Z)"),
];
const BAR: [(Button, &str, &str); 4] = [
    (Button::Print, "\u{E749}", "In (Ctrl+P)"),
    (Button::Copy, "\u{E8C8}", "Sao chép (Ctrl+C)"),
    (Button::Save, "\u{E74E}", "Lưu (Ctrl+S)"),
    (Button::Close, "\u{E711}", "Đóng (Esc)"),
];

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
    shapes: Vec<Shape>,
    typing: bool,
    hover: Option<Button>,
    _gdip: Gdiplus,
}

/// Vị trí nút quanh vùng chọn, tính theo màn hình chứa góc dưới phải của vùng.
struct Layout {
    side: Rect,
    bar: Rect,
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
    let Some((shot, x, y)) = grab_screen(cfg.cursor != 0) else {
        return alert("Không chụp được màn hình.");
    };
    let Some(back) = Bitmap::new(shot.w, shot.h) else {
        return alert("Không đủ bộ nhớ để chụp màn hình.");
    };
    let (w, h, last) = (shot.w, shot.h, LAST.get());
    let area = Rect::new(0, 0, w, h);
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW, CLASS, w!("snap_app"), WS_POPUP,
            x, y, w, h, null_mut(), null_mut(), GetModuleHandleW(null()), null(),
        );
        if hwnd.is_null() {
            return alert("Không mở được cửa sổ chụp.");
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
            shapes: Vec::new(),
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
        let mut dpi = (96, 96);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..unsafe { std::mem::zeroed() } };
        unsafe {
            let corner = POINT { x: sel.r - 1 + self.origin.0, y: sel.b - 1 + self.origin.1 };
            let mon = MonitorFromPoint(corner, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(mon, &mut info);
            GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi.0, &mut dpi.1);
        }
        let m = info.rcMonitor;
        let mon = Rect::new(m.left - self.origin.0, m.top - self.origin.1, m.right - m.left, m.bottom - m.top);
        let btn = 28 * dpi.0 as i32 / 96;
        let (side, bar) = place_bars(sel, mon, btn, btn / 5, SIDE.len() as i32, BAR.len() as i32);
        Layout { side, bar, btn, mon }
    }

    /// Các nút đang hiện: ô, nút, ký tự, chú thích.
    fn buttons(l: &Layout) -> impl Iterator<Item = (Rect, Button, &'static str, &'static str)> {
        let (side, bar, n) = (l.side, l.bar, l.btn);
        let a = SIDE.iter().enumerate().map(move |(i, b)| (Rect::new(side.l, side.t + i as i32 * n, n, n), b.0, b.1, b.2));
        let b = BAR.iter().enumerate().map(move |(i, b)| (Rect::new(bar.l + i as i32 * n, bar.t, n, n), b.0, b.1, b.2));
        a.chain(b)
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
        let r = sel.inflate(l.btn * 2).union(&l.side.inflate(l.btn * 7)).union(&l.bar.inflate(l.btn * 7));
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
        self.end_typing();
        if let Some(b) = self.button_at(p) {
            return Some(b);
        }
        unsafe { SetCapture(self.hwnd) };
        match (self.sel, self.handle_at(p)) {
            (Some(sel), Some((hx, hy))) => self.drag = Drag::Resize(hx, hy, sel),
            (Some(sel), None) if sel.contains(p) => match self.tool {
                Some(kind) => {
                    self.shapes.push(Shape::new(kind, self.color, self.width, p));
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
        self.width = (self.width + if up { 1 } else { -1 }).clamp(1, 30);
        if (self.typing || matches!(self.drag, Drag::Draw)) && let Some(s) = self.shapes.last_mut() {
            s.width = self.width;
        }
        self.refresh();
    }

    fn undo(&mut self) {
        self.typing = false;
        self.shapes.pop();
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
            Some((0, _)) => IDC_SIZENS,
            Some((_, 0)) => IDC_SIZEWE,
            Some((x, y)) => if x == y { IDC_SIZENWSE } else { IDC_SIZENESW },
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
        draw_shapes(img.dc, &self.shapes, sel, (sel.l, sel.t));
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
        // ô chữ đang gõ được vẽ riêng kèm dấu nháy ở `paint_controls`
        let done = &self.shapes[..self.shapes.len() - self.typing as usize];
        if !done.is_empty() {
            draw_shapes(dc, done, sel.intersect(&dirty), (0, 0));
        }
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
                let mut caret = Shape::new(Kind::Text, s.color, s.width, s.pts[0]);
                caret.text = s.text.iter().copied().chain([b'|' as u16]).collect();
                draw_shapes(dc, [&caret], sel, (0, 0));
            }
            let brush = CreateHatchBrush(HS_BDIAGONAL, 0);
            SetBkColor(dc, 0xFFFFFF);
            FrameRect(dc, &to_win(sel.inflate(1)), brush);
            DeleteObject(brush);
            for (_, _, r) in sel.handles(dpi_px(6) | 1) {
                fill(dc, r, 0xFFFFFF);
                fill(dc, r.inflate(-1), 0);
            }
        }

        let mut label = format!("{}x{}", sel.w(), sel.h());
        if self.tool.is_some() {
            label += &format!("  nét {}", self.width);
        }
        let size = text_size(dc, &label, dpi_px(13));
        let (w, h) = (size.0 + dpi_px(8), size.1 + dpi_px(4));
        let y = if sel.t - h - dpi_px(5) >= l.mon.t { sel.t - h - dpi_px(5) } else { sel.t + dpi_px(5) };
        tag(dc, Rect::new(sel.l.min(l.mon.r - w).max(l.mon.l), y, w, h), &label, dpi_px(13));

        if !matches!(self.drag, Drag::None) {
            return;
        }
        for (r, button, glyph, _) in Self::buttons(&l) {
            let on = matches!(button, Button::Tool(k) if Some(k) == self.tool);
            let bg = if on { 0xF0C8A0 } else if self.hover == Some(button) { 0xF7E3CF } else { 0xF3F3F3 };
            fill(dc, r, bg);
            let (a, z) = ((r.l + r.w() * 3 / 10, r.b - r.h() * 3 / 10), (r.r - r.w() * 3 / 10, r.t + r.h() * 3 / 10));
            match button {
                Button::Tool(k @ (Kind::Line | Kind::Arrow | Kind::Box)) => {
                    let mut icon = Shape::new(k, 0x202020, dpi_px(if k == Kind::Arrow { 1 } else { 2 }), a);
                    icon.drag_to(z);
                    draw_shapes(dc, [&icon], r, (0, 0));
                }
                Button::Color => {
                    let c = Rect::from_points(a, z);
                    fill(dc, c.inflate(dpi_px(2)), 0x808080);
                    fill(dc, c.inflate(dpi_px(1)), swap_rb(self.color));
                }
                _ => text(dc, glyph, r, w!("Segoe MDL2 Assets"), dpi_px(15), 0x202020),
            }
        }
        if let Some((r, _, _, hint)) = Self::buttons(&l).find(|b| Some(b.1) == self.hover) {
            let size = text_size(dc, hint, dpi_px(13));
            let (w, h) = (size.0 + dpi_px(12), size.1 + dpi_px(6));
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

fn to_win(r: Rect) -> RECT {
    RECT { left: r.l, top: r.t, right: r.r, bottom: r.b }
}

/// GDI dùng 0xBBGGRR, GDI+ dùng 0xRRGGBB.
fn swap_rb(c: u32) -> u32 {
    (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF
}

fn fill(dc: HDC, r: Rect, color: COLORREF) {
    unsafe {
        SetDCBrushColor(dc, color);
        FillRect(dc, &to_win(r), GetStockObject(DC_BRUSH));
    }
}

fn with_font<T>(dc: HDC, face: *const u16, px: i32, f: impl FnOnce() -> T) -> T {
    unsafe {
        let font = CreateFontW(-px, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, face);
        let old = SelectObject(dc, font);
        let out = f();
        SelectObject(dc, old);
        DeleteObject(font);
        out
    }
}

fn text(dc: HDC, s: &str, r: Rect, face: *const u16, px: i32, color: COLORREF) {
    let s = wide(s);
    with_font(dc, face, px, || unsafe {
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        DrawTextW(dc, s.as_ptr(), -1, &mut to_win(r), DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    })
}

fn text_size(dc: HDC, s: &str, px: i32) -> (i32, i32) {
    let s = wide(s);
    let mut size = SIZE { cx: 0, cy: 0 };
    with_font(dc, w!("Segoe UI"), px, || unsafe { GetTextExtentPoint32W(dc, s.as_ptr(), s.len() as i32 - 1, &mut size) });
    (size.cx, size.cy)
}

fn tag(dc: HDC, r: Rect, s: &str, px: i32) {
    fill(dc, r, 0x202020);
    text(dc, s, r, w!("Segoe UI"), px, 0xFFFFFF);
}

fn ctrl_down() -> bool {
    unsafe { GetKeyState(VK_CONTROL as i32) < 0 }
}

/// Làm việc của một nút. Hộp thoại mở vòng lặp tin nhắn riêng và gọi lại `wnd_proc`,
/// nên không được giữ `&mut Overlay` trong lúc hộp thoại đang mở.
unsafe fn perform(hwnd: HWND, state: *mut Overlay, button: Button) {
    match button {
        Button::Tool(k) => {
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
            (*state).refresh();
        }
        Button::Close => {
            DestroyWindow(hwnd);
        }
        Button::Copy | Button::Save | Button::Print => {
            let Some(mut img) = (*state).result() else { return };
            let done = match button {
                Button::Copy => output::copy(hwnd, &mut img).then_some("Đã sao chép ảnh.".to_string()).ok_or("Không ghi được vào clipboard, app khác đang giữ."),
                Button::Save => {
                    let Some(path) = output::ask_path(hwnd) else { return };
                    output::encode(&path, &mut img, config::get().quality).then(|| format!("Đã lưu {}", path.display())).ok_or("Không lưu được ảnh vào chỗ đã chọn.")
                }
                _ => {
                    let Some(ok) = output::print(hwnd, &mut img) else { return };
                    ok.then_some("Đã gửi ảnh tới máy in.".to_string()).ok_or("Không in được.")
                }
            };
            match done {
                Result::Ok(message) => {
                    DestroyWindow(hwnd);
                    notify(&message);
                }
                Err(message) => {
                    MessageBoxW(hwnd, wide(message).as_ptr(), w!("snap_app"), MB_ICONERROR);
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
            SetCursor(LoadCursorW(null_mut(), (*state).cursor((p.x, p.y))));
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
        WM_KEYDOWN if ctrl_down() => match wp as u8 {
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
            drop(s);
            // hộp thoại lưu / in kéo theo nhiều DLL của Explorer, trả RAM đó lại cho máy
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
