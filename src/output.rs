//! Đưa ảnh ra ngoài: clipboard, file, máy in.

use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::Storage::Xps::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Ole::CF_DIB;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::{CSIDL_MYPICTURES, SHGetFolderPathW};
use windows_sys::core::GUID;
use windows_sys::w;

use crate::bitmap::Bitmap;
use crate::{config, from_wide, wide};

/// PixelFormat32bppRGB của GDI+ (macro trong header nên windows-sys không có).
const RGB32: i32 = 0x22009;
const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
const JPEG: GUID = GUID::from_u128(0x557cf401_1a04_11d3_9a73_0000f81ef32e);

fn header(img: &Bitmap, height: i32) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: img.w,
        biHeight: height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..unsafe { std::mem::zeroed() }
    }
}

pub fn copy(owner: HWND, img: &mut Bitmap) -> bool {
    unsafe {
        // app khác (trình quản lý clipboard, Office) có thể đang giữ clipboard trong chốc lát
        if !(0..20).any(|i| {
            if i > 0 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            OpenClipboard(owner) != 0
        }) {
            return false;
        }
        let ok = put_dib(img);
        CloseClipboard();
        ok
    }
}

unsafe fn put_dib(img: &mut Bitmap) -> bool {
    let head = size_of::<BITMAPINFOHEADER>();
    let mem = GlobalAlloc(GMEM_MOVEABLE, head + (img.w * img.h) as usize * 4);
    if mem.is_null() {
        return false;
    }
    let at = GlobalLock(mem) as *mut u8;
    at.cast::<BITMAPINFOHEADER>().write_unaligned(header(img, img.h));
    // nhiều app chỉ đọc đúng DIB có dòng dưới cùng nằm trước
    let (mut to, w) = (at.add(head).cast::<u32>(), img.w as usize);
    for row in img.pixels().chunks_exact(w).rev() {
        to.copy_from_nonoverlapping(row.as_ptr(), w);
        to = to.add(w);
    }
    GlobalUnlock(mem);
    EmptyClipboard();
    if SetClipboardData(CF_DIB as u32, mem).is_null() {
        GlobalFree(mem);
        return false;
    }
    true
}

/// Lưu JPEG nếu đuôi là .jpg / .jpeg, còn lại lưu PNG. Cần GDI+ đang chạy.
pub fn encode(path: &Path, img: &mut Bitmap, quality: i32) -> bool {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut quality = quality.clamp(0, 100) as u32;
    let params = EncoderParameters {
        Count: 1,
        Parameter: [EncoderParameter {
            Guid: EncoderQuality,
            NumberOfValues: 1,
            Type: EncoderParameterValueTypeLong as u32,
            Value: (&raw mut quality).cast(),
        }],
    };
    let (codec, params) = if ext == "jpg" || ext == "jpeg" { (&JPEG, &raw const params) } else { (&PNG, null()) };
    let (w, h) = (img.w, img.h);
    unsafe {
        let mut bmp: *mut GpBitmap = null_mut();
        if GdipCreateBitmapFromScan0(w, h, w * 4, RGB32, img.pixels().as_ptr().cast(), &mut bmp) != Ok {
            return false;
        }
        let ok = GdipSaveImageToFile(bmp.cast(), wide(&path.to_string_lossy()).as_ptr(), codec, params) == Ok;
        GdipDisposeImage(bmp.cast());
        ok
    }
}

