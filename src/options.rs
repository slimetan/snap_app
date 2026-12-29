//! Hộp thoại Tùy chọn (mẫu ở `res/pages.rc`) và mục chạy cùng Windows.
//! Nút là nút chuẩn của Windows, chỉ phần vẽ là của app, nên bàn phím và trình đọc màn hình vẫn dùng được.

use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::bitmap::Bitmap;
use crate::config::Config;
use crate::draw::Gdiplus;
use crate::geom::Rect;
use crate::ui::*;
use crate::{alert, config, from_wide, output, settings_changed, small_icon, tr, wide};

const NOTIFY: i32 = 101;
const KEEP_REGION: i32 = 102;
const CURSOR: i32 = 103;
const AUTOSTART: i32 = 104;
const FRAME: i32 = 105;
const SAVE_DIR: i32 = 106;
const SAVE_PICK: i32 = 107;
const VIETNAMESE: i32 = 108;
const SAVE_DIRECT: i32 = 109;
const ENGLISH: i32 = 110;
const DARK_THEME: i32 = 111;
const LIGHT_THEME: i32 = 112;
const REGION_ON: i32 = 201;
const REGION_KEY: i32 = 202;
const FULL_ON: i32 = 203;
const FULL_KEY: i32 = 204;
const FRAME_KEY_ON: i32 = 205;
const FRAME_KEY: i32 = 206;
const KEY_HINT: i32 = 207;
const PNG: i32 = 301;
const QUALITY: i32 = 302;
const QUALITY_TEXT: i32 = 303;
const JPEG: i32 = 304;
const VERSION: i32 = 401;
const HOMEPAGE: i32 = 402;
const SOURCE: i32 = 403;
const FIRST_TAB: i32 = 1001;
const LAST_TAB: i32 = 1004;
const APPLY: i32 = 1010;
const TBM_GETPOS: u32 = WM_USER;

/// Hộp thoại đóng để mở lại bằng ngôn ngữ khác.
const REOPEN: isize = 1;

const RUN_KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: *const u16 = w!("snap_app");

thread_local! {
    static DIALOG: Cell<HWND> = const { Cell::new(null_mut()) };
    /// Tab và vị trí để mở lại đúng chỗ khi đổi ngôn ngữ.
    static TAB: Cell<i32> = const { Cell::new(FIRST_TAB) };
    static PLACE: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
}

/// Mở hộp thoại, chờ tới khi đóng.
pub fn show() {
    let _gdip = Gdiplus::start();
    TAB.set(FIRST_TAB);
    PLACE.set(None);
    loop {
        let template = if config::get().english != 0 { 20 } else { 10 };
        let result = unsafe {
            DialogBoxParamW(GetModuleHandleW(null()), std::ptr::without_provenance(template), null_mut(), Some(dialog_proc), 0)
        };
        DIALOG.set(null_mut());
        if result != REOPEN {
            return;
        }
    }
}

/// Khung nổi vừa bị tắt từ bên ngoài: tắt công tắc, để bấm OK không bật nó lại.
pub fn frame_closed() {
    let dialog = DIALOG.get();
    if !dialog.is_null() {
        unsafe {
            CheckDlgButton(dialog, FRAME, 0);
            sync(dialog);
        }
    }
}

/// Phím tắt đang chạy mà bấm trong ô chọn phím thì Windows không đưa vào ô, nên tự điền vào.
/// Trả false nếu con trỏ không ở ô chọn phím.
pub fn typed_hotkey(key: i32) -> bool {
    unsafe {
        let field = GetFocus();
        let ours = !field.is_null() && GetParent(field) == DIALOG.get() && is_key_field(GetDlgCtrlID(field));
        if ours {
            set_key(field, key);
        }
        ours
    }
}

/// Ô nằm trong thẻ của một tab, không phải nút tab hay OK / Huỷ / Áp dụng.
fn is_setting(id: i32) -> bool {
    (100..500).contains(&id)
}

fn is_key_field(id: i32) -> bool {
    matches!(id, REGION_KEY | FULL_KEY | FRAME_KEY)
}

