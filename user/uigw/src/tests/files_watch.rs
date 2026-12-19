// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — test poll `generation()`/refresh panel Files và Editor khi tệp bị xoá.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use vifast_gateway_core::FsError;

use crate::{DesktopFs, FileItem, GuestDesktop};

/// **`KT-843`** — mock Files có generation đổi được từ "shell" (thread chính test).
struct WatchState {
    entries: Vec<(String, Vec<u8>)>,
    generation: u64,
    lists: usize,
}

struct WatchFiles {
    state: alloc::rc::Rc<core::cell::RefCell<WatchState>>,
}

impl DesktopFs for WatchFiles {
    fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
        self.list_root_into(&mut Vec::new())?;
        Ok(self
            .state
            .borrow()
            .entries
            .iter()
            .map(|(name, data)| FileItem {
                name: name.clone(),
                size: data.len() as u64,
            })
            .collect())
    }

    fn list_root_into(&mut self, out: &mut Vec<FileItem>) -> Result<(), FsError> {
        let mut state = self.state.borrow_mut();
        state.lists += 1;
        out.clear();
        for (name, data) in &state.entries {
            out.push(FileItem {
                name: name.clone(),
                size: data.len() as u64,
            });
        }
        Ok(())
    }

    fn read_preview(&mut self, name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
        let state = self.state.borrow();
        state
            .entries
            .iter()
            .find(|(entry, _)| entry == name)
            .map(|(_, data)| data.clone())
            .ok_or(FsError::Abi(8))
    }

    fn delete_root(&mut self, name: &str) -> Result<(), FsError> {
        let mut state = self.state.borrow_mut();
        let before = state.entries.len();
        state.entries.retain(|(entry, _)| entry != name);
        if state.entries.len() == before {
            return Err(FsError::Abi(8));
        }
        state.generation += 1;
        Ok(())
    }

    fn read_file(&mut self, name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
        let state = self.state.borrow();
        let (_, data) = state
            .entries
            .iter()
            .find(|(entry, _)| entry == name)
            .ok_or(FsError::Abi(8))?;
        if data.len() > buf.len() {
            return Err(FsError::TooLarge);
        }
        buf[..data.len()].copy_from_slice(data);
        Ok(data.len())
    }

    fn write_text(&mut self, name: &str, data: &[u8]) -> Result<(), FsError> {
        let mut state = self.state.borrow_mut();
        match state.entries.iter_mut().find(|(entry, _)| entry == name) {
            Some((_, content)) => *content = data.to_vec(),
            None => state.entries.push((String::from(name), data.to_vec())),
        }
        state.generation += 1;
        Ok(())
    }

    fn generation(&mut self) -> Option<u64> {
        Some(self.state.borrow().generation)
    }
}

/// **`KT-843`** (`DM-06`) — `poll_files_generation`: gen không đổi ⇒ `None` + **0** `list_root`
/// và 0 mutation/Upsert; ghi đè cùng kích thước ⇒ `Some(gen)` nhưng danh sách không đổi nên
/// không mutation; tạo tệp mới ⇒ cây Files có thêm mục + Web nhận khung (`seq` tăng).
#[test]
fn kt843_poll_chi_refresh_khi_generation_doi() {
    use alloc::rc::Rc;
    use core::cell::RefCell;
    let state = Rc::new(RefCell::new(WatchState {
        entries: vec![
            (String::from("hello.txt"), b"hello".to_vec()),
            (String::from("notes.txt"), b"notes".to_vec()),
        ],
        generation: 1,
        lists: 0,
    }));
    let mut d = GuestDesktop::new_with_files(Box::new(WatchFiles {
        state: Rc::clone(&state),
    }));
    assert_eq!(d.file_count(), 2);
    let lists0 = state.borrow().lists;
    let seq0 = d.seq();
    // Bỏ khung Hello/Snapshot ban đầu mà `with_backend` đẩy cho remote.
    let _ = d.drain_out();

    // Gen không đổi: không list_root, không seq/khung, không cấp phát mới.
    assert_eq!(d.poll_files_generation(), None);
    assert_eq!(state.borrow().lists, lists0, "gen không đổi ⇒ 0 list_root");
    assert_eq!(d.seq(), seq0);
    assert!(d.drain_out().is_empty());

    // Ghi đè cùng kích thước (5 B) từ "shell": gen đổi, danh sách y nguyên.
    state.borrow_mut().entries[0].1 = b"HELLO".to_vec();
    state.borrow_mut().generation += 1;
    assert_eq!(d.poll_files_generation(), Some(2));
    assert_eq!(
        state.borrow().lists,
        lists0 + 1,
        "gen đổi ⇒ đúng 1 lượt list"
    );
    assert_eq!(d.file_count(), 2);
    assert_eq!(d.seq(), seq0, "danh sách không đổi ⇒ 0 Upsert");
    assert!(d.drain_out().is_empty());

    // Tạo tệp mới từ "shell": cây Files có mục thứ 3 + Web nhận Upsert.
    state
        .borrow_mut()
        .entries
        .push((String::from("watch.txt"), b"abc".to_vec()));
    state.borrow_mut().generation += 1;
    assert_eq!(d.poll_files_generation(), Some(3));
    assert_eq!(state.borrow().lists, lists0 + 2);
    assert_eq!(d.file_count(), 3);
    assert!(
        d.find_file_index(2).is_some(),
        "watch.txt phải vào panel Files"
    );
    assert!(d.seq() > seq0, "Web nhận Upsert/Remove qua gateway");
    assert!(!d.drain_out().is_empty(), "có khung COBS cho Web");

    // Poll lại: gen không đổi ⇒ không list, không việc.
    let seq1 = d.seq();
    assert_eq!(d.poll_files_generation(), None);
    assert_eq!(state.borrow().lists, lists0 + 2);
    assert_eq!(d.seq(), seq1);
    assert!(d.drain_out().is_empty());
}

/// **`KT-843`** — edge (c): tệp đang mở trong Editor bị xoá từ shell (gen đổi, refresh bỏ nút);
/// `editor_save` phải trả `false` + `status=missing`, không recreate/panic.
#[test]
fn kt843_editor_save_bao_missing_khi_tep_bi_xoa() {
    use alloc::rc::Rc;
    use core::cell::RefCell;
    let state = Rc::new(RefCell::new(WatchState {
        entries: vec![(String::from("hello.txt"), b"hello".to_vec())],
        generation: 1,
        lists: 0,
    }));
    let mut d = GuestDesktop::new_with_files(Box::new(WatchFiles {
        state: Rc::clone(&state),
    }));
    let node = d.find_file_index(0).expect("hello.txt");
    assert!(d.editor_open_node(node));
    d.editor_insert_bytes(b"!");
    assert!(d.editor_dirty());

    // "shell" xoá tệp + gen tăng; termsrv poll thấy gen đổi ⇒ refresh panel Files.
    state.borrow_mut().entries.clear();
    state.borrow_mut().generation += 1;
    assert_eq!(d.poll_files_generation(), Some(2));
    assert_eq!(d.file_count(), 0, "panel Files không còn hello.txt");

    assert!(!d.editor_save(), "lưu tệp đã bị xoá phải fail");
    assert_eq!(d.editor_status(), "missing");
    assert!(d.editor_open(), "Editor vẫn mở, không panic");
    assert!(d.editor_dirty(), "nội dung chưa lưu vẫn giữ");
    assert!(
        state.borrow().entries.is_empty(),
        "không được recreate tệp đã xoá một cách im lặng"
    );
    d.editor_close();
    assert!(!d.editor_open());
}
