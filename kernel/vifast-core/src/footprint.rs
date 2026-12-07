// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Dấu chân **tĩnh** của [`Machine`] — D2-84 pin core ≤ **196.608 B** (192 KiB) = trần ảnh
//! 262.144 B trừ 64 KiB headroom; vượt pin ⇒ **tối ưu** (giảm bảng/nhật ký), **không** nâng
//! pin.
//!
//! KT-59 dựng bảng 14 dòng; KT-60 thêm body Endpoint/Reply/Notification + pool message đang
//! chờ + bảng WaitOnAddress + biến thể `IpcArea` trong TCB; KT-63 thêm **receive window**
//! (`TcbData.recv_window`, 4 CPTR) + cap nguồn/ảnh chụp trong `Message` + 3 bộ đếm cap;
//! KT-64 thêm `slot_mem` + `harness_region` (thay `slot_pool`) + `tlb_pending[8]`; KT-312 thu hẹp
//! kiểu ba trường chỉ số của [`crate::objmeta::Meta`] (bảng **không** đổi số dòng). Hàm [`Machine::footprint`] trả
//! **phân bố byte** để test pin và KT-61 đối chiếu trước khi link; bất biến
//! `sum(bytes) + scalars + padding == size_of::<Machine>()` được test pin kiểm.

use core::mem::{size_of, size_of_val};

use crate::machine::{
    Machine, MAX_CAPS, MAX_ENDPOINTS, MAX_HARTS, MAX_NOTIFICATIONS, MAX_OBJECTS,
    MAX_QUEUED_MESSAGES, MAX_REPLIES, MAX_SCHED_CONTEXTS, MAX_TCBS, MAX_UNTYPEDS,
};
use crate::objstate::{
    AddrWord, EndpointData, QueuedMsg, ReplyData, WaitNode, MAX_ADDR_WORDS, MAX_WAIT_NODES,
    WAITADDR_BUCKETS,
};
use crate::observer::{CoreObserver, TestObserver};
use crate::store::StaticStore;
// **`KT-417f`** — bốn dòng bảng VM (`vm_mappings`/`vm_flushes`/`vm_untypeds`/`vm_obj_meta`).
// Dùng `size_of_val` trên một `VmTables::EMPTY` cục bộ nên **không** phải gọi tên các kiểu
// `Mapping`/`Flush`/`Untyped` (chúng `pub(crate)` trong `vm/objects.rs`/`vm/arena.rs`).
use crate::vm::VmTables;
use crate::vm::{
    MAX_FLUSHES as VM_MAX_FLUSHES, MAX_MAPPINGS as VM_MAX_MAPPINGS,
    MAX_UNTYPEDS as VM_MAX_VM_UNTYPEDS,
};

/// Số thành phần của báo cáo [`Footprint`] (**32** bảng/mảng; scalar + padding tính riêng).
///
/// **KT-405**: 29 → 26 — bốn bảng rời `sched[8]`/`mail[8]`/`published[8]`/`tlb_pending[8]` gộp
/// thành **một** `perhart[8]` ([`crate::PerHartState`]); ba bảng oracle vẫn là ba phần
/// (`obs.*`, `[0; 3]` với `NoopObserver`).
///
/// **KT-417f**: 26 → **30** — bốn dòng bảng VM (`D2-264` mục 3): `vm_mappings[64]`,
/// `vm_flushes[16]`, `vm_untypeds[4]`, `vm_obj_meta[256]`. Phần thứ tư gánh **luôn** 4 bộ đếm
/// của `VmTables` (`n_untypeds`/`n_flushes`/`next_id`/`next_asid`, 8 B) để **phân hoạch** khối
/// `vm` được trọn vẹn — nhờ vậy `padding ≤ 8 B` vẫn là phép kiểm **thật** (không có trường nào
/// bị bỏ sót), còn `scalars` giữ nguyên `311` (pin `kt60_core_parity` phía sim).
/// **`KT-419`** (`D2-269`): 30 → **31** — thêm **một** dòng `irqs[16]+free[16]`
/// ([`crate::core_irq::IrqTable`], **288 B**): `size_of::<Machine>()` `179824 → 180112`, trần
/// `184832`/`196608` **không** nới và `scalars` giữ **311** (bảng IRQ là *bảng*, không phải
/// trường vô hướng).
/// **`KT-419b`** (`D2-274` mục 1): 31 → **32** — thêm **một** dòng `io[4]+maps[32]`
/// ([`crate::core_io::IoTable`], **816 B**); cùng lượt `vm::MAX_UNTYPEDS 4→6` (+2 × 248 B) ⇒
/// `size_of::<Machine>()` `180112 → 181424`, `padding` giữ `1`, `scalars` giữ **311**.
pub const FOOTPRINT_PARTS: usize = 32;

