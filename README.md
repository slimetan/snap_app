# snap_app

> Cập nhật: 2026-12-25 (Phase 04)

App chụp màn hình cho Windows kiểu Lightshot, viết bằng Rust: nằm ở khay, bấm phím là chụp, không tải gì lên mạng.

## Dùng
- Chạy `target\release\snap.exe`. Chỉ có 1 bản chạy; mở exe lần nữa là chụp luôn.
- `` Ctrl+` ``: chụp vùng. `` Alt+` ``: lưu cả màn hình, không hỏi. Bấm icon ở khay cũng chụp vùng, chuột phải mở menu.
- Trong lúc chụp: kéo để chọn, kéo trong vùng để dời, kéo ô vuông để giãn. Lăn chuột đổi độ dày nét / cỡ chữ.
- Công cụ Chữ có thanh riêng: font, cỡ, đậm, gạch chân, nghiêng, gạch ngang. Đổi lúc đang gõ thì áp vào ô đang gõ; app nhớ kiểu chữ cho lần sau.
- **Khung nổi**: bật ở menu khay hoặc Tùy chọn. Khung nằm trên mọi cửa sổ, bên trong bấm xuyên qua được, không lọt vào ảnh chụp. Kéo thanh tiêu đề để dời, kéo viền để giãn; `` Ctrl+Shift+` `` hoặc nút máy ảnh để chụp và lưu vùng đó. Nút mũi tên có sẵn các cỡ 16:9 và 4:3, ngang và dọc; cỡ to hơn màn hình thì mờ. Vẫn chụp vùng bình thường khi khung đang hiện.
- **Nơi lưu**: chọn thư mục trong Tùy chọn (mặc định Pictures), mọi kiểu lưu đều ghi thẳng vào đó. Muốn nút Lưu / Ctrl+S hỏi chỗ lưu từng lần thì bỏ tick «Bấm Lưu thì lưu thẳng, không hỏi chỗ lưu». PNG hay JPEG cũng chọn trong Tùy chọn. Tên file theo lúc chụp: `Screenshot_20261224_231659_126.png`.

| Phím | Việc |
|---|---|
| Ctrl+C / Ctrl+S / Ctrl+P | Sao chép / lưu / in |
| Ctrl+Z | Hoàn tác |
| Ctrl+A | Chọn cả màn hình |
| Esc | Bỏ ô chữ đang gõ, hoặc đóng |

- Phím tắt bị app khác giữ thì app báo, và tự nhận lại trong 5 giây sau khi app kia nhả.
- Giao diện tiếng Việt hoặc tiếng Anh, đổi trong Tùy chọn. Nút Apply áp dụng ngay mà không đóng cửa sổ; riêng chữ trong cửa sổ Tùy chọn đổi ngôn ngữ ở lần mở sau.
- Đưa sang máy khác: chép riêng `snap.exe` là chạy, không cần cài gì (Windows 10 trở lên, 64 bit). Exe chưa ký số nên lần đầu Windows có thể báo «Windows protected your PC»: bấm More info → Run anyway.
- Cấu hình ở `snap.ini` cạnh exe, nên để exe trong thư mục ghi được (không phải `Program Files`). Muốn dời exe đi chỗ khác thì tắt rồi bật lại «Tự mở khi Windows khởi động».

## Giới hạn
- Ô chọn phím của Windows không nhận Print Screen. Có thể ghi `region_key=44` vào `snap.ini` rồi mở lại app (chưa thử).
- Khung nổi chỉ chụp ảnh, không quay phim. Vì được loại khỏi ảnh chụp nên app khác chia sẻ màn hình cũng không thấy khung (cần Windows 10 bản 2004 trở lên).
- Màn hình bật HDR: màu ảnh chụp có thể nhạt. Video có bản quyền (DRM) ra ô đen.

## Build
Cần Rust (msvc), Visual Studio C++ Build Tools và Windows SDK (`build.rs` tự tìm `rc.exe`).

```powershell
cargo build --release
cargo test
cargo test -- --ignored    # in thử ra .scratch\in.pdf
```
Bản có `debug_assertions` dùng tên cửa sổ riêng nên chạy song song được với bản đang dùng. App đang chạy thì build báo «Access is denied»: thoát app ở khay trước.

## Code
| File | Việc |
|---|---|
| `src/main.rs` | Khay, menu, phím tắt, vòng lặp tin nhắn |
| `src/overlay.rs` | Lớp phủ: chọn vùng, nút, gõ chữ |
| `src/frame.rs` | Khung nổi |
| `src/geom.rs` | Hình chữ nhật, vị trí thanh nút |
| `src/ui.rs` | Hàm vẽ GDI, màn hình và DPI dùng chung |
| `src/draw.rs` | Các hình vẽ (GDI+) và chữ (GDI) |
| `src/bitmap.rs` | Ảnh trong bộ nhớ, chụp màn hình |
| `src/output.rs` | Clipboard, file, máy in |
| `src/options.rs`, `res/pages.rc` | Hộp thoại Tùy chọn; `app.rc` nạp mẫu 2 lần cho 2 ngôn ngữ |
| `src/config.rs` | Đọc / ghi `snap.ini` |

Thư viện duy nhất là `windows-sys`. Vẽ và nén PNG / JPEG dùng GDI+ có sẵn của Windows; ảnh màn hình và GDI+ chỉ nằm trong RAM lúc đang chụp.
