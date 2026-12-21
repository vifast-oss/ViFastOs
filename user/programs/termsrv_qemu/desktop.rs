// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-890`** — `Desktop`: khởi tạo, marker audit/output, render, `poll_gateway`/Processes;
//! tách nguyên văn từ `termsrv_qemu.rs`.
//!
//! Nạp bằng `mod desktop;` (chỉ `desktop_gpu`) ở crate root `termsrv_qemu/main.rs`; `use super::*` lấy
//! struct/hằng/import của root.
use super::*;

impl Desktop {
    /// Mở GPU + bàn phím; **lỗi bất kỳ ⇒ `None`** kèm dòng `# term: desktop=0 stage=… reason=…`
    /// (fail-soft: vòng serve chạy tiếp serial-only, khác `gpukey_qemu` là `Exit`). Vẽ banner
    /// `ViFast desktop` + flush toàn khung một lần rồi in `# term: desktop=1 …`.
    pub(super) fn init() -> Option<Box<Desktop>> {
        let caps = BootCaps::new(
            SELF_VSPACE as u16,
            D_RAM_UNTYPED,
            D_IRQ_CTRL,
            D_PCI_ECAM,
            D_GPU_BAR,
        );
        let mut inv = SysInvoke;
        let layout = gdev::Layout::new(D_ECAM_VA, D_GPU_BAR_VA, D_GPU_DMA_VA, 0, 0);
        let (ecam, found_gpu, report_gpu) = match gdev::probe(&mut inv, &caps, &layout) {
            Ok(triple) => triple,
            Err(error) => {
                term_line!("desktop=0 stage=probe reason={}", error.name());
                return None;
            }
        };
        // **`KT-882`** (`DM-19`) — RNG trong tiến trình tin cậy: ECAM đã map bởi probe ở trên;
        // vắng thiết bị ⇒ `None` + `# rng: no device …`, desktop vẫn chạy (auth fail-closed).
        let mut rng = termsrv_rng::init(&mut inv);
        // **`KT-866b`** — boot tag 32 B CSPRNG cho marker `audit-head`. Vắng/hỏng RNG ⇒ `None`
        // (fail-closed: không phát head; không fallback thời gian/PID/hằng).
        let mut audit_tag: Option<[u8; 32]> = None;
        if let Some(r) = rng.as_mut() {
            let mut tag = [0u8; 32];
            let filled = r
                .fill(&mut tag, vifast_rngsrv::FILL_TIMEOUT_NS)
                .map(|n| n == tag.len())
                .unwrap_or(false);
            if filled && tag.iter().any(|b| *b != 0) {
                audit_tag = Some(tag);
            }
        }
        let gpu_bar = match d_map_bar_frame(&mut inv, D_GPU_BAR, D_GPU_BAR_VA) {
            Ok(bar) => bar,
            Err(code) => {
                term_line!("desktop=0 stage=gpu_bar abi={}", code);
                return None;
            }
        };
        let (gpu_region_dma, gpu_dma_pa) = match DmaRegion::map_from_cap(
            SELF_VSPACE,
            u64::from(D_GPU_DMA),
            D_GPU_DMA_VA as usize,
            DMA_FRAME_BYTES,
        ) {
            Ok(pair) => pair,
            Err(error) => {
                term_line!("desktop=0 stage=gpu_dma detail={:?}", error);
                return None;
            }
        };
        let gpu_token = match DmaBuf::new(gpu_region_dma, 0, DMA_FRAME_BYTES, gpu_dma_pa) {
            Ok(token) => token,
            Err(error) => {
                term_line!("desktop=0 stage=gpu_dma_buf detail={:?}", error);
                return None;
            }
        };
        let reserved = gdev::Reserved {
            bar: gpu_bar,
            token: gpu_token,
            dma_pa: gpu_dma_pa,
        };
        let pci_gpu = match gdev::bind_bar(&report_gpu, &reserved.bar) {
            Ok(pci) => pci,
            Err(error) => {
                term_line!("desktop=0 stage=gpu_bind reason={}", error.name());
                return None;
            }
        };
        let gpu_region_owned = match gdev::bar_region(&reserved.bar) {
            Ok(region) => region,
            Err(error) => {
                term_line!("desktop=0 stage=gpu_region reason={}", error.name());
                return None;
            }
        };
        // `BarWindow<'a>` mượn region ⇒ leak region một lần lúc khởi tạo (tiến trình thường
        // trú, không bao giờ unmap) để cửa sổ sống tới suốt vòng serve.
        let gpu_region: &'static _ = Box::leak(Box::new(gpu_region_owned));
        let (mut gpu_bus, mut gpu_dma) =
            match gdev::attach_device(gpu_region, &pci_gpu, reserved.token) {
                Ok(pair) => pair,
                Err(error) => {
                    term_line!("desktop=0 stage=gpu_attach reason={}", error.name());
                    return None;
                }
            };
        let ioas_gpu =
            gdev::attach_optional(&mut inv, &caps, found_gpu.bdf, D_SLOT_IOS).unwrap_or(None);
        let mut gpu_clock = GpuClock::new(D_GPU_SPINS);
        let mut gpu = match GpuSrv::init(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock, &pci_gpu) {
            Ok(gpu) => gpu,
            Err(error) => {
                term_line!(
                    "desktop=0 stage=gpu_init reason={} detail={}",
                    error.name(),
                    error.detail()
                );
                return None;
            }
        };
        if let Err(error) = gpu.display_info(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
            term_line!(
                "desktop=0 stage=display_info reason={} detail={}",
                error.name(),
                error.detail()
            );
            return None;
        }
        if let Err(error) = gpu.create_2d(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
            term_line!(
                "desktop=0 stage=create_2d reason={} detail={}",
                error.name(),
                error.detail()
            );
            return None;
        }
        if let Err(error) = gpu.attach_backing(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
            term_line!(
                "desktop=0 stage=attach_backing reason={} detail={}",
                error.name(),
                error.detail()
            );
            return None;
        }
        if let Err(error) = gpu.set_scanout(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
            term_line!(
                "desktop=0 stage=set_scanout reason={} detail={}",
                error.name(),
                error.detail()
            );
            return None;
        }
        // ---- bàn phím (chuỗi init chép `gpukey_qemu` mục (2)) -------------------------
        let kbd = match idev::find(&ecam, vifast_pcidrv::SCAN) {
            Ok(found) => found,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_find detail={}", error.detail());
                return None;
            }
        };
        let report_kbd = match idev::report(&ecam, kbd.bdf) {
            Ok(report) => report,
            Err(error) => {
                term_line!(
                    "desktop=0 stage=kbd_report reason={} detail={}",
                    error.name(),
                    error.detail()
                );
                return None;
            }
        };
        let kbd_bar = match d_map_bar_frame(&mut inv, D_INPUT_BAR, D_INPUT_BAR_VA) {
            Ok(bar) => bar,
            Err(code) => {
                term_line!("desktop=0 stage=kbd_bar abi={}", code);
                return None;
            }
        };
        let pci_kbd = match idev::bind_bar(&report_kbd, &kbd_bar) {
            Ok(pci) => pci,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_bind reason={}", error.name());
                return None;
            }
        };
        let kbd_region_owned = match idev::bar_region(&kbd_bar) {
            Ok(region) => region,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_region reason={}", error.name());
                return None;
            }
        };
        let kbd_region: &'static _ = Box::leak(Box::new(kbd_region_owned));
        // KT-831: DMA bàn phím dùng frame boot cấp sẵn ở slot 41 (không retype runtime).
        let kbd_dma_slot = D_SLOT_INPUT_DMA;
        let (kbd_region_dma, kbd_dma_pa) = match DmaRegion::map_from_cap(
            SELF_VSPACE,
            kbd_dma_slot,
            D_INPUT_DMA_VA as usize,
            D_INPUT_DMA_BYTES,
        ) {
            Ok(pair) => pair,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_dma detail={:?}", error);
                return None;
            }
        };
        let kbd_token = match DmaBuf::new(kbd_region_dma, 0, D_INPUT_DMA_BYTES, kbd_dma_pa) {
            Ok(token) => token,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_dma_buf detail={:?}", error);
                return None;
            }
        };
        let (mut kbd_bus, mut kbd_dma) = match idev::attach_device(kbd_region, &pci_kbd, kbd_token)
        {
            Ok(pair) => pair,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_attach reason={}", error.name());
                return None;
            }
        };
        let ioas_kbd = idev::attach_optional(&mut inv, &caps, kbd.bdf, D_SLOT_IOS).unwrap_or(None);
        let mut input = InputSrv::new();
        if let Err(error) = input.init(&mut kbd_bus, &mut kbd_dma, &pci_kbd) {
            term_line!(
                "desktop=0 stage=kbd_init reason={} detail={}",
                error.name(),
                error.detail()
            );
            return None;
        }
        // ---- **`KT-840`** tablet (input thứ hai) — fail-soft: vắng/hỏng ⇒ log + không con trỏ.
        let tablet = match open_tablet(&mut inv, &caps, &ecam, kbd.bdf, &kbd_bar, kbd_region) {
            Ok(tablet) => Some(Box::new(tablet)),
            Err(reason) => {
                term_line!("desktop: tablet=0 reason={}", reason);
                None
            }
        };
        // **KT-835** — map buffer `fs.vidl` một lần, dựng Files backend TRƯỚC `Gateway::new`
        // (sau KT-831 `Gateway` không mở `tree_mut()`): `DesktopBackend::init` cần đọc `/` thật.
        let termsrv_audit::Prepared { files, mapped } = termsrv_audit::prepare();
        // **`KT-873`** — dựng **lazy** (chưa Elm): `boot_elm` chạy sau khi khung init trả về.
        let mut gw = match files {
            Some(files) => GuestDesktop::new_with_files_lazy(files),
            None => GuestDesktop::new_lazy(),
        };
        // **compat `app-rig-kt872`** — ảnh rig KT-872 giữ `NodeId`/số node cũ (app root=10);
        // ảnh sản phẩm/app-rig không bật.
        #[cfg(app_rig_kt872)]
        gw.set_legacy_ids(true);
        let mut desktop = Box::new(Desktop {
            gpu,
            gpu_bus,
            gpu_dma,
            gpu_clock,
            kbd_bus,
            kbd_dma,
            input,
            tablet,
            term_in: TermIn::new(),
            ui: DesktopState::new(),
            gw,
            term_text: [0u8; 1024],
            term_text_len: 0,
            term_dirty: false,
            audit_printed: 0,
            lease_printed: "",
            native_sel_printed: usize::MAX,
            pending_printed: None,
            confirm_from_gateway: false,
            serial_line_open: false,
            flush_errors: 0,
            ioas_gpu: match ioas_gpu {
                Some(domain) => domain as i64,
                None => -1,
            },
            ioas_kbd: match ioas_kbd {
                Some(domain) => domain as i64,
                None => -1,
            },
            files_refresh_pending: None,
            next_files_poll_tick: 0,
            native_sel_pending: None,
            files_poll_defer: false,
            render_dirty: false,
            render_activity: false,
            next_render_tick: 0,
            // **`KT-846b`** — cấp trễ ở lần poll WS đầu (boot không tốn heap/stack WS).
            ws: None,
            rng,
            resize_markers: Vec::new(),
            proc_next_tick: 0,
            proc_pending: false,
            // **`KT-880`** — IME native khởi động Off (không đổi hành vi ảnh khi không toggle).
            ime: desktop_ime::ImeState::new(),
            app_bridge: app_bridge::AppBridge::new(),
        });
        // KT-831: seed terminal text + phát snapshot gateway ban đầu ra serial (COBS).
        desktop.append_term_text(b"ViFast desktop\n");
        desktop.flush_terminal_to_gateway();
        desktop.flush_gateway_out();
        // **`KT-742`** — cài sink audit bền **sau** khi `GuestDesktop` đã dựng (`gw` đã `pub`);
        // buffer ô 32 đã được `prepare()` map (KT-835). Fail-soft: map/store lỗi ⇒ không cài sink, vẫn chạy desktop;
        // marker chẩn đoán (`audit-fs`/`audit-recover`) **không** chứa token `audit-durable`.
        match termsrv_audit::attach_audit(&mut desktop.gw, mapped, audit_tag) {
            Ok(attached) => {
                uigw_line!(
                    "audit-recover records={} torn={} corrupt={}",
                    attached.records,
                    attached.torn as u8,
                    attached.corrupt
                );
                // **`KT-866b`** — head sau `recover`, phát **trước** khi WS listener nhận kết
                // nối (poll_ws chạy ở vòng serve sau `Desktop::init`). Không tag ⇒ fail-closed.
                if !termsrv_audit::emit_head(
                    attached.head.seq,
                    &attached.head.hash,
                    attached.head.len,
                ) {
                    uigw_line!("audit-head-absent err=no-rng");
                }
            }
            Err(error) => {
                uigw_line!("audit-fs ok=0 err={}", error.slug());
                let reason = if audit_tag.is_some() {
                    "store"
                } else {
                    "no-rng"
                };
                uigw_line!("audit-head-absent err={}", reason);
            }
        }
        Some(desktop)
    }

    /// **`KT-873`** — dựng app Elm Files/Processes/Text + render lần đầu sau khi khung
    /// `Desktop::init` đã trả về (stack 7 trang sát đáy, xem `DesktopBackend::ensure_elm`).
    pub(super) fn boot_elm(&mut self) {
        self.gw.boot_elm();
    }

    /// **KT-831** — marker `[UIGW] ready heap=<used>/<cap>` sau khi desktop dựng xong.
    pub(super) fn emit_ready(&self) {
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!("ready heap={}/{}", used, cap);
    }

    fn actor_name(actor: Actor) -> &'static str {
        match actor {
            Actor::Local => "local",
            Actor::Agent(_) => "agent",
            Actor::Remote(_) => "remote",
            // **`KT-870`** — audit app bridge (marker `actor=app`).
            Actor::App(_) => "app",
        }
    }

    /// In marker audit mới (từ AuditLog guest) — `seq/actor/op/decision/reason/ticket`.
    fn emit_audit_markers(&mut self) {
        let total = self.gw.audit_log().len();
        if total <= self.audit_printed {
            return;
        }
        let entries = self.gw.audit_log();
        for e in &entries[self.audit_printed..] {
            let actor = Self::actor_name(e.actor);
            let (mut op, decision, reason, ticket) = match &e.outcome {
                AuditOutcome::Allowed => ("action", "allow", "-", None),
                AuditOutcome::LeaseGranted => ("req_write", "allow", "-", None),
                AuditOutcome::PendingConfirm(t) => ("action", "pending", "-", Some(*t)),
                AuditOutcome::Confirmed(t) => ("action", "approved", "-", Some(*t)),
                AuditOutcome::ConfirmDenied(t) => ("action", "rejected", "-", Some(*t)),
                AuditOutcome::Rejected(r) => ("action", "deny", *r, None),
            };
            if e.summary == "request_write" {
                op = "req_write";
            } else if e.summary == "confirm" {
                op = "confirm";
            }
            match ticket {
                Some(t) => uigw_line!(
                    "audit seq={} actor={} op={} decision={} reason={} ticket={}",
                    e.seq,
                    actor,
                    op,
                    decision,
                    reason,
                    t
                ),
                None => uigw_line!(
                    "audit seq={} actor={} op={} decision={} reason={} ticket=-",
                    e.seq,
                    actor,
                    op,
                    decision,
                    reason
                ),
            }
        }
        self.audit_printed = total;
    }

    /// **`KT-742`** — in marker `# [UIGW] audit-durable seq=<record_seq> ok=1` (hoặc `ok=0
    /// err=<slug>`) cho các bản ghi sink đã `write+sync` xong; FIFO; 0 cấp phát. Gate
    /// `serial_line_open` do [`Desktop::flush_gateway_out`] giữ như mọi marker `[UIGW]`.
    fn emit_durable_markers(&mut self) {
        while let Some(marker) = termsrv_audit::pop_marker() {
            if marker.ok {
                uigw_line!("audit-durable seq={} ok=1", marker.seq);
                // **`KT-866b`** — head chỉ phát sau append + sync bền; marker cũ giữ nguyên.
                termsrv_audit::emit_head(marker.seq, &marker.hash, marker.len);
            } else {
                uigw_line!(
                    "audit-durable seq={} ok=0 err={}",
                    marker.seq,
                    termsrv_audit::err_slug(marker.err)
                );
            }
        }
    }

    /// In marker khi holder lease đổi (`local|agent|remote|none`).
    fn emit_lease_marker(&mut self) {
        let kind = self.gw.lease_kind();
        if kind != self.lease_printed {
            uigw_line!("lease holder={} seq={}", kind, self.gw.seq());
            self.lease_printed = kind;
        }
    }

    /// In `confirm=pending ticket=<t>` đúng một lần khi gateway mở phiếu mới.
    fn emit_pending_marker(&mut self) {
        let cur = self.gw.pending_confirm().map(|p| p.ticket);
        if let Some(t) = cur {
            if self.pending_printed != Some(t) {
                uigw_line!("confirm=pending ticket={}", t);
                self.pending_printed = Some(t);
            }
        } else {
            self.pending_printed = None;
        }
    }

    /// In `# [UIGW] stats audit=… seq=… heap=<used>/<cap>` (đo để chống OOM bump heap).
    fn emit_stats(&self) {
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!(
            "stats audit={} seq={} heap={}/{}",
            self.gw.audit_len(),
            self.gw.seq(),
            used,
            cap
        );
    }

    /// KT-831: đẩy mọi khung COBS (Event) của gateway ra serial.
    pub(super) fn flush_gateway_out(&mut self) {
        // Text shell và khung/marker dùng chung UART; nếu dòng output đang mở thì hoãn hết
        // (khung + marker `[UIGW]`) tới khi shell in newline, tránh cắt `# shell: …`/`shell>`.
        if self.serial_line_open {
            return;
        }
        if let Some(next) = self.native_sel_pending.take() {
            if self.native_sel_printed != next {
                uigw_line!("native sel={}", next);
                self.native_sel_printed = next;
            }
        }
        let audit_before = self.gw.audit_len();
        let lease_before = self.lease_printed;
        let pending_before = self.pending_printed;
        self.emit_audit_markers();
        self.emit_durable_markers();
        self.emit_pending_marker();
        self.emit_lease_marker();
        // **`KT-841b`** — marker resize sau khi authority `termsrv` áp dụng (kèm size thực).
        // Nhiều yêu cầu có thể được áp trong một lượt drain ngắn ⇒ in **mọi** marker chờ.
        let mut resize_emitted = false;
        for i in 0..self.resize_markers.len() {
            let (cols, rows, status, actual_cols, actual_rows) = self.resize_markers[i];
            uigw_line!(
                "term resize cols={} rows={} status={} size={}x{}",
                cols,
                rows,
                status,
                actual_cols,
                actual_rows
            );
            resize_emitted = true;
        }
        self.resize_markers.clear();
        let emitted = self.gw.has_out();
        if emitted {
            self.gw.flush_out(|bytes| vifast_user_abi::put(bytes));
        }
        // Giữ marker text thẳng hàng dòng: COBS là byte nhị phân trên cùng UART.
        if emitted {
            vifast_user_abi::put(b"\n");
        }
        // Chỉ in stats khi có hoạt động thật (khung/marker/audit/lease/pending đổi) — tránh
        // spam mỗi vòng poll (hàng chục nghìn dòng) và tránh cắt dòng text shell.
        let mut activity = emitted
            || resize_emitted
            || self.gw.audit_len() != audit_before
            || self.lease_printed != lease_before
            || self.pending_printed != pending_before;
        // **`KT-843`** (`DM-06`) — marker gen Files đổi (in sau khung COBS + newline; 0 alloc).
        if let Some(generation) = self.files_refresh_pending.take() {
            uigw_line!("files refresh gen={} n={}", generation, self.file_count());
            activity = true;
        }
        // **`KT-884`** — cây Processes đổi do nguồn `PS_REPLY` thật: `mark_render_dirty()` đã
        // đẩy `Upsert`/`Remove` (WS + Native); bằng chứng serial đọc ở `stats`/WS seq, không
        // thêm marker riêng (trần trang 96/96).
        if activity {
            self.emit_stats();
        }
    }

    fn file_count(&self) -> usize {
        self.gw.file_count()
    }

    /// **`KT-883`** — số mục chọn được của từng cửa sổ **từ cây** (generic N cửa sổ: Files/
    /// Processes/Text…) + số cửa sổ dùng cho máy trạng thái (kẹp `MAX_WINDOWS`); Terminal là
    /// cửa sổ 0 theo cây (shell input), không hard-code tên panel.
    pub(super) fn window_counts(&self) -> ([usize; MAX_WINDOWS], usize) {
        let mut counts = [0usize; MAX_WINDOWS];
        let nodes = TreeNodes(self.gw.tree());
        let n = fill_window_counts(&nodes, &mut counts).min(MAX_WINDOWS);
        (counts, n)
    }

    /// Chỉ số cửa sổ Files trong cây (theo `files_window_id`, không hard-code 1).
    pub(super) fn files_panel(&self) -> Option<usize> {
        let id = self.gw.gw.backend().files_window_id();
        self.gw
            .tree()
            .iter()
            .filter(|n| n.role == vifast_ui_proto::Role::Window)
            .position(|n| n.id == id)
    }

    /// Nhãn cửa sổ thứ `panel` từ cây (log marker; fallback `"Unknown"`).
    pub(super) fn panel_label(&self, panel: usize) -> &str {
        self.gw
            .tree()
            .iter()
            .filter(|n| n.role == vifast_ui_proto::Role::Window)
            .nth(panel)
            .and_then(|n| n.label.as_deref())
            .unwrap_or("Unknown")
    }

    fn panel_index_for_node(&self, node: Option<u32>) -> (usize, usize) {
        let files = self.files_panel().unwrap_or(0);
        if let Some(n) = node {
            if let Some(i) = self.gw.file_index(n) {
                return (files, i);
            }
        }
        let count = self.gw.file_count();
        let sel = if count == 0 {
            0
        } else {
            self.ui
                .selected
                .get(files)
                .copied()
                .unwrap_or(0)
                .min(count - 1)
        };
        (files, sel)
    }

    pub(super) fn sync_selection_from_gateway(&mut self) {
        let Some(files) = self.files_panel() else {
            return;
        };
        let count = self.gw.file_count();
        let mut next = self.ui.selected.get(files).copied().unwrap_or(0);
        if count == 0 {
            next = 0;
        } else if let Some(sel) = self.gw.selected_file_node() {
            if let Some(i) = self.gw.file_index(sel) {
                next = i;
            } else if next >= count {
                next = count - 1;
            }
        } else if next >= count {
            next = count - 1;
        }
        if let Some(slot) = self.ui.selected.get_mut(files) {
            *slot = next;
        }
        if self.native_sel_printed != next {
            if self.serial_line_open {
                self.native_sel_pending = Some(next);
            } else {
                uigw_line!("native sel={}", next);
                self.native_sel_printed = next;
            }
        }
    }

    /// Đồng bộ confirm từ gateway vào DesktopState để renderer vẽ hộp thoại trên QEMU.
    pub(super) fn sync_confirm_from_gateway(&mut self) {
        if let Some(p) = self.gw.pending_confirm() {
            if self.ui.confirm.is_none() {
                let (panel, index) = self.panel_index_for_node(p.node);
                self.ui.confirm = Some(ConfirmState { panel, index });
                if let Some(files) = self.files_panel() {
                    self.ui.focus = files;
                }
                self.confirm_from_gateway = true;
            }
        } else if self.confirm_from_gateway {
            // **`KT-866`** (`D-08`) — phiếu gateway đã hết TTL/bị huỷ: đóng modal. Không để
            // Enter rơi xuống UX local (`ConfirmAccepted` có thể xoá tệp ngoài ý muốn).
            self.ui.confirm = None;
            self.confirm_from_gateway = false;
        }
    }

    /// Vẽ toàn khung desktop đa panel (renderer 0-heap) + flush toàn bộ.
    /// **`KT-840`**: màn hình guest giờ là **desktop 3 panel thật** (`render_desktop_static`),
    /// không còn đường terminal-only `Term::render`.
    pub(super) fn flush_full(&mut self, _term: &mut Term) -> Result<(), ()> {
        self.render_desktop_full()
    }

    /// Render+flush toàn bộ màn hình theo trạng thái gateway + DesktopState hiện tại.
    fn render_desktop_full(&mut self) -> Result<(), ()> {
        // KT-831: không sync selection từ gateway (gateway là no-op cho terminal/select)
        // để ui.selected giữ giá trị do on_key đặt.
        self.sync_confirm_from_gateway();
        let nodes = TreeNodes(self.gw.tree());
        // **`KT-842`** — Editor (nếu mở) mượn thẳng buffer cố định của `GuestDesktop`.
        let editor = if self.gw.editor_open() {
            Some(EditorPane {
                path: self.gw.editor_path(),
                text: self.gw.editor_text(),
                dirty: self.gw.editor_dirty(),
                status: self.gw.editor_status(),
            })
        } else {
            None
        };
        // **`KT-880`** — status bar hiển thị mode/preedit IME Terminal (Editor hiển thị preedit
        // ngay trong buffer; preedit không bao giờ vào cây/`seq`/audit).
        let ime_field = self.ime_field_kind();
        #[cfg(not(app_rig_kt872))]
        let ime_preedit = if self.gw.editor_open() {
            ""
        } else {
            self.ime.service.preedit()
        };
        #[cfg(app_rig_kt872)]
        let ime_preedit = "";
        let ime_view = ImeView {
            mode: self.ime_mode_view(),
            field_kind: ime_field,
            preedit: ime_preedit,
        };
        // **`KT-880b`** — `TextField` trong cây đang focus: preedit/cursor hiển thị native qua
        // `FieldView` (chỉ đọc; preedit không vào cây/`seq`/audit).
        let field_node = self.focused_text_field();
        let ime_field_mode = self.ime_mode_view();
        #[cfg(not(app_rig_kt872))]
        let tf_preedit = if field_node.is_some() {
            self.ime.service.preedit()
        } else {
            ""
        };
        #[cfg(app_rig_kt872)]
        let tf_preedit = "";
        let field_cursor = field_node
            .and_then(|n| self.gw.tree().get(n))
            .and_then(|n| match &n.value {
                vifast_ui_proto::Value::Text(t) => Some(t.chars().count() as u32),
                _ => None,
            })
            .unwrap_or(0);
        let field_view = field_node.map(|node| FieldView {
            node,
            field_kind: vifast_ui_proto::FieldKind::Text,
            ime_mode: ime_field_mode,
            preedit: tf_preedit,
            preedit_cursor: tf_preedit.chars().count() as u32,
            cursor: field_cursor,
            selection: None,
        });
        let screen = &mut self.gpu_dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES];
        render_desktop_static_with_ime(
            screen,
            FB_WIDTH as usize,
            FB_HEIGHT as usize,
            FB_STRIDE,
            &nodes,
            "ViFastOS Desktop",
            &self.ui,
            editor.as_ref(),
            field_view.as_ref(),
            Some(&ime_view),
        )
        .map_err(|_| ())?;
        self.gpu_dma.sync_for_device(FB_OFFSET, FB_BYTES);
        self.gpu
            .flush(
                Rect::full(FB_WIDTH, FB_HEIGHT),
                &mut self.gpu_bus,
                &mut self.gpu_dma,
                &mut self.gpu_clock,
            )
            .map_err(|_| ())?;
        Ok(())
    }

    /// Cập nhật text terminal (đệm cố định) và đồng bộ node Terminal trong gateway.
    pub(super) fn append_term_text(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.term_text_len >= self.term_text.len() {
                // trượt cửa sổ: bỏ nửa đầu, giữ nửa cuối
                let keep = self.term_text.len() / 2;
                let start = self.term_text_len - keep;
                let mut i = 0;
                while i < keep {
                    self.term_text[i] = self.term_text[start + i];
                    i += 1;
                }
                self.term_text_len = keep;
            }
            let ch = if b == b'\n' || b == b'\r' || (b >= 0x20 && b < 0x7f) {
                b
            } else {
                b'.'
            };
            self.term_text[self.term_text_len] = ch;
            self.term_text_len += 1;
        }
        // KT-831: gộp đồng bộ terminal — `mirror` chỉ đánh dấu; mỗi vòng poll mới đẩy gateway
        // (tái dùng `String` của Node Terminal, không cấp phát lại mỗi chunk).
        self.term_dirty = true;
    }

    /// KT-831: đẩy text terminal đã gộp vào gateway (delta `Upsert` + `seq`).
    pub(super) fn flush_terminal_to_gateway(&mut self) {
        if !self.term_dirty {
            return;
        }
        // KT-831: gộp theo **prompt** `shell>\n` — vừa bảo đảm ranh giới dòng (khung COBS không
        // cắt text shell), vừa gộp mọi chunk output của một lệnh/boot thành **một** Upsert
        // (heap bump 64 KiB không chịu nổi 1 event/chunk).
        const PROMPT: &[u8] = b"shell>\n";
        let len = self.term_text_len;
        if len < PROMPT.len() || &self.term_text[len - PROMPT.len()..len] != PROMPT {
            return;
        }
        let text = core::str::from_utf8(&self.term_text[..self.term_text_len]).unwrap_or("");
        self.gw.set_terminal_text(text);
        self.term_dirty = false;
    }

    /// **`KT-841b`** — chỉ **cập nhật tick gateway** (rate-limit/lease TTL) trước khi drain ring.
    /// KHÔNG gọi `poll_files_generation` (fs.vidl): lần poll Files phải chạy **sau**
    /// `poll_keyboard` để cờ `files_poll_defer` (KT-843) hoãn nó khi có phím — nếu không, IPC fs
    /// làm đầy 16 đệm `virtio-input` và QEMU huỷ lô phím kế tiếp (đo được: Editor check 5 mất
    /// `Alt+C`/các phím sau `Ctrl+S`, `files refresh` chạy ngay trong lúc Editor mở).
    pub(super) fn refresh_gateway_tick(&mut self) {
        let r = syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0);
        if r[0] == 0 {
            self.gw.tick(r[1] / 100_000_000);
        }
    }

    /// **`KT-849`** — đánh dấu khung bẩn + có hoạt động (đẩy lùi vẽ thưa).
    pub(super) fn mark_render_dirty(&mut self) {
        self.render_dirty = true;
        self.render_activity = true;
    }

    /// **`KT-849`** — vẽ khung **ngay** (trước marker harness chờ). Harness chỉ gửi lô phím kế
    /// sau khi thấy marker ⇒ lúc vẽ không có lô phím mới, 16 đệm `virtio-input` không tràn.
    pub(super) fn render_now(&mut self) {
        let _ = self.render_desktop_full();
        self.render_dirty = false;
    }

    /// **`KT-849`** — vẽ thưa: chỉ khi khung bẩn và bàn phím/đầu ra/tablet đã im
    /// ≥ [`RENDER_QUIET_TICKS`]; mỗi hoạt động mới lại đẩy lùi mốc.
    fn render_if_quiet(&mut self, tick: u64) {
        if self.render_activity {
            self.render_activity = false;
            self.next_render_tick = tick.saturating_add(RENDER_QUIET_TICKS);
        }
        if self.render_dirty && tick >= self.next_render_tick {
            let _ = self.render_desktop_full();
            self.render_dirty = false;
        }
    }

    /// KT-831: một vòng poll gateway — tick TTL, đẩy terminal gộp, xuất khung + marker.
    ///
    /// **`KT-849`** — nhận `srv`/`input_bytes` để vét bàn phím ngay **trước và sau** mỗi IPC
    /// dài (fs `generation()` ~150 ms yên máy, `poll_ws` ~100 ms/lượt): phím tới trong lúc chờ
    /// IPC không nằm lại trong 16 đệm `virtio-input` rồi bị QEMU huỷ cả lô.
    pub(super) fn poll_gateway(&mut self, srv: &mut TermSrv, input_bytes: &mut u64) -> u64 {
        let mut tick_now = 0u64;
        let r = syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0);
        if r[0] == 0 {
            let tick = r[1] / 100_000_000;
            tick_now = tick;
            // `LEASE_TTL=150` tick × 10 Hz = 15 s.
            self.gw.tick(tick);
            // **`KT-843`** — poll `generation()` thưa (1 IPC); chỉ refresh khi gen đổi.
            let mut ws_defer_this_tick = false;
            if tick >= self.next_files_poll_tick {
                // **`KT-849`** — vét bàn phím ngay trước khi quyết định: phím tới sau lượt
                // `poll_keyboard` của vòng serve (nhưng trước lúc gọi fs IPC) vẫn được thấy ⇒
                // hoãn fs/ws poll thay vì làm tràn đệm lúc driver còn đang gửi lô.
                self.poll_keyboard(srv, input_bytes);
                if self.files_poll_defer {
                    // Đang có bàn phím (gồm HMP sendkey giữ phím ~100 ms): nhường input trước,
                    // không để refresh fs.vidl làm đầy 16 đệm virtio-input rồi QEMU huỷ lô.
                    self.files_poll_defer = false;
                    self.next_files_poll_tick = tick.saturating_add(FILES_QUIET_TICKS);
                    // **`KT-841b`** — cùng lý do, hoãn luôn `poll_ws` (socket IPCs) ở tick
                    // "nhường bàn phím" này: trên nền KT-846b, WS poll trước đây chạy ngay sau
                    // file poll đã hoãn và vẫn đủ làm QEMU huỷ lô phím sau Ctrl+S (Editor check 5
                    // đỏ); WS poll lại ở tick sau (last_tick cũ ⇒ need_ws). WS vẫn chạy 10 Hz.
                    ws_defer_this_tick = true;
                } else {
                    self.next_files_poll_tick = tick.saturating_add(FILES_POLL_TICKS);
                    let generation = self.gw.poll_files_generation();
                    // **`KT-849`** — vét bàn phím ngay sau IPC fs: driver HMP gửi lô kế trong
                    // lúc `termsrv` chặn chờ `fs`; không vét thì lô đó nằm lại tới 16 đệm.
                    self.poll_keyboard(srv, input_bytes);
                    if let Some(generation) = generation {
                        // Danh sách có thể đã ngắn lại (xoá từ shell) ⇒ kẹp lại index chọn Native.
                        self.sync_selection_from_gateway();
                        self.files_refresh_pending = Some(generation);
                    }
                }
            }
            // **`KT-846b`** — WS server trong guest: poll thưa 1 lần/tick (10 Hz) — accept ≤3
            // kết nối, recv/send `socket.vidl`, handshake/khung qua `GuestDesktop::ws_*`.
            let need_ws = self.ws.as_ref().is_none_or(|ws| ws.last_tick != tick);
            if need_ws && !ws_defer_this_tick {
                if self.ws.is_none() {
                    self.ws = Some(Box::new(WsIo::new()));
                }
                if let Some(ws) = self.ws.as_mut() {
                    ws.last_tick = tick;
                }
                // **`KT-849`** — vét bàn phím trước/sau lượt WS (nhiều `socket.vidl` IPC/blượt).
                self.poll_keyboard(srv, input_bytes);
                self.poll_ws(srv, input_bytes);
                self.poll_keyboard(srv, input_bytes);
            }
            // **`KT-884`** — nhịp refresh Processes (1 s): `NBSend(PS_REQ_TERM)` + `NBRecv`
            // không chặn; chỉ refresh cây Gateway khi nhận `PS_REPLY` (không thêm poll/không
            // đụng nhịp idle KT-858).
            self.poll_processes(tick);
            // **`KT-872`** — transport app bridge thật (app process ↔ gateway) trước khi vẽ
            // thưa: patch/register/teardown đánh dấu dirty + phát event tới WS/client.
            self.poll_app_bridge();
            // **`KT-849`** — vẽ khung thưa sau khi đã im; xong trước khi in marker của lượt này
            // để ảnh/scanout khớp trạng thái mà harness đọc từ marker.
            self.render_if_quiet(tick);
        }
        // **`KT-899`** — Web/Agent `Invoke run` trên Terminal: gateway đã kiểm lease/policy và
        // xếp byte lệnh; bơm xuống shell input y như phím gõ (partial ⇒ giữ phần còn lại).
        self.flush_terminal_run(srv);
        self.flush_terminal_to_gateway();
        self.flush_gateway_out();
        tick_now
    }

    /// **`KT-899`** — bơm lệnh `run` đang chờ xuống `TermSrv::push_input`; `push_input` trả
    /// số byte đã nhận (ring có thể đầy) ⇒ chỉ bỏ đúng số đó, phần còn lại thử lượt sau.
    fn flush_terminal_run(&mut self, srv: &mut TermSrv) {
        let mut chunk = [0u8; 32];
        loop {
            let n = {
                let pending = self.gw.pending_terminal_run();
                if pending.is_empty() {
                    break;
                }
                let n = pending.len().min(chunk.len());
                chunk[..n].copy_from_slice(&pending[..n]);
                n
            };
            let accepted = srv.push_input(&chunk[..n]);
            if accepted == 0 {
                break;
            }
            self.gw.consume_terminal_run(accepted);
        }
    }

    /// **`KT-884`** — một nhịp poll nguồn process thật (`PS_REQ_TERM` → `PS_REPLY` trên endpoint
    /// reply riêng). Không chặn: nhịp gửi `NBSend`; lượt kế `NBRecv` (Busy/lỗi ⇒ bỏ yêu cầu,
    /// thử lại sau 1 s). Reply 4 word ⇒ giải mã 8 ô + `GuestDesktop::refresh_processes` (chỉ sửa
    /// cây khi bản `PS_REPLY` đổi). Thiếu cap ⇒ retry thưa, không log spam/PANIC.
    fn poll_processes(&mut self, tick: u64) {
        if self.proc_pending {
            let r = nb_recv(PROC_REPLY_SLOT);
            self.proc_pending = false;
            self.proc_next_tick = tick.saturating_add(PROC_POLL_TICKS);
            if r[0] == 0 && (r[2] & 0xF_FFFF) as u32 == PS_REPLY && ((r[2] >> 28) & 0x7F) == 4 {
                let (entries, n) = decode_ps_reply(&[r[3], r[4], r[5], r[6]]);
                if self.gw.refresh_processes(&entries, n) {
                    // Cây đổi ⇒ đã phát Upsert/Remove (WS + Native); không thêm marker riêng.
                    self.mark_render_dirty();
                }
            }
            return;
        }
        if tick >= self.proc_next_tick {
            set_send_caps(&[]);
            let r = syscall7(
                SYS_NB_SEND,
                PROC_EP_SLOT,
                info(PS_REQ_TERM, 0, false, 4),
                0,
                0,
                0,
                0,
            );
            self.proc_pending = r[0] == 0;
            if !self.proc_pending {
                self.proc_next_tick = tick.saturating_add(PROC_POLL_TICKS);
            }
        }
    }
}
