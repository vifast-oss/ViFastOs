// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — test Editor/Clipboard (mở/sửa/lưu/copy/paste, 10 chu kỳ 0 realloc).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use vifast_gateway_core::FsError;

use crate::{DesktopFs, FileItem, GuestDesktop, EDITOR_MAX};

/// **KT-842** — mock Files trong bộ nhớ cho test Editor (đọc/ghi thật nội dung).
struct EditorFiles {
    data: alloc::rc::Rc<core::cell::RefCell<Vec<u8>>>,
}

impl EditorFiles {
    fn new(initial: &[u8]) -> (Self, alloc::rc::Rc<core::cell::RefCell<Vec<u8>>>) {
        let data = alloc::rc::Rc::new(core::cell::RefCell::new(initial.to_vec()));
        (
            Self {
                data: alloc::rc::Rc::clone(&data),
            },
            data,
        )
    }
}

impl DesktopFs for EditorFiles {
    fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
        Ok(vec![FileItem {
            name: String::from("hello.txt"),
            size: self.data.borrow().len() as u64,
        }])
    }

    fn read_preview(&mut self, _name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
        Ok(self.data.borrow().clone())
    }

    fn delete_root(&mut self, _name: &str) -> Result<(), FsError> {
        Ok(())
    }

    fn read_file(&mut self, _name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
        let data = self.data.borrow();
        if data.len() > buf.len() {
            return Err(FsError::TooLarge);
        }
        buf[..data.len()].copy_from_slice(&data);
        Ok(data.len())
    }

    fn write_text(&mut self, _name: &str, data: &[u8]) -> Result<(), FsError> {
        *self.data.borrow_mut() = data.to_vec();
        Ok(())
    }
}

/// **KT-842** — Local mở/sửa/lưu/backspace hết ⇒ 0 byte ghi đúng; tệp > 512 B và UTF-8
/// hỏng bị từ chối (Editor không cắt ngầm rồi ghi đè).
#[test]
fn kt842_local_editor_open_edit_save_truncate_and_reject_bad_files() {
    let (files, disk) = EditorFiles::new(b"hello");
    let mut d = GuestDesktop::new_with_files(Box::new(files));
    let hello = d.find_file_index(0).expect("hello.txt");
    assert!(d.editor_open_node(hello));
    assert!(d.editor_open());
    assert_eq!(d.editor_path(), "hello.txt");
    assert_eq!(d.editor_text(), "hello");
    assert_eq!(d.editor_status(), "opened");
    d.editor_insert_bytes(b"!");
    assert!(d.editor_dirty());
    assert_eq!(d.editor_text(), "hello!");
    assert_eq!(d.editor_status(), "editing");
    assert!(d.editor_save());
    assert_eq!(d.editor_status(), "saved");
    assert!(!d.editor_dirty());
    assert_eq!(disk.borrow().as_slice(), b"hello!");

    // Xoá hết ký tự ⇒ ghi 0 byte (truncate đúng).
    for _ in 0..d.editor_text().len() {
        d.editor_backspace();
    }
    assert_eq!(d.editor_text(), "");
    assert!(d.editor_save());
    assert!(disk.borrow().is_empty(), "lưu rỗng ⇒ tệp 0 byte");
    d.editor_close();
    assert!(!d.editor_open());
    assert!(d.editor_open_node(hello));
    assert_eq!(d.editor_text(), "", "mở lại thấy tệp rỗng đã lưu");

    // Tệp > EDITOR_MAX ⇒ từ chối mở ('too large'), buffer không bị cắt ngầm.
    *disk.borrow_mut() = vec![b'x'; EDITOR_MAX + 1];
    assert!(!d.editor_open_node(hello));
    assert_eq!(d.editor_status(), "too large");
    assert!(!d.editor_open());

    // UTF-8 hỏng ⇒ từ chối ('invalid utf8').
    *disk.borrow_mut() = vec![0xff, 0xfe];
    assert!(!d.editor_open_node(hello));
    assert_eq!(d.editor_status(), "invalid utf8");
    assert!(!d.editor_open());
}

/// **KT-842** — chặn nhập vượt `EDITOR_MAX` êm ái, không cắt giữa ký tự UTF-8.
#[test]
fn kt842_editor_caps_at_512_without_splitting_utf8() {
    let (files, _disk) = EditorFiles::new(b"hello");
    let mut d = GuestDesktop::new_with_files(Box::new(files));
    let hello = d.find_file_index(0).unwrap();
    assert!(d.editor_open_node(hello));
    let fill = [b'a'; EDITOR_MAX - 5];
    d.editor_insert_bytes(&fill);
    assert_eq!(d.editor_text().len(), EDITOR_MAX);
    assert_eq!(d.editor_status(), "editing");

    // Còn 0 byte: ký tự 2 byte không vừa ⇒ 'full', không ghi byte nào.
    d.editor_insert_bytes("é".as_bytes());
    assert_eq!(d.editor_text().len(), EDITOR_MAX);
    assert_eq!(d.editor_status(), "full");
    assert!(core::str::from_utf8(d.editor_text().as_bytes()).is_ok());

    // Nhả 2 byte ⇒ 'é' (2 byte) vừa trọn vẹn.
    d.editor_backspace();
    d.editor_backspace();
    assert_eq!(d.editor_text().len(), EDITOR_MAX - 2);
    d.editor_insert_bytes("é".as_bytes());
    assert_eq!(d.editor_text().len(), EDITOR_MAX);
    assert!(d.editor_text().ends_with('é'));
    assert!(core::str::from_utf8(d.editor_text().as_bytes()).is_ok());
    assert_eq!(d.editor_status(), "editing");
}

