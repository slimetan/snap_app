//! Khung nổi: viền luôn nằm trên cùng quanh một vùng, bên trong bấm xuyên qua được.
//! Chụp đúng vùng đó bằng nút trên khung hoặc phím tắt, chạy song song với lớp chụp.

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::bitmap::{Bitmap, grab};
use crate::draw::Gdiplus;
use crate::geom::Rect;
use crate::ui::*;
use crate::{SAVE_FAILED, alert, config, notify, options, output, refresh_hotkeys, tr, wide};

const CLASS: *const u16 = w!("snap_app_frame");
const MESSAGE_TIMER: usize = 1;

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Size,
    Save,
    Copy,
    Close,
}

/// Cỡ ngang có sẵn trong menu; cỡ dọc là đảo lại.
const SIZES: [(i32, i32, &str); 9] = [
    (2560, 1440, "16:9"),
    (1920, 1080, "16:9"),
    (1280, 720, "16:9"),
    (854, 480, "16:9"),
    (640, 360, "16:9"),
    (1024, 768, "4:3"),
    (800, 600, "4:3"),
    (640, 480, "4:3"),
    (320, 240, "4:3"),
];

const BUTTONS: [(Button, &str, [&str; 2]); 4] = [
    (Button::Size, "\u{E70D}", ["Chọn cỡ khung", "Frame size"]),
    (Button::Save, "\u{E722}", ["Chụp và lưu", "Capture and save"]),
    (Button::Copy, "\u{E8C8}", ["Chụp và sao chép", "Capture and copy"]),
    (Button::Close, "\u{E711}", ["Tắt khung", "Close frame"]),
];

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Button(Button),
    Move,
    Resize(i32, i32),
}

struct Frame {
    hwnd: HWND,
    /// Vùng sẽ chụp, toạ độ màn hình.
    area: Rect,
    hover: Option<Button>,
    message: Option<&'static str>,
    /// Đang kéo: kiểu kéo, điểm bắt đầu, vùng lúc bắt đầu.
    drag: Option<(Hit, (i32, i32), Rect)>,
}

/// Các phần của khung, toạ độ màn hình.
struct Parts {
    border: Rect,
    strip: Rect,
    btn: i32,
}

thread_local!(static FRAME: RefCell<Option<Frame>> = const { RefCell::new(None) });

/// Thanh tiêu đề nằm trên khung, hết chỗ thì xuống dưới, vẫn hết thì vào trong vùng.
fn parts(area: Rect, mon: Rect, dpi: i32) -> Parts {
    let btn = 28 * dpi / 96;
    let border = area.inflate((4 * dpi / 96).max(3));
    let top = if border.t - btn >= mon.t {
        border.t - btn
    } else if border.b + btn <= mon.b {
        border.b
    } else {
        area.t
    };
    Parts { border, strip: Rect::new(border.l, top, border.w(), btn), btn }
}

/// Vùng nhỏ nhất mà thanh tiêu đề còn đủ chỗ cho chữ và nút.
fn min_size(dpi: i32) -> (i32, i32) {
    (240 * dpi / 96, 40 * dpi / 96)
}

impl Parts {
    fn at(area: Rect) -> Self {
        let (mon, dpi) = monitor_at((area.l + area.w() / 2, area.t + area.h() / 2));
        parts(area, mon, dpi)
    }
    fn window(&self) -> Rect {
        self.border.union(&self.strip)
    }
    fn buttons(&self) -> impl Iterator<Item = (Rect, Button, &'static str, [&'static str; 2])> + use<> {
        let (s, n, count) = (self.strip, self.btn, BUTTONS.len() as i32);
        BUTTONS.iter().enumerate().map(move |(i, b)| (Rect::new(s.r - (count - i as i32) * n, s.t, n, n), b.0, b.1, b.2))
    }
    fn hit(&self, p: (i32, i32)) -> Hit {
        if let Some(b) = self.buttons().find(|b| b.0.contains(p)) {
            return Hit::Button(b.1);
        }
        if self.strip.contains(p) {
            return Hit::Move;
        }
        // góc dễ bắt hơn viền: 1/2 nút tính từ mỗi góc
        let side = |v: i32, lo: i32, hi: i32| if v < lo + self.btn / 2 { -1 } else if v >= hi - self.btn / 2 { 1 } else { 0 };
        Hit::Resize(side(p.0, self.border.l, self.border.r), side(p.1, self.border.t, self.border.b))
    }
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

