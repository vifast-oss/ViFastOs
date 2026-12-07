// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-444`** (`D2-313`) — ứng dụng mẫu **`bigfile`**: tạo tệp `/big.txt` **4 KiB** trên đĩa thật
//! bằng client `fs.vidl` của `u1b-std`, rồi đọc lại **so từng byte** và in **một** dòng evidence
//! ổn định cho `v2/test/boot/vishell.sh`:
//!
//! ```text
//! # bigfile: write=4096 read=4096 match=1 chunks=8 sha=<hex> ok=1
//! ```
//!
//! # Vì sao là chương trình **riêng** của ảnh `product-all`
//!
//! `KT-442` đã chứng minh `u1b-std::fs::File::read/write` chia lô **512 B** (`MAX_IO`) cho buffer
//! lớn hơn một message. `KT-444` đóng vai **ứng dụng mẫu** của đường đó: byte đi từ bộ đệm của
//! chương trình qua `fs.vidl` xuống volume thật (`fs_qemu`/`fssrv`) rồi quay lại **đúng từng
//! byte**, `chunks` lấy từ số request **đo được** (`IpcStats`), kèm SHA-256 của nội dung (host kiểm
//! lại độc lập bằng `shasum -a 256` trên tệp lấy ra từ đĩa — xem runner).
//!
//! # Ngân sách ảnh (`Tcb.Exec` con): 4 KiB stack, ngân sách mapping chung 64
//!
//! Chương trình **không** link `vifast-rt` (không `#[global_allocator]`, không `core::fmt`): bộ đệm
//! 4 KiB nằm trong `.bss` qua `StaticSlot` (một trang), giống lý do của `vishell` probe. Bộ đệm
//! được **dùng lại**: sinh nội dung → ghi → xoá 0 → đọc lại → so; nhờ vậy chỉ tốn **một** trang
//! `.bss` thay vì hai bản 4 KiB.
//!
//! # Nội dung tệp (mẫu kiểm được, in được, 4096 B)
//!
//! 64 dòng × 64 B: `bigfile-line-NN:` (16 B tiền tố đánh số) + 47 B của dãy chữ-số **lặp**
//! `0..9 a..z A..Z` + `\n`. Mẫu in được nên runner `cat` lại được nguyên văn qua UART và so
//! **byte-for-byte** với tệp lấy từ đĩa bằng `vifast-fsutil`; không có byte điều khiển nào ngoài
//! `\n`.
//!
//! # Buffer cap của bundle `proc_exec`
//!
//! Ảnh `exec` thừa hưởng CSpace của shell và nhận bundle cap: `VSpace` ô 35, `Frame` dữ liệu ô 49
//! (`KT-429`). Chương trình tự map Frame đó vào VA `0x4008_0000` (`proc_exec::DATA_FRAME_VA`) bằng
//! `DmaRegion::map_from_cap` rồi bàn giao **cùng** CPTR cho client `fs.vidl` — server đọc/ghi
//! thẳng vào Frame, không copy qua dây.
//!
//! # Bất biến
//!
//! * **0 `unsafe`** trong thân chương trình (`#[no_mangle]` của `_start` là unsafe **attribute**,
//!   đúng một chỗ `#[allow(unsafe_code)]` như `u1b-demo`); 0 `unwrap`/`expect`/`panic!`.
//! * Không cấp phát động, không `format!`; mọi số in qua đệm tĩnh trên stack.
//! * Fail-closed: map/FS lỗi ⇒ in dòng `ok=0` **có tên**, `Exit` mã khác 0 — không giả vờ thành
//!   công, không treo ảnh.

#![no_std]
#![no_main]
// `#[no_mangle]` của `_start` là unsafe attribute từ Rust ≥ 1.82; `deny` + một chỗ `allow` giữ
// đúng khuôn `u1b-demo.rs` (thân hàm 0 `unsafe`).
#![deny(unsafe_code)]

extern crate vifast_u1b_std;
extern crate vifast_user_abi;

use vifast_u1b_std::fs::{Fs, FsError, KernelIpc};
use vifast_user_abi::dma::{DmaBuf, DmaError, DmaRegion};
use vifast_user_abi::static_slot::StaticSlot;
use vifast_user_abi::{exit, init_ipc_buffer, put, set_recv_window};
// **`KT-449`** — client `ns.vidl` của ảnh `product-general` (chỉ nhánh `general-lookup`).
#[cfg(feature = "general-lookup")]
use vifast_user_abi::{info_caps, info_label, info_length, syscall7, SYS_CALL};

