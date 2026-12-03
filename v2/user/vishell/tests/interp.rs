// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424b`** — host integration test của ViScript gọn: parser + interpreter chạy trên
//! **mock FS/exec** (không QEMU), gồm cả **ca âm** theo yêu cầu ticket:
//!
//! * cú pháp sai ⇒ lỗi **có tên** (`MissingFi`, `UnmatchedFi`, `UnterminatedQuote`, …);
//! * biến chưa đặt ⇒ `UnsetVariable`;
//! * `run` tệp không tồn tại ⇒ `NotFound`;
//! * vòng lặp vượt trần ⇒ `TooManySteps` **fail-closed**;
//! * lệnh lạ ⇒ `UnknownCommand`;
//! * `exit 3` trả đúng mã 3.
//!
//! Mock dùng **cùng** trait `Vfs`/`Exec`/`Output` với probe ELF, nên mỗi ca kiểm chứng minh lõi
//! 0 phụ thuộc QEMU/FS thật (D2-05: đỏ-trước trên host).

use vifast_vishell::{
    parse, run, EntryKind, Exec, ExecError, FsError, Output, Vfs, VsError, MAX_ITEMS,
    MAX_SCRIPT_BYTES,
};

// ---------------------------------------------------------------------------------------------
// Mock FS
// ---------------------------------------------------------------------------------------------

/// FS trong bộ nhớ: danh sách tệp + thư mục, có log lời gọi để kiểm `write`/`mkdir`/`rm`.
#[derive(Default)]
struct MockFs {
    files: Vec<(String, Vec<u8>)>,
    dirs: Vec<String>,
    calls: Vec<String>,
    /// Lỗi tiêm cho lần gọi kế tiếp (để kiểm đường lỗi FS).
    inject: Option<FsError>,
}

impl MockFs {
    fn new() -> Self {
        Self {
            dirs: vec!["/".to_string()],
            ..Self::default()
        }
    }

    fn with_file(mut self, path: &str, data: &[u8]) -> Self {
        self.add_parents(path);
        self.files.push((path.to_string(), data.to_vec()));
        self
    }

    fn with_dir(mut self, path: &str) -> Self {
        self.add_parents(path);
        if !self.dirs.iter().any(|dir| dir == path) {
            self.dirs.push(path.to_string());
        }
        self
    }

    fn add_parents(&mut self, path: &str) {
        let mut index = 0usize;
        while let Some(position) = path[index + 1..].find('/') {
            let end = index + 1 + position;
            let parent = &path[..end];
            if parent != "/" && !self.dirs.iter().any(|dir| dir == parent) {
                self.dirs.push(parent.to_string());
            }
            index = end;
        }
    }

    fn parent_of(path: &str) -> &str {
        match path.rfind('/') {
            Some(0) | None => "/",
            Some(position) => &path[..position],
        }
    }

    fn base_of(path: &str) -> &str {
        &path[path.rfind('/').map_or(0, |position| position + 1)..]
    }

    fn take_inject(&mut self) -> Option<FsError> {
        self.inject.take()
    }
}

impl Vfs for MockFs {
    fn ls(&mut self, path: &[u8], sink: &mut dyn FnMut(&[u8], EntryKind)) -> Result<(), FsError> {
        if let Some(error) = self.take_inject() {
            return Err(error);
        }
        let path = core::str::from_utf8(path).map_err(|_| FsError::Invalid)?;
        if !self.dirs.iter().any(|dir| dir == path) {
            return Err(FsError::NotFound);
        }
        self.calls.push(format!("ls {path}"));
        for dir in &self.dirs {
            if dir != "/" && Self::parent_of(dir) == path {
                sink(Self::base_of(dir).as_bytes(), EntryKind::Dir);
            }
        }
        for (file, _) in &self.files {
            if Self::parent_of(file) == path {
                sink(Self::base_of(file).as_bytes(), EntryKind::File);
            }
        }
        Ok(())
    }

    fn read(&mut self, path: &[u8], offset: usize, out: &mut [u8]) -> Result<usize, FsError> {
        if let Some(error) = self.take_inject() {
            return Err(error);
        }
        let path = core::str::from_utf8(path).map_err(|_| FsError::Invalid)?;
        self.calls.push(format!("read {path} at={offset}"));
        let (_, data) = self
            .files
            .iter()
            .find(|(file, _)| file == path)
            .ok_or(FsError::NotFound)?;
        if offset >= data.len() {
            return Ok(0);
        }
        let count = core::cmp::min(out.len(), data.len() - offset);
        out[..count].copy_from_slice(&data[offset..offset + count]);
        Ok(count)
    }

