// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-461** — nạp `\EFI\VIFAST\KERNEL.ELF` từ ESP bằng `EFI_SIMPLE_FILE_SYSTEM_PROTOCOL`.
//!
//! Trình tự (mọi bước **fail-closed có tên** — lỗi ⇒ stub in `# uefi: fail-closed err=<mã>` và
//! thoát QEMU, **không** nhảy vào rác):
//!
//! 1. `ImageHandle` → `EFI_LOADED_IMAGE_PROTOCOL` → `DeviceHandle` của ESP;
//! 2. `HandleProtocol` → `EFI_SIMPLE_FILE_SYSTEM_PROTOCOL` → `OpenVolume` → volume gốc;
//! 3. `Open("\EFI\VIFAST\KERNEL.ELF", READ)` → `GetInfo` (lấy `FileSize`) → `Read` **đủ** byte
//!    vào đệm tĩnh 2 MiB (không `AllocatePool` — một đường cấp phát duy nhất là `AllocatePages`);
//! 4. [`crate::elf::parse`] kiểm ảnh (`EM_X86_64`, `ET_EXEC`, `PT_LOAD` identity, không dynamic);
//! 5. từng `PT_LOAD`: `AllocatePages(AllocateAddress, EfiLoaderCode)` **đúng `p_paddr`** rồi
//!    zero `p_memsz` + chép `p_filesz`. Vì kernel liên kết tuyệt đối, nạp lệch địa chỉ là lỗi —
//!    stub **từ chối** chứ không "nạp đại rồi hy vọng".
//!
//! Đệm tệp là `static` trong ảnh `.efi` (vùng `EfiLoaderCode/Data` do firmware cấp): chỉ dùng
//! **trước** `ExitBootServices` để chép vào các trang `EfiLoaderCode` riêng; sau EBS không còn
//! ai đọc nó.

use core::ffi::c_void;

use crate::efi::{
    BootServices, FileInfoHeader, FileProtocol, LoadedImageProtocol, SimpleFileSystemProtocol,
    ALLOCATE_ADDRESS, EFI_FILE_MODE_READ, EFI_LOADER_CODE, EFI_SUCCESS, FILE_INFO_GUID,
    LOADED_IMAGE_PROTOCOL_GUID, SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
};
use crate::elf::{self, Image};

/// Trần kích thước tệp kernel chấp nhận (4 MiB) — ảnh UEFI hiện tại < 256 KiB.
pub const KERNEL_FILE_MAX: usize = 4 * 1024 * 1024;

/// Đường dẫn kernel trên ESP (UTF-16, có NUL) — cùng một nguồn với `run.sh`.
pub const KERNEL_PATH_ASCII: &str = "\\EFI\\VIFAST\\KERNEL.ELF";

/// Dựng mảng UTF-16 từ chuỗi ASCII lúc biên dịch (không cấp phát).
const fn build_path() -> [u16; 23] {
    let src = KERNEL_PATH_ASCII.as_bytes();
    let mut out = [0u16; 23];
    let mut i = 0usize;
    while i < src.len() {
        out[i] = src[i] as u16;
        i += 1;
    }
    out
}

/// Đường dẫn UTF-16 kết thúc NUL cho `EFI_FILE_PROTOCOL::Open`.
static KERNEL_PATH: [u16; 23] = build_path();

/// Đường dẫn UTF-16 đã dựng (test host đối chiếu với `KERNEL_PATH_ASCII`).
pub fn kernel_path() -> &'static [u16] {
    &KERNEL_PATH
}

/// Đệm đọc cả tệp kernel — `static` (không dùng `AllocatePool`).
static mut FILE_BUF: [u8; KERNEL_FILE_MAX] = [0; KERNEL_FILE_MAX];
/// Đệm `GetInfo` (1 KiB: đủ cho `EFI_FILE_INFO` + tên tệp).
static mut INFO_BUF: [u8; 1024] = [0; 1024];