/// Phân bố byte **tĩnh** của [`Machine`] (D2-84). `bytes[i]` là `size_of::<[T; N]>()` của
/// từng bảng; `scalars` là tổng các trường đếm/cờ; `padding` là byte đệm/đuôi `repr(Rust)`:
/// `sum(bytes) + scalars + padding == total == size_of::<Machine>()`.
///
/// **`KT-417f`** — dòng `vm_obj_meta[256]` là bảng A3 20 B × 256 **cộng** 4 bộ đếm của
/// `VmTables` (8 B), nhờ vậy bốn dòng bảng VM **phân hoạch trọn** khối `vm` và `padding` vẫn
/// đúng nghĩa là "phần chưa kể" (0 sửa `scalars` = 311).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Footprint {
    /// Tên 31 thành phần (cùng thứ tự `bytes`).
    pub names: [&'static str; FOOTPRINT_PARTS],
    /// Byte của từng thành phần.
    pub bytes: [usize; FOOTPRINT_PARTS],
    /// Tổng byte của các trường vô hướng.
    pub scalars: usize,
    /// Byte đệm (giữa các trường/đuôi struct).
    pub padding: usize,
    /// `size_of::<Machine>()`.
    pub total: usize,
}

/// **KT-405** — `footprint()` trên **kiểu cụ thể** `Machine<StaticStore, TestObserver>` để `Machine::footprint()`
/// (vị trí biểu thức, không chú thích kiểu) vẫn suy ra được `O` — cùng lý do như
/// [`Machine::new`]. Đường generic là [`Machine::footprint_of`].
impl Machine<StaticStore, TestObserver> {
    /// Báo cáo phân bố byte tĩnh của [`Machine`] (D2-84) — observer mặc định.
    pub fn footprint() -> Footprint {
        Self::footprint_of()
    }
}

