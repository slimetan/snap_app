//! Cấu hình lưu ở `snap.ini` cạnh file exe.

use std::cell::Cell;
use windows_sys::Win32::System::WindowsProgramming::{GetPrivateProfileIntW, WritePrivateProfileStringW};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::w;

use crate::wide;

/// Mọi giá trị là số nguyên; cờ bật / tắt là 1 / 0.
/// Phím tắt theo dạng của ô HOTKEY: byte thấp = mã phím, byte cao = Shift 1, Ctrl 2, Alt 4.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Config {
    pub notify: i32,
    pub keep_region: i32,
    pub cursor: i32,
    pub region_on: i32,
    pub region_key: i32,
    pub full_on: i32,
    pub full_key: i32,
    pub jpeg: i32,
    pub quality: i32,
}

const DEFAULT: Config = Config {
    notify: 0,
    keep_region: 0,
    cursor: 0,
    region_on: 1,
    region_key: 0x200 | VK_OEM_3 as i32,
    full_on: 1,
    full_key: 0x400 | VK_OEM_3 as i32,
    jpeg: 0,
    quality: 100,
};

thread_local!(static CURRENT: Cell<Config> = const { Cell::new(DEFAULT) });

pub fn get() -> Config {
    CURRENT.get()
}

impl Config {
    fn fields(&mut self) -> [(&'static str, &mut i32); 9] {
        [
            ("notify", &mut self.notify),
            ("keep_region", &mut self.keep_region),
            ("cursor", &mut self.cursor),
            ("region_on", &mut self.region_on),
            ("region_key", &mut self.region_key),
            ("full_on", &mut self.full_on),
            ("full_key", &mut self.full_key),
            ("jpeg", &mut self.jpeg),
            ("quality", &mut self.quality),
        ]
    }
}

fn ini_path() -> Vec<u16> {
    let exe = std::env::current_exe().unwrap_or_default();
    wide(&exe.with_file_name("snap.ini").to_string_lossy())
}

pub fn load() {
    let (mut cfg, path) = (DEFAULT, ini_path());
    for (name, value) in cfg.fields() {
        *value = unsafe { GetPrivateProfileIntW(w!("snap"), wide(name).as_ptr(), *value, path.as_ptr()) };
    }
    cfg.quality = cfg.quality.clamp(0, 100);
    CURRENT.set(cfg);
}

/// Trả false nếu không ghi được file (cấu hình vẫn dùng cho lần chạy này).
pub fn save(mut cfg: Config) -> bool {
    CURRENT.set(cfg);
    let path = ini_path();
    cfg.fields().into_iter().all(|(name, value)| unsafe {
        WritePrivateProfileStringW(w!("snap"), wide(name).as_ptr(), wide(&value.to_string()).as_ptr(), path.as_ptr()) != 0
    })
}

/// Đổi mã của ô HOTKEY sang (modifier, mã phím) cho `RegisterHotKey`: hai bên đảo chỗ Shift và Alt.
pub fn hotkey_parts(key: i32) -> (u32, u32) {
    let flags = (key >> 8) as u32;
    let mut mods = MOD_NOREPEAT;
    for (from, to) in [(1, MOD_SHIFT), (2, MOD_CONTROL), (4, MOD_ALT)] {
        if flags & from != 0 {
            mods |= to;
        }
    }
    (mods, (key & 0xff) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_flags_are_translated() {
        assert_eq!(hotkey_parts(DEFAULT.region_key), (MOD_NOREPEAT | MOD_CONTROL, VK_OEM_3 as u32));
        assert_eq!(hotkey_parts(DEFAULT.full_key), (MOD_NOREPEAT | MOD_ALT, VK_OEM_3 as u32));
        assert_eq!(hotkey_parts(0x100 | 0x70), (MOD_NOREPEAT | MOD_SHIFT, 0x70));
    }
}
