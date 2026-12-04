// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424c`** — ca tích hợp trên **đường dẫn công khai** `sys::pal::vifast`: chứng minh lớp PAL
//! dùng được từ ngoài crate (đúng hình dạng `std::sys`), không chỉ qua `#[cfg(test)]` nội bộ.
//!
//! Thêm vào 35 ca host trong `src/**`: cùng một API, khác điểm nhìn (public path + đa module).

use vifast_u1b_std::sys::pal::vifast::alloc::{Heap, StaticPages, PAGE_SIZE};
use vifast_u1b_std::sys::pal::vifast::clock::{Duration, Instant};
use vifast_u1b_std::sys::pal::vifast::fs::{mock::MockFs, Fs};
use vifast_u1b_std::sys::pal::vifast::stdout::{write_line, Sink};
use vifast_u1b_std::sys::pal::vifast::thread::{CoopStep, Mutex};

/// Sink ghi `Vec<u8>` (host) — chứng minh `Sink` công khai đủ để tự cài.
#[derive(Default)]
struct VecSink {
    bytes: Vec<u8>,
}

impl Sink for VecSink {
    fn put(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }
}

#[test]
fn duong_dan_pal_cong_khai_stdout_clock_va_alloc() {
    let mut sink = VecSink::default();
    let n = write_line(&mut sink, format_args!("# u1b: tich hop"));
    assert_eq!(n, 16);
    assert_eq!(sink.bytes, b"# u1b: tich hop\n");

    let start = Instant::from_ns(1_000);
    let end = Instant::from_ns(4_500);
    assert_eq!(
        end.saturating_duration_since(start),
        Duration::from_ns(3_500)
    );

    let mut heap = Heap::new(StaticPages::new(0x8000_0000, PAGE_SIZE, 1)).expect("heap");
    let a = heap.alloc(32, 8).expect("khoi a");
    let b = heap.alloc(32, 8).expect("khoi b");
    assert_eq!(b, a + 32);
    assert_eq!(heap.stats().source, "static");
}

#[test]
fn duong_dan_pal_cong_khai_fs_va_thread() {
    let mut fs = Fs::new(MockFs::new(), 7, 21);
    let fd = fs.open(b"/u1b-demo.txt").expect("open");
    assert_eq!(fs.write(fd, 0, b"km"), Ok(2));
    assert_eq!(fs.close(fd), Ok(()));

    let mutex = Mutex::new(5);
    let mut futex = vifast_u1b_std::sys::pal::vifast::thread::CoopFutex::new();
    let value = mutex.with_lock(&mut futex, |v| v + 1).expect("lock");
    assert_eq!(value, 6);
    assert_eq!(mutex.value(), 6);
}

#[test]
fn coope_hai_task_kieu_std_join_tra_gia_tri() {
    struct Shared {
        total: Mutex,
    }
    fn task(ctx: &mut vifast_u1b_std::sys::pal::vifast::thread::TaskCtx<'_, Shared>) -> CoopStep {
        match ctx.shared.total.try_acquire() {
            Ok(value) => match ctx.shared.total.release(value + 1, ctx.futex) {
                Ok(value) => CoopStep::Done(value),
                Err(_) => CoopStep::Done(0),
            },
            // Bận: nhường lượt (đúng đường `Mutex` hợp tác — không chặn cả tiến trình).
            Err(_) => CoopStep::Yield,
        }
    }
    let shared = Shared {
        total: Mutex::new(0),
    };
    let mut coop: vifast_u1b_std::sys::pal::vifast::thread::Coop<Shared, 2> =
        vifast_u1b_std::sys::pal::vifast::thread::Coop::new();
    coop.spawn(task).expect("task 0");
    coop.spawn(task).expect("task 1");
    let mut futex = vifast_u1b_std::sys::pal::vifast::thread::CoopFutex::new();
    let report = coop.run(&mut futex, &shared, 8).expect("run");
    assert_eq!(report.joined, 2);
    assert_eq!(shared.total.value(), 2);
}

#[test]
fn duong_dan_pal_cong_khai_file_dir_va_ledger_frame() {
    use vifast_u1b_std::sys::pal::vifast::alloc::{probe_frame_ledger, PAGE_SIZE};
    use vifast_u1b_std::sys::pal::vifast::fs::{mock::MockFs, Fs};

    let mut fs = Fs::new(MockFs::new(), 7, 21);
    {
        let mut file = fs.file(b"/u1b-demo.txt").expect("mo tep");
        assert_eq!(file.write(b"pal"), Ok(3));
        assert_eq!(file.seek(0), Ok(0));
        let mut buffer = [0u8; 8];
        assert_eq!(file.read(&mut buffer), Ok(3));
        assert_eq!(&buffer[..3], b"pal");
        file.close().expect("close");
    }
    {
        let mut dir = fs.dir(b"/u1b-demo.txt").expect("mo thu muc");
        let mut names = [0u8; 32];
        assert_eq!(
            dir.next(&mut names).expect("entry"),
            Some(&b"/u1b-demo.txt"[..])
        );
        assert_eq!(dir.next(&mut names).expect("END"), None);
        dir.close().expect("close");
    }
    let report =
        probe_frame_ledger(0x9000_0000, 2 * PAGE_SIZE as u32, 0x8000_0000, 2).expect("ledger");
    assert_eq!((report.pages_live, report.pages_after), (2, 0));
    assert_eq!(report.free_before, report.free_after, "không rò byte nào");
    assert!(report.accounting_ok);
}
