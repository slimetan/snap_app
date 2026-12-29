//! Cập nhật từ GitHub Releases: xem bản mới nhất, tải về, thay file exe.

use std::ffi::c_void;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::Win32::Networking::WinInet::*;
use windows_sys::w;

use crate::{from_wide, wide};

const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");

/// Bản mới hơn đã thấy trên GitHub, dạng `1.4`.
static FOUND: Mutex<Option<String>> = Mutex::new(None);

pub fn found() -> Option<String> {
    FOUND.lock().unwrap().clone()
}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { InternetCloseHandle(self.0) };
    }
}

/// Trang web đã mở xong, sau mọi lần chuyển hướng.
struct Page {
    request: Handle,
    _net: Handle,
}

impl Page {
    fn open(url: &str) -> Option<Self> {
        unsafe {
            let net = Handle(InternetOpenW(w!("snap_app"), INTERNET_OPEN_TYPE_PRECONFIG, null(), null(), 0));
            let flags = INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI;
            let request = Handle(InternetOpenUrlW(net.0, wide(url).as_ptr(), null(), 0, flags, 0));
            let page = Self { request, _net: net };
            (page.number(HTTP_QUERY_STATUS_CODE)? == 200).then_some(page)
        }
    }

    fn number(&self, what: u32) -> Option<u32> {
        let (mut value, mut size) = (0u32, 4u32);
        let ok = unsafe {
            HttpQueryInfoW(self.request.0, what | HTTP_QUERY_FLAG_NUMBER, (&raw mut value).cast(), &mut size, null_mut())
        };
        (ok != 0).then_some(value)
    }

    fn url(&self) -> Option<String> {
        let mut buf = [0u16; 1024];
        let mut size = size_of_val(&buf) as u32;
        let ok = unsafe { InternetQueryOptionW(self.request.0, INTERNET_OPTION_URL, buf.as_mut_ptr().cast(), &mut size) };
        (ok != 0).then(|| from_wide(&buf))
    }

    /// None nếu đứt giữa chừng.
    fn body(&self) -> Option<Vec<u8>> {
        let (mut all, mut buf) = (Vec::new(), vec![0u8; 1 << 16]);
        loop {
            let mut read = 0;
            if unsafe { InternetReadFile(self.request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read) } == 0 {
                return None;
            }
            if read == 0 {
                return (self.number(HTTP_QUERY_CONTENT_LENGTH)? as usize == all.len()).then_some(all);
            }
            all.extend_from_slice(&buf[..read as usize]);
        }
    }
}

fn parts(version: &str) -> Option<Vec<u32>> {
    version.trim_end_matches(".0").split('.').map(|n| n.parse().ok()).collect()
}

/// Bản trong địa chỉ `.../tag/vX.Y` nếu mới hơn `current`; None nếu không đọc được địa chỉ.
fn newer(url: &str, current: &str) -> Option<Option<String>> {
    let version = url.rsplit_once("/tag/v")?.1;
    Some((parts(version)? > parts(current)?).then(|| version.to_string()))
}

/// Xem GitHub có bản mới không, ghi vào `found()`. Trả false nếu không xem được.
pub fn check() -> bool {
    // /latest chuyển hướng sang /tag/vX.Y; không dùng API vì API giới hạn số lượt theo IP
    let result = Page::open(&format!("{RELEASES}/latest")).and_then(|p| newer(&p.url()?, env!("CARGO_PKG_VERSION")));
    let ok = result.is_some();
    if let Some(version) = result {
        *FOUND.lock().unwrap() = version;
    }
    ok
}

/// Tải bản đã thấy rồi thay vào exe đang chạy. Trả false nếu lỗi, exe cũ còn nguyên.
pub fn install() -> bool {
    let (Some(version), Ok(exe)) = (found(), std::env::current_exe()) else { return false };
    let data = Page::open(&format!("{RELEASES}/download/v{version}/snap.exe")).and_then(|p| p.body());
    data.is_some_and(|data| replace(&exe, &data).is_ok())
}

/// Windows không cho ghi đè exe đang chạy nhưng cho đổi tên.
fn replace(exe: &Path, data: &[u8]) -> std::io::Result<()> {
    let (new, old) = (exe.with_extension("new"), exe.with_extension("old"));
    let result = std::fs::write(&new, data).and_then(|_| std::fs::rename(exe, &old)).and_then(|_| {
        std::fs::rename(&new, exe).inspect_err(|_| {
            let _ = std::fs::rename(&old, exe);
        })
    });
    if result.is_err() {
        let _ = std::fs::remove_file(new);
    }
    result
}

/// Xoá exe cũ của lần cập nhật trước.
pub fn clean() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old"));
    }
}

/// Mở exe vừa thay; gọi sau khi cửa sổ chính đã đóng, không thì bản mới tưởng app đang chạy.
pub fn restart() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_version_is_offered() {
        let see = |tag: &str| newer(&format!("{RELEASES}/tag/{tag}"), "1.4.0");
        assert_eq!(see("v1.3"), Some(None));
        assert_eq!(see("v1.4"), Some(None));
        assert_eq!(see("v1.4.0"), Some(None));
        assert_eq!(see("v1.4.1"), Some(Some("1.4.1".into())));
        assert_eq!(see("v1.10"), Some(Some("1.10".into())));
        assert_eq!(see("v2.0"), Some(Some("2.0".into())));
        assert_eq!(see("beta"), None);
        assert_eq!(newer(RELEASES, "1.4.0"), None);
    }

    #[test]
    fn exe_is_replaced_or_kept() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(".scratch/update");
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("snap.exe");
        std::fs::write(&exe, "cu").unwrap();
        replace(&exe, b"moi").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"moi");
        assert_eq!(std::fs::read(dir.join("snap.old")).unwrap(), b"cu");
        std::fs::remove_file(dir.join("snap.old")).unwrap();
        std::fs::create_dir_all(dir.join("snap.old/x")).unwrap(); // chỗ cất exe cũ bị chiếm
        assert!(replace(&exe, b"hong").is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"moi");
        assert!(!dir.join("snap.new").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "cần mạng"]
    fn reads_the_real_release() {
        let page = Page::open(&format!("{RELEASES}/latest")).unwrap();
        let version = newer(&page.url().unwrap(), "0.1.0").unwrap().unwrap();
        let exe = Page::open(&format!("{RELEASES}/download/v{version}/snap.exe")).unwrap().body().unwrap();
        assert!(exe.starts_with(b"MZ"));
        assert!(Page::open(&format!("{RELEASES}/download/v0.0/snap.exe")).is_none());
    }
}
