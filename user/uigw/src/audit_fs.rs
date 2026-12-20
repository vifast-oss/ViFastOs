// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-742`** (B3b) — `FssrvAuditStore`: audit bền trên `fs.vidl` (`/audit.log`).
//!
//! # Vì sao ở đây
//!
//! Codec B1 (`vifast_gateway_core::audit_store`) đã cho khung ≤ 512 B + `recover` torn-write.
//! Tệp này nối codec đó vào **`FsVidl`** (trait của `vifast-gateway-core`, không kéo
//! `vifast-idl`/`vifast-rt` vào `user/uigw` ⇒ host test vẫn `no_std`): mở/tạo `/audit.log`
//! (`open` = O_CREAT theo `fs.vidl` v1), `stat` lấy kích thước, quét `recover` để nạp
//! `next_seq`/offset, rồi `append` = encode (không cấp phát) → `write` tại EOF → `sync(fd)`
//! **xong mới trả** `record_seq`. Lỗi bất kỳ: đếm `fails`, **không** tăng `next_seq`/offset.
//!
//! KT-847: `open` nối `tail_hash` từ `recover`, `append` dùng `encode_audit_chained` và cập
//! nhật `tail_hash` sau `sync`; `corrupt > 0` (hash/CRC sai, xoá bản ghi giữa) ⇒ `Tamper`,
//! từ chối ghi tiếp. Cắt **đuôi** vẫn cần neo head bên ngoài (giới hạn trung thực). `open`/`recover` chỉ đọc tối đa [`IO_CHUNK`] (512 B) mỗi `read` — đúng staging
//! của `fs_qemu` — và `recover` tự lặp để phủ khối 1024 B của codec.

use vifast_gateway_core::{
    encode_audit_chained, recover, AuditEntry, AuditRead, FsVidl, Recovery, MAX_RECORD,
};

/// Đường dẫn audit bền trong FS guest (`bytes24` của `fs.vidl` v1).
pub const AUDIT_LOG_PATH: &[u8] = b"/audit.log";
/// Trần một lượt `read`/`write` của `fs.vidl` (`fs_qemu` staging 512 B; `fs::IO_CHUNK`).
const IO_CHUNK: usize = 512;
/// `status` thành công (`fs.vidl`).
const STATUS_OK: u32 = 0;
/// `info` của `stat`: `[size u64, ino u64]` LE (16 B).
const STAT_BYTES: usize = 16;

/// Lỗi của [`FssrvAuditStore`] — slug ổn định cho marker `audit-durable ok=0 err=<slug>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditStoreError {
    /// `open("/audit.log")` trả khác `OK` hoặc fd = 0.
    Open(u32),
    /// `stat(fd)` trả khác `OK`.
    Stat(u32),
    /// `encode_audit` từ chối (buffer/record — phòng vệ).
    Encode,
    /// `write` trả khác `OK`.
    Write(u32),
    /// `write` trả 0 hoặc nhiều hơn yêu cầu (không thể tiến).
    ShortWrite,
    /// `sync(fd)` trả khác `OK` — byte có thể đã tới đĩa nhưng chưa bền.
    Sync(u32),
    /// `recover` thấy khung hỏng giữa tệp hoặc hash chuỗi lệch (KT-847): từ chối mở để không
    /// ghi tiếp lên chuỗi đã bị sửa.
    Tamper,
}

impl AuditStoreError {
    /// Tên ngắn cho marker chẩn đoán (không số bịa).
    pub fn slug(&self) -> &'static str {
        match self {
            Self::Open(_) => "open",
            Self::Stat(_) => "stat",
            Self::Encode => "encode",
            Self::Write(_) => "write",
            Self::ShortWrite => "short-write",
            Self::Sync(_) => "sync",
            Self::Tamper => "tamper",
        }
    }
}

/// Bộ đọc `AuditRead` trên một fd `fs.vidl`: mỗi `read_at` ≤ [`IO_CHUNK`]; `recover` lặp để
/// phủ `SCAN_BLOCK` 1024 B của codec.
struct FdReader<'a, F: FsVidl> {
    fs: &'a mut F,
    fd: u32,
}

