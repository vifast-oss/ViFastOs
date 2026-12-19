// SPDX-License-Identifier: MIT OR Apache-2.0
//! KT-878: run the no_std engine on the real guest desktop free-list allocator
//! (v2/user/runtime/freelist.rs, KT-862) with a 64 KiB arena on the host.

#[path = "../../../../../user/runtime/freelist.rs"]
mod freelist;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use freelist::{Heap, Memory, Stats, WORD};
use vfk_core::{transform_str, Composer, ToneStyle, TransformOptions, TELEX, VNI};

const MAX_CAP: usize = 256 * 1024;
const WORDS: usize = MAX_CAP / WORD;

extern "C" {
    fn getenv(name: *const u8) -> *const u8;
}

/// Arena capacity for this run, read from the environment without allocating
/// (std startup allocates before `main`, so the global allocator must configure itself lazily).
fn heap_cap() -> usize {
    static NAME: &[u8] = b"KT878_HEAP_CAP\0";
    let mut cap = 64 * 1024;
    // SAFETY: NAME is NUL-terminated; getenv returns a valid NUL-terminated C string or NULL.
    unsafe {
        let p = getenv(NAME.as_ptr());
        if !p.is_null() {
            let mut n = 0usize;
            let mut i = 0usize;
            loop {
                let b = *p.add(i);
                if b == 0 {
                    break;
                }
                if !b.is_ascii_digit() {
                    n = 0;
                    break;
                }
                n = n.saturating_mul(10).saturating_add((b - b'0') as usize);
                i += 1;
            }
            if n >= 4096 && n <= MAX_CAP {
                cap = n;
            }
        }
    }
    cap & !(WORD - 1)
}

static FAILS: AtomicUsize = AtomicUsize::new(0);
static SPILL_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static SPILL_BYTES: AtomicUsize = AtomicUsize::new(0);

struct Store {
    heap: Option<Heap>,
    words: [usize; WORDS],
}
struct SyncStore(std::cell::UnsafeCell<Store>);
// SAFETY: single-threaded harness.
unsafe impl Sync for SyncStore {}
static STORE: SyncStore = SyncStore(std::cell::UnsafeCell::new(Store { heap: None, words: [0; WORDS] }));

struct Mem<'a> {
    words: &'a mut [usize],
}
impl Memory for Mem<'_> {
    fn words(&self) -> usize {
        self.words.len()
    }
    fn load_word(&self, index: usize) -> Option<usize> {
        self.words.get(index).copied()
    }
    fn store_word(&mut self, index: usize, value: usize) -> bool {
        match self.words.get_mut(index) {
            Some(w) => {
                *w = value;
                true
            }
            None => false,
        }
    }
    fn zero(&mut self, offset: usize, len: usize) -> bool {
        let end = match offset.checked_add(len) {
            Some(e) => e,
            None => return false,
        };
        if end > self.words.len() * WORD {
            return false;
        }
        // SAFETY: bounds checked above; byte view of the word array.
        unsafe {
            let p = (self.words.as_mut_ptr() as *mut u8).add(offset);
            std::ptr::write_bytes(p, 0, len);
        }
        true
    }
}

fn stats() -> Option<Stats> {
    // SAFETY: single-threaded; immutable access while no allocation is in progress.
    unsafe {
        let store = &mut *STORE.0.get();
        let Store { heap, words } = store;
        let mut mem = Mem { words: &mut words[..] };
        heap.as_ref()?.stats(&mem)
    }
}

struct GuestAlloc;
unsafe impl GlobalAlloc for GuestAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let store = &mut *STORE.0.get();
        let Store { heap, words } = store;
        let base = words.as_ptr() as usize;
        if heap.is_none() {
            *heap = Some(Heap::new(base, heap_cap()).expect("arena"));
        }
        let mut mem = Mem { words: &mut words[..] };
        let h = heap.as_mut().unwrap();
        match h.alloc(&mut mem, layout.size(), layout.align()) {
            Some(off) => (base + off) as *mut u8,
            None => {
                FAILS.fetch_add(1, Ordering::Relaxed);
                SPILL_ALLOCS.fetch_add(1, Ordering::Relaxed);
                SPILL_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
                System.alloc(layout)
            }
        }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let store = &mut *STORE.0.get();
        let Store { heap, words } = store;
        let base = words.as_ptr() as usize;
        if heap.is_none() {
            *heap = Some(Heap::new(base, heap_cap()).expect("arena"));
        }
        let mut mem = Mem { words: &mut words[..] };
        let h = heap.as_mut().unwrap();
        match h.alloc_zeroed(&mut mem, layout.size(), layout.align()) {
            Some(off) => (base + off) as *mut u8,
            None => {
                FAILS.fetch_add(1, Ordering::Relaxed);
                SPILL_ALLOCS.fetch_add(1, Ordering::Relaxed);
                SPILL_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
                System.alloc_zeroed(layout)
            }
        }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let addr = ptr as usize;
        let store = &mut *STORE.0.get();
        let Store { heap, words } = store;
        let base = words.as_ptr() as usize;
        let cap = heap.as_ref().map(|h| h.capacity()).unwrap_or(0);
        if addr >= base && addr < base + cap {
            let mut mem = Mem { words: &mut words[..] };
            if let Some(h) = heap.as_mut() {
                h.dealloc(&mut mem, addr - base);
            }
        } else {
            System.dealloc(ptr, layout);
        }
    }
}
#[global_allocator]
static ALLOC: GuestAlloc = GuestAlloc;

