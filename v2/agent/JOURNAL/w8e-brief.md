# Brief recon `W8e` — `KT-417g` (chuẩn bị; task còn BLOCKED)

Chỉ là recon đọc mã ở `b3e9c589` (main) + nhánh spike `c6fd9f0b`; **không** sửa gì. Số đếm dưới đây
là **grep thật**, không phải số trong kế hoạch.

## Số đo hiện trạng (khác kế hoạch — executor phải biết)

| Mục | Kế hoạch (`KE-HOACH` dòng 184) | **Hiện trạng grep** |
|---|---:|---:|
| `impl … SyscallEnv` | 18 impl / 16 tệp | **30 impl** (`grep -rn "impl.*SyscallEnv" v2/kernel`) |
| Điểm `aobj::machine()` | 105 điểm / 22 tệp | **105 điểm / 22 tệp** ✓ |
| Chỗ gọi hook `env.invoke(` trong `invoke.rs` | 8 | **5** (`grep -c`) — xác nhận lại khi thi công, kế hoạch có thể đếm cả `release_object`/`ipc_header` |

⇒ Con số "18 impl" của kế hoạch đã **cũ** (thêm arch/kbin/test từ đó). Việc generic hoá
`SyscallEnv` sẽ lan tới **30 impl**, gồm cả test harness (`invoke417_tests`, `capalloc_tests`,
`configure_tests`, `resume_tests`, `suspend_tests`, `tls_tests`, `ptmap_tests`,
`plat-riscv64-logic/tests/user.rs`, …) — **không** chỉ 16 tệp sản phẩm.

## Bản đồ tệp (22 tệp có `aobj::machine()`)

- `vifast-plat-riscv64/src/`: `exec.rs`, `user/load.rs`, `user/trap.rs`, `user/mem.rs`,
  `ktest_bridge.rs`, `mem_bridge.rs`, `uart_console.rs`, `init_pages.rs`.
- `vifast-kbin-riscv64/src/`: `ktest_vfs_rig.rs`, `ktest_ipc_rig.rs`, `ktest_inv.rs`,
  `ktest_conf.rs`, `proc_rt.rs`, `proc_demo.rs`, `ktest_core64.rs`, `ktest_fault.rs`,
  `ktest_ring.rs`, `ktest_obj.rs`, `ktest_vfs.rs`, `ktest_mem.rs`, `ktest_capa.rs`, `ktest_capx.rs`.

## Điểm phải quyết trước khi sửa (2 câu cho Agent 0)

1. **Cách truyền `&mut S::Vm`**: `SyscallEnv` hiện **không** generic theo store. Hai lựa chọn:
   (a) `trait SyscallEnv<S: KernelStore>` (lan 30 impl + mọi type bound); (b) thêm
   `type Vm`/method nhận `&mut Self::Vm` + impl `SyscallEnv` cho từng store. Kế hoạch chỉ nói
   “hook `SyscallEnv::invoke` nhận `&mut S::Vm`” — **chưa chốt** (a) hay (b); (a) đúng chữ “S::Vm”
   nhưng phình 30 impl kể cả test.
2. **2 cặp gọi lồng `mem_bridge.rs`**: kế hoạch nói “vá 2 cặp gọi lồng” nhưng không chỉ dòng. Ứng
   viên đã thấy khi đọc: `mem_bridge.rs:134` (temporary `aobj::machine().retype`) + `:138`
   (`let m = aobj::machine()` tách rời), `:160` (`aobj::machine().revoke` trong nhánh lỗi đang giữ
   `with_machine` của **core**), `:324` (trong closure?). Executor phải **xác định đúng 2 cặp** bằng
   test deadlock đỏ-trước, không đoán.

## Ràng buộc thi công

- Không chạm `spec/`; không đụng cơ chế `with_machine` của core (chỉ **truyền** bảng đã khoá).
- Đích nghiệm thu: `grep "aobj::machine()"` = **0**; ca **đỏ-trước** chứng minh không deadlock; T2.
- Việc này **phụ thuộc** `KT-417f` (bảng VM đã vào `KernelStore`) — chỉ bắt đầu sau khi `W8d`
  merge + T2 xanh. Brief này để sẵn, **chưa** làm spike (rủi ro cao hơn `KT-417f`: 30 impl + 105
  điểm, dễ tạo diff khổng lồ không kiểm được nếu chưa có T2 trên base).

## Ghi chú công cụ

`./v2/bin/v2 gate --dev` **không** có `--only`/`--step` (thử `--only` ngày 29/11 làm chạy nhầm T1
đầy đủ, đã dừng ngay, khoá đo nhả sạch). Muốn chạy 1 bước thì gọi thẳng `bash v2/test/...` như các
lần trước.
