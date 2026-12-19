// SPDX-License-Identifier: MIT OR Apache-2.0
//! KT-885 spike harness (host, aarch64; reuse of KT-878 harness): heap/conformance measurement for the
//! no_std configuration of vfk-core + vi-syllable (default-features = false).
//!
//! Not a product artifact. It links the upstream crates from the KT-885 ViFastKey worktree.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use vfk_core::{
    transform_str, Composer, InputMethodSpec, ToneStyle, TransformOptions, TELEX, VNI,
};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicUsize = AtomicUsize::new(0);

struct Counting;

#[inline]
fn record_alloc(size: usize) {
    let live = LIVE.fetch_add(size, Ordering::Relaxed) + size;
    TOTAL.fetch_add(size, Ordering::Relaxed);
    COUNT.fetch_add(1, Ordering::Relaxed);
    PEAK.fetch_max(live, Ordering::Relaxed);
}

#[inline]
fn record_dealloc(size: usize) {
    LIVE.fetch_sub(size, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            record_alloc(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc_zeroed(layout);
        if !p.is_null() {
            record_alloc(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        record_dealloc(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = System.realloc(ptr, layout, new_size);
        if !p.is_null() {
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
            let live = LIVE.fetch_add(new_size, Ordering::Relaxed) + new_size;
            TOTAL.fetch_add(new_size, Ordering::Relaxed);
            COUNT.fetch_add(1, Ordering::Relaxed);
            PEAK.fetch_max(live, Ordering::Relaxed);
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

#[derive(Clone, Copy, Debug)]
struct Snap {
    live: usize,
    peak: usize,
    total: usize,
    count: usize,
}

fn snap() -> Snap {
    Snap {
        live: LIVE.load(Ordering::Relaxed),
        peak: PEAK.load(Ordering::Relaxed),
        total: TOTAL.load(Ordering::Relaxed),
        count: COUNT.load(Ordering::Relaxed),
    }
}

fn reset_peak() {
    PEAK.store(LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
}

/// Run `f` with allocation accounting relative to the live bytes at entry, without
/// allocating in the harness before the closing snapshot.
fn measure<R>(f: impl FnOnce() -> R) -> (R, Snap, Snap) {
    let before = snap();
    reset_peak();
    let out = f();
    let after = snap();
    (out, before, after)
}

fn opts() -> TransformOptions {
    TransformOptions { tone_style: ToneStyle::Old, ..Default::default() }
}

fn im_by_name(name: &str) -> &'static InputMethodSpec {
    match name {
        "telex" => &TELEX,
        "vni" => &VNI,
        "simple_telex" => InputMethodSpec::by_name("simple_telex").unwrap(),
        other => panic!("unsupported im {other}"),
    }
}

fn print_op(label: &str, before: &Snap, after: &Snap, base: usize) {
    let live_delta = after.live as isize - before.live as isize;
    let peak_delta = after.peak as isize - before.live as isize;
    let bytes = after.total - before.total;
    let count = after.count - before.count;
    println!(
        "  {label:<32} allocs={count:<3} bytes={bytes:<5} live_delta={live_delta:<+6} peak_delta={peak_delta:<+6} live_vs_base={:<+6}",
        after.live as isize - base as isize
    );
}

fn cold_start() -> usize {
    println!("== cold start: first engine call (spell_check=default=true) ==");
    let base = LIVE.load(Ordering::Relaxed);
    let (r, before, after) = measure(|| {
        let r = transform_str("a", &TELEX, &opts(), false);
        r.text.len()
    });
    println!(
        "  transform_str(\"a\") -> len={} allocs={} bytes={} live_after_delta={} peak_delta={}",
        r,
        after.count - before.count,
        after.total - before.total,
        after.live as isize - base as isize,
        after.peak as isize - base as isize
    );
    after.live - base
}

fn composer_session(label: &str, im: &'static InputMethodSpec, keys: &str, expect: &str) {
    println!("== Composer session: {label} keys={keys:?} expect={expect:?} ==");
    let base = LIVE.load(Ordering::Relaxed);
    let o = opts();
    let (mut c, before, after) = measure(|| Composer::new(im, o));
    print_op("Composer::new", &before, &after, base);
    for (i, k) in keys.chars().enumerate() {
        let (r, before, after) = measure(|| {
            c.push(k);
            let r = c.result(false);
            let len = r.text.len();
            (r.text, len)
        });
        print_op(&format!("push({k:?})[#{i}] + result(false)"), &before, &after, base);
        let _ = r.1;
    }
    let (final_res, before, after) = measure(|| c.result(true));
    print_op("result(true) [commit]", &before, &after, base);
    println!("  final text={:?} ok={} status={:?}", final_res.text, final_res.text == expect, final_res.status);
    let (_, before, after) = measure(|| drop(c));
    print_op("drop(Composer)", &before, &after, base);
    println!(
        "  end live_vs_base={} (engine state baseline; should be ~0 after drop)",
        after.live as isize - base as isize
    );
}

#[derive(Debug)]
struct OptionsRow {
    tone_style: String,
    spell_check: bool,
    w_as_u: bool,
    bracket_keys: bool,
    quick_telex: bool,
    allow_coda_k: bool,
}

fn parse_opts(op: &serde_json::Value) -> OptionsRow {
    OptionsRow {
        tone_style: op["tone_style"].as_str().unwrap().to_string(),
        spell_check: op["spell_check"].as_bool().unwrap(),
        w_as_u: op["w_as_u"].as_bool().unwrap(),
        bracket_keys: op["bracket_keys"].as_bool().unwrap(),
        quick_telex: op["quick_telex"].as_bool().unwrap(),
        allow_coda_k: op["allow_coda_k"].as_bool().unwrap_or(false),
    }
}

fn to_transform_options(o: &OptionsRow) -> TransformOptions {
    TransformOptions {
        tone_style: if o.tone_style == "new" { ToneStyle::New } else { ToneStyle::Old },
        spell_check: o.spell_check,
        w_as_u: o.w_as_u,
        bracket_keys: o.bracket_keys,
        quick_telex: o.quick_telex,
        allow_coda_k: o.allow_coda_k,
    }
}

fn conformance(path: &str) -> Result<(), String> {
    println!("== conformance/core.jsonl (telex+vni subset), no_std-configured engine ==");
    let text = std::fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let mut total = 0usize;
    let mut str_pass = 0usize;
    let mut str_fail = 0usize;
    let mut comp_pass = 0usize;
    let mut comp_fail = 0usize;
    let mut max_peak_delta = 0usize;
    let mut max_result_len = 0usize;
    let mut max_keys = 0usize;
    let mut fails: Vec<String> = Vec::new();
    let mut comp_fails: Vec<String> = Vec::new();
    let start = Instant::now();
    let table_base = LIVE.load(Ordering::Relaxed);
    for line in lines {
        let v: serde_json::Value = serde_json::from_str(line).map_err(|e| format!("json: {e}"))?;
        let im = v["im"].as_str().unwrap();
        if im != "telex" && im != "vni" {
            continue;
        }
        let orow = parse_opts(&v["opts"]);
        let final_ = v["final"].as_bool().unwrap();
        let keys = v["keys"].as_str().unwrap().to_string();
        let expected = v["expected"].as_str().unwrap().to_string();
        let im_ref = im_by_name(im);
        let o = to_transform_options(&orow);
        total += 1;
        max_keys = max_keys.max(keys.chars().count());

        // 1) transform_str path
        let base = LIVE.load(Ordering::Relaxed);
        reset_peak();
        let got_str = {
            let r = transform_str(&keys, im_ref, &o, final_);
            let peak = PEAK.load(Ordering::Relaxed);
            let text = r.text.clone();
            let peak_delta = peak.saturating_sub(base);
            // clone above is harness allocation; account only up to the engine call for peak.
            drop(r);
            (text, peak_delta)
        };
        max_peak_delta = max_peak_delta.max(got_str.1);
        max_result_len = max_result_len.max(got_str.0.chars().count());
        if got_str.0 == expected {
            str_pass += 1;
        } else {
            str_fail += 1;
            if fails.len() < 10 {
                fails.push(format!(
                    "{im} keys={keys:?} final={final_} got={:?} want={expected:?}",
                    got_str.0
                ));
            }
        }

        // 2) incremental Composer path (push + result(false) after each key, then result(true))
        let base = LIVE.load(Ordering::Relaxed);
        reset_peak();
        let mut c = Composer::new(im_ref, o);
        for k in keys.chars() {
            c.push(k);
            let r = c.result(false);
            std::hint::black_box(r.text.len());
            drop(r);
        }
        let r = c.result(final_);
        let peak = PEAK.load(Ordering::Relaxed);
        let got_comp = r.text.clone();
        let status = r.status;
        let peak_delta = peak.saturating_sub(base);
        drop(r);
        drop(c);
        max_peak_delta = max_peak_delta.max(peak_delta);
        if got_comp == expected {
            comp_pass += 1;
        } else {
            comp_fail += 1;
            if comp_fails.len() < 10 {
                comp_fails.push(format!(
                    "{im} keys={keys:?} final={final_} got={got_comp:?} want={expected:?} status={status:?}"
                ));
            }
        }
        if total % 2000 == 0 {
            eprintln!("  ... {total} vectors");
        }
    }
    let elapsed = start.elapsed();
    println!("  vectors={total} max_keys_chars={max_keys} max_result_chars={max_result_len}");
    println!("  transform_str: pass={str_pass} fail={str_fail}");
    println!("  Composer     : pass={comp_pass} fail={comp_fail}");
    println!(
        "  peak heap delta over table_base (both paths, engine allocations only): {} bytes",
        max_peak_delta
    );
    println!("  table_base live at start={} live now={}", table_base, LIVE.load(Ordering::Relaxed));
    println!("  elapsed={elapsed:?}");
    if !fails.is_empty() {
        println!("  first transform_str failures:");
        for f in &fails {
            println!("    {f}");
        }
    }
    if !comp_fails.is_empty() {
        println!("  first Composer failures:");
        for f in &comp_fails {
            println!("    {f}");
        }
    }
    if str_fail > 0 || comp_fail > 0 {
        return Err(format!("conformance failed: str_fail={str_fail} comp_fail={comp_fail}"));
    }
    Ok(())
}

fn edge_cases() {
    println!("== edge cases ==");
    let o = opts();
    let base = LIVE.load(Ordering::Relaxed);
    // MAX_RAW boundary: 24 keys processed; >24 keys returned raw.
    let keys24: String = "a".repeat(24);
    let (r, before, after) = measure(|| transform_str(&keys24, &TELEX, &o, false));
    println!(
        "  transform_str(24 x 'a'): len={} status={:?} allocs={} bytes={} live_delta={} peak_delta={}",
        r.text.len(),
        r.status,
        after.count - before.count,
        after.total - before.total,
        after.live as isize - before.live as isize,
        after.peak as isize - before.live as isize
    );
    let keys25: String = "a".repeat(25);
    let (r, before, after) = measure(|| transform_str(&keys25, &TELEX, &o, false));
    println!(
        "  transform_str(25 x 'a'): len={} status={:?} restored={} live_delta={} peak_delta={}",
        r.text.len(),
        r.status,
        r.restored,
        after.live as isize - before.live as isize,
        after.peak as isize - before.live as isize
    );
    // Composer with 100 keys: raw grows, states stop at MAX_RAW+1.
    let mut c = Composer::new(&TELEX, o);
    let base2 = LIVE.load(Ordering::Relaxed);
    reset_peak();
    for _ in 0..100 {
        c.push('a');
    }
    let r = c.result(true);
    let peak = PEAK.load(Ordering::Relaxed);
    println!(
        "  Composer 100 x push('a'): raw_len={} result_len={} live_after={} peak_delta_vs_start={} (raw Vec not capped)",
        c.raw().len(),
        r.text.chars().count(),
        LIVE.load(Ordering::Relaxed) as isize - base2 as isize,
        peak as isize - base2 as isize
    );
    drop(r);
    drop(c);
    println!("  live_vs_base after edge cases={}", LIVE.load(Ordering::Relaxed) as isize - base as isize);
}


// ---------------------------------------------------------------- stack painting
const PAINT: u8 = 0xA5;

#[inline(never)]
fn stack_probe<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let marker = 0u8;
    let sp = std::ptr::addr_of!(marker) as usize;
    let top = (sp & !0xF).saturating_sub(512);
    let depth = 48 * 1024;
    let bottom = top - depth;
    // SAFETY: paint the unused part of the current thread stack below SP; this is a
    // diagnostic harness on the host, not product code.
    unsafe {
        let p = bottom as *mut u8;
        for i in 0..depth {
            std::ptr::write_volatile(p.add(i), PAINT);
        }
    }
    let out = f();
    let mut first = top;
    // SAFETY: same region, read back; no other thread touches this stack.
    unsafe {
        let p = bottom as *const u8;
        for i in 0..depth {
            if std::ptr::read_volatile(p.add(i)) != PAINT {
                first = bottom + i;
                break;
            }
        }
    }
    (out, top.saturating_sub(first) + 512)
}

fn run_in_thread(name: &str, f: impl FnOnce() -> (String, usize) + Send + 'static) {
    let handle = std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(512 * 1024)
        .spawn(move || f())
        .expect("spawn stack-probe thread");
    match handle.join() {
        Ok((desc, used)) => println!("  {name}: stack_used≈{used} B  {desc}"),
        Err(_) => println!("  {name}: thread panicked"),
    }
}

fn stack_mode() {
    println!("== stack painting (host aarch64, 512 KiB thread stack, opt-level=z) ==");
    println!("  note: host frames differ from riscv64 guest; cross-check with .stack_sizes below");
    // 1) cold call (first engine call + transform)
    run_in_thread("cold transform_str(\"a\")", || {
        let (text, used) = stack_probe(|| transform_str("a", &TELEX, &opts(), false).text);
        (format!("text={text:?}"), used)
    });
    // 2) warm transform_str on a 13-key vector
    run_in_thread("warm transform_str(\"tieengs\")", || {
        let (text, used) = stack_probe(|| transform_str("tieengs", &TELEX, &opts(), false).text);
        (format!("text={text:?}"), used)
    });
    // 3) Composer session: new + push + result(false) per key + result(true)
    run_in_thread("warm Composer push+result x7", || {
        let (text, used) = stack_probe(|| {
            let o = opts();
            let mut c = Composer::new(&TELEX, o);
            for k in "tieengs".chars() {
                c.push(k);
                let r = c.result(false);
                std::hint::black_box(r.text.len());
            }
            c.result(true).text
        });
        (format!("text={text:?}"), used)
    });
    // 4) worst-case 13-key vector with per-key result(false) (longest in conformance)
    run_in_thread("warm Composer \"nguyennguyn\" x12", || {
        let (text, used) = stack_probe(|| {
            let o = opts();
            let mut c = Composer::new(&TELEX, o);
            for k in "nguyennguyen".chars() {
                c.push(k);
                let r = c.result(false);
                std::hint::black_box(r.text.len());
            }
            c.result(true).text
        });
        (format!("text={text:?}"), used)
    });
    // 5) exact 24-key worst case (states Vec capacity 32)
    run_in_thread("warm Composer 24 keys (MAX_RAW)", || {
        let (text, used) = stack_probe(|| {
            let o = opts();
            let mut c = Composer::new(&TELEX, o);
            for _ in 0..24 {
                c.push('a');
                let r = c.result(false);
                std::hint::black_box(r.text.len());
            }
            c.result(true).text
        });
        (format!("text_len={}", text.len()), used)
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let conf = args
        .get(1)
        .map(|s| s.as_str())
        .unwrap_or(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../../wt-vfk-kt885/rust/conformance/core.jsonl"
        ));
    println!("engine crates: vfk-core + vi-syllable (default-features = false, Rust 1.100.0)");
    println!(
        "sizeof: Composer={} WordState={} Letter={} TransformResult={} TransformOptions={}",
        std::mem::size_of::<Composer>(),
        std::mem::size_of::<vfk_core::WordState>(),
        std::mem::size_of::<vfk_core::Letter>(),
        std::mem::size_of::<vfk_core::TransformResult>(),
        std::mem::size_of::<TransformOptions>()
    );
    if args.get(1).map(|s| s.as_str()) == Some("--stack") {
        stack_mode();
        return;
    }
    if args.get(1).map(|s| s.as_str()) == Some("--no-spell") {
        let before = snap();
        reset_peak();
        let o = TransformOptions { spell_check: false, ..Default::default() };
        let r = transform_str("tieengs", &TELEX, &o, true);
        let after = snap();
        println!(
            "cold transform_str(\"tieengs\", spell_check=false) -> {:?}; allocs={} bytes={} live_delta={} peak_delta={}",
            r.text,
            after.count - before.count,
            after.total - before.total,
            after.live as isize - before.live as isize,
            after.peak as isize - before.live as isize
        );
        return;
    }
    if args.get(1).map(|s| s.as_str()) == Some("--tables-only") {
        let base = LIVE.load(Ordering::Relaxed);
        reset_peak();
        let st = vi_syllable::check("a", 0);
        let after = snap();
        println!(
            "vi_syllable::check(\"a\",0) -> {:?}; allocs={} bytes={} live_delta={} peak_delta={}",
            st,
            after.count,
            after.total,
            after.live as isize - base as isize,
            after.peak as isize - base as isize
        );
        return;
    }

    let tables_live = cold_start();
    println!("  -> persistent live bytes after first call (engine state + first result strings dropped): {tables_live}");
    println!("  -> live now={} (harness runtime baseline included)", LIVE.load(Ordering::Relaxed));

    // After the first call, the baseline for per-word measurements.
    composer_session("TELEX", &TELEX, "tieengs", "tiếng");
    composer_session("VNI", &VNI, "Vie65t", "Việt");
    composer_session("TELEX", &TELEX, "thuowng", "thương");
    composer_session("TELEX", &TELEX, "nguowif", "người");
    composer_session("TELEX", &TELEX, "dduowngf", "đường");
    composer_session("TELEX", &TELEX, "Vieejt", "Việt");
    composer_session("TELEX", &TELEX, "tieengs", "tiếng");

    println!("== words: peak heap per word (after first call) ==");
    let base = LIVE.load(Ordering::Relaxed);
    for (im, keys, expect) in [
        (&TELEX, "tieengs", "tiếng"),
        (&TELEX, "thuowng", "thương"),
        (&TELEX, "nguowif", "người"),
        (&TELEX, "Vieejt", "Việt"),
        (&VNI, "Vie65t", "Việt"),
        (&VNI, "tie61ng", "tiếng"),
    ] {
        reset_peak();
        let mut c = Composer::new(im, opts());
        for k in keys.chars() {
            c.push(k);
            let r = c.result(false);
            drop(r);
        }
        let r = c.result(true);
        let peak = PEAK.load(Ordering::Relaxed);
        let ok = r.text == expect;
        drop(r);
        println!(
            "  {:<4} {:<8} -> {:<8} ok={} peak_live_delta={} bytes",
            im.name,
            keys,
            expect,
            ok,
            peak as isize - base as isize
        );
        drop(c);
    }
    println!("  live after words vs base={}", LIVE.load(Ordering::Relaxed) as isize - base as isize);

    edge_cases();

    if let Err(e) = conformance(conf) {
        println!("CONFORMANCE ERROR: {e}");
        std::process::exit(1);
    }
    println!("DONE");
}
