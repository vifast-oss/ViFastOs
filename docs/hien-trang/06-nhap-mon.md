# 06. Nhập môn ViFastOs (đọc nhanh 5 phút)

> Bản gọn duy nhất thay thế các tài liệu nhập môn dài trước đây (bản gốc ở tag `docs-archive-2026-12`).

## 1. Microkernel là gì?

Hãy hình dung máy tính là một **toà nhà**:
- **Kernel (lõi)** là lễ tân + bảo vệ: chỉ quản lý CPU, bảng trang bộ nhớ và quyền truy cập.
- **Dịch vụ & driver** (mạng, đĩa, hệ thống tệp, màn hình, UI Gateway) là các công ty thuê văn phòng chạy ở **User Space** như tiến trình bình thường. Một driver gặp lỗi không kéo sập toàn bộ hệ thống.
- **Capability** là chiếc **vé có quyền cụ thể**: không có vé thì tiến trình không thể chạm tới đối tượng hay vùng nhớ đó.
- **Syscall** là mẫu đơn gửi xuống lõi. ViFastOs v2 chỉ có **16 syscall** (bảng chuẩn ở [`../abi.md`](../abi.md)).

## 2. Tám khái niệm lõi của v2

| Khái niệm | Nghĩa ngắn |
|---|---|
| **Untyped** | Vùng nhớ thô chưa cắt thành đối tượng |
| **Retype** | Cắt Untyped thành `TCB`, `CNode`, `Endpoint`, `Frame`, `PageTable`… |
| **CNode** | Bảng chứa các capability của một tiến trình |
| **TCB** | Hồ sơ một luồng (thanh ghi, trạng thái, VSpace, fault endpoint) |
| **Endpoint** | Điểm hẹn gửi/nhận thông điệp IPC đồng bộ |
| **Reply** | Vé trả lời một lần gắn với lời gọi `Call` |
| **Notification** | Cờ tín hiệu bất đồng bộ (dùng cho ngắt IRQ, sự kiện) |
| **SchedContext (MCS)** | Thẻ ngân sách CPU; có thể tạm tặng cho server khi gọi `Call` |

## 3. Điểm mới: Headless UI Gateway

Thay vì vẽ giao diện cố định trong kernel hay ép mọi thứ qua một desktop compositor từ đầu, ViFastOs xây **Headless UI Gateway** ở User Space:
- Ứng dụng xuất **cây ngữ nghĩa** (`Terminal`, `List`, `Button`, hành động) chứ không giữ trạng thái trong giao diện.
- Trình duyệt web, giao diện native, thiết bị di động và **AI Agent** đều là client cùng nói một protocol.
- Lõi Gateway chạy được ngay trên máy thường (chế độ hosted) để phát triển nhanh, rồi chạy nguyên xi thành dịch vụ trên ViFastOs.

## 4. Đọc tiếp & chạy thử

- **Bản v0.1 dùng được (đường sản phẩm guest-direct)**: [`../guides/quickstart.md`](../guides/quickstart.md)
  — `./bin/vifast ui desktop --disk os-desktop.img`, pairing Local `Alt+P`/`Alt+O`/`Alt+T`/`Alt+R`,
  nhập token trong Web, IME `Alt+I`, audit + `audit-verify`; workflow Agent:
  [`../guides/workflow-agent.md`](../guides/workflow-agent.md); giới hạn:
  [`../guides/limits.md`](../guides/limits.md); bảo mật: [`../guides/security-model.md`](../guides/security-model.md).
- Bắt đầu chạy cổng: [`04-cong-kiem-va-van-hanh.md`](04-cong-kiem-va-van-hanh.md).
- Chặng cũ U1 (`./bin/vifast ui os --disk os.img --build` + hub/Web Desktop) là **dev/legacy**,
  không phải đường sản phẩm v0.1 (xem cảnh báo trong [`quickstart.md`](../guides/quickstart.md) §9).
- Bản đồ mã nguồn: [`00-kien-truc-va-crate.md`](00-kien-truc-va-crate.md).
- Lộ trình hiện tại: [`../ROADMAP.md`](../ROADMAP.md); kế hoạch sản phẩm kế tiếp **v0.1** ở §3g và
  [`../../agent/JOURNAL/v0.1-ke-hoach-20261219.md`](../../agent/JOURNAL/v0.1-ke-hoach-20261219.md).
- Lịch sử v1 → v2 (đã bỏ khỏi cây, `D2-372`): [`07-lich-su-v1-v2.md`](07-lich-su-v1-v2.md).
- Lịch sử kế hoạch U1 → U3 & bài học vận hành: [`08-lich-su-u1-u3.md`](08-lich-su-u1-u3.md).