// ---------------------------------------------------------------------------------------------
// Bố cục cap của ảnh `product-all` (bản sao **có canh** của `proc_exec`/`proc_abi`; runner kiểm
// dòng `# product exec bundle:` nên lệch là thấy ngay). Cùng giá trị `u1b-demo` đang dùng.
// ---------------------------------------------------------------------------------------------

/// Ô endpoint FS (`ns_layout::ep::FS_U64`).
const FS_EP: u64 = 7;
/// Ô cap `VSpace` của chính ảnh (bundle `proc_exec`).
const CAP_SELF_VSPACE: u64 = 35;
/// Ô cap `Frame` buffer dữ liệu của bundle (`KT-429` dời 41 → 49).
const CAP_BUF_FRAME: u64 = 49;
/// VA ảnh map Frame buffer (`proc_exec::DATA_FRAME_VA`).
const DATA_FRAME_VA: usize = 0x4008_0000;
/// Cỡ Frame buffer của bundle (`Frame` 4 KiB).
const BUF_FRAME_BYTES: usize = 4096;

/// Đường dẫn tệp mẫu — `open` của `fs.vidl` là `O_CREAT` nên chưa tồn tại cũng được.
const FILE_PATH: &[u8] = b"/big.txt";
/// Cỡ tệp (byte) — 8 lô `MAX_IO` = 512 B.
const FILE_BYTES: usize = 4096;
/// Số byte mỗi dòng nội dung (dòng cuối kết thúc bằng `\n`).
const LINE_BYTES: usize = 64;
/// Số dòng của tệp.
const LINE_COUNT: usize = FILE_BYTES / LINE_BYTES;
/// Số request **không phải** `write` trong một lượt `open → write → sync → close`.
const NON_WRITE_CALLS: u32 = 3;
/// Số lô `write` mong đợi (4 KiB / `MAX_IO` 512 B) — số **đo** vẫn là nguồn sự thật, đây là neo.
const EXPECTED_CHUNKS: u32 = 8;
/// Mã thoát khi lỗi map/FS (khác 0 ⇒ kernel báo `shell_exit` đỏ, không im lặng).
const EXIT_FAIL: u64 = 3;
/// Mã thoát của `panic` (không bao giờ được chạm ở đường thành công).
const EXIT_PANIC: u64 = 99;

/// Bộ đệm 4 KiB của chương trình trong `.bss` — một trang mapping, không đụng stack 4 KiB của
/// ảnh `exec`.
static DATA: StaticSlot<[u8; FILE_BYTES]> = StaticSlot::new([0u8; FILE_BYTES]);

/// Dãy chữ-số dùng cho mẫu nội dung (`0..9 a..z A..Z`), in được nên `cat` lại được nguyên văn.
const ALPHABET: &[u8; 62] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// Tiền tố đánh số dòng (13 B) — đủ cho hai chữ số dòng (0..63) + dấu `:`.
const LINE_PREFIX: &[u8; 13] = b"bigfile-line-";

#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn _start() -> ! {
    // Hợp đồng `_start` của mọi ELF U-mode: IPC buffer phải init **trước** syscall IPC đầu tiên.
    init_ipc_buffer();
    rt_main();
    exit(0)
}

/// `panic` fail-closed: thoát mã riêng, không treo ảnh.
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(EXIT_PANIC)
}

