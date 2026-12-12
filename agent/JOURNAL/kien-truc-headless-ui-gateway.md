# Phân tích kiến trúc — Microkernel + Headless-first UI Gateway + Semantic UI cho AI Agent

**Trạng thái**: bản phân tích/đề xuất (chưa phải đặc tả triển khai). **Phạm vi**: OS greenfield Rust,
microkernel/microservice, đa giao diện (native/web/mobile), session đồng bộ, agent thao tác UI
như công dân hạng nhất. **Ngày**: 2026-12-13. **Người soạn**: Agent 2 (Lead) — chờ Agent 0 duyệt
để chuyển thành backlog.

---

## 0. Kết luận điều hành

Hướng kiến trúc **ổn và nên làm**, với ba điều kiện bắt buộc:

1. **Protocol-first, Gateway là trung tâm** — UI (native/web/mobile/agent) chỉ là client; state
   không nằm trong UI.
2. **Semantic UI Tree + Action có version/idempotency/actor** ngay từ MVP, không bổ sung sau.
3. **MVP bắt đầu bằng terminal/file-manager dạng semantic qua web**, không phải desktop compositor.

Rủi ro lớn nhất **không phải kernel** mà là **đồng bộ đa client** và **bảo mật agent**. Hai phần
này phải có test + policy ngay từ P1–P2.

---

## 1. Sơ đồ tổng thể

```
                 ┌──────────────────────────── Clients ────────────────────────────┐
                 │  Native UI (Rust, framebuffer/GPU)   Web UI (WASM/DOM)          │
                 │  Mobile UI (responsive, cùng schema) AI Agent (Actions, policy)  │
                 └───────────────▲──────────────────────────▲─────────────────────┘
                                 │  Unified Protocol (MessagePack, versioned)
                 ┌───────────────┴──────────────────────────┴─────────────────────┐
                 │                 Session & UI Gateway (user-space service)       │
                 │  Session Registry · State Store · Event Bus · Policy/Audit      │
                 │  Writer Lease · Snapshot/Delta · Reconnect · Confirmation       │
                 └───────────────▲──────────────────────────▲─────────────────────┘
                                 │ Capability endpoints (IPC)
        ┌────────────────────────┴───────────┬──────────────────────────┐
        │  Terminal service                  │  Files service           │  Notification…
        │  (session, PTY, scrollback)        │  (tree, ops, watcher)    │
        └────────────────────────┬───────────┴──────────────┬───────────┘
                                 │  IPC (Call/Reply/Notify/SharedMem)
                 ┌───────────────┴──────────────────────────┴─────────────────────┐
                 │                     Microkernel (caps, TCB, VSpace, IPC)       │
                 └────────────────────────────────────────────────────────────────┘
```

---

## 2. Đánh giá khả thi & trade-offs

### 2.1 Ưu điểm cốt lõi
- Một nguồn sự thật cho session/state; đổi UI không mất trạng thái; debug một chỗ.
- Headless-first buộc tách sạch kernel/services khỏi trình bày — hợp microkernel.
- Semantic tree + Action cho agent thao tác ổn định, kiểm toán được, không phụ thuộc pixel;
  accessibility gần như miễn phí.
- Capability ở Gateway khớp mô hình cap của kernel.

### 2.2 Điểm nghẽn cần đo trước khi cam kết
| Tầng | Rủi ro | Cách giảm |
|---|---|---|
| IPC kernel | Nhiều round-trip/action; agent tần suất cao chạm trần | Batch action, shared-memory ring cho event stream |
| Gateway ↔ Web | WAN RTT; tree lớn | Snapshot + delta theo `seq`, backpressure, coalesce event “giá trị cuối” |
| Serialization | Cấp phát nhiều khi tree lớn | NodeId ổn định + patch; `rkyv`/capnp khi cần zero-copy |
| Đa client | Xung đột input, thứ tự event | Writer lease/workspace, `expected_version`, event log có `seq` |
| Mobile | Re-render tốn pin | Delta + virtualized list; tắt animation khi mạng yếu |

### 2.3 Rủi ro kiến trúc phải tránh ngay
1. Không để UI giữ state nghiệp vụ.
2. Không gắn semantic tree với widget cụ thể (button/div).
3. Không lấy “ảnh + toạ độ” làm đường chính cho agent.
4. Không đưa protocol vào kernel.
5. Không làm compositor trước P4.
6. Không expose Gateway trực tiếp ra Internet.
7. Không để agent tự cấp quyền hoặc tự duyệt hành động phá huỷ.

---

## 3. Session & UI Gateway

### 3.1 Vị trí
Một user-space service (hoặc cụm service nhỏ) giữa apps/services và clients. Kernel chỉ thấy IPC.
Gateway giữ endpoint capability tới service, expose endpoint cho client, và là **policy enforcement
point duy nhất**.

