// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_std]
#![no_main]

extern crate alloc;

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::panic::PanicInfo;
use core::ptr;
use core::sync::atomic::{AtomicUsize, Ordering};

use vfk_core::{
    diff, transform_str, Composer, InputMethodSpec, Status, ToneStyle, TransformOptions, TELEX, VNI,
};

const ARENA_BYTES: usize = 64 * 1024;

struct Arena(UnsafeCell<[u8; ARENA_BYTES]>);
// SAFETY: single-threaded spike; only the bump allocator touches ARENA.
unsafe impl Sync for Arena {}
static ARENA: Arena = Arena(UnsafeCell::new([0u8; ARENA_BYTES]));
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Bump;
impl Bump {
    fn bump(&self, layout: Layout) -> *mut u8 {
        let align = layout.align().max(1);
        let cur = NEXT.load(Ordering::Relaxed);
        let start = (cur + align - 1) & !(align - 1);
        let end = match start.checked_add(layout.size()) {
            Some(end) if end <= ARENA_BYTES => end,
            _ => return ptr::null_mut(),
        };
        NEXT.store(end, Ordering::Relaxed);
        // SAFETY: `start < ARENA_BYTES` and `ARENA` is a static array.
        unsafe { (ARENA.0.get() as *mut u8).add(start) }
    }
}
unsafe impl GlobalAlloc for Bump {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.bump(layout)
    }
    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {}
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = self.bump(layout);
        if !p.is_null() {
            // SAFETY: the bump allocator never hands out overlapping live ranges.
            unsafe { ptr::write_bytes(p, 0, layout.size()) };
        }
        p
    }
}

#[global_allocator]
static ALLOC: Bump = Bump;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

static mut OUT_LEN: usize = 0;
static mut OUT_BYTES: [u8; 64] = [0u8; 64];

fn record(bytes: &[u8]) {
    let n = bytes.len().min(64);
    // SAFETY: single-threaded; `OUT_*` is only written from `_start`.
    unsafe {
        OUT_BYTES[..n].copy_from_slice(&bytes[..n]);
        OUT_LEN = n;
    }
}

fn exercise(im: &'static InputMethodSpec, keys: &str) {
    let opts = TransformOptions { tone_style: ToneStyle::Old, ..Default::default() };
    let mut c = Composer::new(im, opts);
    for ch in keys.chars() {
        c.push(ch);
        let r = c.result(false);
        record(r.text.as_bytes());
        let _ = r.status == Status::Invalid && r.restored;
    }
    let raw: alloc::vec::Vec<char> = c.raw().to_vec();
    let _ = raw.len();
    let r = c.result(true);
    record(r.text.as_bytes());
    c.pop();
    let one = transform_str(keys, im, &opts, true);
    let edit = diff(&one.text, &r.text);
    let _ = edit.delete_before;
    let _ = edit.insert.len();
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    exercise(&TELEX, "tieengs");
    exercise(&VNI, "Vie65t");
    // SAFETY: single-threaded static access, keeps the measurement results observable.
    unsafe {
        let sink = OUT_LEN + OUT_BYTES[0] as usize;
        ptr::write_volatile(&raw mut OUT_LEN, sink);
    }
    loop {}
}