/// Thân chương trình: map buffer cap → ghi 4 KiB → đọc lại → so từng byte → in evidence.
fn rt_main() {
    // Receive window phải có 4 CPTR **khác nhau** (header IPC buffer): ô 15/16/17/19 trống trong
    // cspace mà ảnh `exec` thừa hưởng — cùng bố cục `u1b-demo`.
    set_recv_window([15, 16, 17, 19]);

    let mapped = DmaRegion::map_from_cap(
        CAP_SELF_VSPACE,
        CAP_BUF_FRAME,
        DATA_FRAME_VA,
        BUF_FRAME_BYTES,
    );
    let (region, pa) = match mapped {
        Ok(pair) => pair,
        Err(error) => fail_map(error),
    };
    let mut buffer = match DmaBuf::new(region, 0, BUF_FRAME_BYTES, pa) {
        Ok(buffer) => buffer,
        Err(error) => fail_map(error),
    };
    // Client `fs.vidl` của `u1b-std`: endpoint FS ô 7, buffer cap ô 49 — server ghi/đọc **thẳng**
    // vào Frame đã map ở trên.
    let mut fs = Fs::new(
        KernelIpc::with_window(buffer.as_mut_slice()),
        FS_EP,
        CAP_BUF_FRAME,
    );

    let data = DATA.get_mut();
    fill(data);
    let sha_written = sha256::digest(&data[..]);

    // (1) Ghi 4 KiB: `File::write` chia 8 lô 512 B theo `off`; `sync` bền hoá xuống volume.
    let calls_before = fs.stats().calls;
    let mut written = 0usize;
    let mut write_error: Option<FsError> = None;
    match fs.file(FILE_PATH) {
        Ok(mut file) => {
            match file.write(&data[..]) {
                Ok(count) => written = count,
                Err(error) => write_error = Some(error),
            }
            if file.sync().is_err() {
                write_error = Some(FsError::BadReply);
            }
            let _ = file.close();
        }
        Err(error) => write_error = Some(error),
    }
    // `open` + `sync` + `close` mỗi lượt **một** request; phần còn lại là số lô `write` **đo** được.
    let chunks = fs
        .stats()
        .calls
        .saturating_sub(calls_before)
        .saturating_sub(NON_WRITE_CALLS);

    // (2) Đọc lại vào **cùng** bộ đệm (đã xoá 0) rồi so **từng byte** với mẫu sinh ban đầu + so
    // SHA-256 của lần đọc với lần ghi.
    let mut read = 0usize;
    let mut read_error: Option<FsError> = None;
    let mut sha_read = [0u8; 32];
    if written == FILE_BYTES {
        for byte in data.iter_mut() {
            *byte = 0;
        }
        match fs.file(FILE_PATH) {
            Ok(mut file) => {
                match file.read(&mut data[..]) {
                    Ok(count) => {
                        read = count;
                        sha_read = sha256::digest(&data[..]);
                    }
                    Err(error) => read_error = Some(error),
                }
                let _ = file.close();
            }
            Err(error) => read_error = Some(error),
        }
    }
    let matched = read == FILE_BYTES
        && data
            .iter()
            .enumerate()
            .all(|(index, byte)| *byte == expected_byte(index))
        && sha_read == sha_written;

    // (3) Evidence **một dòng** — runner kiểm đúng mẫu này; nhánh lỗi in `ok=0` có tên.
    if let Some(error) = write_error.or(read_error) {
        put(b"# bigfile: fs err=");
        put(error.name().as_bytes());
        put(b" ok=0\n");
        exit(EXIT_FAIL);
    }
    let ok = written == FILE_BYTES && read == FILE_BYTES && matched && chunks == EXPECTED_CHUNKS;
    put(b"# bigfile: write=");
    put_u64(written as u64);
    put(b" read=");
    put_u64(read as u64);
    put(b" match=");
    put_u64(matched as u64);
    put(b" chunks=");
    put_u64(u64::from(chunks));
    put(b" sha=");
    put_hex(&sha_written);
    put(b" ok=");
    put_u64(ok as u64);
    put(b"\n");
    if !ok {
        exit(EXIT_FAIL);
    }
    // **`KT-449`** (`D2-314`) — ảnh `product-general`: sau khi `vishell` (qua `run`) và `bigfile`
    // đã chạy, **client** tra tên `net` trên `namesrv` (`ns.vidl`). Bằng chứng in ra **chính** dòng
    // `# ns: lookup name=net ok=1` (người gọi xác nhận `status=OK` **và** reply mang cap); phía
    // server in dòng `# ns: lookup name=net ep=… ok=1 cap=ok` của nó. Chỉ build `--features
    // general-lookup` ⇒ ảnh Mission (`vishell.sh`) **0 đổi byte/hành vi**.
    #[cfg(feature = "general-lookup")]
    lookup_net();
}

/// **`KT-449`** — `lookup("net")` qua `ns.vidl` trên `NS_EP` (ô **28** của bố cục boot, ảnh
/// `exec` thừa hưởng cspace của shell); in `# ns: lookup name=net ok=1` khi người **gọi** nhận
/// `status=OK` (`ns.vidl` `status::OK = 0`) **và** `MessageInfo.caps = 1` (reply cap đã cài vào
/// receive window — hợp đồng `KT-420`: `lookup` thành công **phải** mang cap). Mọi nhánh hỏng in
/// dòng `ok=0` **có tên** rồi `Exit` khác 0 — không giả vờ thành công.
#[cfg(feature = "general-lookup")]
fn lookup_net() {
    /// Ô `NS_EP` trong bố cục boot (`proc_abi::NS_EP`, canh bởi `check-boot-abi.py`).
    const NS_EP: u64 = 28;
    /// `ns.vidl` `status::OK` — mã **thành công** duy nhất (`spec/abi.toml [error]` `0`).
    const NS_OK: u32 = 0;
    let mut name = [0u8; 16];
    name[..3].copy_from_slice(b"net");
    let (info, mr) = vifast_idl::ns::encode_lookup(name, 3);
    // Reply cap đi vào receive window (ô 15 — trống trong cspace ảnh `exec`, `KT-429`).
    set_recv_window([15, 16, 17, 19]);
    let r = syscall7(SYS_CALL, NS_EP, info, mr[0], mr[1], mr[2], mr[3]);
    if r[0] != 0 {
        put(b"# ns: lookup name=net err=ipc ok=0\n");
        exit(EXIT_FAIL);
    }
    let reply = [r[3], r[4], r[5], r[6]];
    let status = vifast_idl::ns::decode_lookup_reply(info_label(r[2]), info_length(r[2]), &reply);
    if status == Some(NS_OK) && info_caps(r[2]) == 1 {
        put(b"# ns: lookup name=net ok=1\n");
    } else {
        put(b"# ns: lookup name=net err=bad_reply ok=0\n");
        exit(EXIT_FAIL);
    }
}

