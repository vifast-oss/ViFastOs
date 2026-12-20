// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-866b`** — test đỏ-trước cho head/checkpoint của `FssrvAuditStore` (AUD-10, AUD-16, AUD-17):
//! head `(seq, hash, len)` chỉ tiến sau khi `append` + `sync` thành công; lỗi write/sync giữ
//! nguyên head cũ (không phát head mới); torn tail lúc mở dùng `valid_end` làm `len` của head
//! (không lẫn byte rác vào head); append sau torn vẫn nối chuỗi đúng.

use std::cell::RefCell;
use std::rc::Rc;

use vifast_gateway_core::{
    encode_audit_chained, AuditEntry, AuditOutcome, FsVidl, GENESIS_HASH, MAX_RECORD,
};
use vifast_uigw_guest::{AuditStoreError, FssrvAuditStore, AUDIT_LOG_PATH};

#[derive(Default)]
struct MemState {
    data: Vec<u8>,
    opened: bool,
    fail_write: bool,
    fail_sync: bool,
}

struct MemFs {
    state: Rc<RefCell<MemState>>,
}

impl MemFs {
    fn new(state: Rc<RefCell<MemState>>) -> Self {
        Self { state }
    }
}

impl FsVidl for MemFs {
    fn open(&mut self, path: &[u8]) -> u32 {
        if path != AUDIT_LOG_PATH {
            return 2 | (2 << 8);
        }
        self.state.borrow_mut().opened = true;
        1 << 8
    }
    fn read(&mut self, fd: u32, off: u64, buf: &mut [u8]) -> u32 {
        let st = self.state.borrow();
        if fd != 1 || !st.opened {
            return 2 | (1 << 8);
        }
        let off = off as usize;
        if off >= st.data.len() {
            return 0;
        }
        let n = buf.len().min(st.data.len() - off);
        buf[..n].copy_from_slice(&st.data[off..off + n]);
        (n as u32) << 8
    }
    fn write(&mut self, fd: u32, off: u64, buf: &[u8]) -> u32 {
        let mut st = self.state.borrow_mut();
        if fd != 1 || !st.opened {
            return 2 | (1 << 8);
        }
        if st.fail_write {
            return 2 | (5 << 8);
        }
        let off = off as usize;
        let end = off + buf.len();
        if end > st.data.len() {
            st.data.resize(end, 0);
        }
        st.data[off..end].copy_from_slice(buf);
        (buf.len() as u32) << 8
    }
    fn close(&mut self, _fd: u32) -> u32 {
        0
    }
    fn mkdir(&mut self, _path: &[u8]) -> u32 {
        2 | (1 << 8)
    }
    fn unlink(&mut self, _path: &[u8]) -> u32 {
        2 | (1 << 8)
    }
    fn rename(&mut self, _from: &[u8], _to: &[u8]) -> u32 {
        2 | (1 << 8)
    }
    fn readdir(&mut self, _fd: u32, _index: u32, _name: &mut [u8]) -> u32 {
        2 | (1 << 8)
    }
    fn stat(&mut self, fd: u32, info: &mut [u8; 16]) -> u32 {
        let st = self.state.borrow();
        if fd != 1 || !st.opened {
            return 2 | (1 << 8);
        }
        info[..8].copy_from_slice(&(st.data.len() as u64).to_le_bytes());
        info[8..16].copy_from_slice(&1u64.to_le_bytes());
        0
    }
    fn sync(&mut self, fd: u32) -> u32 {
        let st = self.state.borrow();
        if fd != 1 || !st.opened {
            return 2 | (1 << 8);
        }
        if st.fail_sync {
            return 2 | (5 << 8);
        }
        0
    }
}

fn entry(seq: u64, summary: &str) -> AuditEntry {
    AuditEntry {
        seq,
        tick: 1,
        client: 1,
        actor: vifast_ui_proto::Actor::Local,
        action_id: seq,
        node: None,
        summary: String::from(summary),
        outcome: AuditOutcome::Allowed,
    }
}

fn expected_hash(seq: u64, e: &AuditEntry, prev: &[u8; 32]) -> (usize, [u8; 32]) {
    let mut buf = [0u8; MAX_RECORD];
    encode_audit_chained(seq, e, prev, &mut buf).expect("encode chained")
}