    fn write(&mut self, path: &[u8], data: &[u8]) -> Result<(), FsError> {
        if let Some(error) = self.take_inject() {
            return Err(error);
        }
        let path = core::str::from_utf8(path).map_err(|_| FsError::Invalid)?;
        self.calls
            .push(format!("write {path} bytes={}", data.len()));
        if !self.dirs.iter().any(|dir| dir == Self::parent_of(path)) {
            return Err(FsError::NotFound);
        }
        match self.files.iter_mut().find(|(file, _)| file == path) {
            Some((_, target)) => *target = data.to_vec(),
            None => self.files.push((path.to_string(), data.to_vec())),
        }
        Ok(())
    }

    fn mkdir(&mut self, path: &[u8]) -> Result<(), FsError> {
        if let Some(error) = self.take_inject() {
            return Err(error);
        }
        let path = core::str::from_utf8(path).map_err(|_| FsError::Invalid)?;
        self.calls.push(format!("mkdir {path}"));
        if self.dirs.iter().any(|dir| dir == path) || self.files.iter().any(|(f, _)| f == path) {
            return Err(FsError::Exists);
        }
        if !self.dirs.iter().any(|dir| dir == Self::parent_of(path)) {
            return Err(FsError::NotFound);
        }
        self.dirs.push(path.to_string());
        Ok(())
    }