/// Byte thứ `index` của mẫu 4 KiB: 64 dòng × 64 B, mỗi dòng `bigfile-line-NN:` + 47 B dãy lặp +
/// `\n`. Hàm **thuần** để lần đọc lại so được **từng byte** mà không cần bản sao thứ hai.
fn expected_byte(index: usize) -> u8 {
    let line = index / LINE_BYTES;
    let column = index % LINE_BYTES;
    if column < LINE_PREFIX.len() {
        return LINE_PREFIX[column];
    }
    if column == LINE_PREFIX.len() {
        return b'0' + (line / 10) as u8;
    }
    if column == LINE_PREFIX.len() + 1 {
        return b'0' + (line % 10) as u8;
    }
    if column == LINE_PREFIX.len() + 2 {
        return b':';
    }
    if column + 1 == LINE_BYTES {
        return b'\n';
    }
    // 47 B dãy lặp: bước 7 trên bảng 62 ký tự, lệch theo dòng để mỗi dòng một pha khác nhau.
    let pattern = column - LINE_PREFIX.len() - 3;
    ALPHABET[(line * 47 + pattern * 7 + 3) % ALPHABET.len()]
}

/// Sinh toàn bộ mẫu vào `data` (4 KiB, in được, có dòng đánh số).
fn fill(data: &mut [u8; FILE_BYTES]) {
    let mut line = 0usize;
    while line < LINE_COUNT {
        let mut column = 0usize;
        while column < LINE_BYTES {
            data[line * LINE_BYTES + column] = expected_byte(line * LINE_BYTES + column);
            column += 1;
        }
        line += 1;
    }
}