unsafe extern "system" fn dialog_proc(dialog: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            DIALOG.set(dialog);
            SendMessageW(dialog, WM_SETICON, ICON_SMALL as usize, small_icon() as isize);
            fill_in(dialog);
            dark_title(dialog);
            show_tab(dialog, TAB.get());
            if let Some((x, y)) = PLACE.get() {
                SetWindowPos(dialog, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            }
            1
        }
        WM_COMMAND => {
            match wp as u16 as i32 {
                IDOK => {
                    apply(dialog);
                    EndDialog(dialog, 0);
                }
                IDCANCEL => {
                    EndDialog(dialog, 0);
                }
                APPLY => {
                    let before = config::get();
                    apply(dialog);
                    let now = config::get();
                    if now.english != before.english {
                        let mut r = std::mem::zeroed();
                        GetWindowRect(dialog, &mut r);
                        PLACE.set(Some((r.left, r.top)));
                        EndDialog(dialog, REOPEN);
                    } else if now.light != before.light {
                        dark_title(dialog);
                        RedrawWindow(dialog, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
                    }
                    sync(dialog);
                }
                SAVE_PICK => {
                    if let Some(dir) = pick_folder(dialog) {
                        show_save_dir(dialog, &dir);
                    }
                    sync(dialog);
                }
                HOMEPAGE => open_link(dialog, env!("CARGO_PKG_HOMEPAGE")),
                SOURCE => open_link(dialog, env!("CARGO_PKG_REPOSITORY")),
                tab @ FIRST_TAB..=LAST_TAB => show_tab(dialog, tab),
                _ => sync(dialog),
            }
            1
        }
        WM_HSCROLL => {
            sync(dialog);
            1
        }
        WM_NOTIFY if (*(lp as *const NMHDR)).code == NM_CUSTOMDRAW => {
            let result = draw_control(dialog, &*(lp as *const NMCUSTOMDRAW));
            SetWindowLongPtrW(dialog, 0, result as isize); // DWLP_MSGRESULT
            1
        }
        WM_CTLCOLORSTATIC => {
            let (dc, t) = (wp as HDC, theme());
            let dim = matches!(GetDlgCtrlID(lp as HWND), SAVE_DIR | KEY_HINT | QUALITY_TEXT);
            SetTextColor(dc, if dim { t.text_dim } else { t.text });
            SetBkColor(dc, t.surface);
            SetDCBrushColor(dc, t.surface);
            GetStockObject(DC_BRUSH) as isize
        }
        WM_ERASEBKGND => {
            let (dc, t) = (wp as HDC, theme());
            let mut r = std::mem::zeroed();
            GetClientRect(dialog, &mut r);
            fill(dc, from_win(r), t.background);
            // thẻ chứa các hàng cài đặt, đơn vị của mẫu hộp thoại
            let mut card = RECT { left: 10, top: 32, right: 270, bottom: 199 };
            MapDialogRect(dialog, &mut card);
            panel(dc, from_win(card), 18 * dpi(dialog) / 96, t.surface, t.outline);
            SetWindowLongPtrW(dialog, 0, 1);
            1
        }
        _ => 0,
    }
}

unsafe fn open_link(dialog: HWND, url: &str) {
    ShellExecuteW(dialog, null(), wide(url).as_ptr(), null(), null(), SW_SHOWNORMAL);
}

fn dpi(window: HWND) -> i32 {
    unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(window) as i32 }
}

unsafe fn dark_title(dialog: HWND) {
    let dark = (config::get().light == 0) as i32;
    DwmSetWindowAttribute(dialog, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), size_of::<i32>() as u32);
}

/// Đưa cấu hình đang dùng vào các ô.
unsafe fn fill_in(dialog: HWND) {
    let cfg = config::get();
    for (id, on) in [
        (NOTIFY, cfg.notify),
        (KEEP_REGION, cfg.keep_region),
        (CURSOR, cfg.cursor),
        (AUTOSTART, autostart() as i32),
        (FRAME, cfg.frame_on),
        (SAVE_DIRECT, cfg.save_direct),
        (REGION_ON, cfg.region_on),
        (FULL_ON, cfg.full_on),
        (FRAME_KEY_ON, cfg.frame_key_on),
    ] {
        CheckDlgButton(dialog, id, on as u32);
    }
    for (off, on, value) in [(VIETNAMESE, ENGLISH, cfg.english), (DARK_THEME, LIGHT_THEME, cfg.light), (PNG, JPEG, cfg.jpeg)] {
        CheckDlgButton(dialog, if value != 0 { on } else { off }, 1);
    }
    for (id, key) in [(REGION_KEY, cfg.region_key), (FULL_KEY, cfg.full_key), (FRAME_KEY, cfg.frame_key)] {
        let field = GetDlgItem(dialog, id);
        SetWindowSubclass(field, Some(key_field_proc), 1, 0);
        SetWindowLongPtrW(field, GWLP_USERDATA, key as isize);
        SetWindowTextW(field, wide(&key_name(key)).as_ptr());
    }
    let slider = GetDlgItem(dialog, QUALITY);
    SendMessageW(slider, TBM_SETRANGE, 1, 100 << 16);
    SendMessageW(slider, TBM_SETPOS, 1, cfg.quality as isize);
    show_save_dir(dialog, &cfg.save_base);
    SetDlgItemTextW(dialog, VERSION, wide(env!("CARGO_PKG_VERSION")).as_ptr());
    sync(dialog);
}

