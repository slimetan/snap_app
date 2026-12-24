# snap_app

> Cập nhật: 2026-12-24 (Phase 01)

App chụp màn hình cho Windows kiểu Lightshot, viết bằng Rust: nằm ở khay, bấm phím là chụp, không tải gì lên mạng.

## Dùng
- Chạy `target\release\snap.exe`. Chỉ có 1 bản chạy; mở exe lần nữa là chụp luôn.
- `` Ctrl+` ``: chụp vùng. `` Alt+` ``: lưu cả màn hình vào `Pictures\Screenshots`. Bấm icon ở khay cũng chụp vùng, chuột phải mở menu.
- Trong lúc chụp: kéo để chọn, kéo trong vùng để dời, kéo ô vuông để giãn. Lăn chuột đổi độ dày nét / cỡ chữ.

| Phím | Việc |
|---|---|
| Ctrl+C / Ctrl+S / Ctrl+P | Sao chép / lưu / in |
| Ctrl+Z | Hoàn tác |
| Ctrl+A | Chọn cả màn hình |
| Esc | Bỏ ô chữ đang gõ, hoặc đóng |

- Phím tắt bị app khác giữ thì app báo, và tự nhận lại trong 5 giây sau khi app kia nhả.
- Cấu hình ở `snap.ini` cạnh exe. Muốn dời exe đi chỗ khác thì tắt rồi bật lại «Chạy cùng Windows».

## Giới hạn
- Ô chọn phím của Windows không nhận Print Screen. Có thể ghi `region_key=44` vào `snap.ini` rồi mở lại app (chưa thử).
- Màn hình bật HDR: màu ảnh chụp có thể nhạt. Video có bản quyền (DRM) ra ô đen.

## Build
Cần Rust (msvc), Visual Studio C++ Build Tools và Windows SDK (`build.rs` tự tìm `rc.exe`).

```powershell
cargo build --release
cargo test
cargo test -- --ignored    # in thử ra .scratch\in.pdf
```
App đang chạy thì build báo «Access is denied»: thoát app ở khay trước.

## Code
| File | Việc |
|---|---|
| `src/main.rs` | Khay, menu, phím tắt, vòng lặp tin nhắn |
| `src/overlay.rs` | Lớp phủ: chọn vùng, nút, gõ chữ |
| `src/geom.rs` | Hình chữ nhật, vị trí thanh nút |
| `src/draw.rs` | Các hình vẽ (GDI+) |
| `src/bitmap.rs` | Ảnh trong bộ nhớ, chụp màn hình |
| `src/output.rs` | Clipboard, file, máy in |
| `src/options.rs`, `res/app.rc` | Hộp thoại Tùy chọn |
| `src/config.rs` | Đọc / ghi `snap.ini` |

Thư viện duy nhất là `windows-sys`. Vẽ và nén PNG / JPEG dùng GDI+ có sẵn của Windows; ảnh màn hình và GDI+ chỉ nằm trong RAM lúc đang chụp.