/// In số thập phân không dấu qua đệm stack (không `format!`, không cấp phát).
fn put_u64(mut value: u64) {
    let mut buffer = [0u8; 24];
    let mut index = buffer.len();
    loop {
        index -= 1;
        buffer[index] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    put(&buffer[index..]);
}

/// In digest dạng hex thường (32 B ⇒ 64 ký tự) qua đệm stack.
fn put_hex(bytes: &[u8; 32]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut buffer = [0u8; 64];
    let mut index = 0usize;
    while index < bytes.len() {
        buffer[index * 2] = HEX[(bytes[index] >> 4) as usize];
        buffer[index * 2 + 1] = HEX[(bytes[index] & 0x0F) as usize];
        index += 1;
    }
    put(&buffer[..bytes.len() * 2]);
}

/// Ca lỗi map buffer cap: in tên lỗi **không dùng `Debug`** (định dạng `Debug` của Rust có thể
/// đổi) rồi thoát khác 0.
fn fail_map(error: DmaError) -> ! {
    let name: &[u8] = match error {
        DmaError::InvalidArgument => b"InvalidArgument",
        DmaError::Bounds => b"Bounds",
        DmaError::Overflow => b"Overflow",
        DmaError::Size => b"Size",
        DmaError::Misaligned => b"Misaligned",
        DmaError::Denied(_) => b"Denied",
    };
    put(b"# bigfile: map err=");
    put(name);
    put(b" ok=0\n");
    exit(EXIT_FAIL)
}

// ---------------------------------------------------------------------------------------------
// SHA-256 (FIPS 180-4) — bản tối giản `no_std`, 0 `unsafe`, 0 cấp phát.
//
// Vì sao tự cài thay vì thêm crate: ảnh `exec` chỉ còn ít trang mapping và trần tệp `run` 40 KiB;
// 64 hằng `K` + ~64 dòng nén là đủ, không kéo thêm dependency ngoài allowlist (D2-21) và không
// đụng `spec/`. Host `shasum -a 256` trên tệp lấy từ đĩa kiểm **độc lập** digest in ra.
// ---------------------------------------------------------------------------------------------
mod sha256 {
    /// Hằng vòng của SHA-256 (FIPS 180-4 §4.2.2).
    #[rustfmt::skip]
    const K: [u32; 64] = [
        0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4,
        0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe,
        0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f,
        0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da, 0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
        0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc,
        0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
        0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070, 0x19a4_c116,
        0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
        0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7,
        0xc671_78f2,
    ];

    /// Giá trị khởi tạo `H0..H7` (FIPS 180-4 §5.3.3).
    #[rustfmt::skip]
    const INIT: [u32; 8] = [
        0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab,
        0x5be0_cd19,
    ];

    /// Trạng thái SHA-256: 8 từ `H`, khối đệm 64 B, số byte đã nhận và tổng độ dài bit (mod 2^64).
    struct Sha256 {
        state: [u32; 8],
        block: [u8; 64],
        used: usize,
        bytes: u64,
    }

    impl Sha256 {
        const fn new() -> Self {
            Self {
                state: INIT,
                block: [0u8; 64],
                used: 0,
                bytes: 0,
            }
        }

        /// Nạp thêm dữ liệu; nén mỗi khi đủ 64 B.
        fn update(&mut self, mut data: &[u8]) {
            while !data.is_empty() {
                let take = core::cmp::min(64 - self.used, data.len());
                self.block[self.used..self.used + take].copy_from_slice(&data[..take]);
                self.used += take;
                self.bytes = self.bytes.saturating_add(take as u64);
                data = &data[take..];
                if self.used == 64 {
                    let block = self.block;
                    self.compress(&block);
                    self.used = 0;
                }
            }
        }

        /// Đệm `0x80` + `0x00` tới 56 B (mod 64), nối độ dài bit 64-bit big-endian, trả digest.
        fn finish(mut self) -> [u8; 32] {
            let bit_length = self.bytes.saturating_mul(8);
            self.update(&[0x80]);
            while self.used != 56 {
                self.update(&[0x00]);
            }
            self.update(&bit_length.to_be_bytes());
            let mut digest = [0u8; 32];
            let mut index = 0usize;
            while index < 8 {
                digest[index * 4..index * 4 + 4].copy_from_slice(&self.state[index].to_be_bytes());
                index += 1;
            }
            digest
        }

        /// Nén một khối 64 B vào trạng thái.
        fn compress(&mut self, block: &[u8; 64]) {
            let mut schedule = [0u32; 64];
            let mut index = 0usize;
            while index < 16 {
                schedule[index] = u32::from_be_bytes([
                    block[index * 4],
                    block[index * 4 + 1],
                    block[index * 4 + 2],
                    block[index * 4 + 3],
                ]);
                index += 1;
            }
            while index < 64 {
                let x = schedule[index - 15];
                let y = schedule[index - 2];
                let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
                let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
                schedule[index] = schedule[index - 16]
                    .wrapping_add(s0)
                    .wrapping_add(schedule[index - 7])
                    .wrapping_add(s1);
                index += 1;
            }
            let mut a = self.state[0];
            let mut b = self.state[1];
            let mut c = self.state[2];
            let mut d = self.state[3];
            let mut e = self.state[4];
            let mut f = self.state[5];
            let mut g = self.state[6];
            let mut h = self.state[7];
            let mut round = 0usize;
            while round < 64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let choose = (e & f) ^ ((!e) & g);
                let temp1 = h
                    .wrapping_add(s1)
                    .wrapping_add(choose)
                    .wrapping_add(K[round])
                    .wrapping_add(schedule[round]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let majority = (a & b) ^ (a & c) ^ (b & c);
                let temp2 = s0.wrapping_add(majority);
                h = g;
                g = f;
                f = e;
                e = d.wrapping_add(temp1);
                d = c;
                c = b;
                b = a;
                a = temp1.wrapping_add(temp2);
                round += 1;
            }
            self.state[0] = self.state[0].wrapping_add(a);
            self.state[1] = self.state[1].wrapping_add(b);
            self.state[2] = self.state[2].wrapping_add(c);
            self.state[3] = self.state[3].wrapping_add(d);
            self.state[4] = self.state[4].wrapping_add(e);
            self.state[5] = self.state[5].wrapping_add(f);
            self.state[6] = self.state[6].wrapping_add(g);
            self.state[7] = self.state[7].wrapping_add(h);
        }
    }

    /// SHA-256 của `data` (một lượt, 0 cấp phát).
    pub fn digest(data: &[u8]) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(data);
        hasher.finish()
    }
}