### 3.2 State Store
- **Authoritative model**: `Session → Workspace → AppInstance → SemanticNode`.
- Mỗi node: `NodeId` ổn định, `version`, `rev`; cây không phụ thuộc renderer.
- **Event log** append-only có `seq`; snapshot định kỳ.
- Tách **state chung** (dữ liệu app) và **state riêng client** (selection, scroll, focus tạm).
- Persist qua service fs/log; crash → replay snapshot + log.

### 3.3 Event Bus
- Topic theo session/workspace/node; subscribe có filter subtree.
- `seq` liên tục; client phát hiện gap → xin snapshot.
- Backpressure: coalesce event “giá trị cuối”; **không** drop action event.

### 3.4 Đồng bộ đa client
- **Writer lease** theo workspace (hoặc app): một client ghi tại một thời điểm; client khác đọc.
- Action mang `expected_version`; lệch ⇒ từ chối, client refresh node rồi thử lại.
- Reconnect: gửi `last_seq` → delta hoặc snapshot; session sống độc lập kết nối.
- Khôi phục phiên: session là thực thể bền, đăng ký với procsrv/fs, không phải socket.
- Hiển thị “đang được điều khiển bởi …” để tránh giật khi nhiều UI.

### 3.5 Trạng thái phiên (state machine)
```
Detached ──attach──► Attached(read) ──grant──► Attached(write lease)
    ▲                     │                         │
    └─────detach──────────┴────lease timeout────────┘
```
- `Detached`: app vẫn chạy; UI không hiện.
- `Attached(read)`: nhận snapshot/delta, không gửi action ghi.
- `Attached(write)`: được gửi action; lease timeout/không heartbeat → thu hồi.

---

## 4. Unified Protocol & Semantic UI Schema

### 4.1 Lựa chọn
Rust structs + `serde` + **MessagePack** (`rmp-serde`) cho MVP; zero-copy (`rkyv`) chỉ khi hot path
chứng minh cần. Một format duy nhất; versioned; không trộn Protobuf/Cap’n Proto sớm.

### 4.2 Nguyên tắc
- `PROTOCOL_VERSION`; thêm field optional, không đổi nghĩa field cũ.
- `NodeId` ổn định, không tái sử dụng; path chỉ để debug.
- `action_id` (client sinh) để idempotent; Gateway dedupe.
- Không nhúng blob lớn vào tree; dùng handle.

### 4.3 Kiểu dữ liệu (phác thảo)
```rust
pub type NodeId = u128;
pub type SessionId = u128;
pub type Seq = u64;

pub struct State {
    pub session: SessionId,
    pub seq: Seq,
    pub version: u64,
    pub root: NodeId,
    pub nodes: Vec<SemanticNode>,   // hoặc map + delta
    pub clipboard: Option<String>,
    pub notifications: Vec<Notification>,
}

pub struct SemanticNode {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub role: Role,                 // Window, Terminal, List, Button, TextField…
    pub label: Option<String>,
    pub value: Option<Value>,
    pub actions: Vec<ActionSpec>,
    pub state: NodeState,           // enabled/focused/selected/…
    pub children: Vec<NodeId>,
}

pub enum Action {
    Invoke { node: NodeId, action: String, args: ActionArgs },
    SetValue { node: NodeId, value: Value },
    Focus { node: NodeId },
    Key { node: NodeId, key: KeyEvent },
    Pointer { node: NodeId, kind: PointerKind, pos: Option<Point> },
    Session { op: SessionOp },
}

pub struct ActionEnvelope {
    pub v: u16,
    pub action_id: u128,
    pub session: SessionId,
    pub actor: Actor,               // Local | Remote | Agent
    pub expected_version: Option<u64>,
    pub action: Action,
}

pub enum Event {
    Snapshot(State),
    NodeAdded(SemanticNode),
    NodeUpdated { id: NodeId, patch: NodePatch, version: u64 },
    NodeRemoved { id: NodeId },
    ActionRejected { action_id: u128, reason: RejectReason },
    SessionChanged { .. },
    Seq(Seq),
}
```

### 4.4 Ánh xạ renderer
- **Web**: DOM thuần (không framework) hoặc WASM giữ cùng structs; mỗi `Role` → component.
- **Native**: framebuffer/GPU renderer cùng protocol.
- **Mobile**: cùng schema, layout responsive theo kích thước + input mode.
- **Agent**: chỉ gửi `Action`, đọc `State`/`Event`; không cần render.

---

## 5. Bảo mật & phân quyền

### 5.1 Danh tính & transport
- **Local**: seat/console + login local; quyền cao nhất nhưng vẫn theo app scope.
- **Remote Web/Mobile**: WebAuthn/passkey + session token ngắn hạn; WSS/TLS; sau reverse proxy/VPN
  hoặc relay có auth; mặc định **read-only** tới khi người local cấp “remote control”.