    fn rm(&mut self, path: &[u8]) -> Result<(), FsError> {
        if let Some(error) = self.take_inject() {
            return Err(error);
        }
        let path = core::str::from_utf8(path).map_err(|_| FsError::Invalid)?;
        self.calls.push(format!("rm {path}"));
        match self.files.iter().position(|(file, _)| file == path) {
            Some(index) => {
                self.files.remove(index);
                Ok(())
            }
            None => Err(FsError::NotFound),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Mock exec + Output
// ---------------------------------------------------------------------------------------------

struct MockExec {
    result: Result<u8, ExecError>,
    calls: Vec<String>,
}

impl MockExec {
    fn ok(code: u8) -> Self {
        Self {
            result: Ok(code),
            calls: Vec::new(),
        }
    }

    fn missing() -> Self {
        Self {
            result: Err(ExecError::NotFound),
            calls: Vec::new(),
        }
    }
}

impl Exec for MockExec {
    fn run(&mut self, path: &[u8]) -> Result<u8, ExecError> {
        self.calls.push(String::from_utf8_lossy(path).into_owned());
        self.result
    }
}

/// Đích in của test — newtype địa phương (luật orphan: `Vec<u8>` là kiểu ngoại).
#[derive(Default)]
struct Sink(Vec<u8>);

impl Output for Sink {
    fn out(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }
}

/// Chạy script trên mock; trả `(kết quả, stdout dạng chuỗi)`.
fn run_script(script: &str, fs: &mut MockFs, exec: &mut MockExec) -> (Result<u8, VsError>, String) {
    let program = match parse(script.as_bytes()) {
        Ok(program) => program,
        Err(error) => return (Err(error), String::new()),
    };
    let mut out = Sink::default();
    let result = run(&program, script.as_bytes(), fs, exec, &mut out);
    (result, String::from_utf8_lossy(&out.0).into_owned())
}

fn run_ok(script: &str) -> (u8, String) {
    let mut fs = MockFs::new();
    let mut exec = MockExec::missing();
    let (result, out) = run_script(script, &mut fs, &mut exec);
    (result.expect("script phai xanh"), out)
}

fn run_err(script: &str) -> VsError {
    let mut fs = MockFs::new();
    let mut exec = MockExec::missing();
    let (result, _) = run_script(script, &mut fs, &mut exec);
    result.expect_err("script phai do")
}

// ---------------------------------------------------------------------------------------------
// Ca kiểm
// ---------------------------------------------------------------------------------------------

#[test]
fn echo_va_bien_noi_tuyen() {
    let (code, out) = run_ok("set x chao\necho $x the-gioi\nset y \"hai word\"\necho [$y]\n");
    assert_eq!(code, 0);
    assert_eq!(out, "chao the-gioi\n[hai word]\n");
}

#[test]
fn set_cong_tru_co_kiem_tran() {
    let (_, out) = run_ok("set n 2\nset n $n + 3\necho n=$n\nset n $n - 10\necho n=$n\n");
    assert_eq!(out, "n=5\nn=-5\n");
    assert_eq!(
        run_err("set n 9223372036854775807\nset n $n + 1\n"),
        VsError::ArithmeticOverflow { line: 2 }
    );
}

#[test]
fn if_dung_thi_chay_sai_thi_bo() {
    let (_, out) =
        run_ok("set x 3\nif $x -eq 3\necho dung\nfi\nif $x -gt 9\necho sai\nfi\necho het\n");
    assert_eq!(out, "dung\nhet\n");
}

#[test]
fn so_sanh_chuoi_va_khac() {
    let (_, out) = run_ok("set s ok\nif $s = ok\necho bang\nfi\nif $s != hong\necho khac\nfi\n");
    assert_eq!(out, "bang\nkhac\n");
}

#[test]
fn while_lap_ba_lan() {
    let (_, out) =
        run_ok("set n 0\nwhile $n -lt 3\necho vong $n\nset n $n + 1\ndone\necho xong n=$n\n");
    assert_eq!(out, "vong 0\nvong 1\nvong 2\nxong n=3\n");
}

#[test]
fn while_vuot_tran_toomany_steps_fail_closed() {
    // `n` không đổi ⇒ vòng lặp chạm trần bước và phải trả lỗi CÓ TÊN, không treo.
    let error = run_err("set n 0\nwhile $n -lt 1\necho x\ndone\n");
    assert_eq!(error.name(), "TooManySteps");
    assert_eq!(error.code(), 70);
}

#[test]
fn nested_if_trong_while() {
    let (_, out) =
        run_ok("set n 0\nwhile $n -lt 2\nif $n = 0\necho khong\nfi\nset n $n + 1\ndone\n");
    assert_eq!(out, "khong\n");
}

#[test]
fn exit_3_tra_dung_ma() {
    let (code, out) = run_ok("echo truoc\nexit 3\necho sau\n");
    assert_eq!(code, 3);
    assert_eq!(out, "truoc\n");
}

#[test]
fn exit_ngoai_pham_vi_va_sai_so() {
    assert_eq!(run_err("exit 300\n"), VsError::ExitOutOfRange { line: 1 });
    assert_eq!(run_err("exit abc\n"), VsError::BadNumber { line: 1 });
}

#[test]
fn lenh_la_unknown_command() {
    assert_eq!(
        run_err("echo ok\nkhong-biet-lenh\n"),
        VsError::UnknownCommand { line: 2 }
    );
}

#[test]
fn bien_chua_dat_unset_variable() {
    assert_eq!(
        run_err("echo $chua_dat\n"),
        VsError::UnsetVariable { line: 1 }
    );
    assert_eq!(
        run_err("set x 1\nif $x -eq $y\nfi\n"),
        VsError::UnsetVariable { line: 2 }
    );
}

#[test]
fn run_tep_khong_ton_tai_notfound() {
    let mut fs = MockFs::new();
    let mut exec = MockExec::missing();
    let (result, _) = run_script("run /khong.elf\n", &mut fs, &mut exec);
    let error = result.expect_err("phai NotFound");
    assert_eq!(error, VsError::NotFound { line: 1 });
    assert_eq!(error.name(), "NotFound");
    assert_eq!(exec.calls, vec!["/khong.elf".to_string()]);
}

#[test]
fn run_thanh_cong_ket_thuc_voi_ma_elf() {
    let mut fs = MockFs::new();
    let mut exec = MockExec::ok(7);
    let (result, out) = run_script("echo truoc\nrun /hello.elf\necho sau\n", &mut fs, &mut exec);
    assert_eq!(result.expect("run mock xanh"), 7);
    assert_eq!(out, "truoc\n");
    assert_eq!(exec.calls, vec!["/hello.elf".to_string()]);
}

#[test]
fn thieu_fi_va_thua_fi_va_sai_khop() {
    assert_eq!(
        run_err("if $x = 1\necho trong\n"),
        VsError::MissingFi { line: 1 }
    );
    assert_eq!(run_err("echo x\nfi\n"), VsError::UnmatchedFi { line: 2 });
    assert_eq!(
        run_err("while $n -lt 1\nfi\n"),
        VsError::UnmatchedFi { line: 2 }
    );
    assert_eq!(
        run_err("if $x = 1\ndone\n"),
        VsError::UnmatchedDone { line: 2 }
    );
    assert_eq!(
        run_err("while $n -lt 1\n"),
        VsError::MissingDone { line: 1 }
    );
}

#[test]
fn chuoi_khong_dong_ngoac() {
    assert_eq!(
        run_err("echo \"chua dong\n"),
        VsError::UnterminatedQuote { line: 1 }
    );
    assert_eq!(run_err("echo \"a\"b\n"), VsError::BadQuote { line: 1 });
}

#[test]
fn set_sai_tham_so_va_toan_tu() {
    assert_eq!(run_err("set\n"), VsError::MissingArgument { line: 1 });
    assert_eq!(run_err("set x\n"), VsError::MissingArgument { line: 1 });
    assert_eq!(run_err("set x 1 * 2\n"), VsError::BadOperator { line: 1 });
    assert_eq!(run_err("set 1x 2\n"), VsError::BadVariableName { line: 1 });
}

#[test]
fn dieu_kien_sai_so_va_sai_dang() {
    assert_eq!(
        run_err("set x 1\nif $x -lt abc\nfi\n"),
        VsError::BadNumber { line: 2 }
    );
    assert_eq!(run_err("if x = 1\nfi\n"), VsError::BadCondition { line: 1 });
    assert_eq!(
        run_err("if $x == 1\nfi\n"),
        VsError::BadCondition { line: 1 }
    );
}

#[test]
fn duong_dan_sai_bad_path() {
    assert_eq!(run_err("cat relative.txt\n"), VsError::BadPath { line: 1 });
    assert_eq!(
        run_err("run /duong-dan-qua-dai.elf\n"),
        VsError::BadPath { line: 1 }
    );
}

#[test]
fn cat_doc_tung_khoi_va_bang_chung() {
    let data: Vec<u8> = (0..150u8).map(|byte| b'a' + byte % 26).collect();
    let expected = String::from_utf8(data.clone()).expect("ascii");
    let mut fs = MockFs::new().with_file("/a.txt", &data);
    let mut exec = MockExec::missing();
    let (result, out) = run_script("cat /a.txt\n", &mut fs, &mut exec);
    assert_eq!(result.expect("cat xanh"), 0);
    assert_eq!(out, format!("{expected}\n# vishell: cat ok bytes=150\n"));
}

#[test]
fn cat_tep_rong_va_tep_thieu() {
    let mut fs = MockFs::new().with_file("/rong.txt", b"");
    let mut exec = MockExec::missing();
    let (_, out) = run_script("cat /rong.txt\n", &mut fs, &mut exec);
    assert_eq!(out, "\n# vishell: cat ok bytes=0\n");
    let error = run_err("cat /khong.txt\n");
    assert_eq!(error, VsError::NotFound { line: 1 });
}

#[test]
fn ls_liet_ke_va_dem() {
    let mut fs = MockFs::new()
        .with_dir("/d")
        .with_file("/d/a.txt", b"a")
        .with_file("/d/b.txt", b"bb")
        .with_dir("/d/sub");
    let mut exec = MockExec::missing();
    let (_, out) = run_script("ls /d\n", &mut fs, &mut exec);
    assert_eq!(
        out,
        "  d sub\n  f a.txt\n  f b.txt\n# vishell: ls n=3 path=/d\n"
    );
    assert!(fs.calls.contains(&"ls /d".to_string()));
    assert_eq!(run_err("ls /khong\n"), VsError::NotFound { line: 1 });
}

#[test]
fn write_mkdir_rm_goi_dung_vfs() {
    let mut fs = MockFs::new();
    let mut exec = MockExec::missing();
    let script = "mkdir /d\nwrite /d/a.txt xin chao\ncat /d/a.txt\nrm /d/a.txt\nls /d\n";
    let (result, out) = run_script(script, &mut fs, &mut exec);
    assert_eq!(result.expect("script xanh"), 0);
    assert_eq!(
        fs.calls,
        vec![
            "mkdir /d".to_string(),
            "write /d/a.txt bytes=8".to_string(),
            "read /d/a.txt at=0".to_string(),
            "read /d/a.txt at=8".to_string(),
            "rm /d/a.txt".to_string(),
            "ls /d".to_string(),
        ]
    );
    assert!(out.contains("# vishell: write /d/a.txt bytes=8\n"));
    assert!(out.contains("# vishell: mkdir ok /d\n"));
    assert!(out.contains("# vishell: rm ok /d/a.txt\n"));
    assert!(out.contains("# vishell: ls n=0 path=/d\n"));
}

#[test]
fn loi_fs_duoc_chieu_co_ten() {
    let mut fs = MockFs::new();
    fs.inject = Some(FsError::NoService);
    let mut exec = MockExec::missing();
    let (result, _) = run_script("cat /a.txt\n", &mut fs, &mut exec);
    assert_eq!(
        result.expect_err("phai loi FS"),
        VsError::FsUnavailable { line: 1 }
    );
    let mut fs = MockFs::new().with_file("/a.txt", b"x");
    fs.inject = Some(FsError::Io);
    let (result, _) = run_script("rm /a.txt\n", &mut fs, &mut exec);
    assert_eq!(
        result.expect_err("phai loi FS"),
        VsError::FsError { line: 1 }
    );
}

#[test]
fn script_rong_chi_chu_thich_va_crlf() {
    let mut fs = MockFs::new();
    let mut exec = MockExec::missing();
    let (result, out) = run_script(
        "# chi chu thich\r\n\r\necho ok\r\n# het\r\n",
        &mut fs,
        &mut exec,
    );
    assert_eq!(result.expect("script xanh"), 0);
    assert_eq!(out, "ok\n");
    let (result, out) = run_script("", &mut fs, &mut exec);
    assert_eq!(result.expect("rong xanh"), 0);
    assert_eq!(out, "");
}

#[test]
fn tran_kich_ban_va_qua_nhieu_muc() {
    let long = vec![b'#'; MAX_SCRIPT_BYTES + 1];
    assert_eq!(parse(&long).unwrap_err(), VsError::ScriptTooLarge);

    // MAX_ITEMS + 1 dòng `echo` (vẫn vừa 2 KiB) ⇒ lỗi có tên, không cắt âm thầm.
    let mut script = String::new();
    for _ in 0..=MAX_ITEMS {
        script.push_str("echo x\n");
    }
    assert_eq!(
        parse(script.as_bytes()).unwrap_err(),
        VsError::TooManyItems {
            line: MAX_ITEMS as u16 + 1
        }
    );
}

#[test]
fn nguon_thu_vien_khong_co_unsafe() {
    // Bản sao kiểm máy của luật R5 + t0.sh: thư viện chỉ có `#![forbid(unsafe_code)]`, không khối
    // `unsafe`, không raw-bypass, không `unwrap`/`expect`/`panic!` ngoài `#[cfg(test)]`.
    //
    // **Vì sao ghép needle từ mảnh**: `v2 rules` R5 quét *văn bản thô* của mọi tệp `.rs` bằng
    // regex `unsafe[[:space:]]*(fn|impl|trait|extern|{)` — nếu tệp này chứa literal đó (dù chỉ
    // trong string) thì chính nó làm R5 đỏ. Ghép `"uns" + "afe"` giữ nguyên phép kiểm mà nguồn
    // vẫn sạch với bộ quét.
    let u = ["uns", "afe"].concat();
    let blocked = [
        [u.as_str(), " {"].concat(),
        [u.as_str(), " fn"].concat(),
        [u.as_str(), " impl"].concat(),
        [u.as_str(), " trait"].concat(),
        [u.as_str(), " extern"].concat(),
        ["allow(", u.as_str(), "_code)"].concat(),
        "asm!".to_string(),
        "peek_u64".to_string(),
        "poke_u64".to_string(),
        "read_volatile".to_string(),
        "write_volatile".to_string(),
        "atomic_load_".to_string(),
        "atomic_store_".to_string(),
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for name in [
        "lib.rs",
        "error.rs",
        "lexer.rs",
        "num.rs",
        "parser.rs",
        "vars.rs",
        "interp.rs",
        "wire.rs",
        "bin/vishell.rs",
    ] {
        let path = root.join(name);
        let text = std::fs::read_to_string(&path).expect("doc duoc nguon");
        for needle in &blocked {
            assert!(!text.contains(needle), "{name} co {needle}");
        }
        // Bỏ phần test (sau `#[cfg(test)]`) rồi kiểm token cấm.
        let production = text.split("#[cfg(test)]").next().unwrap_or("");
        for forbidden in ["unwrap(", "expect(", "panic!("] {
            assert!(
                !production.contains(forbidden),
                "{name} co {forbidden} ngoai test"
            );
        }
    }
    let lib = std::fs::read_to_string(root.join("lib.rs")).expect("doc lib.rs");
    assert!(lib.contains("#![forbid(unsafe_code)]"));
}
