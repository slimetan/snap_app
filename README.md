# snap_app

> Cập nhật: 2026-12-29 (Phase 09)

App chụp màn hình cho Windows kiểu Lightshot, viết bằng Rust: nằm ở khay, bấm phím là chụp, không tải gì lên mạng. Chỉ dùng mạng để xem và tải bản mới của app.

## Dùng
- Chạy `target\release\snap.exe`. Chỉ có 1 bản chạy; mở exe lần nữa là chụp luôn.
- `` Ctrl+` ``: chụp vùng. `` Alt+` ``: lưu cả màn hình, không hỏi. Bấm icon ở khay cũng chụp vùng, chuột phải mở menu.
- Trong lúc chụp: kéo để chọn, kéo trong vùng để dời, kéo ô vuông để giãn. Lăn chuột đổi độ dày nét / cỡ chữ.
- **Che ô vuông**: kéo khung quanh chỗ cần che (email, số điện thoại), lăn chuột đổi cỡ ô. Mật khẩu hay mã bí mật thì để ô thật to: ô nhỏ vẫn có thể bị đoán ngược ra chữ.
- Công cụ Chữ có thanh riêng: font, cỡ, đậm, gạch chân, nghiêng, gạch ngang. Đổi lúc đang gõ thì áp vào ô đang gõ; app nhớ kiểu chữ cho lần sau.
- **Khung nổi**: bật ở menu khay hoặc Tùy chọn. Khung nằm trên mọi cửa sổ, bên trong bấm xuyên qua được, không lọt vào ảnh chụp. Kéo thanh tiêu đề để dời, kéo viền để giãn; `` Ctrl+Shift+` `` hoặc nút máy ảnh để chụp và lưu vùng đó. Nút mũi tên có sẵn các cỡ 16:9 và 4:3, ngang và dọc; cỡ to hơn màn hình thì mờ. Vẫn chụp vùng bình thường khi khung đang hiện.
- **Nơi lưu**: chọn thư mục trong Tùy chọn (mặc định Pictures), mọi kiểu lưu đều ghi thẳng vào đó. Riêng một ảnh muốn để chỗ khác thì bấm nút cạnh nút Lưu, nơi lưu đã đặt không đổi. Muốn nút Lưu / Ctrl+S luôn hỏi chỗ lưu từng lần thì bỏ tick «Bấm Lưu thì lưu thẳng, không hỏi chỗ lưu». PNG hay JPEG cũng chọn trong Tùy chọn. Tên file theo lúc chụp: `Screenshot_20261224_231659_126.png`.

| Phím | Việc |
|---|---|
| Ctrl+C / Ctrl+S / Ctrl+P | Sao chép / lưu / in |
| Ctrl+Shift+S | Lưu, hỏi chỗ lưu cho riêng ảnh này |
| Ctrl+Z / Ctrl+Shift+Z | Hoàn tác / làm lại |
| Ctrl+A | Chọn cả màn hình |
| Esc | Bỏ ô chữ đang gõ, hoặc đóng |

- Phím tắt bị app khác giữ thì app báo, và tự nhận lại trong 5 giây sau khi app kia nhả.
- Giao diện tiếng Việt hoặc tiếng Anh, đổi trong Tùy chọn. Giao diện tối (mặc định) hoặc sáng cũng đổi ở đó. Nút Áp dụng áp ngay mà không đóng cửa sổ. Mọi lựa chọn được nhớ trong `snap.ini`. Tab Thông tin ghi phiên bản, trang tác giả và mã nguồn.
- Đưa sang máy khác: chép riêng `snap.exe` là chạy, không cần cài gì (Windows 10 trở lên, 64 bit). Exe chưa ký số nên lần đầu Windows có thể báo «Windows protected your PC»: bấm More info → Run anyway.
- **Cập nhật**: app xem GitHub 1 phút sau khi mở rồi mỗi ngày 1 lần, có bản mới thì báo ở khay. Chuột phải vào icon → «Cập nhật lên bản …»: app tải về, thay `snap.exe` rồi tự mở lại; đang chụp dở thì chờ chụp xong. Muốn xem ngay thì bấm «Kiểm tra bản mới».
- Cấu hình ở `snap.ini` cạnh exe, nên để exe trong thư mục ghi được (không phải `Program Files`). Muốn dời exe đi chỗ khác thì tắt rồi bật lại «Tự mở khi Windows khởi động».

## Giới hạn
- Khung nổi chỉ chụp ảnh, không quay phim. Vì được loại khỏi ảnh chụp nên app khác chia sẻ màn hình cũng không thấy khung (cần Windows 10 bản 2004 trở lên).
- Màn hình bật HDR: màu ảnh chụp có thể nhạt. Video có bản quyền (DRM) ra ô đen.

## Build
Cần Rust (msvc), Visual Studio C++ Build Tools và Windows SDK (`build.rs` tự tìm `rc.exe`).

```powershell
cargo build --release
cargo test
cargo test -- --ignored    # in thử ra .scratch\in.pdf, tải thử bản trên GitHub
```
Bản có `debug_assertions` dùng tên cửa sổ riêng nên chạy song song được với bản đang dùng. App đang chạy thì build báo «Access is denied»: thoát app ở khay trước.

Phát hành: tag là `v` + `version` trong `Cargo.toml` (bỏ `.0` cuối được), file đính kèm phải tên `snap.exe`; sai tên thì bản cũ không tự cập nhật được.

## Code
| File | Việc |
|---|---|
| `src/main.rs` | Khay, menu, phím tắt, vòng lặp tin nhắn |
| `src/overlay.rs` | Lớp phủ: chọn vùng, nút, gõ chữ |
| `src/frame.rs` | Khung nổi |
| `src/geom.rs` | Hình chữ nhật, vị trí thanh nút |
| `src/ui.rs` | Bảng màu tối / sáng, hàm vẽ GDI, màn hình và DPI dùng chung |
| `src/draw.rs` | Các hình vẽ (GDI+) và chữ (GDI) |
| `src/bitmap.rs` | Ảnh trong bộ nhớ, chụp màn hình |
| `src/output.rs` | Clipboard, file, máy in |
| `src/options.rs`, `res/pages.rc` | Hộp thoại Tùy chọn, tự vẽ trên nút chuẩn của Windows; `app.rc` nạp mẫu 2 lần cho 2 ngôn ngữ |
| `src/update.rs` | Xem, tải bản mới từ GitHub Releases, thay exe |
| `src/config.rs` | Đọc / ghi `snap.ini` |

Thư viện duy nhất là `windows-sys`. Vẽ và nén PNG / JPEG dùng GDI+ có sẵn của Windows; ảnh màn hình và GDI+ chỉ nằm trong RAM lúc đang chụp.