/// Lỗi nạp **có tên** (in trong `# uefi: fail-closed err=<mã> code=0x23`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// Không lấy được `EFI_LOADED_IMAGE_PROTOCOL`.
    NoLoadedImage,
    /// Không lấy được `EFI_SIMPLE_FILE_SYSTEM_PROTOCOL` từ `DeviceHandle`.
    NoFileSystem,
    /// `OpenVolume` thất bại.
    OpenVolume,
    /// Không mở được `\EFI\VIFAST\KERNEL.ELF` (thiếu tệp/đường dẫn sai).
    OpenKernel,
    /// Tệp rỗng hoặc lớn hơn [`KERNEL_FILE_MAX`].
    KernelTooBig,
    /// `GetInfo`/`Read` thất bại hoặc đọc thiếu byte.
    ReadKernel,
    /// `AllocatePages` thất bại.
    Allocate,
    /// `AllocateAddress` cấp **sai** địa chỉ (kernel không thể chạy lệch).
    AllocateAddress,
    /// Ảnh ELF không hợp lệ — mã con từ [`elf::ElfError`].
    Elf(elf::ElfError),
}

impl LoadError {
    /// Mã chữ **ổn định**.
    pub const fn name(self) -> &'static str {
        match self {
            LoadError::NoLoadedImage => "no-loaded-image",
            LoadError::NoFileSystem => "no-file-system",
            LoadError::OpenVolume => "open-volume",
            LoadError::OpenKernel => "open-kernel",
            LoadError::KernelTooBig => "kernel-too-big",
            LoadError::ReadKernel => "read-kernel",
            LoadError::Allocate => "allocate",
            LoadError::AllocateAddress => "allocate-address",
            LoadError::Elf(e) => e.name(),
        }
    }
}

/// Lấy protocol `T` từ `handle`; lỗi mang tên `missing` khi firmware không có.
///
/// # Safety
/// `bs` phải là `BootServices` còn hiệu lực (trước `ExitBootServices`) và `guid`/`handle` do
/// firmware cấp.
unsafe fn protocol<T>(
    bs: *mut BootServices,
    handle: usize,
    guid: *const [u8; 16],
    missing: LoadError,
) -> Result<*mut T, LoadError> {
    let mut iface: *mut c_void = core::ptr::null_mut();
    // SAFETY: `bs` hợp lệ (điều kiện hàm); `iface` là ô nhớ cục bộ sống tới hết lời gọi.
    let status = unsafe { ((*bs).handle_protocol)(handle, guid, &mut iface) };
    if status != EFI_SUCCESS || iface.is_null() {
        return Err(missing);
    }
    Ok(iface.cast::<T>())
}

/// Đọc **đủ** `want` byte từ `file` vào `dst` (vòng `Read`, dừng khi đủ — `Read` được phép trả
/// ít hơn yêu cầu).
///
/// # Safety
/// `file` là `EFI_FILE_PROTOCOL` hợp lệ; `dst` đủ `want` byte ghi được.
unsafe fn read_exact(file: *mut FileProtocol, dst: *mut u8, want: usize) -> Result<(), LoadError> {
    let mut done = 0usize;
    while done < want {
        let mut n = want - done;
        // SAFETY: `file` hợp lệ; `dst.add(done)` đủ `n` byte (điều kiện hàm).
        let status = unsafe { ((*file).read)(file, &mut n, dst.add(done).cast::<c_void>()) };
        if status != EFI_SUCCESS || n == 0 || n > want - done {
            return Err(LoadError::ReadKernel);
        }
        done += n;
    }
    Ok(())
}