/// Cấu hình theo các ô đang hiện.
unsafe fn read(dialog: HWND) -> Config {
    let checked = |id| IsDlgButtonChecked(dialog, id) as i32;
    let key = |id| GetWindowLongPtrW(GetDlgItem(dialog, id), GWLP_USERDATA) as i32;
    let mut cfg = config::get();
    let dir = save_dir_text(dialog);
    // chưa đổi thì giữ nguyên, để mặc định vẫn đi theo thư mục Pictures
    if dir != output::save_dir(&cfg.save_base).to_string_lossy() {
        cfg.save_base = dir;
    }
    Config {
        notify: checked(NOTIFY),
        keep_region: checked(KEEP_REGION),
        cursor: checked(CURSOR),
        frame_on: checked(FRAME),
        save_direct: checked(SAVE_DIRECT),
        english: checked(ENGLISH),
        light: checked(LIGHT_THEME),
        region_on: checked(REGION_ON),
        full_on: checked(FULL_ON),
        frame_key_on: checked(FRAME_KEY_ON),
        region_key: key(REGION_KEY),
        full_key: key(FULL_KEY),
        frame_key: key(FRAME_KEY),
        jpeg: checked(JPEG),
        quality: SendMessageW(GetDlgItem(dialog, QUALITY), TBM_GETPOS, 0, 0) as i32,
        ..cfg
    }
}

/// Mờ ô phím của mục đang tắt, ghi số chất lượng, chỉ sáng nút Áp dụng khi có thay đổi.
unsafe fn sync(dialog: HWND) {
    for (check, key) in [(REGION_ON, REGION_KEY), (FULL_ON, FULL_KEY), (FRAME_KEY_ON, FRAME_KEY)] {
        EnableWindow(GetDlgItem(dialog, key), IsDlgButtonChecked(dialog, check) as i32);
    }
    let cfg = read(dialog);
    if GetDlgItemInt(dialog, QUALITY_TEXT, null_mut(), 0) != cfg.quality as u32 || cfg.quality == 0 {
        SetDlgItemInt(dialog, QUALITY_TEXT, cfg.quality as u32, 0);
    }
    let changed = cfg != config::get() || (IsDlgButtonChecked(dialog, AUTOSTART) != 0) != autostart();
    EnableWindow(GetDlgItem(dialog, APPLY), changed as i32);
}

unsafe fn show_tab(dialog: HWND, tab: i32) {
    TAB.set(tab);
    CheckRadioButton(dialog, FIRST_TAB, LAST_TAB, tab);
    let mut child = GetWindow(dialog, GW_CHILD);
    while !child.is_null() {
        let id = GetDlgCtrlID(child);
        if is_setting(id) {
            ShowWindow(child, if id / 100 == tab - FIRST_TAB + 1 { SW_SHOW } else { SW_HIDE });
        }
        child = GetWindow(child, GW_HWNDNEXT);
    }
}