impl<F: FsVidl> AuditRead for FdReader<'_, F> {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> Result<usize, ()> {
        if buf.is_empty() {
            return Ok(0);
        }
        let want = buf.len().min(IO_CHUNK);
        let reply = self.fs.read(self.fd, off, &mut buf[..want]);
        if reply & 0xFF != STATUS_OK {
            return Err(());
        }
        let n = ((reply >> 8) & 0xFF_FFFF) as usize;
        Ok(n.min(want))
    }
}

/// Audit bền trên `fs.vidl` — sở hữu fd `/audit.log` + `next_seq`/offset bền.
pub struct FssrvAuditStore<F: FsVidl> {
    fs: F,
    fd: u32,
    next_seq: u64,
    offset: u64,
    tail_hash: [u8; 32],
    /// **`KT-866b`** — độ dài phần **bền** tới head: offset kết thúc bản ghi hợp lệ cuối
    /// (`valid_end` lúc mở; cập nhật theo `offset` sau `append` + `sync` thành công). Byte torn
    /// ở EOF không nằm trong head; lỗi append/sync không đổi giá trị này.
    head_len: u64,
    fails: u32,
    recovery: Recovery,
}

impl<F: FsVidl> FssrvAuditStore<F> {
    /// Mở/tạo `/audit.log`, đọc kích thước rồi `recover` (codec B1) ⇒ `next_seq`/offset.
    ///
    /// `open` của `fs.vidl` v1 là O_CREAT (`fssrv::FsServer::open`) ⇒ boot đầu tạo tệp rỗng.
    /// Không cấp phát theo kích thước tệp (`recover` dùng bộ đệm stack cố định).
    pub fn open(mut fs: F) -> Result<Self, AuditStoreError> {
        let opened = fs.open(AUDIT_LOG_PATH);
        if opened & 0xFF != STATUS_OK {
            return Err(AuditStoreError::Open(opened));
        }
        let fd = (opened >> 8) & 0xFF_FFFF;
        if fd == 0 {
            return Err(AuditStoreError::Open(opened));
        }
        let mut info = [0u8; STAT_BYTES];
        let stated = fs.stat(fd, &mut info);
        if stated & 0xFF != STATUS_OK {
            return Err(AuditStoreError::Stat(stated));
        }
        let mut size_le = [0u8; 8];
        size_le.copy_from_slice(&info[..8]);
        let size = u64::from_le_bytes(size_le);
        let recovery = {
            let mut reader = FdReader { fs: &mut fs, fd };
            recover(&mut reader, size)
        };
        if recovery.corrupt > 0 {
            return Err(AuditStoreError::Tamper);
        }
        Ok(Self {
            fs,
            fd,
            next_seq: recovery.next_seq,
            offset: size,
            tail_hash: recovery.tail_hash,
            // **`KT-866b`** — head dùng `valid_end` (không gồm byte torn ở EOF).
            head_len: recovery.valid_end,
            fails: 0,
            recovery,
        })
    }

