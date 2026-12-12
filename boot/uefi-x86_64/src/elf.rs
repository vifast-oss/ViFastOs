// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-461** — parser ELF64 **thuần** cho ảnh kernel `x86_64` nạp từ ESP.
//!
//! Boot stub chỉ chấp nhận **một** dạng ảnh: `ET_EXEC` tĩnh, liên kết tuyệt đối ở
//! `0x0040_0000` (`linker-uefi.ld`), `e_machine = EM_X86_64` (62), `PT_LOAD` có
//! `p_paddr == p_vaddr` (identity: stub nạp đúng địa chỉ vật lý mà kernel đã liên kết) và
//! **không** có `PT_DYNAMIC`/`PT_INTERP` (không có loader động nào sau `ExitBootServices`).
//!
//! Hàm [`parse`] chỉ đọc `&[u8]` nên chạy được **cả trên host** — test `tests/elf.rs` dựng header
//! tổng hợp và chứng minh từng mã lỗi **có tên** (kể cả ca "entry ngoài segment").
//!
//! # Vì sao **fail-closed** thay vì "nạp đại"
//!
//! Sau `ExitBootServices` không còn dịch vụ firmware nào để chữa lỗi: một segment chồng lấn
//! hoặc `p_paddr` lệch trang sẽ ghi đè bảng/trang khác **im lặng**. Mọi bất thường ⇒ lỗi có tên,
//! stub in `# uefi: fail-closed err=<mã>` rồi thoát QEMU mã lỗi — **không** nhảy vào rác.

/// `e_machine` x86_64.
pub const EM_X86_64: u16 = 62;
/// **Q-9** — `e_machine` aarch64 (`EM_AARCH64`) — ảnh sản phẩm `vifast-kbin-aarch64` nạp bởi
/// `boot/uefi-aarch64`. Parser **không** mặc định arch: caller truyền `machine` vào
/// [`parse_for`], nên stub aarch64 **từ chối** ảnh x86_64 và ngược lại.
pub const EM_AARCH64: u16 = 183;
/// `e_type` ảnh thực thi tuyệt đối (không PIE/relocatable).
pub const ET_EXEC: u16 = 2;
/// `p_type` segment nạp được.
pub const PT_LOAD: u32 = 1;
/// `p_type` bảng động — bị **từ chối** (không có loader động sau EBS).
pub const PT_DYNAMIC: u32 = 2;
/// `p_type` interpreter động — bị **từ chối**.
pub const PT_INTERP: u32 = 3;

/// Cỡ trang của boot stub (4 KiB).
pub const PAGE_BYTES: u64 = 4096;
/// Trần số `PT_LOAD` chấp nhận (ảnh kernel thật có 3–4; trần chặn ảnh dị dạng).
pub const MAX_SEGMENTS: usize = 8;
/// Trần **dải** ảnh nạp (byte) — ảnh UEFI hiện tại < 256 KiB; 4 MiB là trần cứng chống ảnh
/// khổng lồ làm cạn RAM firmware.
pub const MAX_IMAGE_BYTES: u64 = 4 * 1024 * 1024;
/// Địa chỉ nạp thấp nhất chấp nhận: dưới 64 KiB là IVT/BDA/EBDA/option ROM — không được ghi.
pub const MIN_LOAD_PA: u64 = 0x10_000;

/// Một `PT_LOAD` đã kiểm (mọi trường đều **đã** hợp lệ).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    /// `p_offset` — vị trí trong tệp.
    pub offset: u64,
    /// `p_paddr == p_vaddr` — địa chỉ vật lý đích (liên kết tuyệt đối).
    pub paddr: u64,
    /// `p_filesz` — số byte chép từ tệp.
    pub filesz: u64,
    /// `p_memsz` — số byte chiếm trong bộ nhớ (`>= filesz`; phần dư phải zero).
    pub memsz: u64,
}

impl Segment {
    /// Địa chỉ kết thúc **không bao gồm** (bão hoà khi tràn — parser đã từ chối tràn).
    pub const fn end(&self) -> u64 {
        self.paddr.saturating_add(self.memsz)
    }

    /// `entry` có nằm trong `[paddr, paddr + memsz)` không.
    pub const fn contains(&self, entry: u64) -> bool {
        entry >= self.paddr && entry < self.end()
    }
}

/// Ảnh kernel đã kiểm — đủ để cấp trang + chép + nhảy `e_entry`.
#[derive(Clone, Copy, Debug)]
pub struct Image {
    /// `e_entry` — điểm vào 64-bit (SysV ABI, `rdi = handoff_pa`).
    pub entry: u64,
    /// Các segment theo thứ tự **tăng dần** `paddr`.
    pub segments: [Segment; MAX_SEGMENTS],
    /// Số segment hợp lệ (`<= MAX_SEGMENTS`).
    pub n_segments: usize,
    /// `paddr` thấp nhất.
    pub load_pa: u64,
    /// `end` cao nhất − `load_pa`.
    pub span_bytes: u64,
}