unsafe fn apply(dialog: HWND) {
    let on = IsDlgButtonChecked(dialog, AUTOSTART) != 0;
    if on != autostart() && !set_autostart(on) {
        alert(tr(["Không đổi được mục tự mở cùng Windows.", "Could not change the start-with-Windows setting."]));
    }
    let cfg = read(dialog);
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

/// Vẽ nút, công tắc, ô phím và thanh trượt. Trả mã `CDRF_*`.
unsafe fn draw_control(dialog: HWND, nm: &NMCUSTOMDRAW) -> u32 {
    let (id, t) = (nm.hdr.idFrom as i32, theme());
    if id == QUALITY {
        return draw_slider(nm);
    }
    if nm.dwDrawStage != CDDS_PREPAINT {
        return 0;
    }
    let window = nm.hdr.hwndFrom;
    let area = from_win(nm.rc);
    let Some(buffer) = Bitmap::new(area.w(), area.h()) else { return 0 };
    let (dc, r) = (buffer.dc, Rect::new(0, 0, area.w(), area.h()));
    let px = |n: i32| n * dpi(dialog) / 96;
    let state = |flag| nm.uItemState & flag != 0;
    let on_card = is_setting(id);
    let behind = if on_card { t.surface } else { t.background };
    fill(dc, r, behind);

    let checked = SendMessageW(window, BM_GETCHECK, 0, 0) != 0;
    // chỉ hiện viền tiêu điểm khi người dùng đang đi bằng bàn phím
    let keyboard = SendMessageW(window, WM_QUERYUISTATE, 0, 0) as u32 & UISF_HIDEFOCUS == 0;
    let focus = state(CDIS_FOCUS) && (keyboard || is_key_field(id));
    let mut color = t.text;
    let (mut text_area, mut align) = (r.inflate(-px(4)), DT_CENTER);
    match GetWindowLongPtrW(window, GWL_STYLE) as i32 & BS_TYPEMASK {
        BS_AUTOCHECKBOX => {
            if focus {
                panel(dc, r, r.h() / 2, behind, t.primary);
            }
            let (w, h) = (px(34), px(18));
            let track = Rect::new(r.r - w - px(4), (r.h() - h) / 2, w, h);
            let (body, edge, knob) = if checked { (t.primary, t.primary, t.on_primary) } else { (t.background, t.text_dim, t.text_dim) };
            panel(dc, track, h / 2, body, edge);
            let size = h - px(8);
            let x = if checked { track.r - size - px(4) } else { track.l + px(4) };
            panel(dc, Rect::new(x, track.t + px(4), size, size), size / 2, knob, knob);
            text_area = Rect { l: if focus { px(8) } else { 0 }, r: track.l - px(6), ..r };
            align = DT_LEFT;
        }
        BS_AUTORADIOBUTTON => {
            let body = if checked { t.picked } else if state(CDIS_HOT) { t.outline } else { behind };
            panel(dc, r, r.h() / 2, body, if checked || focus { t.primary } else { t.outline });
            color = if checked { t.on_picked } else { t.text_dim };
        }
        _ if id == IDOK => {
            panel(dc, r, r.h() / 2, t.primary, if focus { t.text } else { t.primary });
            color = t.on_primary;
        }
        _ => {
            let body = if is_key_field(id) { t.background } else if state(CDIS_HOT) { t.outline } else { t.surface };
            panel(dc, r, r.h() / 2, body, if focus { t.primary } else { t.outline });
        }
    }
    if IsWindowEnabled(window) == 0 {
        // nút mờ: pha chữ một nửa với nền
        color = (color >> 1 & 0x7F7F7F) + (behind >> 1 & 0x7F7F7F);
    }
    let mut label = [0u16; 256];
    GetWindowTextW(window, label.as_mut_ptr(), label.len() as i32);
    let old = SelectObject(dc, SendMessageW(window, WM_GETFONT, 0, 0) as HGDIOBJ);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    DrawTextW(dc, label.as_ptr(), -1, &mut to_win(text_area), align | DT_VCENTER | DT_SINGLELINE | DT_HIDEPREFIX | DT_END_ELLIPSIS);
    SelectObject(dc, old);
    BitBlt(nm.hdc, area.l, area.t, area.w(), area.h(), dc, 0, 0, SRCCOPY);
    CDRF_SKIPDEFAULT
}

unsafe fn draw_slider(nm: &NMCUSTOMDRAW) -> u32 {
    let (r, t) = (from_win(nm.rc), theme());
    match (nm.dwDrawStage, nm.dwItemSpec as u32) {
        (CDDS_PREPAINT, _) => CDRF_NOTIFYITEMDRAW,
        (CDDS_ITEMPREPAINT, TBCD_CHANNEL) => {
            panel(nm.hdc, r, r.h() / 2, t.text_dim, t.text_dim);
            CDRF_SKIPDEFAULT
        }
        (CDDS_ITEMPREPAINT, TBCD_THUMB) => {
            panel(nm.hdc, r, r.w() / 2, t.primary, t.primary);
            CDRF_SKIPDEFAULT
        }
        _ => 0,
    }
}

/// Đặt phím cho ô rồi báo hộp thoại là có thay đổi.
unsafe fn set_key(field: HWND, key: i32) {
    SetWindowLongPtrW(field, GWLP_USERDATA, key as isize);
    SetWindowTextW(field, wide(&key_name(key)).as_ptr());
    SendMessageW(GetParent(field), WM_COMMAND, GetDlgCtrlID(field) as usize, field as isize);
}

/// Tên phím để hiện, ví dụ `Ctrl + Shift + F11`. Dạng của `key`: xem `Config`.
fn key_name(key: i32) -> String {
    let vk = key as u32 & 0xFF;
    if vk == 0 {
        return tr(["Chưa đặt", "Not set"]).into();
    }
    let mut parts: Vec<String> =
        [(2, "Ctrl"), (1, "Shift"), (4, "Alt")].iter().filter(|m| key >> 8 & m.0 != 0).map(|m| m.1.into()).collect();
    let mut buf = [0u16; 64];
    unsafe {
        let scan = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX);
        let extended = (scan & 0xFF00 != 0) as u32;
        GetKeyNameTextW(((scan & 0xFF) << 16 | extended << 24) as i32, buf.as_mut_ptr(), buf.len() as i32);
    }
    parts.push(if vk == VK_SNAPSHOT as u32 { "Print Screen".into() } else { from_wide(&buf) });
    parts.join(" + ")
}

