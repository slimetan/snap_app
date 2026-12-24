//! Hộp thoại Tùy chọn (3 tab, mẫu ở `res/app.rc`) và mục chạy cùng Windows.

use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::{alert, config, from_wide, output, settings_changed, tr, wide};

const NOTIFY: i32 = 101;
const KEEP_REGION: i32 = 102;
const CURSOR: i32 = 103;
const AUTOSTART: i32 = 104;
const FRAME: i32 = 105;
const SAVE_DIR: i32 = 106;
const SAVE_PICK: i32 = 107;
const LANGUAGE: i32 = 108;
const SAVE_DIRECT: i32 = 109;
const REGION_ON: i32 = 201;
const REGION_KEY: i32 = 202;
const FULL_ON: i32 = 203;
const FULL_KEY: i32 = 204;
const FRAME_KEY_ON: i32 = 205;
const FRAME_KEY: i32 = 206;
const FORMAT: i32 = 301;
const QUALITY: i32 = 302;
const QUALITY_TEXT: i32 = 303;
const TBM_GETPOS: u32 = WM_USER;

const RUN_KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: *const u16 = w!("snap_app");

thread_local! {
    /// Tab Thông thường đang mở.
    static GENERAL: Cell<HWND> = const { Cell::new(null_mut()) };
}

/// Khung nổi vừa bị tắt từ bên ngoài: bỏ tick, để bấm OK không bật nó lại.
pub fn frame_closed() {
    unsafe { CheckDlgButton(GENERAL.get(), FRAME, 0) };
}

/// Phím tắt đang chạy mà bấm trong ô chọn phím thì Windows không đưa vào ô, nên tự điền vào.
/// Trả false nếu con trỏ không ở ô chọn phím.
pub fn typed_hotkey(key: i32) -> bool {
    unsafe {
        let field = GetFocus();
        let id = GetDlgCtrlID(field);
        if !matches!(id, REGION_KEY | FULL_KEY | FRAME_KEY) {
            return false;
        }
        SendMessageW(field, HKM_SETHOTKEY, key as usize, 0);
        SendMessageW(GetParent(field), WM_COMMAND, (EN_CHANGE << 16) as usize | id as usize, field as isize);
        true
    }
}

/// Mở hộp thoại, chờ tới khi đóng.
pub fn show() {
    unsafe {
        let module = GetModuleHandleW(null());
        // mẫu tiếng Anh có số hiệu lớn hơn 10
        let first = if config::get().english != 0 { 20usize } else { 10 };
        let title = wide(tr(["Tùy chọn", "Options"]));
        let pages = [first, first + 1, first + 2].map(|id| PROPSHEETPAGEW {
            dwSize: size_of::<PROPSHEETPAGEW>() as u32,
            hInstance: module,
            Anonymous1: PROPSHEETPAGEW_0 { pszTemplate: id as *const u16 },
            pfnDlgProc: Some(page_proc),
            ..Default::default()
        });
        let mut sheet = PROPSHEETHEADERW_V2 {
            dwSize: size_of::<PROPSHEETHEADERW_V2>() as u32,
            dwFlags: PSH_PROPSHEETPAGE | PSH_NOCONTEXTHELP,
            hInstance: module,
            pszCaption: title.as_ptr(),
            nPages: pages.len() as u32,
            ..Default::default()
        };
        sheet.Anonymous3.ppsp = pages.as_ptr().cast_mut();
        PropertySheetW(&mut sheet);
        GENERAL.set(null_mut());
    }
}

/// Dùng chung cho cả 3 tab: ô nào không có ở tab này thì bỏ qua.
unsafe extern "system" fn page_proc(page: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    let item = |id| GetDlgItem(page, id);
    let changed = || SendMessageW(GetParent(page), PSM_CHANGED, page as usize, 0); // làm sáng nút Apply
    let sync = || {
        for (check, key) in [(REGION_ON, REGION_KEY), (FULL_ON, FULL_KEY), (FRAME_KEY_ON, FRAME_KEY)] {
            EnableWindow(item(key), IsDlgButtonChecked(page, check) as i32);
        }
        SetDlgItemInt(page, QUALITY_TEXT, SendMessageW(item(QUALITY), TBM_GETPOS, 0, 0) as u32, 0);
    };
    match msg {
        WM_INITDIALOG => {
            let cfg = config::get();
            if !item(FRAME).is_null() {
                GENERAL.set(page);
            }
            for (id, on) in [
                (NOTIFY, cfg.notify),
                (KEEP_REGION, cfg.keep_region),
                (CURSOR, cfg.cursor),
                (AUTOSTART, autostart() as i32),
                (REGION_ON, cfg.region_on),
                (FULL_ON, cfg.full_on),
                (FRAME, cfg.frame_on),
                (SAVE_DIRECT, cfg.save_direct),
                (FRAME_KEY_ON, cfg.frame_key_on),
            ] {
                CheckDlgButton(page, id, on as u32);
            }
            for (id, key) in [(REGION_KEY, cfg.region_key), (FULL_KEY, cfg.full_key), (FRAME_KEY, cfg.frame_key)] {
                SendMessageW(item(id), HKM_SETHOTKEY, key as usize, 0);
            }
            for (id, names, picked) in [
                (FORMAT, [w!("PNG"), w!("JPEG")], cfg.jpeg),
                (LANGUAGE, [w!("Tiếng Việt"), w!("English")], cfg.english),
            ] {
                for name in names {
                    SendMessageW(item(id), CB_ADDSTRING, 0, name as isize);
                }
                SendMessageW(item(id), CB_SETCURSEL, picked as usize, 0);
            }
            SendMessageW(item(QUALITY), TBM_SETRANGE, 1, 100 << 16);
            SendMessageW(item(QUALITY), TBM_SETPOS, 1, cfg.quality as isize);
            show_save_dir(page, &cfg.save_base);
            sync();
            1
        }
        WM_COMMAND if wp as i32 == SAVE_PICK => {
            if let Some(dir) = pick_folder(page) {
                show_save_dir(page, &dir);
                changed();
            }
            0
        }
        WM_COMMAND | WM_HSCROLL => {
            sync();
            // ô nơi lưu chỉ đọc, nó báo đổi cả khi chính app điền chữ vào
            if msg == WM_HSCROLL || matches!((wp >> 16) as u32, BN_CLICKED | CBN_SELCHANGE | EN_CHANGE) && wp as u16 as i32 != SAVE_DIR {
                changed();
            }
            0
        }
        WM_NOTIFY if (*(lp as *const NMHDR)).code == PSN_APPLY => {
            apply(page);
            SetWindowLongPtrW(page, 0, PSNRET_NOERROR as isize); // DWLP_MSGRESULT
            1
        }
        _ => 0,
    }
}