#[test]
fn head_tien_sau_append_va_dung_lai_khi_sync_hoac_write_loi() {
    let state = Rc::new(RefCell::new(MemState::default()));
    let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).expect("open");
    assert_eq!(store.next_seq(), 1);
    assert_eq!(store.durable_len(), 0);
    assert_eq!(store.tail_hash(), GENESIS_HASH);

    let e1 = entry(1, "one");
    let (n1, h1) = expected_hash(1, &e1, &GENESIS_HASH);
    assert_eq!(store.append(&e1).unwrap(), 1);
    assert_eq!(store.durable_len(), n1 as u64);
    assert_eq!(store.tail_hash(), h1);
    assert_eq!(store.offset(), n1 as u64);

    let e2 = entry(2, "two");
    let (n2, h2) = expected_hash(2, &e2, &h1);
    assert_eq!(store.append(&e2).unwrap(), 2);
    assert_eq!(store.durable_len(), (n1 + n2) as u64);
    assert_eq!(store.tail_hash(), h2);

    // Sync fail: byte có thể đã ghi nhưng head KHÔNG được tiến ⇒ không phát head mới (AUD-16).
    let e3 = entry(3, "three");
    state.borrow_mut().fail_sync = true;
    let err = store.append(&e3).unwrap_err();
    assert!(matches!(err, AuditStoreError::Sync(_)));
    assert_eq!(store.next_seq(), 3, "seq giữ nguyên khi sync lỗi");
    assert_eq!(store.offset(), (n1 + n2) as u64, "offset bền giữ nguyên");
    assert_eq!(store.durable_len(), (n1 + n2) as u64, "head len giữ nguyên");
    assert_eq!(store.tail_hash(), h2, "head hash giữ nguyên");
    // Write fail: head cũng không tiến.
    state.borrow_mut().fail_sync = false;
    state.borrow_mut().fail_write = true;
    let err = store.append(&e3).unwrap_err();
    assert!(matches!(err, AuditStoreError::Write(_)));
    assert_eq!(store.next_seq(), 3);
    assert_eq!(store.tail_hash(), h2);
    assert_eq!(store.durable_len(), (n1 + n2) as u64);

    // Hết lỗi: ghi lại cùng seq 3 từ đúng head cũ, head tiến khớp offset sau sync.
    state.borrow_mut().fail_write = false;
    assert_eq!(store.append(&e3).unwrap(), 3);
    let (n3, h3) = expected_hash(3, &e3, &h2);
    assert_eq!(store.durable_len(), (n1 + n2 + n3) as u64);
    assert_eq!(store.tail_hash(), h3);
    assert_eq!(store.offset(), store.durable_len());
}

#[test]
fn torn_tail_luc_mo_dung_valid_end_cho_head_va_append_sau_torn_noi_chuoi_dung() {
    let state = Rc::new(RefCell::new(MemState::default()));
    let e1 = entry(1, "a");
    let (n1, h1) = expected_hash(1, &e1, &GENESIS_HASH);
    let e2 = entry(2, "b");
    let (n2, h2) = expected_hash(2, &e2, &h1);
    {
        let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).expect("open");
        assert_eq!(store.append(&e1).unwrap(), 1);
        assert_eq!(store.append(&e2).unwrap(), 2);
    }
    let valid_end = (n1 + n2) as u64;
    {
        // Đuôi cụt: nửa header bản ghi kế tiếp.
        let mut st = state.borrow_mut();
        st.data
            .extend_from_slice(b"VFAU\x01\x00\x10\x00\x03\x00\x00\x00\x00");
    }
    let file_len = state.borrow().data.len() as u64;
    let e3 = entry(3, "c");
    let (n3, h3) = expected_hash(3, &e3, &h2);
    let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).expect("reopen");
    assert_eq!(store.recovery().torn_tail, true);
    assert_eq!(store.offset(), file_len);
    assert_eq!(
        store.durable_len(),
        valid_end,
        "head len phải là cuối bản ghi hợp lệ, không gồm byte rác torn"
    );
    assert_eq!(store.tail_hash(), h2);
    // Append tại EOF (sau torn): bản ghi mới nối từ h2; head tiến tới cuối bản ghi mới.
    assert_eq!(store.append(&e3).unwrap(), 3);
    assert_eq!(store.tail_hash(), h3);
    assert_eq!(store.durable_len(), file_len + n3 as u64);
    assert_eq!(store.offset(), store.durable_len());
}