    /// Ghi **một** bản ghi tại EOF rồi `sync(fd)`; trả `record_seq` **sau khi** bền.
    ///
    /// Encode vào bộ đệm stack `[u8; MAX_RECORD]` (0 heap/bản ghi); `write` có thể trả ngắn
    /// (vifast-fs chẻ theo block) ⇒ lặp phần còn lại. Lỗi ⇒ `fails += 1`, **không** đổi
    /// `next_seq`/`offset` (lần sau thử lại cùng `record_seq`/offset; nếu lỗi giữa chừng để lại
    /// đuôi hỏng thì `recover` ở boot sau resync qua).
    pub fn append(&mut self, entry: &AuditEntry) -> Result<u64, AuditStoreError> {
        let mut record = [0u8; MAX_RECORD];
        let seq = self.next_seq;
        let (len, hash) = match encode_audit_chained(seq, entry, &self.tail_hash, &mut record) {
            Ok(encoded) => encoded,
            Err(_) => {
                self.fails = self.fails.saturating_add(1);
                return Err(AuditStoreError::Encode);
            }
        };
        let mut written = 0usize;
        while written < len {
            let chunk = (len - written).min(IO_CHUNK);
            let reply = self.fs.write(
                self.fd,
                self.offset + written as u64,
                &record[written..written + chunk],
            );
            if reply & 0xFF != STATUS_OK {
                self.fails = self.fails.saturating_add(1);
                return Err(AuditStoreError::Write(reply));
            }
            let n = ((reply >> 8) & 0xFF_FFFF) as usize;
            if n == 0 || n > chunk {
                self.fails = self.fails.saturating_add(1);
                return Err(AuditStoreError::ShortWrite);
            }
            written += n;
        }
        let synced = self.fs.sync(self.fd);
        if synced & 0xFF != STATUS_OK {
            self.fails = self.fails.saturating_add(1);
            return Err(AuditStoreError::Sync(synced));
        }
        self.offset = self.offset.saturating_add(len as u64);
        self.next_seq = seq.saturating_add(1);
        self.tail_hash = hash;
        // **`KT-866b`** — head chỉ tiến sau khi `write` + `sync` thành công.
        self.head_len = self.offset;
        Ok(seq)
    }

    /// `record_seq` kế tiếp (chưa bền cho tới khi [`append`](Self::append) xong `write`+`sync`).
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// Offset EOF kế tiếp (byte đã bền).
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Số lần ghi/sync/encode thất bại kể từ lúc mở.
    pub fn fails(&self) -> u32 {
        self.fails
    }

    /// Kết quả `recover` lúc mở (records/torn/corrupt) — chẩn đoán.
    pub fn recovery(&self) -> &Recovery {
        &self.recovery
    }

    /// **`KT-866b`** — tail hash 32 B của bản ghi bền cuối (`GENESIS_HASH` nếu rỗng); dùng cho
    /// marker `audit-head` (hash) sau `append` + `sync` thành công.
    pub fn tail_hash(&self) -> [u8; 32] {
        self.tail_hash
    }

