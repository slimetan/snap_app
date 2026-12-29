//! App chụp màn hình nằm ở khay: khay, phím tắt, vòng lặp tin nhắn.
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]

mod bitmap;
mod config;
mod draw;
mod frame;
mod geom;
mod options;
mod output;
mod overlay;
mod ui;
mod update;

use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

// bản dev có tên riêng để chạy song song với bản đang dùng
const CLASS: *const u16 = if cfg!(debug_assertions) { w!("snap_app_main_dev") } else { w!("snap_app_main") };
const WM_TRAY: u32 = WM_APP;
/// Bản mở lần hai gửi tin này cho bản đang chạy.
const WM_CAPTURE: u32 = WM_APP + 1;
/// Luồng cập nhật xong việc: wp = `UPDATE_*`, lp = 1 nếu thành công.
const WM_UPDATE: u32 = WM_APP + 2;
const UPDATE_CHECKED: usize = 0;
const UPDATE_ASKED: usize = 1;
const UPDATE_INSTALLED: usize = 2;
const KEY_REGION: i32 = 1;
const KEY_FULL: i32 = 2;
const KEY_FRAME: i32 = 3;
const RETRY_TIMER: usize = 1;
const UPDATE_TIMER: usize = 2;
const RESTART_TIMER: usize = 3;

pub const SAVE_FAILED: [&str; 2] =
    ["Không lưu được ảnh, xem lại nơi lưu trong Tùy chọn.", "Could not save the image. Check the save folder in Options."];

const MENU_REGION: usize = 1;
const MENU_FULL: usize = 2;
const MENU_FRAME: usize = 3;
const MENU_OPTIONS: usize = 4;
const MENU_EXIT: usize = 5;
const MENU_UPDATE: usize = 6;