unsafe fn apply(page: HWND) {
    let mut cfg = config::get();
    let checked = |id| IsDlgButtonChecked(page, id) as i32;
    let send = |id, msg| SendMessageW(GetDlgItem(page, id), msg, 0, 0) as i32;
    if !GetDlgItem(page, NOTIFY).is_null() {
        cfg.notify = checked(NOTIFY);
        cfg.keep_region = checked(KEEP_REGION);
        cfg.cursor = checked(CURSOR);
        cfg.frame_on = checked(FRAME);
        cfg.save_direct = checked(SAVE_DIRECT);
        cfg.english = send(LANGUAGE, CB_GETCURSEL).max(0);
        let dir = save_dir_text(page);
        // chưa đổi thì giữ nguyên, để mặc định vẫn đi theo thư mục Pictures
        if dir != output::save_dir(&cfg.save_base).to_string_lossy() {
            cfg.save_base = dir;
        }
        let on = checked(AUTOSTART) != 0;
        if on != autostart() && !set_autostart(on) {
            alert(tr(["Không đổi được mục tự mở cùng Windows.", "Could not change the start-with-Windows setting."]));
        }
    } else if !GetDlgItem(page, REGION_ON).is_null() {
        cfg.region_on = checked(REGION_ON);
        cfg.full_on = checked(FULL_ON);
        cfg.region_key = send(REGION_KEY, HKM_GETHOTKEY);
        cfg.full_key = send(FULL_KEY, HKM_GETHOTKEY);
        cfg.frame_key_on = checked(FRAME_KEY_ON);
        cfg.frame_key = send(FRAME_KEY, HKM_GETHOTKEY);
    } else {
        cfg.jpeg = send(FORMAT, CB_GETCURSEL).max(0);
        cfg.quality = send(QUALITY, TBM_GETPOS);
    }
    if cfg == config::get() {
        return;
    }
    let saved = config::save(cfg);
    settings_changed();
    if !saved {
        alert(tr([
            "Không ghi được snap.ini cạnh file exe, cấu hình chỉ dùng cho lần chạy này.",
            "Could not write snap.ini next to the exe. Settings only last for this run.",
        ]));
    }
}

/// Chưa chọn nơi lưu thì hiện thư mục mặc định.
unsafe fn show_save_dir(page: HWND, base: &str) {
    SetDlgItemTextW(page, SAVE_DIR, wide(&output::save_dir(base).to_string_lossy()).as_ptr());
}

unsafe fn save_dir_text(page: HWND) -> String {
    let mut buf = [0u16; 1024];
    GetDlgItemTextW(page, SAVE_DIR, buf.as_mut_ptr(), buf.len() as i32);
    from_wide(&buf)
}

unsafe fn pick_folder(page: HWND) -> Option<String> {
    let current = wide(&save_dir_text(page));
    let title = wide(tr(["Chọn nơi lưu ảnh", "Choose where to save images"]));
    let info = BROWSEINFOW {
        hwndOwner: GetParent(page),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS,
        lpfn: Some(start_at),
        lParam: current.as_ptr() as isize,
        ..std::mem::zeroed()
    };
    OleInitialize(null());
    let picked = SHBrowseForFolderW(&info);
    let mut buf = [0u16; MAX_PATH as usize];
    let ok = !picked.is_null() && SHGetPathFromIDListW(picked, buf.as_mut_ptr()) != 0;
    CoTaskMemFree(picked.cast());
    OleUninitialize();
    ok.then(|| from_wide(&buf))
}

/// Mở hộp thoại sẵn ở thư mục hiện tại (`data`).
unsafe extern "system" fn start_at(dialog: HWND, msg: u32, _: LPARAM, data: LPARAM) -> i32 {
    if msg == BFFM_INITIALIZED {
        SendMessageW(dialog, BFFM_SETSELECTIONW, 1, data);
    }
    0
}

fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut()) == ERROR_SUCCESS }
}

fn set_autostart(on: bool) -> bool {
    let result = unsafe {
        if on {
            let exe = std::env::current_exe().unwrap_or_default();
            let value = wide(&format!("\"{}\"", exe.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ, value.as_ptr().cast(), value.len() as u32 * 2)
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME)
        }
    };
    result == ERROR_SUCCESS
}