impl<S: crate::store::KernelStore, O: CoreObserver> Machine<S, O> {
    /// Báo cáo phân bố byte tĩnh của `Machine<O>` (D2-84) — đường **generic**.
    pub fn footprint_of() -> Footprint {
        // **KT-405** — ba phần oracle/test do observer sở hữu (`[0; 3]` với `NoopObserver`).
        let obs_parts = O::footprint_parts();
        // **KT-417f** — bốn phần bảng VM. `footprint_of` báo phân bố của mô hình **Mission**
        // (23 dòng cũ cũng đã dùng biên `MAX_*`), nên dùng **biên bảng VM Mission**
        // (`VmTables<64, 16, 4, 256>`). Bốn phần **phân hoạch trọn** khối `vm`: phần thứ tư gánh
        // bảng A3 20 B × 256 **và** 4 bộ đếm `n_untypeds`/`n_flushes`/`next_id`/`next_asid` (8 B).
        let vm =
            VmTables::<VM_MAX_MAPPINGS, VM_MAX_FLUSHES, VM_MAX_VM_UNTYPEDS, MAX_OBJECTS>::EMPTY;
        let vm_mappings = size_of_val(&vm.mappings);
        let vm_flushes = size_of_val(&vm.flushes);
        let vm_untypeds = size_of_val(&vm.untypeds);
        let vm_metas = size_of_val(&vm.metas);
        let vm_total =
            size_of::<VmTables<VM_MAX_MAPPINGS, VM_MAX_FLUSHES, VM_MAX_VM_UNTYPEDS, MAX_OBJECTS>>();
        let vm_obj_meta = vm_total - (vm_mappings + vm_flushes + vm_untypeds);
        debug_assert!(vm_obj_meta >= vm_metas, "vm_obj_meta phải chứa bảng A3");
        let bytes = [
            size_of::<[crate::arena::Region; MAX_UNTYPEDS]>(),
            size_of::<[crate::machine::Meta; MAX_OBJECTS]>(),
            size_of::<[crate::machine::Cap; MAX_CAPS]>(),
            size_of::<crate::slotmem::SlotMem>(),
            size_of::<crate::arena::Region>(),
            size_of::<[crate::tcbdata::TcbData; MAX_TCBS]>(),
            size_of::<[u16; MAX_TCBS]>(),
            size_of::<[crate::tcbdata::ScData; MAX_SCHED_CONTEXTS]>(),
            size_of::<[u16; MAX_SCHED_CONTEXTS]>(),
            obs_parts[0],
            obs_parts[1],
            obs_parts[2],
            size_of::<[crate::perhart::PerHartState; MAX_HARTS]>(),
            size_of::<[EndpointData; MAX_ENDPOINTS]>(),
            size_of::<[u16; MAX_ENDPOINTS]>(),
            size_of::<[ReplyData; MAX_REPLIES]>(),
            size_of::<[u16; MAX_REPLIES]>(),
            size_of::<[crate::objstate::NotificationData; MAX_NOTIFICATIONS]>(),
            size_of::<[u16; MAX_NOTIFICATIONS]>(),
            size_of::<[QueuedMsg; MAX_QUEUED_MESSAGES]>(),
            size_of::<[u16; MAX_QUEUED_MESSAGES]>(),
            size_of::<[AddrWord; MAX_ADDR_WORDS]>(),
            size_of::<[WaitNode; MAX_WAIT_NODES]>(),
            size_of::<[u16; MAX_WAIT_NODES]>(),
            size_of::<[u16; WAITADDR_BUCKETS]>(),
            size_of::<[u16; WAITADDR_BUCKETS]>(),
            vm_mappings,
            vm_flushes,
            vm_untypeds,
            vm_obj_meta,
            // **`KT-419`** — bảng IRQ (288 B = `[IrqHandlerData; 16]` 256 + free-list 32).
            size_of::<crate::core_irq::IrqTable>(),
            // **`KT-419b`** — bảng IOVA (816 B = `IoSpaceData[4]` 48 + `IoMapping[32]` 768).
            size_of::<crate::core_io::IoTable>(),
        ];
        // 20 × usize + 18 × u64 (9 bộ đếm cũ + 3 bộ đếm chuyển cap KT-63 + `tlb_seq`/
        // `tlb_local_flushes`/`tlb_remote_posts`/`tlb_serviced` của KT-64 + 2 bộ đếm extra cap
        // KT-309) + u16 (current_hart) + u32 (`finalise_overflow`) + bool. **KT-405**: ba bảng
        // oracle (`pair_hits`/`forbidden_hits`/`finalise_log`) đã sang observer ⇒ `bytes` 29 → 26
        // dòng, nhưng **không** trường vô hướng nào rời `Machine` (`finalise_overflow` ở lại) ⇒
        // `scalars` **311 không đổi** (pin `kt60_core_parity` phía sim).
        // **KT-417f**: bảng VM là **một** trường `vm: S::Vm`; 4 bộ đếm của nó nằm **trong** khối
        // đó nên được gán cho dòng `vm_obj_meta[256]` (không phải `scalars`) ⇒ `scalars` **vẫn
        // 311**, và `sum(bytes) + scalars + padding == total` giữ nguyên nghĩa.
        let scalars = 20 * size_of::<usize>()
            + 18 * size_of::<u64>()
            + size_of::<u16>()
            + size_of::<u32>()
            + size_of::<bool>();
        let total = size_of::<Self>();
        let used: usize = bytes.iter().sum::<usize>() + scalars;
        Footprint {
            names: [
                "regions[16]",
                "objects[256]",
                "caps[512]",
                "slot_mem",
                "harness_region",
                "tcbs[64]",
                "tcb_free[64]",
                "scs[32]",
                "sc_free[32]",
                "obs.pair_hits[121]",
                "obs.forbidden_hits[121]",
                "obs.finalise_log[256]",
                "perhart[8]",
                "endpoints[16]",
                "endpoint_free[16]",
                "replies[32]",
                "reply_free[32]",
                "notifications[16]",
                "notification_free[16]",
                "ipc_msgs[24]",
                "ipc_msg_free[24]",
                "addr_words[64]",
                "wait_nodes[64]",
                "wait_free[64]",
                "wait_buckets[64]",
                "wait_buckets_tail[64]",
                "vm_mappings[64]",
                "vm_flushes[16]",
                "vm_untypeds[6]",
                "vm_obj_meta[256]",
                "irqs[16]+free[16]",
                "io[4]+maps[32]",
            ],
            bytes,
            scalars,
            padding: total.saturating_sub(used),
            total,
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::MAX_SLOT_WORDS;
    use std::println;

    /// **KT-312** — `Meta` **không** được đệm thừa: ba trường chỉ số có miền giá trị **chứng
    /// minh được** nhỏ hơn nhiều so với `usize`:
    ///
    /// - `untyped` = chỉ số **object** của Untyped chứa object ⇒ `< MAX_OBJECTS = 256`;
    /// - `region` = chỉ số arena trong `Machine::regions` ⇒ `< MAX_UNTYPEDS = 16`;
    /// - `slots_meta` = số slot CNode ⇒ `≤ MAX_SLOT_WORDS = 4096` (harness ≤ `HARNESS_SLOT_WORDS`
    ///   = 1024, arena ≤ `REGION_SLOT_WORDS` = 192).
    ///
    /// `Option<usize>` chiếm **16 B** mỗi trường (không niche) ⇒ `Meta` **88 B**; kiểu hẹp
    /// `Option<u8>`/`Option<u16>` giữ **nguyên** ngữ nghĩa (`Some`/`None`, cùng giá trị) và cho
    /// `Meta` **48 B** ⇒ thu hồi **40 B × 256 = 10.240 B** trên `objects[256]`. D2-84: **tối ưu**
    /// chứ không nới pin.
    #[test]
    fn kt312_meta_khong_dem_thua() {
        // Miền giá trị của ba trường — tiền đề của việc thu hẹp kiểu.
        assert!(
            MAX_OBJECTS - 1 <= u8::MAX as usize,
            "untyped phải vừa u8: MAX_OBJECTS = {MAX_OBJECTS}"
        );
        assert!(
            MAX_UNTYPEDS - 1 <= u8::MAX as usize,
            "region phải vừa u8: MAX_UNTYPEDS = {MAX_UNTYPEDS}"
        );
        assert!(
            MAX_SLOT_WORDS <= u16::MAX as usize,
            "slots_meta phải vừa u16: MAX_SLOT_WORDS = {MAX_SLOT_WORDS}"
        );
        assert_eq!(
            size_of::<crate::machine::Meta>(),
            48,
            "Meta phải 48 B (ba trường chỉ số dùng kiểu hẹp, không Option<usize>)"
        );
        // **KT-311** (merge cùng vòng 20) thêm `TcbData.entry: u64` ⇒ `+8 × MAX_TCBS(64) = 512`
        // ⇒ trần của KT-312 là `184320 + 512 = 184832`. Trần **không** nới: nó vẫn chốt đúng
        // "thu hồi ≥ 10.200 B của KT-312" cộng phần tăng **có ghi** của KT-311.
        assert!(
            size_of::<Machine>() <= 184_832,
            "KT-312 + KT-311: size_of::<Machine>() = {} > 184832 (thu hồi < 10.200 B)",
            size_of::<Machine>()
        );
    }

    /// **KT-312** — giá trị **cực đại** của ba trường chỉ số vẫn **vừa** kiểu hẹp: 16 Untyped
    /// (chỉ số `0..=15`), object retype từ Untyped **cuối** (`untyped = 15`), CNode harness
    /// **1000 slot** (`slots_meta = 1000 > u8::MAX`). Nếu kiểu hẹp **cắt** giá trị thì
    /// `untyped_arena`/`object_bytes`/`cnode_slot_count` trả sai **ngay** — test này là chứng
    /// minh ngữ nghĩa, không chỉ chứng minh byte.
    #[test]
    fn kt312_meta_gia_tri_cuc_dai_van_vua_kieu_hep() {
        use crate::error::{ObjType, SlotRef};
        let mut m = Machine::<crate::store::StaticStore, crate::observer::TestObserver>::new();
        let root = m.add_cnode(MAX_UNTYPEDS);
        let mut last_untyped = 0;
        for i in 0..MAX_UNTYPEDS {
            let base = 0x1000_0000 + (i as u64) * 0x10_0000;
            let u = m.add_untyped(base, 1 << 16);
            let uc = m.root_cap(u);
            m.put_cap(root, i, uc).expect("cap untyped");
            last_untyped = u;
        }
        // `region = Some(15)` — chỉ số arena lớn nhất.
        assert_eq!(
            m.untyped_arena(last_untyped),
            Some((0x1000_0000 + 15 * 0x10_0000, 1 << 16)),
            "region = 15 phải đọc lại đúng (Option<u8>)"
        );
        // `untyped = Some(15)` — chỉ số Untyped lớn nhất.
        let cap = m
            .retype(SlotRef::new(root, MAX_UNTYPEDS - 1), ObjType::Tcb, 0, 0)
            .expect("retype TCB từ Untyped cuối");
        let obj = m.cap_obj(cap).expect("object của cap");
        let (off, len) = m
            .object_bytes(obj)
            .expect("object_bytes phải Some (untyped = 15)");
        assert!(len > 0, "len phải dương");
        assert!(
            off + len <= 1 << 16,
            "object phải nằm trong Untyped: off={off} len={len}"
        );
        // `slots_meta = 1000` — lớn hơn `u8::MAX` ⇒ chứng minh phải là `u16`, không phải `u8`.
        let big = m.add_cnode(1000);
        assert_eq!(m.cnode_slot_count(big), Ok(1000), "slots_meta = 1000");
        assert!(1000 > u8::MAX as usize, "ca này phải vượt u8");
    }

    /// **KT-405** — thân ABI **tại chỗ** phải vừa `spec/abi.toml:159` (`tcb = 512`,
    /// `endpoint = 64`, `sched_context = 256`, `notification = 64`, `reply = 64`) với 16 B
    /// header/đệm cho `UntypedStore` (KT-410). Đây là `const` assert ở `tcbdata.rs`/`objstate.rs`
    /// **cộng** phép đo ở đây (test bắt được cả khi ai đổi `repr`/thứ tự trường).
    #[test]
    fn kt405_than_abi_vua_spec_abi_toml_159() {
        let tcb_core = size_of::<crate::tcbdata::TcbCore>();
        let endpoint_core = size_of::<crate::objstate::EndpointCore>();
        let sc = size_of::<crate::tcbdata::ScData>();
        let notif = size_of::<crate::objstate::NotificationData>();
        let reply = size_of::<crate::objstate::ReplyData>();
        println!(
            "# kt405 abi: TcbCore={tcb_core} EndpointCore={endpoint_core} ScData={sc} \
             NotificationData={notif} ReplyData={reply} Meta={} Machine={} \
             TcbData={} TcbModel={} IpcArea={} EndpointData={} EndpointModel={} \
             MachineNoop={} TestObserver={}",
            size_of::<crate::machine::Meta>(),
            size_of::<Machine>(),
            size_of::<crate::tcbdata::TcbData>(),
            size_of::<crate::tcbdata::TcbModel>(),
            size_of::<crate::ipc::IpcArea>(),
            size_of::<crate::objstate::EndpointData>(),
            size_of::<crate::objstate::EndpointModel>(),
            size_of::<Machine<StaticStore, crate::observer::NoopObserver>>(),
            size_of::<crate::observer::TestObserver>(),
        );
        assert!(tcb_core <= 496, "TcbCore {tcb_core} > 496 (spec tcb = 512)");
        assert!(
            endpoint_core <= 48,
            "EndpointCore {endpoint_core} > 48 (spec endpoint = 64)"
        );
        assert!(sc <= 240, "ScData {sc} > 240 (spec sched_context = 256)");
        assert_eq!(notif, 32, "NotificationData phải 32 B");
        assert_eq!(reply, 8, "ReplyData phải 8 B");
        assert_eq!(size_of::<crate::machine::Meta>(), 48, "Meta phải 48 B");
        assert!(
            size_of::<Machine>() <= 184_832,
            "Machine {} > 184832 (KT-312)",
            size_of::<Machine>()
        );
    }

    #[test]
    fn in_bang_phan_bo_va_pin_d2_84() {
        let f = Machine::<crate::store::StaticStore, crate::observer::TestObserver>::footprint();
        let mut sum = 0usize;
        for i in 0..FOOTPRINT_PARTS {
            println!("{:28} {:>8}", f.names[i], f.bytes[i]);
            sum += f.bytes[i];
        }
        println!("{:28} {:>8}", "scalars", f.scalars);
        println!("{:28} {:>8}", "padding", f.padding);
        println!("{:28} {:>8}", "TOTAL", f.total);
        assert_eq!(sum + f.scalars + f.padding, f.total);
        // **KT-417f** — bốn dòng cuối là **phân hoạch trọn** khối `vm` (`padding ≤ 8 B` chỉ có
        // nghĩa nếu khối này không bị bỏ sót trường nào):
        assert_eq!(
            f.names[FOOTPRINT_PARTS - 6..],
            [
                "vm_mappings[64]",
                "vm_flushes[16]",
                "vm_untypeds[6]",
                "vm_obj_meta[256]",
                // **`KT-419`** — dòng bảng IRQ (288 B) sau bốn dòng VM.
                "irqs[16]+free[16]",
                // **`KT-419b`** — dòng bảng IOVA (816 B) sau bảng IRQ.
                "io[4]+maps[32]"
            ],
            "4 dòng bảng VM + bảng IRQ + bảng IO phải đúng tên/thứ tự (KT-417f/KT-419/KT-419b)"
        );
        assert_eq!(
            f.bytes[FOOTPRINT_PARTS - 2],
            288,
            "IrqTable phải 288 B (KT-419/D2-269)"
        );
        assert_eq!(
            f.bytes[FOOTPRINT_PARTS - 1],
            816,
            "IoTable phải 816 B (KT-419b/D2-274: pin 181424 = 180112 + 816 + 496)"
        );
        let vm_rows = f.bytes[FOOTPRINT_PARTS - 6..FOOTPRINT_PARTS - 2]
            .iter()
            .sum::<usize>();
        assert_eq!(
            vm_rows,
            size_of::<VmTables<VM_MAX_MAPPINGS, VM_MAX_FLUSHES, VM_MAX_VM_UNTYPEDS, MAX_OBJECTS>>(),
            "4 dòng bảng VM phải phủ trọn size_of::<VmTables<64,16,6,256>>()"
        );
        assert_eq!(
            f.bytes[FOOTPRINT_PARTS - 3] - size_of::<[crate::vm::VmObjMeta; MAX_OBJECTS]>(),
            8,
            "dòng vm_obj_meta[256] phải gánh đúng 8 B bộ đếm của VmTables (4 trường)"
        );
        // F5 reviewer-kt60 (D2-85c): padding ≤ 8 B — nếu lớn hơn, bảng đã bỏ sót trường và
        // tổng sẽ "đúng" một cách vô nghĩa.
        assert!(
            f.padding <= 8,
            "bang phan bo bo sot truong: padding {} B > 8",
            f.padding
        );
        assert!(f.total <= 196_608, "D2-84: {} > 196608", f.total);
    }

    /// **KT-417b** — `Cap` phải **32 B** (`D2-262` `Q2(c)`, khuôn `KT-312`/`D2-84`: vượt pin ⇒
    /// **tối ưu cấu trúc, KHÔNG nâng pin**).
    ///
    /// **KT-417f** — **tái neo pin** (KHÔNG nới trần): `KT-417b` giữ pin tạm
    /// `total ≤ 184.832 − 12.288 = 172.544` để chứng minh đã thu hồi 12 KiB **trước khi** nạp
    /// bảng VM (`D2-262` `Q2(c)`). Nay bảng VM đã vào `Machine` nên pin đúng là trần KT-312
    /// **`total ≤ 184.832`** **kèm** `size_of::<VmTables<64,16,4,256>>() ≤ 12_288`: bảng VM vừa
    /// trọn trong **chính** 12.288 B mà `Cap` 56→32 B trả lại.
    ///
    /// Trước `KT-417b` mỗi `Cap` chiếm **56 B** vì ba trường `Option` không có niche:
    /// `Option<CapId>` (8 B), `Option<SlotRef>` (**24 B** = `cnode` 8 + `slot` 8 + cờ 8),
    /// `Option<u64>` (**16 B**). Mọi trường đều `pub(crate)` nên đóng gói lại là thay đổi
    /// **nội bộ**, 0 đổi ngữ nghĩa:
    ///
    /// | Trường cũ | Trường mới | Ghi chú |
    /// |---|---|---|
    /// | `parent: Option<CapId>` | `parent_raw: u32` | `0 == None` (`CapId` 1-based) |
    /// | `slot: Option<SlotRef>` | `slot_cnode: u32` + `slot_idx: u16` | `slot_cnode == 0` ⇒ `None`; `slot_idx ≤ MAX_SLOT_WORDS = 4096` |
    /// | `badge: Option<u64>` | `badge_val: u64` + `flags: u8` | bit `CAP_HAS_BADGE` |
    /// | `alive: bool` | `flags: u8` | bit `CAP_ALIVE` |
    ///
    /// `caps[512]` **28.672 → 16.384 B** ⇒ thu hồi **12.288 B** (12,0 KiB) trên `StaticStore`
    /// (và 24,0 KiB trên `UntypedStore`, 1.024 cap).
    #[test]
    fn kt417b_cap_dong_goi_32_b() {
        let cap = size_of::<crate::machine::Cap>();
        let table = size_of::<[crate::machine::Cap; MAX_CAPS]>();
        let total = size_of::<Machine>();
        // **KT-417f** — bảng VM Mission nay nằm **trong** `Machine`; đo riêng để chứng minh nó
        // vừa trọn 12.288 B thu hồi từ `Cap` (`D2-264` mục 3).
        let vm =
            size_of::<VmTables<VM_MAX_MAPPINGS, VM_MAX_FLUSHES, VM_MAX_VM_UNTYPEDS, MAX_OBJECTS>>();
        assert_eq!(cap, 32, "KT-417b: size_of::<Cap>() phải 32 B (đo {cap})");
        assert_eq!(
            table,
            32 * MAX_CAPS,
            "caps[{MAX_CAPS}] phải 32 x {MAX_CAPS} = {} B (đo {table})",
            32 * MAX_CAPS
        );
        assert!(
            vm <= crate::store::STATIC_VM_BUDGET,
            "KT-417f/M3: VmTables<64,16,4,256> = {vm} B > {} B (không vừa 12.288 B thu hồi từ Cap)",
            crate::store::STATIC_VM_BUDGET
        );
        // Trần KT-312 **không** nới (`184.832`), và pin tạm `184.832 − 12.288` của `KT-417b` đã
        // được **tái neo** đúng nghĩa: bảng VM vừa trọn trong phần đã thu hồi.
        assert!(
            total <= 184_832,
            "KT-417b + KT-417f: Machine {total} > 184832 (trần KT-312, KHÔNG nới)"
        );
        println!(
            "# kt417b cap: Cap={cap} caps[{MAX_CAPS}]={table} vm={vm} Machine={total} \
             (truoc: 56 / 28672 / 184712; 172424 truoc bang VM)"
        );
    }

    /// **KT-417b** — ca **biên** của cách đóng gói (`D2-262` `Q2(c)`): cận trên `slot_idx =
    /// MAX_SLOT_WORDS - 1 = 4095` (đúng `u16`, không tràn), `badge = Some(0)` **khác**
    /// `None`, `badge = Some(u64::MAX)` không mất bit, `parent_raw` `0 == None` (và `CapId` là
    /// chỉ số **1-based** nên `Some(1)` khác `None`), cờ `alive` độc lập với `has_badge`.
    ///
    /// Đây là **chứng minh ngữ nghĩa** của việc thay ba `Option` bằng trường hẹp + bit cờ —
    /// không chỉ chứng minh byte.
    #[test]
    fn kt417b_cap_ca_bien_slot_va_badge() {
        use crate::error::SlotRef;
        use crate::machine::Cap;

        let mut c = Cap::EMPTY;
        // Mặc định: mọi thứ vắng mặt.
        assert_eq!(c.parent(), None, "EMPTY: parent phải None");
        assert_eq!(c.slot(), None, "EMPTY: slot phải None");
        assert_eq!(c.badge(), None, "EMPTY: badge phải None");
        assert!(!c.alive(), "EMPTY: chưa sống");

        // `parent_raw == 0 ⇔ None`; `Some(1)` là giá trị **hợp lệ** (CapId 1-based).
        c.set_parent(Some(1));
        assert_eq!(c.parent(), Some(1), "parent 1-based");
        c.set_parent(Some(u32::MAX));
        assert_eq!(c.parent(), Some(u32::MAX), "parent_raw cận trên u32");
        c.set_parent(None);
        assert_eq!(c.parent(), None, "set_parent(None) phải xoá về 0");
        assert_eq!(c.parent_raw, 0, "sentinel None phải đúng 0");

        // `slot = 4095` = `MAX_SLOT_WORDS - 1` — cận trên thật của `Machine`, vừa `u16`.
        let edge = SlotRef::new(7, MAX_SLOT_WORDS - 1);
        c.set_slot(Some(edge));
        assert_eq!(c.slot(), Some(edge), "slot 4095 phải đọc lại nguyên vẹn");
        assert_eq!(c.slot_idx as usize, MAX_SLOT_WORDS - 1, "slot_idx = 4095");
        c.set_slot(Some(SlotRef::new(1, 0)));
        assert_eq!(
            c.slot(),
            Some(SlotRef::new(1, 0)),
            "slot 0 là giá trị hợp lệ, KHÔNG phải None"
        );
        c.set_slot(None);
        assert_eq!(c.slot(), None, "set_slot(None) phải xoá về 0");
        assert_eq!(
            (c.slot_cnode, c.slot_idx),
            (0, 0),
            "sentinel None đúng (0,0)"
        );

        // `Some(0)` **khác** `None` — đây là lý do phải có bit `CAP_HAS_BADGE`, không thể dùng
        // `badge_val == 0` làm sentinel.
        c.set_badge(Some(0));
        assert_eq!(c.badge(), Some(0), "badge Some(0) phải giữ nghĩa Some");
        assert_ne!(c.badge(), None, "Some(0) KHÁC None");
        c.set_badge(Some(u64::MAX));
        assert_eq!(c.badge(), Some(u64::MAX), "badge u64::MAX không mất bit");
        c.set_badge(None);
        assert_eq!(c.badge(), None);
        assert_eq!(c.badge_val, 0, "set_badge(None) phải xoá badge_val");

        // `alive` là bit riêng, độc lập với `has_badge`.
        c.set_badge(Some(0x5a));
        c.set_alive(true);
        assert!(
            c.alive() && c.badge() == Some(0x5a),
            "alive + badge cùng lúc"
        );
        c.set_alive(false);
        assert!(
            !c.alive() && c.badge() == Some(0x5a),
            "xoá alive KHÔNG đụng badge"
        );
        c.set_badge(None);
        assert!(
            !c.alive() && c.badge().is_none(),
            "xoá badge KHÔNG đụng alive"
        );

        // Toàn bộ trường vẫn `pub(crate)` (đóng gói nội bộ crate — không đổi API ngoài).
        let _ = (
            c.obj,
            c.ty,
            c.rights,
            c.flags,
            c.parent_raw,
            c.slot_cnode,
            c.slot_idx,
        );
    }
}