thread_local! {
    static MAIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static OPTIONS_OPEN: Cell<bool> = const { Cell::new(false) };
    static UPDATING: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Chọn chuỗi [tiếng Việt, tiếng Anh] theo ngôn ngữ trong Tùy chọn.
pub fn tr([vi, en]: [&'static str; 2]) -> &'static str {
    if config::get().english != 0 { en } else { vi }
}

/// Chuỗi trong ô đệm, tới số 0 đầu tiên.
pub fn from_wide(buf: &[u16]) -> String {
    String::from_utf16_lossy(buf.split(|c| *c == 0).next().unwrap())
}

fn main() {
    unsafe {
        let running = FindWindowW(CLASS, null());
        if !running.is_null() {
            AllowSetForegroundWindow(ASFW_ANY);
            PostMessageW(running, WM_CAPTURE, 0, 0);
            return;
        }
        config::load();
        ui::theme_menus();
        overlay::register();
        frame::register();
        let module = GetModuleHandleW(null());
        let class = WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: module, lpszClassName: CLASS, ..std::mem::zeroed() };
        RegisterClassW(&class);
        // cửa sổ ẩn thường, không dùng loại message-only vì loại đó không nhận TaskbarCreated
        let hwnd = CreateWindowExW(0, CLASS, w!("snap_app"), 0, 0, 0, 0, 0, null_mut(), null_mut(), module, null());
        MAIN.set(hwnd);
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        tray(NIM_ADD, None);
        frame::sync();
        refresh_hotkeys();
        SetTimer(hwnd, UPDATE_TIMER, 60_000, None); // lúc Windows vừa khởi động thường chưa có mạng

        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Icon app cỡ nhỏ.
pub fn small_icon() -> HICON {
    unsafe {
        let (w, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        LoadImageW(GetModuleHandleW(null()), std::ptr::without_provenance(1), IMAGE_ICON, w, h, LR_SHARED)
    }
}

fn tray(action: NOTIFY_ICON_MESSAGE, balloon: Option<&str>) {
    unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: MAIN.get(),
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: small_icon(),
            ..Default::default()
        };
        put(&mut data.szTip, tr(["snap_app: bấm để chụp màn hình", "snap_app: click to take a screenshot"]));
        if let Some(s) = balloon {
            data.uFlags |= NIF_INFO;
            put(&mut data.szInfoTitle, "snap_app");
            put(&mut data.szInfo, s);
        }
        Shell_NotifyIconW(action, &data);
    }
}

/// Chép chuỗi vào ô cỡ cố định, dài quá thì cắt, luôn còn số 0 ở cuối.
fn put(to: &mut [u16], s: &str) {
    let max = to.len() - 1;
    to.iter_mut().zip(s.encode_utf16().take(max)).for_each(|(a, b)| *a = b);
}

/// Báo lỗi: luôn hiện.
pub fn alert(s: &str) {
    tray(NIM_MODIFY, Some(s));
}

/// Báo xong việc: chỉ hiện khi bật trong Tùy chọn.
pub fn notify(s: &str) {
    if config::get().notify != 0 {
        alert(s);
    }
}

/// Đăng ký lại phím tắt; phím nào đang bị giữ thì báo và thử lại mỗi 5 giây.
pub fn refresh_hotkeys() {
    unsafe { KillTimer(MAIN.get(), RETRY_TIMER) };
    if !register_hotkeys() {
        alert(tr([
            "Có phím tắt bị trùng hoặc đang bị app khác giữ. Tắt app đó (phím sẽ tự chạy) hoặc đổi phím trong Tùy chọn.",
            "A hotkey is duplicated or held by another app. Close that app (the key then works by itself) or change it in Options.",
        ]));
        unsafe { SetTimer(MAIN.get(), RETRY_TIMER, 5000, None) };
    }
}

/// (số hiệu, có bật, phím). Phím chụp khung chỉ giữ khi khung đang hiện.
fn hotkeys() -> [(i32, i32, i32); 3] {
    let cfg = config::get();
    [
        (KEY_REGION, cfg.region_on, cfg.region_key),
        (KEY_FULL, cfg.full_on, cfg.full_key),
        (KEY_FRAME, cfg.frame_on & cfg.frame_key_on, cfg.frame_key),
    ]
}

/// Trả false nếu có phím không đăng ký được.
fn register_hotkeys() -> bool {
    let mut ok = true;
    unsafe {
        // nhả hết trước, không thì hai mục đổi phím cho nhau sẽ báo trùng
        for (id, ..) in hotkeys() {
            UnregisterHotKey(MAIN.get(), id);
        }
        for (id, on, key) in hotkeys() {
            let (mods, vk) = config::hotkey_parts(key);
            if on != 0 && vk != 0 {
                ok &= RegisterHotKey(MAIN.get(), id, mods, vk) != 0;
            }
        }
    }
    ok
}

/// Áp cấu hình vừa đổi trong Tùy chọn, kể cả khi hộp thoại còn mở.
pub fn settings_changed() {
    tray(NIM_MODIFY, None); // chú thích của icon theo ngôn ngữ vừa chọn
    ui::theme_menus();
    frame::sync();
    refresh_hotkeys();
}

fn save_full() {
    if overlay::is_open() {
        return;
    }
    let _gdip = draw::Gdiplus::start();
    let name = output::time_name();
    let shot = bitmap::grab(ui::virtual_screen(), config::get().cursor != 0);
    let saved = shot.and_then(|mut img| output::save_quick(&mut img, &name));
    match saved {
        Some(path) => notify(&format!("{} {}", tr(["Đã lưu", "Saved"]), path.display())),
        None => alert(tr(SAVE_FAILED)),
    }
}

/// Chạy `work` ở luồng riêng, xong thì gửi `WM_UPDATE` với `kind`.
fn update_in_background(kind: usize, work: fn() -> bool) {
    if UPDATING.replace(true) {
        return;
    }
    let hwnd = MAIN.get() as usize;
    std::thread::spawn(move || unsafe { PostMessageW(hwnd as HWND, WM_UPDATE, kind, work() as LPARAM) });
}

fn update_finished(kind: usize, ok: bool) {
    UPDATING.set(false);
    match (kind, ok, update::found()) {
        (UPDATE_INSTALLED, true, _) => unsafe {
            UPDATING.set(true); // chờ mở lại, không cho bấm thêm
            SetTimer(MAIN.get(), RESTART_TIMER, 500, None);
        },
        (UPDATE_INSTALLED, ..) => alert(tr([
            "Chưa cập nhật được. Xem lại mạng và thư mục chứa app có ghi được không.",
            "Could not update. Check the network and that the app folder is writable.",
        ])),
        (_, true, Some(version)) => {
            unsafe { KillTimer(MAIN.get(), UPDATE_TIMER) }; // đã báo rồi, không nhắc lại mỗi ngày
            alert(&format!("{} {version}. {}", tr(["Có bản", "Version"]), tr([
                "Bấm chuột phải vào icon này để cập nhật.",
                "is available. Right-click this icon to update.",
            ])));
        }
        (UPDATE_ASKED, true, None) => alert(tr(["Đang dùng bản mới nhất.", "You have the latest version."])),
        (UPDATE_ASKED, false, _) => alert(tr(["Không kiểm tra được bản mới, xem lại mạng.", "Could not check for updates. Check the network."])),
        _ => {}
    }
}

fn show_options() {
    OPTIONS_OPEN.set(true);
    options::show();
    OPTIONS_OPEN.set(false);
}

unsafe fn show_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    let add = |flags, id, label| AppendMenuW(menu, MF_STRING | flags, id, wide(tr(label)).as_ptr());
    add(0, MENU_REGION, ["Chụp vùng", "Capture region"]);
    add(0, MENU_FULL, ["Lưu ảnh toàn màn hình", "Save full screen"]);
    let check = if config::get().frame_on != 0 { MF_CHECKED } else { MF_UNCHECKED };
    add(check, MENU_FRAME, ["Khung nổi", "Floating frame"]);
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let update = match update::found() {
        Some(version) => format!("{} {version}", tr(["Cập nhật lên bản", "Update to"])),
        None => tr(["Kiểm tra bản mới", "Check for updates"]).into(),
    };
    let grayed = if UPDATING.get() { MF_GRAYED } else { MF_ENABLED };
    AppendMenuW(menu, MF_STRING | grayed, MENU_UPDATE, wide(&update).as_ptr());
    add(0, MENU_OPTIONS, ["Tùy chọn...", "Options..."]);
    add(0, MENU_EXIT, ["Thoát", "Exit"]);
    SetMenuDefaultItem(menu, MENU_REGION as u32, 0);
    let mut p = POINT { x: 0, y: 0 };
    GetCursorPos(&mut p);
    SetForegroundWindow(hwnd); // không có dòng này thì bấm ra ngoài menu không tự đóng
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, null());
    DestroyMenu(menu);
    match picked as usize {
        MENU_REGION => overlay::open(),
        MENU_FULL => save_full(),
        MENU_FRAME => {
            config::update(|c| c.frame_on ^= 1);
            frame::sync();
            refresh_hotkeys();
        }
        MENU_UPDATE if update::found().is_some() => {
            alert(tr(["Đang tải bản mới, xong app tự mở lại.", "Downloading, the app will restart when done."]));
            update_in_background(UPDATE_INSTALLED, update::install);
        }
        MENU_UPDATE => update_in_background(UPDATE_ASKED, update::check),
        MENU_OPTIONS => show_options(),
        MENU_EXIT => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY if hotkeys().iter().any(|k| k.0 == wp as i32 && options::typed_hotkey(k.2)) => {}
        WM_HOTKEY if wp as i32 == KEY_REGION => overlay::open(),
        WM_HOTKEY if wp as i32 == KEY_FULL => save_full(),
        WM_HOTKEY if overlay::is_open() => {}
        WM_HOTKEY => frame::capture_to_file(),
        WM_CAPTURE => overlay::open(),
        WM_TRAY if OPTIONS_OPEN.get() || overlay::is_open() => {}
        WM_TRAY => match lp as u32 {
            WM_LBUTTONUP => overlay::open(),
            WM_RBUTTONUP => show_menu(hwnd),
            _ => {}
        },
        WM_UPDATE => update_finished(wp, lp != 0),
        WM_TIMER if wp == UPDATE_TIMER => {
            update::clean();
            SetTimer(hwnd, UPDATE_TIMER, 24 * 60 * 60 * 1000, None);
            update_in_background(UPDATE_CHECKED, update::check);
        }
        // đang chụp hoặc đang mở Tùy chọn thì chờ làm xong
        WM_TIMER if wp == RESTART_TIMER => {
            if !OPTIONS_OPEN.get() && !overlay::is_open() {
                KillTimer(hwnd, RESTART_TIMER);
                DestroyWindow(hwnd);
                update::restart();
            }
        }
        WM_TIMER => {
            if register_hotkeys() {
                KillTimer(hwnd, RETRY_TIMER);
            }
        }
        WM_DESTROY => {
            tray(NIM_DELETE, None);
            PostQuitMessage(0);
        }
        _ if msg == TASKBAR_CREATED.get() => tray(NIM_ADD, None), // Explorer vừa khởi động lại
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