/// **KT-842** — `Alt+C`/`Alt+V`: copy buffer Editor, paste nối vào buffer; copy tên tệp
/// đang chọn khi Editor đóng (rồi dán vào Editor).
#[test]
fn kt842_editor_copy_paste_and_browse_copy() {
    let (files, _disk) = EditorFiles::new(b"hello");
    let mut d = GuestDesktop::new_with_files(Box::new(files));
    let hello = d.find_file_index(0).unwrap();
    assert!(d.editor_open_node(hello));
    d.editor_insert_bytes(b"abc");
    assert!(d.editor_copy());
    assert_eq!(d.clipboard_bytes(), b"helloabc");
    assert_eq!(d.editor_status(), "copied");
    assert!(d.editor_paste());
    assert_eq!(d.editor_text(), "helloabchelloabc");
    d.editor_close();

    assert!(d.copy_selected_file());
    assert_eq!(d.clipboard_bytes(), b"hello.txt");
    assert!(d.editor_open_node(hello));
    assert!(d.editor_paste());
    assert_eq!(d.editor_text(), "hellohello.txt");
}

/// **KT-842** — 10 chu kỳ mở/sửa/lưu/đóng: buffer `String` KHÔNG reallocate (cùng con
/// trỏ + capacity); mock không cấp phát trong read_file/write_text. Bộ đếm heap thật
/// (bump 64 KiB) đo bằng QEMU (`test/boot/editor.sh`).
#[test]
fn kt842_editor_ten_cycles_keep_capacity_and_pointer() {
    use alloc::rc::Rc;
    use core::cell::Cell;

    struct NoAllocFiles {
        data: [u8; EDITOR_MAX],
        len: usize,
        writes: Rc<Cell<usize>>,
    }

    impl DesktopFs for NoAllocFiles {
        fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
            Ok(vec![FileItem {
                name: String::from("hello.txt"),
                size: self.len as u64,
            }])
        }

        fn read_preview(&mut self, _name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
            Ok(self.data[..self.len].to_vec())
        }

        fn delete_root(&mut self, _name: &str) -> Result<(), FsError> {
            Ok(())
        }

        fn read_file(&mut self, _name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
            if self.len > buf.len() {
                return Err(FsError::TooLarge);
            }
            buf[..self.len].copy_from_slice(&self.data[..self.len]);
            Ok(self.len)
        }

        fn write_text(&mut self, _name: &str, data: &[u8]) -> Result<(), FsError> {
            if data.len() > self.data.len() {
                return Err(FsError::TooLarge);
            }
            self.data[..data.len()].copy_from_slice(data);
            self.len = data.len();
            self.writes.set(self.writes.get() + 1);
            Ok(())
        }
    }

    let writes = Rc::new(Cell::new(0usize));
    let mut d = GuestDesktop::new_with_files(Box::new(NoAllocFiles {
        data: [0u8; EDITOR_MAX],
        len: 5,
        writes: Rc::clone(&writes),
    }));
    {
        let data = *b"hello";
        d.gw.backend_mut()
            .files
            .as_mut()
            .unwrap()
            .write_text("hello.txt", &data)
            .unwrap();
    }
    let hello = d.find_file_index(0).unwrap();
    // Warm-up: mở + lưu một lần để Local giữ writer lease (lần xin lease đầu cấp phát
    // audit/action một lần, ngoài chu kỳ đo).
    assert!(d.editor_open_node(hello));
    d.editor_insert_bytes(b"w");
    assert!(d.editor_save());
    d.editor_close();
    assert_eq!(writes.get(), 2, "init + warm-up");
    assert_eq!(d.editor_capacity(), EDITOR_MAX);

    let cap0 = d.editor_capacity();
    let ptr0 = d.editor_text().as_ptr() as usize;
    for i in 0..10 {
        assert!(d.editor_open_node(hello), "mở lần {i}");
        d.editor_insert_bytes(b"x");
        assert!(d.editor_save(), "lưu lần {i}");
        assert_eq!(d.editor_status(), "saved");
        d.editor_close();
        assert_eq!(d.editor_capacity(), cap0, "capacity đổi ở lần {i}");
        assert_eq!(
            d.editor_text().as_ptr() as usize,
            ptr0,
            "buffer Editor reallocate ở lần {i}"
        );
    }
    assert_eq!(writes.get(), 12, "2 + 10 lần ghi");
    assert!(d.editor_open_node(hello));
    assert_eq!(d.editor_text(), "hellowxxxxxxxxxx");
}