impl Image {
    /// Các segment đã ghi.
    pub fn segments(&self) -> &[Segment] {
        &self.segments[..self.n_segments]
    }
}

/// Mã lỗi **có tên** của parser (in nguyên văn trong `# uefi: fail-closed err=<mã>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElfError {
    /// Không phải ELF (magic/class/endian sai).
    NotElf,
    /// ELF32 hoặc big-endian.
    UnsupportedClass,
    /// `e_type` khác `ET_EXEC`.
    NotExecutable,
    /// `e_machine` khác `EM_X86_64`.
    BadMachine,
    /// `e_ehsize`/`e_phentsize`/`e_phnum`/`e_phoff` hỏng.
    BadHeader,
    /// Không có `PT_LOAD` nào.
    NoLoad,
    /// Nhiều hơn [`MAX_SEGMENTS`].
    TooManySegments,
    /// Có `PT_DYNAMIC`/`PT_INTERP` (cần loader động — không có sau EBS).
    Dynamic,
    /// `p_offset + p_filesz` vượt kích thước tệp.
    SegmentOutOfFile,
    /// `p_memsz == 0`, `p_filesz > p_memsz`, `p_paddr != p_vaddr`, sai căn trang hoặc quá thấp.
    BadSegment,
    /// Hai segment chồng lấn (theo trang).
    SegmentOverlap,
    /// `e_entry` không nằm trong segment nào.
    EntryOutside,
    /// Dải ảnh vượt [`MAX_IMAGE_BYTES`].
    TooLarge,
}

impl ElfError {
    /// Mã chữ **ổn định** cho log/runner.
    pub const fn name(self) -> &'static str {
        match self {
            ElfError::NotElf => "elf-not-elf",
            ElfError::UnsupportedClass => "elf-class",
            ElfError::NotExecutable => "elf-not-exec",
            ElfError::BadMachine => "elf-machine",
            ElfError::BadHeader => "elf-header",
            ElfError::NoLoad => "elf-no-load",
            ElfError::TooManySegments => "elf-too-many-segments",
            ElfError::Dynamic => "elf-dynamic",
            ElfError::SegmentOutOfFile => "elf-seg-out-of-file",
            ElfError::BadSegment => "elf-seg-bad",
            ElfError::SegmentOverlap => "elf-seg-overlap",
            ElfError::EntryOutside => "elf-entry-outside",
            ElfError::TooLarge => "elf-too-large",
        }
    }
}

/// Đọc `u16` little-endian tại `off`; `None` nếu vượt biên (không panic).
fn rd_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

/// Đọc `u32` little-endian tại `off`; `None` nếu vượt biên.
fn rd_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Đọc `u64` little-endian tại `off`; `None` nếu vượt biên.
fn rd_u64(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off.checked_add(8)?)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

/// Parse + kiểm **toàn bộ** ảnh ELF64 của kernel.
///
/// Thứ tự kiểm là **cố định** (header → segment → sắp xếp → chồng lấn → entry) để log lỗi tất
/// định giữa các lần chạy.
pub fn parse(file: &[u8]) -> Result<Image, ElfError> {
    parse_for(file, EM_X86_64)
}

