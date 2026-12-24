//! App chụp màn hình nằm ở khay: khay, phím tắt, vòng lặp tin nhắn.
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]

mod bitmap;
mod config;
mod draw;
mod geom;
mod options;
mod output;
mod overlay;

use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

const CLASS: *const u16 = w!("snap_app_main");
const WM_TRAY: u32 = WM_APP;
/// Bản mở lần hai gửi tin này cho bản đang chạy.
const WM_CAPTURE: u32 = WM_APP + 1;
const KEY_REGION: i32 = 1;
const KEY_FULL: i32 = 2;
const RETRY_TIMER: usize = 1;

const MENU_REGION: usize = 1;
const MENU_FULL: usize = 2;
const MENU_OPTIONS: usize = 3;
const MENU_EXIT: usize = 4;

thread_local! {
    static MAIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static OPTIONS_OPEN: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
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
        overlay::register();
        let module = GetModuleHandleW(null());
        let class = WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: module, lpszClassName: CLASS, ..std::mem::zeroed() };
        RegisterClassW(&class);
        // cửa sổ ẩn thường, không dùng loại message-only vì loại đó không nhận TaskbarCreated
        let hwnd = CreateWindowExW(0, CLASS, w!("snap_app"), 0, 0, 0, 0, 0, null_mut(), null_mut(), module, null());
        MAIN.set(hwnd);
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        tray(NIM_ADD, None);
        if !register_hotkeys() {
            alert("Phím tắt đang bị app khác giữ. Tắt app đó (phím sẽ tự chạy) hoặc đổi phím trong Tùy chọn.");
            SetTimer(hwnd, RETRY_TIMER, 5000, None);
        }

        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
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
            hIcon: LoadImageW(
                GetModuleHandleW(null()), std::ptr::without_provenance(1), IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_SHARED,
            ),
            ..Default::default()
        };
        put(&mut data.szTip, "snap_app: bấm để chụp màn hình");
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

/// Đăng ký lại cả hai phím. Trả false nếu có phím bị app khác giữ.
fn register_hotkeys() -> bool {
    let cfg = config::get();
    let mut ok = true;
    for (id, on, key) in [(KEY_REGION, cfg.region_on, cfg.region_key), (KEY_FULL, cfg.full_on, cfg.full_key)] {
        let (mods, vk) = config::hotkey_parts(key);
        unsafe {
            UnregisterHotKey(MAIN.get(), id);
            if on != 0 && vk != 0 {
                ok &= RegisterHotKey(MAIN.get(), id, mods, vk) != 0;
            }
        }
    }
    ok
}

fn save_full() {
    if overlay::is_open() {
        return;
    }
    let _gdip = draw::Gdiplus::start();
    let saved = bitmap::grab_screen(config::get().cursor != 0).and_then(|(mut img, ..)| output::save_quick(&mut img));
    match saved {
        Some(path) => notify(&format!("Đã lưu {}", path.display())),
        None => alert("Không lưu được ảnh vào Pictures\\Screenshots."),
    }
}

unsafe fn show_options(hwnd: HWND) {
    // nhả phím tắt để gõ lại được chính phím đó trong ô chọn phím
    KillTimer(hwnd, RETRY_TIMER);
    UnregisterHotKey(hwnd, KEY_REGION);
    UnregisterHotKey(hwnd, KEY_FULL);
    OPTIONS_OPEN.set(true);
    options::show();
    OPTIONS_OPEN.set(false);
    if !register_hotkeys() {
        alert("Phím tắt vừa chọn đang bị app khác giữ hoặc bị trùng nhau.");
        SetTimer(hwnd, RETRY_TIMER, 5000, None);
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    AppendMenuW(menu, MF_STRING, MENU_REGION, w!("Chụp vùng"));
    AppendMenuW(menu, MF_STRING, MENU_FULL, w!("Lưu ảnh toàn màn hình"));
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, MENU_OPTIONS, w!("Tùy chọn..."));
    AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Thoát"));
    SetMenuDefaultItem(menu, MENU_REGION as u32, 0);
    let mut p = POINT { x: 0, y: 0 };
    GetCursorPos(&mut p);
    SetForegroundWindow(hwnd); // không có dòng này thì bấm ra ngoài menu không tự đóng
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, null());
    DestroyMenu(menu);
    match picked as usize {
        MENU_REGION => overlay::open(),
        MENU_FULL => save_full(),
        MENU_OPTIONS => show_options(hwnd),
        MENU_EXIT => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY if wp as i32 == KEY_REGION => overlay::open(),
        WM_HOTKEY => save_full(),
        WM_CAPTURE => overlay::open(),
        WM_TRAY if OPTIONS_OPEN.get() || overlay::is_open() => {}
        WM_TRAY => match lp as u32 {
            WM_LBUTTONUP => overlay::open(),
            WM_RBUTTONUP => show_menu(hwnd),
            _ => {}
        },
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