/// Nạp + kiểm ảnh kernel từ ESP; trả [`Image`] đã cấp trang và chép xong.
///
/// # Safety
/// `bs` phải còn hiệu lực (trước `ExitBootServices`); `image` là `ImageHandle` firmware truyền
/// cho `efi_main`.
pub unsafe fn load(bs: *mut BootServices, image: usize, machine: u16) -> Result<Image, LoadError> {
    // 1. LoadedImage → DeviceHandle (handle có SimpleFileSystem của ESP).
    // SAFETY: `bs` hợp lệ (điều kiện hàm).
    let li = unsafe {
        protocol::<LoadedImageProtocol>(
            bs,
            image,
            &LOADED_IMAGE_PROTOCOL_GUID,
            LoadError::NoLoadedImage,
        )?
    };
    // SAFETY: `li` là protocol hợp lệ do firmware trả.
    let device = unsafe { (*li).device_handle };
    // 2. SimpleFileSystem → OpenVolume.
    // SAFETY: `bs` hợp lệ.
    let sfs = unsafe {
        protocol::<SimpleFileSystemProtocol>(
            bs,
            device,
            &SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
            LoadError::NoFileSystem,
        )?
    };
    let mut root: *mut FileProtocol = core::ptr::null_mut();
    // SAFETY: `sfs` hợp lệ; `root` là ô nhớ cục bộ.
    if unsafe { ((*sfs).open_volume)(sfs, &mut root) } != EFI_SUCCESS || root.is_null() {
        return Err(LoadError::OpenVolume);
    }
    // 3. Mở tệp kernel.
    let mut file: *mut FileProtocol = core::ptr::null_mut();
    // SAFETY: `root` hợp lệ; `KERNEL_PATH` là mảng UTF-16 tĩnh kết thúc NUL.
    let status =
        unsafe { ((*root).open)(root, &mut file, KERNEL_PATH.as_ptr(), EFI_FILE_MODE_READ, 0) };
    if status != EFI_SUCCESS || file.is_null() {
        return Err(LoadError::OpenKernel);
    }
    // 3b. GetInfo → FileSize.
    let info_ptr = core::ptr::addr_of_mut!(INFO_BUF).cast::<c_void>();
    let mut info_len = 1024usize;
    // SAFETY: `file` hợp lệ; đệm `INFO_BUF` 1 KiB ghi được.
    let status = unsafe { ((*file).get_info)(file, &FILE_INFO_GUID, &mut info_len, info_ptr) };
    if status != EFI_SUCCESS || info_len < core::mem::size_of::<FileInfoHeader>() {
        // SAFETY: đóng handle mở được; không dùng lại.
        // SAFETY: `file` là handle đã mở thành công.
        unsafe {
            ((*file).close)(file);
        }
        return Err(LoadError::ReadKernel);
    }
    // SAFETY: `GetInfo` vừa ghi `FileInfoHeader` (>= 24 byte) vào `INFO_BUF`.
    let hdr = unsafe { core::ptr::read_unaligned(info_ptr.cast::<FileInfoHeader>()) };
    let size = hdr.file_size;
    if size == 0 || size > KERNEL_FILE_MAX as u64 {
        // SAFETY: đóng handle.
        // SAFETY: `file` là handle đã mở thành công.
        unsafe {
            ((*file).close)(file);
        }
        return Err(LoadError::KernelTooBig);
    }
    let want = size as usize;
    // SAFETY: đệm tĩnh 4 MiB, `want <= KERNEL_FILE_MAX`.
    let dst = core::ptr::addr_of_mut!(FILE_BUF).cast::<u8>();
    // SAFETY: `file` hợp lệ; `dst` đủ `want` byte.
    let read = unsafe { read_exact(file, dst, want) };
    // SAFETY: đóng handle sau khi đọc xong.
    // SAFETY: `file` là handle đã mở thành công.
    unsafe {
        ((*file).close)(file);
    }
    read?;
    // 4. Kiểm ELF (đọc từ đệm tĩnh — `slice::from_raw_parts` chỉ trong lời gọi).
    // SAFETY: `dst` trỏ tới `want` byte vừa đọc; không ai ghi đồng thời (single-thread boot).
    let bytes = unsafe { core::slice::from_raw_parts(dst, want) };
    let img = elf::parse_for(bytes, machine).map_err(LoadError::Elf)?;
    // 5. Cấp trang đúng `p_paddr` + zero `p_memsz` + chép `p_filesz`.
    let mut i = 0usize;
    while i < img.n_segments {
        let seg = img.segments[i];
        let pages = seg.memsz.div_ceil(elf::PAGE_BYTES) as usize;
        let mut addr = seg.paddr;
        // SAFETY: `bs` hợp lệ; `addr` là ô nhớ cục bộ mang địa chỉ yêu cầu.
        let status =
            unsafe { ((*bs).allocate_pages)(ALLOCATE_ADDRESS, EFI_LOADER_CODE, pages, &mut addr) };
        if status != EFI_SUCCESS {
            return Err(LoadError::Allocate);
        }
        if addr != seg.paddr {
            return Err(LoadError::AllocateAddress);
        }
        let base = seg.paddr as *mut u8;
        // SAFETY: `AllocatePages` vừa cấp `pages` trang tại `seg.paddr` (đã kiểm khớp), nên
        // `[base, base + memsz)` ghi được; `dst + offset..+filesz` nằm trong tệp đã đọc (parser
        // đã kiểm `offset + filesz <= len`).
        unsafe {
            core::ptr::write_bytes(base, 0, seg.memsz as usize);
            core::ptr::copy_nonoverlapping(dst.add(seg.offset as usize), base, seg.filesz as usize);
        }
        i += 1;
    }
    Ok(img)
}
