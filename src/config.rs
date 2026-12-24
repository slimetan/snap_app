//! Cấu hình lưu ở `snap.ini` cạnh file exe.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::WindowsProgramming::{GetPrivateProfileStringW, WritePrivateProfileStringW};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::w;

use crate::draw::Font;
use crate::geom::Rect;
use crate::{from_wide, wide};

const FOLDER: &str = "Snap App";

/// Số nguyên: cờ bật / tắt là 1 / 0.
/// Phím tắt theo dạng của ô HOTKEY: byte thấp = mã phím, byte cao = Shift 1, Ctrl 2, Alt 4.
#[derive(Clone, PartialEq, Debug)]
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
    /// Khung nổi: có hiện không, phím chụp, vùng bên trong theo toạ độ màn hình.
    pub frame_on: i32,
    pub frame_key_on: i32,
    pub frame_key: i32,
    pub frame: Rect,
    /// Thư mục người dùng chọn, rỗng = Pictures. Ảnh nằm trong thư mục con `Snap App` của nó.
    pub save_base: String,
    pub font: Font,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            notify: 0,
            keep_region: 0,
            cursor: 0,
            region_on: 1,
            region_key: 0x200 | VK_OEM_3 as i32,
            full_on: 1,
            full_key: 0x400 | VK_OEM_3 as i32,
            jpeg: 0,
            quality: 100,
            frame_on: 0,
            frame_key_on: 1,
            frame_key: 0x300 | VK_OEM_3 as i32,
            frame: Rect::new(200, 200, 1280, 720),
            save_base: String::new(),
            font: Font { face: "Segoe UI".into(), pt: 14, style: 0 },
        }
    }
}

thread_local!(static CURRENT: RefCell<Config> = RefCell::default());

pub fn get() -> Config {
    CURRENT.with_borrow(Config::clone)
}

/// Một khoá trong file: đọc và ghi đều qua chuỗi.
trait Field {
    fn read(&mut self, s: String);
    fn write(&self) -> String;
}

impl Field for i32 {
    fn read(&mut self, s: String) {
        *self = s.trim().parse().unwrap_or(*self);
    }
    fn write(&self) -> String {
        self.to_string()
    }
}

impl Field for String {
    fn read(&mut self, s: String) {
        *self = s;
    }
    fn write(&self) -> String {
        self.clone()
    }
}

impl Config {
    fn fields(&mut self) -> [(&'static str, &mut dyn Field); 20] {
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
            ("frame_on", &mut self.frame_on),
            ("frame_key_on", &mut self.frame_key_on),
            ("frame_key", &mut self.frame_key),
            ("frame_left", &mut self.frame.l),
            ("frame_top", &mut self.frame.t),
            ("frame_right", &mut self.frame.r),
            ("frame_bottom", &mut self.frame.b),
            ("save_base", &mut self.save_base),
            ("font_face", &mut self.font.face),
            ("font_pt", &mut self.font.pt),
            ("font_style", &mut self.font.style),
        ]
    }

    fn read_from(path: &Path) -> Self {
        let (mut cfg, path) = (Self::default(), wide(&path.to_string_lossy()));
        for (name, field) in cfg.fields() {
            let mut buf = [0u16; 1024];
            let default = wide(&field.write());
            unsafe {
                GetPrivateProfileStringW(w!("snap"), wide(name).as_ptr(), default.as_ptr(), buf.as_mut_ptr(), buf.len() as u32, path.as_ptr())
            };
            field.read(from_wide(&buf));
        }
        cfg.quality = cfg.quality.clamp(0, 100);
        cfg.font.pt = cfg.font.pt.clamp(Font::MIN_PT, Font::MAX_PT);
        cfg
    }

    fn write_to(&mut self, path: &Path) -> bool {
        // Windows chỉ ghi được chữ có dấu khi file đã là UTF-16 có BOM
        let old = std::fs::read(path).unwrap_or_default();
        if !old.starts_with(&[0xFF, 0xFE]) {
            let text = format!("\u{FEFF}{}", String::from_utf8_lossy(&old));
            let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            if std::fs::write(path, bytes).is_err() {
                return false;
            }
        }
        let path = wide(&path.to_string_lossy());
        self.fields().into_iter().all(|(name, field)| unsafe {
            WritePrivateProfileStringW(w!("snap"), wide(name).as_ptr(), wide(&field.write()).as_ptr(), path.as_ptr()) != 0
        })
    }
}

fn ini_path() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("snap.ini")
}

pub fn load() {
    CURRENT.set(Config::read_from(&ini_path()));
}

/// Trả false nếu không ghi được file (cấu hình vẫn dùng cho lần chạy này).
pub fn save(mut cfg: Config) -> bool {
    CURRENT.set(cfg.clone());
    cfg.write_to(&ini_path())
}

/// Đổi vài mục rồi lưu, chỉ ghi file khi có khác.
pub fn update(change: impl FnOnce(&mut Config)) {
    let old = get();
    let mut new = old.clone();
    change(&mut new);
    if new != old {
        save(new);
    }
}

/// Thư mục `Snap App` trong thư mục đã chọn; chọn đúng một thư mục tên đó thì không lồng thêm.
pub fn snap_folder(base: &Path) -> PathBuf {
    if base.file_name().is_some_and(|n| n.eq_ignore_ascii_case(FOLDER)) { base.into() } else { base.join(FOLDER) }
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
        let cfg = Config::default();
        assert_eq!(hotkey_parts(cfg.region_key), (MOD_NOREPEAT | MOD_CONTROL, VK_OEM_3 as u32));
        assert_eq!(hotkey_parts(cfg.full_key), (MOD_NOREPEAT | MOD_ALT, VK_OEM_3 as u32));
        assert_eq!(hotkey_parts(cfg.frame_key), (MOD_NOREPEAT | MOD_SHIFT | MOD_CONTROL, VK_OEM_3 as u32));
    }

    #[test]
    fn folder_is_not_nested_twice() {
        assert_eq!(snap_folder(Path::new("D:\\Ảnh")), Path::new("D:\\Ảnh\\Snap App"));
        assert_eq!(snap_folder(Path::new("D:\\snap app")), Path::new("D:\\snap app"));
        assert_eq!(snap_folder(Path::new("D:\\")), Path::new("D:\\Snap App"));
    }

    #[test]
    fn file_keeps_unicode_negatives_and_values_of_the_old_format() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".scratch/test.ini");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "[snap]\r\nnotify=1\r\nquality=80\r\n").unwrap();
        let mut cfg = Config::read_from(&path);
        assert_eq!((cfg.notify, cfg.quality, cfg.region_on), (1, 80, 1));
        cfg.save_base = "D:\\Ảnh chụp\\日本".into();
        cfg.frame.l = -1366;
        assert!(cfg.write_to(&path));
        assert_eq!(Config::read_from(&path), cfg);
        std::fs::remove_file(path).unwrap();
    }
}