/// Như [`parse`] nhưng ghim `e_machine` của arch sẽ chạy ảnh (`EM_X86_64`/`EM_AARCH64`).
pub fn parse_for(file: &[u8], machine: u16) -> Result<Image, ElfError> {
    // 1. Nhận dạng ELF64 little-endian.
    if file.len() < 64 || file.first_chunk::<4>() != Some(b"\x7fELF") {
        return Err(ElfError::NotElf);
    }
    let class = file.get(4).copied();
    let data = file.get(5).copied();
    if class != Some(2) || data != Some(1) {
        return Err(ElfError::UnsupportedClass);
    }
    // 2. Header: loại ảnh + arch.
    let e_type = rd_u16(file, 16).ok_or(ElfError::BadHeader)?;
    let e_machine = rd_u16(file, 18).ok_or(ElfError::BadHeader)?;
    if e_type != ET_EXEC {
        return Err(ElfError::NotExecutable);
    }
    if e_machine != machine {
        return Err(ElfError::BadMachine);
    }
    // 3. Bảng program header.
    let e_entry = rd_u64(file, 24).ok_or(ElfError::BadHeader)?;
    let e_phoff = rd_u64(file, 32).ok_or(ElfError::BadHeader)?;
    let e_phentsize = rd_u16(file, 54).ok_or(ElfError::BadHeader)?;
    let e_phnum = rd_u16(file, 56).ok_or(ElfError::BadHeader)?;
    if e_phentsize as usize != 56 || e_phnum == 0 {
        return Err(ElfError::BadHeader);
    }
    if e_phnum as usize > MAX_SEGMENTS {
        return Err(ElfError::TooManySegments);
    }
    let phoff = usize::try_from(e_phoff).map_err(|_| ElfError::BadHeader)?;
    let phnum = e_phnum as usize;
    let ph_end = phnum
        .checked_mul(56)
        .and_then(|n| phoff.checked_add(n))
        .ok_or(ElfError::BadHeader)?;
    if ph_end > file.len() {
        return Err(ElfError::BadHeader);
    }
    // 4. Từng program header.
    let mut segments = [Segment {
        offset: 0,
        paddr: 0,
        filesz: 0,
        memsz: 0,
    }; MAX_SEGMENTS];
    let mut n = 0usize;
    for i in 0..phnum {
        let base = phoff + i * 56;
        let p_type = rd_u32(file, base).ok_or(ElfError::BadHeader)?;
        if p_type == PT_DYNAMIC || p_type == PT_INTERP {
            return Err(ElfError::Dynamic);
        }
        if p_type != PT_LOAD {
            continue;
        }
        let p_offset = rd_u64(file, base + 8).ok_or(ElfError::BadHeader)?;
        let p_vaddr = rd_u64(file, base + 16).ok_or(ElfError::BadHeader)?;
        let p_paddr = rd_u64(file, base + 24).ok_or(ElfError::BadHeader)?;
        let p_filesz = rd_u64(file, base + 32).ok_or(ElfError::BadHeader)?;
        let p_memsz = rd_u64(file, base + 40).ok_or(ElfError::BadHeader)?;
        // Liên kết tuyệt đối: `p_paddr == p_vaddr` (identity map của firmware).
        if p_paddr != p_vaddr
            || p_memsz == 0
            || p_filesz > p_memsz
            || p_paddr % PAGE_BYTES != 0
            || p_paddr < MIN_LOAD_PA
            || p_memsz > MAX_IMAGE_BYTES
            || p_paddr.checked_add(p_memsz).is_none()
        {
            return Err(ElfError::BadSegment);
        }
        // `p_offset + p_filesz` phải nằm trong tệp (không đọc ngoài biên).
        let off = usize::try_from(p_offset).map_err(|_| ElfError::SegmentOutOfFile)?;
        let end = p_filesz
            .checked_add(p_offset)
            .ok_or(ElfError::SegmentOutOfFile)?;
        // **`KT-677` (P2-2)** — kiểm biên **kể cả** `p_filesz == 0` (nếu không, `dst.add(p_offset)`
        // với `p_offset` ngoài biên là UB theo tiền điều kiện `ptr::add`, dù copy dài 0).
        // `p_filesz == 0` cho phép `p_offset == file.len()` (segment BSS thuần).
        if off > file.len() || end > file.len() as u64 {
            return Err(ElfError::SegmentOutOfFile);
        }
        segments[n] = Segment {
            offset: p_offset,
            paddr: p_paddr,
            filesz: p_filesz,
            memsz: p_memsz,
        };
        n += 1;
    }
    if n == 0 {
        return Err(ElfError::NoLoad);
    }
    // 5. Sắp xếp theo `paddr` (chèn — n <= 8) rồi kiểm chồng lấn theo **trang** (loader cấp
    //    trang nguyên, nên hai segment chung trang vẫn ghi đè nhau).
    let mut i = 1usize;
    while i < n {
        let mut j = i;
        while j > 0 && segments[j - 1].paddr > segments[j].paddr {
            segments.swap(j - 1, j);
            j -= 1;
        }
        i += 1;
    }
    let mut k = 1usize;
    while k < n {
        // **`KT-677` (P2-1)** — làm tròn lên **có kiểm tràn**: `end().div_ceil(PAGE)*PAGE` tràn
        // `u64` ở release (overflow-checks tắt) ⇒ wrap 0 ⇒ hai segment chồng lấn lọt qua.
        let prev_end = segments[k - 1]
            .paddr
            .checked_add(segments[k - 1].memsz)
            .ok_or(ElfError::BadSegment)?;
        let rounded = prev_end
            .checked_add(PAGE_BYTES - 1)
            .map(|v| v / PAGE_BYTES * PAGE_BYTES)
            .ok_or(ElfError::BadSegment)?;
        if segments[k].paddr < rounded {
            return Err(ElfError::SegmentOverlap);
        }
        k += 1;
    }
    // 6. Dải ảnh + entry.
    let load_pa = segments[0].paddr;
    let last_end = segments[n - 1].end();
    let span_bytes = last_end - load_pa;
    if span_bytes == 0 || span_bytes > MAX_IMAGE_BYTES {
        return Err(ElfError::TooLarge);
    }
    if !segments[..n].iter().any(|s| s.contains(e_entry)) {
        return Err(ElfError::EntryOutside);
    }
    Ok(Image {
        entry: e_entry,
        segments,
        n_segments: n,
        load_pa,
        span_bytes,
    })
}