/// Ô chọn phím: nút nhận mọi phím gõ vào.
unsafe extern "system" fn key_field_proc(field: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    let down = |vk: u16| (GetKeyState(vk as i32) < 0) as i32;
    let flags = down(VK_SHIFT) | down(VK_CONTROL) << 1 | down(VK_MENU) << 2;
    let vk = wp as u16;
    match msg {
        WM_GETDLGCODE => {
            // Tab, Enter, Esc không kèm Ctrl / Alt vẫn điều khiển hộp thoại
            let m = lp as *const MSG;
            if !m.is_null() && flags & 6 == 0 && matches!((*m).wParam as u16, VK_TAB | VK_RETURN | VK_ESCAPE) {
                return DefSubclassProc(field, msg, wp, lp);
            }
            DLGC_WANTALLKEYS as LRESULT
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            match vk {
                VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN => {}
                VK_BACK | VK_DELETE if flags == 0 => set_key(field, 0),
                _ => set_key(field, flags << 8 | vk as i32),
            }
            0
        }
        // Print Screen chỉ gửi tin lúc nhả phím
        WM_KEYUP | WM_SYSKEYUP if vk == VK_SNAPSHOT => {
            set_key(field, flags << 8 | vk as i32);
            0
        }
        WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR => 0,
        _ => DefSubclassProc(field, msg, wp, lp),
    }
}

/// Chưa chọn nơi lưu thì hiện thư mục mặc định.
unsafe fn show_save_dir(dialog: HWND, base: &str) {
    SetDlgItemTextW(dialog, SAVE_DIR, wide(&output::save_dir(base).to_string_lossy()).as_ptr());
}

unsafe fn save_dir_text(dialog: HWND) -> String {
    let mut buf = [0u16; 1024];
    GetDlgItemTextW(dialog, SAVE_DIR, buf.as_mut_ptr(), buf.len() as i32);
    from_wide(&buf)
}

unsafe fn pick_folder(dialog: HWND) -> Option<String> {
    let current = wide(&save_dir_text(dialog));
    let title = wide(tr(["Chọn nơi lưu ảnh", "Choose where to save images"]));
    let info = BROWSEINFOW {
        hwndOwner: dialog,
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
unsafe extern "system" fn start_at(picker: HWND, msg: u32, _: LPARAM, data: LPARAM) -> i32 {
    if msg == BFFM_INITIALIZED {
        SendMessageW(picker, BFFM_SETSELECTIONW, 1, data);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_are_readable() {
        assert_eq!(key_name(0x300 | 0x7A), "Ctrl + Shift + F11");
        assert_eq!(key_name(0x400 | VK_SNAPSHOT as i32), "Alt + Print Screen");
        assert_eq!(key_name(0), "Chưa đặt");
    }
}