- **Agent**: `Actor::Agent{id, model, operator}`; capability hẹp theo app/node/action.

### 5.2 Ma trận quyền (ví dụ)
| Hành động | Local | Remote (chưa cấp) | Remote (đã cấp) | Agent mặc định |
|---|---|---|---|---|
| Đọc state/terminal | Có | Có | Có | Có (theo scope) |
| Gõ terminal | Có | Không | Có | Chỉ scope `term:write` |
| Xoá file | Có (confirm) | Không | Có (confirm) | Cần confirm người |
| Đổi cấu hình | Có | Không | Có (confirm) | Không |
| Clipboard | Có | Không | Có | Không |

### 5.3 Chống prompt injection / vượt quyền
- Nội dung app hiển thị là **untrusted data**; không mở rộng capability.
- Tách **plan** và **execute**: agent gửi plan → policy duyệt → (người duyệt nếu cần) → execute.
- Audit log bất biến: actor, action_id, node, before/after, kết quả.
- Rate limit + quota theo actor; kill switch theo session/agent.

---

## 6. Lộ trình MVP

| Pha | Mục tiêu | Thành phần | Tiêu chí xong |
|---|---|---|---|
| P0 | Debug từ xa | serial log + frame protocol (length-prefix + MessagePack) qua UART/TCP | Máy khác đọc log có cấu trúc |
| P1 | Gateway tối thiểu | session service, state tree, event log, WebSocket, 1 client CLI | `attach`, snapshot + delta |
| P2 | Web shell đầu tiên | render semantic tree DOM thuần, gửi Action | Terminal ảo + file list chạy thật |
| P3 | Phiên bền + đa client | writer lease, reconnect/delta, 2 tab | Tab 2 thấy thay đổi tab 1; mất mạng khôi phục |
| P4 | Native UI | cùng protocol, renderer native | Desktop cơ bản: window list, terminal, files |
| P5 | Mobile + agent | responsive, agent API + policy + audit | Agent chạy lệnh trong scope, bị chặn ngoài scope |

**Thứ tự kỹ thuật**: chốt schema/versioning trước renderer → Gateway như service chuẩn → web client
→ terminal app semantic → compositor sau cùng.

---

## 7. Rủi ro & giảm thiểu (risk register)

| # | Rủi ro | Mức | Giảm thiểu |
|---|---|---|---|
| R1 | State phân mảnh giữa UI/app | Cao | Gateway authoritative; UI chỉ cache có `seq` |
| R2 | Xung đột đa client | Cao | Writer lease + `expected_version` + event log |
| R3 | Agent vượt quyền / injection | Cao | Capability hẹp + plan/execute + confirm + audit |
| R4 | Web exposure | Cao | Không expose trực tiếp; auth mạnh; read-only mặc định |
| R5 | Latency IPC/Web | Trung | Batch, shared-mem, delta |
| R6 | Phình schema | Trung | Versioning, optional field, review schema |
| R7 | Compositor quá sớm | Trung | Hoãn P4; P2 dùng DOM |
| R8 | Mobile pin/mạng | Thấp | Delta, virtualize, tắt animation |

---

## 8. Câu hỏi mở cần chốt trước khi code

1. **Ngôn ngữ schema**: MessagePack (MVP) hay Cap’n Proto (zero-copy sớm)?
2. **Gateway là một service hay nhiều** (session/state/event tách riêng)?
3. **Writer lease theo workspace hay theo app**? (mặc định: workspace, thu hẹp sau)
4. **Remote auth**: passkey + QR pairing hay token dài hạn?
5. **Agent plan approval**: ai duyệt (người local? policy tự động? cả hai theo mức)?
6. **Clipboard/notification** thuộc Gateway hay service riêng?
7. **Lưu session**: fs service hay store riêng có journal?
8. **Ngôn ngữ web client**: WASM (Rust) hay TypeScript mirror schema?

---

## 9. Việc tiếp theo (đề xuất backlog)

- **A1**: Chốt schema v1 + versioning + test serde round-trip.
- **A2**: Gateway skeleton (session registry + event log + WS server) + client CLI.
- **A3**: Terminal app semantic + renderer DOM tối giản.
- **A4**: Writer lease + reconnect/delta + test 2 client.
- **A5**: Policy/audit + agent API + confirmation.
- **A6**: Native renderer dùng lại protocol.
- **A7**: Mobile responsive + test thiết bị thật.

**Định nghĩa xong MVP**: P0–P3 chạy trên QEMU/máy thật nhỏ, terminal + file manager dùng được qua
web, 2 client đồng bộ, agent chạy lệnh trong scope bị audit.