    /// **`KT-866b`** — độ dài phần bền tới head (offset cuối bản ghi hợp lệ cuối, không gồm
    /// đuôi torn); lỗi append/sync giữ nguyên giá trị cũ.
    pub fn durable_len(&self) -> u64 {
        self.head_len
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::rc::Rc;
    use alloc::vec;
    use alloc::vec::Vec;
    use core::cell::RefCell;
    use vifast_gateway_core::{crc32, decode_audit, AuditOutcome, HEADER_LEN};
    use vifast_ui_proto::Actor;

    #[derive(Default)]
    struct MemState {
        data: Vec<u8>,
        opened: bool,
        fail_write: bool,
        fail_sync: bool,
        fail_read: bool,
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
            if st.fail_read {
                return 2 | (5 << 8);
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

    fn entry(summary: &str) -> AuditEntry {
        AuditEntry {
            seq: 1,
            tick: 0,
            client: 1,
            actor: Actor::Local,
            action_id: 1,
            node: None,
            summary: alloc::string::String::from(summary),
            outcome: AuditOutcome::Allowed,
        }
    }

    fn records(data: &[u8]) -> Vec<(u64, AuditEntry)> {
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos + 20 <= data.len() {
            let plen = u16::from_le_bytes([data[pos + 6], data[pos + 7]]) as usize;
            let total = 16 + plen + 4;
            let (seq, e) = decode_audit(&data[pos..pos + total]).expect("record hợp lệ");
            out.push((seq, e));
            pos += total;
        }
        assert_eq!(pos, data.len(), "không được có byte thừa");
        out
    }

    #[test]
    fn tamper_middle_record_returns_tamper_on_open() {
        let state = Rc::new(RefCell::new(MemState::default()));
        {
            let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).unwrap();
            assert_eq!(store.append(&entry("first")).unwrap(), 1);
            assert_eq!(store.append(&entry("second")).unwrap(), 2);
            assert_eq!(store.append(&entry("third")).unwrap(), 3);
        }
        {
            let mut st = state.borrow_mut();
            let p0 = u16::from_le_bytes([st.data[6], st.data[7]]) as usize;
            let off = 16 + p0 + 4;
            let plen = u16::from_le_bytes([st.data[off + 6], st.data[off + 7]]) as usize;
            st.data[off + HEADER_LEN + 2] ^= 0xFF;
            let crc_off = off + HEADER_LEN + plen;
            let crc = crc32(&st.data[off..crc_off]);
            st.data[crc_off..crc_off + 4].copy_from_slice(&crc.to_le_bytes());
        }
        let err = match FssrvAuditStore::open(MemFs::new(state)) {
            Ok(_) => panic!("audit đã bị sửa giữa tệp mà open vẫn thành công"),
            Err(err) => err,
        };
        assert!(matches!(err, AuditStoreError::Tamper));
        assert_eq!(err.slug(), "tamper");
    }

    #[test]
    fn empty_file_starts_seq_one_and_appends_durably() {
        let state = Rc::new(RefCell::new(MemState::default()));
        let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).expect("open");
        assert_eq!(store.next_seq(), 1);
        assert_eq!(store.offset(), 0);
        assert_eq!(store.recovery().valid_records, 0);
        assert_eq!(store.append(&entry("first")).expect("append 1"), 1);
        assert_eq!(store.append(&entry("second")).expect("append 2"), 2);
        assert_eq!(store.next_seq(), 3);
        assert_eq!(store.offset(), state.borrow().data.len() as u64);
        let recs = records(&state.borrow().data);
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].0, 1);
        assert_eq!(recs[0].1.summary, "first");
        assert_eq!(recs[1].0, 2);
        assert_eq!(recs[1].1.summary, "second");
    }

    #[test]
    fn reopen_recovers_next_seq_and_appends_without_gap() {
        let state = Rc::new(RefCell::new(MemState::default()));
        {
            let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).expect("open");
            assert_eq!(store.append(&entry("a")).unwrap(), 1);
            assert_eq!(store.append(&entry("b")).unwrap(), 2);
        }
        let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).expect("reopen");
        assert_eq!(store.next_seq(), 3, "không reset về 1");
        assert_eq!(store.offset(), state.borrow().data.len() as u64);
        assert_eq!(store.recovery().valid_records, 2);
        assert!(!store.recovery().torn_tail);
        assert_eq!(store.append(&entry("c")).unwrap(), 3);
        let seqs: Vec<u64> = records(&state.borrow().data)
            .iter()
            .map(|(seq, _)| *seq)
            .collect();
        assert_eq!(seqs, vec![1, 2, 3]);
    }

    #[test]
    fn torn_tail_is_reported_and_append_stays_at_eof() {
        let state = Rc::new(RefCell::new(MemState::default()));
        {
            let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).unwrap();
            assert_eq!(store.append(&entry("a")).unwrap(), 1);
            assert_eq!(store.append(&entry("b")).unwrap(), 2);
        }
        {
            // Đuôi cụt: nửa đầu của một khung kế tiếp (magic + header).
            let mut st = state.borrow_mut();
            st.data
                .extend_from_slice(b"VFAU\x01\x00\x10\x00\x03\x00\x00\x00\x00");
        }
        let torn_len = state.borrow().data.len() as u64;
        let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).unwrap();
        assert_eq!(store.next_seq(), 3);
        assert_eq!(store.offset(), torn_len);
        assert!(store.recovery().torn_tail);
        assert_eq!(store.recovery().valid_records, 2);
        // Append tại EOF (sau đuôi hỏng): host parse nghiêm sẽ thấy torn, nhưng recover của
        // codec phải resync qua đuôi và thấy seq 1,2,3.
        assert_eq!(store.append(&entry("c")).unwrap(), 3);
        let all = state.borrow().data.clone();
        let mut reader = SliceReader { data: &all };
        let rec = recover(&mut reader, all.len() as u64);
        assert_eq!(rec.valid_records, 3);
        assert_eq!(rec.last_seq, 3);
        // Bản ghi mới nằm ở cuối ⇒ `last_valid_end == file_len`; đuôi hỏng cũ nằm **trước**
        // bản ghi mới (resync bỏ qua), không còn là "đuôi".
        assert!(!rec.torn_tail);
    }

    struct SliceReader<'a> {
        data: &'a [u8],
    }

    impl AuditRead for SliceReader<'_> {
        fn read_at(&mut self, off: u64, buf: &mut [u8]) -> Result<usize, ()> {
            let off = off as usize;
            if off >= self.data.len() {
                return Ok(0);
            }
            let n = buf.len().min(self.data.len() - off);
            buf[..n].copy_from_slice(&self.data[off..off + n]);
            Ok(n)
        }
    }

    #[test]
    fn write_error_counts_fail_and_keeps_seq() {
        let state = Rc::new(RefCell::new(MemState::default()));
        let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).unwrap();
        state.borrow_mut().fail_write = true;
        let err = store.append(&entry("nope")).unwrap_err();
        assert!(matches!(err, AuditStoreError::Write(_)));
        assert_eq!(err.slug(), "write");
        assert_eq!(store.next_seq(), 1, "lỗi không được tăng seq");
        assert_eq!(store.offset(), 0);
        assert_eq!(store.fails(), 1);
        assert!(state.borrow().data.is_empty());
        // Hết lỗi ⇒ ghi lại cùng seq 1, không hở.
        state.borrow_mut().fail_write = false;
        assert_eq!(store.append(&entry("ok")).unwrap(), 1);
    }

    #[test]
    fn sync_error_keeps_seq_and_retry_overwrites_same_record() {
        let state = Rc::new(RefCell::new(MemState::default()));
        let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).unwrap();
        state.borrow_mut().fail_sync = true;
        let err = store.append(&entry("retry-me")).unwrap_err();
        assert!(matches!(err, AuditStoreError::Sync(_)));
        assert_eq!(err.slug(), "sync");
        assert_eq!(store.next_seq(), 1);
        assert_eq!(store.offset(), 0);
        assert_eq!(store.fails(), 1);
        state.borrow_mut().fail_sync = false;
        // Cùng độ dài bản ghi (8 B summary) ⇒ ghi lại tại offset 0 phủ đúng bản ghi cũ; nếu
        // khác độ dài, `fs.vidl` v1 không có truncate nên sẽ để lại đuôi (giới hạn đã ghi).
        assert_eq!(store.append(&entry("durable!")).unwrap(), 1);
        let recs = records(&state.borrow().data);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].0, 1);
        assert_eq!(recs[0].1.summary, "durable!");
    }

    #[test]
    fn recovery_handles_files_larger_than_io_chunk() {
        let state = Rc::new(RefCell::new(MemState::default()));
        {
            let mut store = FssrvAuditStore::open(MemFs::new(state.clone())).unwrap();
            for i in 0..20u64 {
                let e = AuditEntry {
                    action_id: i + 1,
                    ..entry("x")
                };
                assert_eq!(store.append(&e).unwrap(), i + 1);
            }
        }
        assert!(
            state.borrow().data.len() > IO_CHUNK,
            "tệp phải vượt 512 B để kiểm read_at chia lô"
        );
        let store = FssrvAuditStore::open(MemFs::new(state.clone())).unwrap();
        assert_eq!(store.recovery().valid_records, 20);
        assert_eq!(store.next_seq(), 21);
        assert!(!store.recovery().torn_tail);
    }

    #[test]
    fn read_error_during_recover_yields_empty_recovery_not_panic() {
        // `recover` dừng ở lỗi đọc: next_seq = 1 (chưa thấy bản ghi nào) — fail-closed về seq,
        // không panic. (Lỗi đọc không làm `open` thất bại.)
        let state = Rc::new(RefCell::new(MemState {
            data: vec![0u8; 32],
            opened: false,
            fail_write: false,
            fail_sync: false,
            fail_read: true,
        }));
        let store = FssrvAuditStore::open(MemFs::new(state)).unwrap();
        assert_eq!(store.next_seq(), 1);
        assert_eq!(store.recovery().valid_records, 0);
    }
}
