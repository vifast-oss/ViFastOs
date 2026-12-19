// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_std]
#![no_main]
extern crate alloc;
use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::panic::PanicInfo;
use core::ptr;
use core::sync::atomic::{AtomicUsize, Ordering};

const ARENA_BYTES: usize = 64 * 1024;
struct Arena(UnsafeCell<[u8; ARENA_BYTES]>);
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
        unsafe { (ARENA.0.get() as *mut u8).add(start) }
    }
}
unsafe impl GlobalAlloc for Bump {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 { self.bump(layout) }
    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {}
}
#[global_allocator]
static ALLOC: Bump = Bump;
#[panic_handler]
fn panic(_info: &PanicInfo) -> ! { loop {} }

#[no_mangle]
pub extern "C" fn _start() -> ! {
    use alloc::string::String;
    use alloc::vec::Vec;
    let mut v: Vec<u32> = Vec::new();
    v.push(1);
    let mut s = String::new();
    s.push('a');
    let n = s.len() + v.len();
    unsafe { ptr::write_volatile(ptr::addr_of_mut!(SINK), n) };
    loop {}
}
static mut SINK: usize = 0;