/// Tên file (chưa có đuôi) theo thời điểm gọi, tới phần nghìn giây để không trùng. Gọi ngay lúc chụp.
pub fn time_name() -> String {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!(
        "Screenshot_{:04}{:02}{:02}_{:02}{:02}{:02}_{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

/// Nơi lưu ảnh: `Snap App` trong thư mục đã chọn, chưa chọn thì trong Pictures.
pub fn save_dir(base: &str) -> PathBuf {
    let mut buf = [0u16; MAX_PATH as usize];
    if base.is_empty() {
        unsafe { SHGetFolderPathW(null_mut(), CSIDL_MYPICTURES as i32, null_mut(), 0, buf.as_mut_ptr()) };
    }
    config::snap_folder(Path::new(&if base.is_empty() { from_wide(&buf) } else { base.into() }))
}

/// Lưu thẳng vào nơi lưu, trả đường dẫn đã lưu.
pub fn save_quick(img: &mut Bitmap, name: &str) -> Option<PathBuf> {
    let cfg = config::get();
    let dir = save_dir(&cfg.save_base);
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{name}.{}", if cfg.jpeg != 0 { "jpg" } else { "png" }));
    encode(&path, img, cfg.quality).then_some(path)
}

/// Hỏi chỗ lưu, mở sẵn ở nơi lưu. `None` khi người dùng bấm Cancel.
pub fn ask_path(owner: HWND, name: &str) -> Option<PathBuf> {
    let cfg = config::get();
    let dir = save_dir(&cfg.save_base);
    let mut buf = [0u16; 1024];
    // ổ đã rút thì chỉ gợi ý tên, hộp thoại tự mở ở chỗ dùng lần trước
    let start = if std::fs::create_dir_all(&dir).is_ok() { dir.join(name) } else { name.into() };
    // không kèm đuôi: hộp thoại tự gắn theo loại file đang chọn
    let start = wide(&start.to_string_lossy());
    buf.get_mut(..start.len())?.copy_from_slice(&start);
    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: w!("PNG\0*.png\0JPEG\0*.jpg;*.jpeg\0"),
        nFilterIndex: if cfg.jpeg != 0 { 2 } else { 1 },
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: w!("png"),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY,
        ..Default::default()
    };
    (unsafe { GetSaveFileNameW(&mut ofn) } != 0).then(|| PathBuf::from(from_wide(&buf)))
}

/// Hỏi máy in rồi in. `None` khi người dùng bấm Cancel.
pub fn print(owner: HWND, img: &mut Bitmap) -> Option<bool> {
    unsafe {
        let mut dlg = PRINTDLGW {
            lStructSize: size_of::<PRINTDLGW>() as u32,
            hwndOwner: owner,
            Flags: PD_RETURNDC | PD_NOPAGENUMS | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE,
            nCopies: 1,
            ..Default::default()
        };
        if PrintDlgW(&mut dlg) == 0 {
            return None;
        }
        let ok = print_to(dlg.hDC, img, null());
        DeleteDC(dlg.hDC);
        GlobalFree(dlg.hDevMode);
        GlobalFree(dlg.hDevNames);
        Some(ok)
    }
}

/// In 1 trang ở cỡ thật (96 điểm ảnh / inch), to quá trang thì thu cho vừa.
unsafe fn print_to(dc: HDC, img: &mut Bitmap, file: *const u16) -> bool {
    let cap = |i: u32| GetDeviceCaps(dc, i as i32) as f64;
    let (w, h) = (img.w as f64, img.h as f64);
    let scale = (cap(LOGPIXELSX) / 96.).min(cap(HORZRES) / w).min(cap(VERTRES) / h);
    let doc = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: w!("Screenshot"),
        lpszOutput: file,
        ..std::mem::zeroed()
    };
    if StartDocW(dc, &doc) <= 0 {
        return false;
    }
    let info = BITMAPINFO { bmiHeader: header(img, -img.h), ..std::mem::zeroed() };
    let (iw, ih) = (img.w, img.h);
    StartPage(dc);
    SetStretchBltMode(dc, HALFTONE);
    let (dw, dh) = ((w * scale) as i32, (h * scale) as i32);
    let bits = img.pixels().as_ptr().cast();
    let rows = StretchDIBits(dc, 0, 0, dw, dh, 0, 0, iw, ih, bits, &info, DIB_RGB_COLORS, SRCCOPY);
    EndPage(dc);
    EndDoc(dc) > 0 && rows != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(".scratch");
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn sample() -> Bitmap {
        let mut img = Bitmap::new(300, 200).unwrap();
        img.pixels().iter_mut().enumerate().for_each(|(i, p)| *p = if i % 300 < 150 { 0xFF0000 } else { i as u32 });
        img
    }

    #[test]
    fn extension_picks_the_format_and_unicode_paths_work() {
        let _gdip = crate::draw::Gdiplus::start();
        for (name, magic) in [("ảnh.png", &b"\x89PNG"[..]), ("ảnh.JPG", &b"\xFF\xD8\xFF"[..])] {
            let path = out(name);
            assert!(encode(&path, &mut sample(), 90));
            assert!(std::fs::read(&path).unwrap().starts_with(magic));
            std::fs::remove_file(path).unwrap();
        }
        assert!(!encode(Path::new("Z:\\khong\\co.png"), &mut sample(), 90));
    }

    /// `cargo test -- --ignored`: in ra PDF bằng máy in ảo của Windows.
    #[test]
    #[ignore]
    fn prints_to_pdf() {
        let path = out("in.pdf");
        let _ = std::fs::remove_file(&path);
        unsafe {
            let dc = CreateDCW(w!("WINSPOOL"), w!("Microsoft Print to PDF"), null(), null());
            assert!(!dc.is_null());
            assert!(print_to(dc, &mut sample(), wide(&path.to_string_lossy()).as_ptr()));
            DeleteDC(dc);
        }
    }
}