fn show(label: &str) {
    let s = stats();
    let f = FAILS.load(Ordering::Relaxed);
    let sa = SPILL_ALLOCS.load(Ordering::Relaxed);
    let sb = SPILL_BYTES.load(Ordering::Relaxed);
    match s {
        Some(s) => println!(
            "{label:<34} used={:<6} high_water={:<6} blocks={:<5} free_blocks={:<5} allocs={:<6} deallocs={:<6} splits={:<5} coalesces={:<5} largest_free={:<5} FAILS={f} spill_allocs={sa} spill_bytes={sb}",
            s.used, s.high_water, s.blocks, s.free_blocks, s.allocations, s.deallocations, s.splits, s.coalesces, s.largest_free
        ),
        None => println!("{label:<34} no stats (heap not initialized) FAILS={f} spill_allocs={sa} spill_bytes={sb}"),
    }
}

fn opts() -> TransformOptions {
    TransformOptions { tone_style: ToneStyle::Old, ..Default::default() }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let sim: usize = if args.get(1).map(|s| s.as_str()) == Some("--sim") {
        args.get(2).map(|s| s.parse().unwrap()).unwrap_or(0)
    } else {
        0
    };
    let stats0 = stats();
    println!(
        "guest freelist allocator: arena={} B; engine=vk-core+vi-syllable no_std; sim filler={sim} B",
        stats0.as_ref().map(|s| s.capacity).unwrap_or(0)
    );
    show("start (harness runtime)");
    let mut filler: Vec<u8> = Vec::new();
    if sim > 0 {
        filler = Vec::with_capacity(sim);
        filler.resize(sim, 0u8);
        std::hint::black_box(filler.as_ptr());
        show("after filler allocation");
    }

    // cold start: first engine call initializes the lazy vi-syllable tables
    {
        let o = opts();
        let r = transform_str("a", &TELEX, &o, false);
        std::hint::black_box(r.text.len());
    }
    show("after cold transform_str(a)");

    // word sessions (per-key preedit + commit)
    for (im, keys, expect) in [
        (&TELEX as &'static vfk_core::InputMethodSpec, "tieengs", "tiếng"),
        (&TELEX, "thuowng", "thương"),
        (&TELEX, "nguowif", "người"),
        (&TELEX, "Vieejt", "Việt"),
        (&VNI, "Vie65t", "Việt"),
        (&VNI, "Vie65t", "Việt"),
    ] {
        let o = opts();
        let mut c = Composer::new(im, o);
        for k in keys.chars() {
            c.push(k);
            let r = c.result(false);
            std::hint::black_box(r.text.len());
        }
        let r = c.result(true);
        std::hint::black_box(r.text == expect);
        drop(r);
        drop(c);
    }
    show("after word sessions (composer live)");

    // worst-case 13-key and 24-key active composer (raw/composer stays alive)
    for keys in ["nguyennguyen", "aaaaaaaaaaaaaaaaaaaaaaaa"] {
        let o = opts();
        let mut c = Composer::new(&TELEX, o);
        for k in keys.chars() {
            c.push(k);
            let r = c.result(false);
            std::hint::black_box(r.text.len());
        }
        let r = c.result(true);
        std::hint::black_box(r.text.len());
        show(&format!("active Composer {} keys", keys.len()));
        drop(r);
        drop(c);
    }
    show("after composer drops");

    // 100-key runaway composer: raw Vec grows without state growth after MAX_RAW
    {
        let o = opts();
        let mut c = Composer::new(&TELEX, o);
        for _ in 0..100 {
            c.push('a');
        }
        let r = c.result(true);
        std::hint::black_box(r.text.len());
        show("100-key runaway Composer (live)");
        drop(r);
        drop(c);
    }
    show("end");
    println!("FINAL FAILS={} spill_allocs={} spill_bytes={}", FAILS.load(Ordering::Relaxed), SPILL_ALLOCS.load(Ordering::Relaxed), SPILL_BYTES.load(Ordering::Relaxed));
    std::hint::black_box(filler.as_mut_ptr());
}
