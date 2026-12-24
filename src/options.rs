//! Hộp thoại Tùy chọn (3 tab, mẫu ở `res/app.rc`) và mục chạy cùng Windows.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::{alert, config, wide};

const NOTIFY: i32 = 101;
const KEEP_REGION: i32 = 102;
const CURSOR: i32 = 103;
const AUTOSTART: i32 = 104;
const REGION_ON: i32 = 201;
const REGION_KEY: i32 = 202;
const FULL_ON: i32 = 203;
const FULL_KEY: i32 = 204;
const FORMAT: i32 = 301;
const QUALITY: i32 = 302;
const QUALITY_TEXT: i32 = 303;
const TBM_GETPOS: u32 = WM_USER;

const RUN_KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: *const u16 = w!("snap_app");

/// Mở hộp thoại, chờ tới khi đóng.
pub fn show() {
    unsafe {
        let module = GetModuleHandleW(null());
        let pages = [10usize, 11, 12].map(|id| PROPSHEETPAGEW {
            dwSize: size_of::<PROPSHEETPAGEW>() as u32,
            hInstance: module,
            Anonymous1: PROPSHEETPAGEW_0 { pszTemplate: id as *const u16 },
            pfnDlgProc: Some(page_proc),
            ..Default::default()
        });
        let mut sheet = PROPSHEETHEADERW_V2 {
            dwSize: size_of::<PROPSHEETHEADERW_V2>() as u32,
            dwFlags: PSH_PROPSHEETPAGE | PSH_NOAPPLYNOW | PSH_NOCONTEXTHELP,
            hInstance: module,
            pszCaption: w!("Tùy chọn"),
            nPages: pages.len() as u32,
            ..Default::default()
        };
        sheet.Anonymous3.ppsp = pages.as_ptr().cast_mut();
        PropertySheetW(&mut sheet);
    }
}

/// Dùng chung cho cả 3 tab: ô nào không có ở tab này thì bỏ qua.
unsafe extern "system" fn page_proc(page: HWND, msg: u32, _: WPARAM, lp: LPARAM) -> isize {
    let item = |id| GetDlgItem(page, id);
    let sync = || {
        for (check, key) in [(REGION_ON, REGION_KEY), (FULL_ON, FULL_KEY)] {
            EnableWindow(item(key), IsDlgButtonChecked(page, check) as i32);
        }
        SetDlgItemInt(page, QUALITY_TEXT, SendMessageW(item(QUALITY), TBM_GETPOS, 0, 0) as u32, 0);
    };
    match msg {
        WM_INITDIALOG => {
            let cfg = config::get();
            for (id, on) in [
                (NOTIFY, cfg.notify),
                (KEEP_REGION, cfg.keep_region),
                (CURSOR, cfg.cursor),
                (AUTOSTART, autostart() as i32),
                (REGION_ON, cfg.region_on),
                (FULL_ON, cfg.full_on),
            ] {
                CheckDlgButton(page, id, on as u32);
            }
            for (id, key) in [(REGION_KEY, cfg.region_key), (FULL_KEY, cfg.full_key)] {
                SendMessageW(item(id), HKM_SETHOTKEY, key as usize, 0);
            }
            for name in [w!("PNG"), w!("JPEG")] {
                SendMessageW(item(FORMAT), CB_ADDSTRING, 0, name as isize);
            }
            SendMessageW(item(FORMAT), CB_SETCURSEL, cfg.jpeg as usize, 0);
            SendMessageW(item(QUALITY), TBM_SETRANGE, 1, 100 << 16);
            SendMessageW(item(QUALITY), TBM_SETPOS, 1, cfg.quality as isize);
            sync();
            1
        }
        WM_COMMAND | WM_HSCROLL => {
            sync();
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
        let on = checked(AUTOSTART) != 0;
        if on != autostart() && !set_autostart(on) {
            alert("Không đổi được mục chạy cùng Windows.");
        }
    } else if !GetDlgItem(page, REGION_ON).is_null() {
        cfg.region_on = checked(REGION_ON);
        cfg.full_on = checked(FULL_ON);
        cfg.region_key = send(REGION_KEY, HKM_GETHOTKEY);
        cfg.full_key = send(FULL_KEY, HKM_GETHOTKEY);
    } else {
        cfg.jpeg = send(FORMAT, CB_GETCURSEL).max(0);
        cfg.quality = send(QUALITY, TBM_GETPOS);
    }
    if cfg != config::get() && !config::save(cfg) {
        alert("Không ghi được snap.ini cạnh file exe, cấu hình chỉ dùng cho lần chạy này.");
    }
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
