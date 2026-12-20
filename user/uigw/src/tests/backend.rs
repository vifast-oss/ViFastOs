// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — test `DesktopBackend` (fixture Files, action open/delete).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use vifast_gateway_core::{AppBackend, FsError, TreeStore};
use vifast_ui_proto::{Action, Actor, Role, Value};

use crate::{DesktopBackend, DesktopFs, FileItem};

struct MockFiles {
    hello: bool,
}

impl DesktopFs for MockFiles {
    fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
        let mut items = vec![
            FileItem {
                name: String::from("hello.txt"),
                size: 5,
            },
            FileItem {
                name: String::from("notes.txt"),
                size: 18,
            },
        ];
        if !self.hello {
            items.remove(0);
        }
        Ok(items)
    }

    fn read_preview(&mut self, name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
        match name {
            "hello.txt" => Ok(b"hello".to_vec()),
            "notes.txt" => Ok(b"real-notes-content".to_vec()),
            _ => Err(FsError::Abi(8)),
        }
    }

    fn delete_root(&mut self, name: &str) -> Result<(), FsError> {
        if name == "hello.txt" {
            self.hello = false;
            Ok(())
        } else {
            Err(FsError::Abi(8))
        }
    }

    fn read_file(&mut self, name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
        let data: &[u8] = match name {
            "hello.txt" => b"hello",
            "notes.txt" => b"real-notes-content",
            _ => return Err(FsError::Abi(8)),
        };
        if data.len() > buf.len() {
            return Err(FsError::TooLarge);
        }
        buf[..data.len()].copy_from_slice(data);
        Ok(data.len())
    }

    fn write_text(&mut self, _name: &str, _data: &[u8]) -> Result<(), FsError> {
        Ok(())
    }
}

#[test]
fn real_files_backend_lists_opens_and_deletes() {
    let mut backend = DesktopBackend::with_files(Box::new(MockFiles { hello: true }));
    let mut tree = TreeStore::new("ViFastOs Desktop");
    backend.init(&mut tree);
    // **KT-873** — Files/Processes/Text dựng qua SDK ở pha 2 (`ensure_elm`).
    backend.ensure_elm(&mut tree);
    let windows = tree.snapshot();
    let hello = windows
        .iter()
        .find(|n| n.role == Role::ListItem && n.label.as_deref() == Some("hello.txt"))
        .expect("hello.txt phải có trong tree");
    let notes = windows
        .iter()
        .find(|n| n.role == Role::ListItem && n.label.as_deref() == Some("notes.txt"))
        .expect("notes.txt phải có trong tree");
    assert_eq!(backend.selected_file(), Some(hello.id));
    let open = Action::Invoke {
        node: notes.id,
        name: String::from("open"),
        arg: Value::None,
    };
    assert_eq!(
        backend.handle(&open, Actor::Local, &mut tree),
        Ok(String::from("selected"))
    );
    let notes_after = tree.get(notes.id).expect("notes còn sau open");
    assert_eq!(
        notes_after.value,
        Value::Text(String::from("real-notes-content"))
    );
    let delete = Action::Invoke {
        node: hello.id,
        name: String::from("delete"),
        arg: Value::None,
    };
    assert_eq!(
        backend.handle(&delete, Actor::Local, &mut tree),
        Ok(String::from("deleted"))
    );
    assert!(
        tree.get(hello.id).is_none(),
        "hello.txt phải bị xoá khỏi tree"
    );
}