/// Hiện / ẩn khung cho khớp với cấu hình.
pub fn sync() {
    let cfg = config::get();
    let open = FRAME.with_borrow(|f| f.as_ref().map(|f| f.hwnd));
    unsafe {
        match open {
            None if cfg.frame_on != 0 => {}
            Some(hwnd) if cfg.frame_on == 0 => {
                FRAME.take();
                DestroyWindow(hwnd);
                return;
            }
            Some(hwnd) => {
                InvalidateRect(hwnd, null(), 0); // giao diện sáng / tối có thể vừa đổi
                return;
            }
            None => return,
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, w!("snap_app"), WS_POPUP,
            0, 0, 0, 0, null_mut(), null_mut(), GetModuleHandleW(null()), null(),
        );
        if hwnd.is_null() {
            return alert(tr(["Không mở được khung nổi.", "Could not open the floating frame."]));
        }
        // khung không lọt vào ảnh chụp, kể cả khi thanh tiêu đề nằm trong vùng
        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        let mut frame = Frame { hwnd, area: cfg.frame, hover: None, message: None, drag: None };
        frame.set_area(cfg.frame);
        FRAME.set(Some(frame));
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

/// Chụp vùng trong khung và lưu vào nơi lưu.
pub fn capture_to_file() {
    capture(Button::Save);
}

fn capture(button: Button) {
    let Some((hwnd, area)) = FRAME.with_borrow(|f| f.as_ref().map(|f| (f.hwnd, f.area))) else { return };
    let name = output::time_name();
    let shot = grab(area, config::get().cursor != 0);
    let message = match (shot, button) {
        (None, _) => ["Không chụp được", "Capture failed"],
        (Some(mut img), Button::Copy) => {
            img.pixels().iter_mut().for_each(|p| *p |= 0xFF00_0000);
            if output::copy(hwnd, &mut img) { ["Đã sao chép", "Copied"] } else { ["Clipboard đang bận", "Clipboard is busy"] }
        }
        (Some(mut img), _) => {
            let _gdip = Gdiplus::start();
            match output::save_quick(&mut img, &name) {
                Some(path) => {
                    notify(&format!("{} {}", tr(["Đã lưu", "Saved"]), path.display()));
                    ["Đã lưu", "Saved"]
                }
                None => {
                    alert(tr(SAVE_FAILED));
                    ["Không lưu được", "Not saved"]
                }
            }
        }
    };
    with(|f| f.message = Some(tr(message)));
    unsafe {
        InvalidateRect(hwnd, null(), 0);
        SetTimer(hwnd, MESSAGE_TIMER, 1500, None);
    }
}

/// Menu cỡ có sẵn: cột trái ngang, cột phải dọc. Cỡ lớn hơn màn hình thì mờ đi.
unsafe fn pick_size(hwnd: HWND) {
    let Some(p) = with(|f| (Parts::at(f.area), f.area)) else { return };
    let ((strip, btn), area, screen) = ((p.0.strip, p.0.btn), p.1, virtual_screen());
    let sizes: Vec<_> = SIZES.iter().map(|s| (s.0, s.1)).chain(SIZES.iter().map(|s| (s.1, s.0))).collect();
    let menu = CreatePopupMenu();
    for (i, &(w, h)) in sizes.iter().enumerate() {
        let ratio = SIZES[i % SIZES.len()].2;
        let ratio = if w > h { ratio.into() } else { ratio.split(':').rev().collect::<Vec<_>>().join(":") };
        let mut flags = if i == SIZES.len() { MF_MENUBARBREAK } else { MF_STRING };
        if w > screen.w() || h > screen.h() {
            flags |= MF_GRAYED;
        }
        if (w, h) == (area.w(), area.h()) {
            flags |= MF_CHECKED;
        }
        AppendMenuW(menu, flags, i + 1, wide(&format!("{w} x {h}  ({ratio})")).as_ptr());
    }
    SetForegroundWindow(hwnd); // không có dòng này thì bấm ra ngoài menu không tự đóng
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, strip.r - btn * BUTTONS.len() as i32, strip.b, 0, hwnd, null());
    DestroyMenu(menu);
    if picked > 0 {
        let (w, h) = sizes[picked as usize - 1];
        if let Some(area) = with(|f| {
            f.set_area(Rect::new(f.area.l, f.area.t, w, h));
            f.area
        }) {
            config::update(|c| c.frame = area);
        }
    }
}

fn with<T>(f: impl FnOnce(&mut Frame) -> T) -> Option<T> {
    FRAME.with_borrow_mut(|x| x.as_mut().map(f))
}

impl Frame {
    /// Đổi vùng chụp, giữ nó trong màn hình, rồi đặt lại cửa sổ và lỗ trống ở giữa.
    fn set_area(&mut self, area: Rect) {
        let screen = virtual_screen();
        let (_, dpi) = monitor_at((area.l, area.t));
        let min = min_size(dpi);
        let size = (area.w().clamp(min.0, screen.w()), area.h().clamp(min.1, screen.h()));
        self.area = Rect::new(area.l, area.t, size.0, size.1).moved(0, 0, &screen);
        let p = Parts::at(self.area);
        let w = p.window();
        let local = |r: Rect| (r.l - w.l, r.t - w.t, r.r - w.l, r.b - w.t);
        unsafe {
            let make = |r: Rect| {
                let (l, t, r, b) = local(r);
                CreateRectRgn(l, t, r, b)
            };
            let (region, hole, strip) = (make(p.border), make(self.area), make(p.strip));
            CombineRgn(region, region, hole, RGN_DIFF);
            CombineRgn(region, region, strip, RGN_OR);
            DeleteObject(hole);
            DeleteObject(strip);
            SetWindowPos(self.hwnd, null_mut(), w.l, w.t, w.w(), w.h(), SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS);
            SetWindowRgn(self.hwnd, region, 1); // từ đây Windows giữ `region`
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    fn drag_to(&mut self, p: (i32, i32)) {
        let Some((hit, from, start)) = self.drag else { return };
        let screen = virtual_screen();
        let area = match hit {
            Hit::Move => start.moved(p.0 - from.0, p.1 - from.1, &screen),
            Hit::Resize(hx, hy) => {
                let (_, dpi) = monitor_at(p);
                // tính theo quãng kéo để cạnh không nhảy tới con trỏ khi vừa bấm vào viền
                let edge = |h: i32, lo: i32, hi: i32, d: i32| if h < 0 { lo + d } else { hi - 1 + d };
                let x = edge(hx, start.l, start.r, p.0 - from.0).clamp(screen.l, screen.r - 1);
                let y = edge(hy, start.t, start.b, p.1 - from.1).clamp(screen.t, screen.b - 1);
                start.resized_min(hx, hy, (x, y), min_size(dpi))
            }
            Hit::Button(_) => return,
        };
        if area != self.area {
            self.set_area(area);
        }
    }

    fn paint(&self, dc: HDC) {
        let p = Parts::at(self.area);
        let w = p.window();
        let local = |r: Rect| Rect { l: r.l - w.l, t: r.t - w.t, r: r.r - w.l, b: r.b - w.t };
        let (b, a) = (local(p.border), local(self.area));
        for edge in [Rect { b: a.t, ..b }, Rect { t: a.b, ..b }, Rect { r: a.l, ..b }, Rect { l: a.r, ..b }] {
            fill(dc, edge, theme().primary);
        }
        // thanh tiêu đề vẽ qua ảnh đệm cho khỏi nháy
        let Some(buffer) = Bitmap::new(p.strip.w(), p.strip.h()) else { return };
        self.paint_strip(buffer.dc, &p);
        let at = local(p.strip);
        unsafe { BitBlt(dc, at.l, at.t, buffer.w, buffer.h, buffer.dc, 0, 0, SRCCOPY) };
    }

    fn paint_strip(&self, dc: HDC, p: &Parts) {
        let (all, icon) = (Rect::new(0, 0, p.strip.w(), p.strip.h()), 15 * p.btn / 28);
        let t = theme();
        fill(dc, all, t.surface);
        for (r, button, glyph, _) in p.buttons() {
            let r = Rect::new(r.l - p.strip.l, 0, p.btn, p.btn);
            if self.hover == Some(button) {
                fill(dc, r, t.outline);
            }
            text(dc, glyph, r, ICONS, icon, 0, t.text_dim);
        }
        let hint = p.buttons().find(|b| Some(b.1) == self.hover).map(|b| tr(b.3));
        let size = format!("{} x {}", self.area.w(), self.area.h());
        let label = Rect { r: all.r - p.btn * BUTTONS.len() as i32, ..all };
        text(dc, self.message.or(hint).unwrap_or(&size), label, "Segoe UI", icon, 0, t.text);
    }
}

fn mouse() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // toạ độ màn hình của tin nhắn chuột
    let point = || {
        let mut p = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
        ClientToScreen(hwnd, &mut p);
        (p.x, p.y)
    };
    let hit = |p| with(|f| Parts::at(f.area).hit(p));
    match msg {
        WM_PAINT => {
            let mut ps = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            with(|f| f.paint(hdc));
            EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT, // không cướp tiêu điểm của app đang được chụp
        WM_LBUTTONDOWN => {
            let p = point();
            match hit(p) {
                Some(Hit::Button(Button::Close)) => {
                    config::update(|c| c.frame_on = 0);
                    options::frame_closed();
                    sync();
                    refresh_hotkeys();
                }
                Some(Hit::Button(Button::Size)) => pick_size(hwnd),
                Some(Hit::Button(b)) => capture(b),
                Some(h) => {
                    SetCapture(hwnd);
                    with(|f| f.drag = Some((h, p, f.area)));
                }
                None => {}
            }
        }
        WM_MOUSEMOVE => {
            let p = point();
            let hover = match hit(p) {
                Some(Hit::Button(b)) => Some(b),
                _ => None,
            };
            with(|f| {
                f.drag_to(p);
                if f.hover != hover && f.drag.is_none() {
                    f.hover = hover;
                    InvalidateRect(hwnd, null(), 0);
                }
            });
            let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut track);
        }
        WM_MOUSELEAVE => {
            with(|f| f.hover = None);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONUP => {
            let area = with(|f| f.drag.take().map(|_| f.area)).flatten();
            ReleaseCapture();
            if let Some(area) = area {
                config::update(|c| c.frame = area);
            }
        }
        WM_SETCURSOR => {
            set_cursor(match hit(mouse()) {
                Some(Hit::Move) => IDC_SIZEALL,
                Some(Hit::Resize(hx, hy)) => resize_cursor(hx, hy),
                _ => IDC_HAND,
            });
            return 1;
        }
        WM_TIMER => {
            KillTimer(hwnd, MESSAGE_TIMER);
            with(|f| f.message = None);
            InvalidateRect(hwnd, null(), 0);
        }
        // đổi độ phân giải hoặc rút màn hình: kéo khung về chỗ còn thấy được
        WM_DISPLAYCHANGE => {
            with(|f| f.set_area(f.area));
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Rect = Rect { l: 0, t: 0, r: 1920, b: 1080 };

    #[test]
    fn strip_stays_on_screen_wherever_the_area_is() {
        for area in [Rect::new(100, 100, 640, 480), Rect::new(0, 0, 640, 480), Rect::new(0, 0, 1920, 1080), Rect::new(0, 600, 640, 480)] {
            let p = parts(area, MON, 96);
            assert!(p.strip.t >= MON.t && p.strip.b <= MON.b, "{area:?} {:?}", p.strip);
            // thanh chỉ được nằm trong vùng khi ngoài vùng hết chỗ
            assert!(area.h() == MON.h() || p.strip.intersect(&area).is_empty(), "{area:?}");
        }
    }

    #[test]
    fn hit_finds_buttons_corners_and_edges() {
        let p = parts(Rect::new(100, 100, 640, 480), MON, 96);
        assert!(p.hit((p.strip.r - 5, p.strip.t + 5)) == Hit::Button(Button::Close));
        assert!(p.hit((p.strip.l + 50, p.strip.t + 5)) == Hit::Move);
        assert!(p.hit((97, 581)) == Hit::Resize(-1, 1));
        assert!(p.hit((400, 581)) == Hit::Resize(0, 1));
        assert!(p.hit((741, 300)) == Hit::Resize(1, 0));
    }

    /// Khung không chụp được từ ngoài (đã loại khỏi ảnh chụp), nên vẽ ra file để xem bằng mắt.
    #[test]
    #[ignore]
    fn renders_to_file() {
        let _gdip = Gdiplus::start();
        let mut frame = Frame { hwnd: null_mut(), area: Rect::new(100, 100, 480, 160), hover: None, message: None, drag: None };
        let w = Parts::at(frame.area).window();
        for (name, hover) in [("khung_1.png", None), ("khung_2.png", Some(Button::Save))] {
            frame.hover = hover;
            let mut img = Bitmap::new(w.w(), w.h()).unwrap();
            img.pixels().fill(0xE0E0E0);
            frame.paint(img.dc);
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".scratch").join(name);
            assert!(output::encode(&path, &mut img, 100));
        }
    }
}
