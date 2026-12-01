// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-417k-c`** — hai luật **Untyped** của [`Machine::check_objmem`], tách sang tệp riêng để
//! `single_revoke.rs` giữ trần **R1** (≤ 1.500 dòng/tệp).
//!
//! # Vì sao phải tách luật (khe lệch thật của T2 bước `product-all`)
//!
//! Sau `D2-268` object layer và core là **một** cây `Machine`, nên `exec` của ảnh sản phẩm gọi
//! `check_objmem` trên **cây chung** (trước đây là engine thứ hai, luôn sạch). Ảnh sản phẩm dựng
//! **bốn** Untyped: `U0`, `U1` (object layer), arena core, và **Untyped con** 4 KiB do
//! `loop_svc` cấp bằng `Retype(Untyped)` — con này **không** có khe bảng VM (byte của nó nằm
//! trong watermark của `U0`) và **nằm trong** arena cha. Hai luật cũ đòi sai:
//!
//! 1. "mọi Untyped phải có khe bảng VM" ⇒ đỏ oan cho Untyped **con**;
//! 2. "hai Untyped sống không được chồng nhau" (bản `P0-2` chống lỗi arena core trùng đáy `U0`)
//!    ⇒ đỏ oan cho **quan hệ cha–con** (chồng là **đúng** thiết kế: con nằm trong cha).
//!
//! Luật đúng, chặt hơn và vẫn bắt đúng lỗi `P0-2`:
//!
//! * **Untyped gốc** (`Meta.untyped = None`): `Region` **và** khe bảng VM; hai **gốc** phải
//!   **rời nhau**;
//! * **Untyped con** (`Meta.untyped = Some(cha)`): cha phải là Untyped **sống** và vùng con phải
//!   **nằm trong** vùng cha (`[con.base, +capacity) ⊆ [cha.base, +capacity)`).

use crate::error::KError;
use crate::machine::Machine;
use crate::{CoreObserver, KernelStore, ObjType};

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    /// Luật cho **một** object Untyped ở slot `i` (đang sống) — gọi từ [`Machine::check_objmem`].
    pub(super) fn check_untyped_object(&self, i: usize) -> Result<(), KError> {
        // **`KT-417k-c`** — có **hai** loại Untyped sống, và luật của mỗi loại khác
        // nhau (bản trước đòi **mọi** Untyped phải có khe bảng VM ⇒ đỏ oan cho
        // Untyped **con**):
        //
        // * **Untyped gốc** (`Meta.untyped = None`, dựng bằng `add_vm_untyped`):
        //   **phải** có `Region` **và** khe bảng VM — nó là mục của `vm.untypeds`
        //   và mọi cấp phát byte của nó đi qua watermark của bảng đó;
        // * **Untyped con** (`Retype(Untyped)` — ABI cho phép, `loop_svc` dùng để
        //   tách arena 4 KiB cho mỗi vòng): có `Region` **riêng** nhưng **không** có
        //   khe bảng VM (byte của nó nằm trong watermark của Untyped **cha**, đúng
        //   một sổ); luật đúng là **cha phải là Untyped sống** — con chết cùng cây
        //   cha qua `Revoke`, nên "cha sống" là bất biến thật, không phải nới.
        if self.objects[i].region.is_none() {
            return Err(KError::IllegalOperation);
        }
        match self.objects[i].untyped {
            None => {
                if self.vm_untyped_index(i).is_none() {
                    return Err(KError::IllegalOperation);
                }
            }
            Some(parent) => {
                let p = usize::from(parent);
                if p >= self.n_objects
                    || !self.vmo_alive(p)
                    || self.objects[p].ty != ObjType::Untyped
                {
                    return Err(KError::IllegalOperation);
                }
            }
        }
        Ok(())
    }

    /// Luật **arena** giữa các Untyped sống — gọi từ [`Machine::check_objmem`].
    pub(super) fn check_untyped_arenas(&self) -> Result<(), KError> {
        // **`KT-417k` (`P0-2`)** + **`KT-417k-c`** — luật **hai sổ arena** cho **hai** loại Untyped:
        //
        // * **Untyped gốc** (`Meta.untyped = None`, `add_vm_untyped`): hai arena **gốc** phải
        //   **rời nhau**. Đây là luật bắt lỗi P0-2 (arena core 64 KiB trùng đáy `U0` 96 KiB);
        //   trước bản vá `check_objmem` chỉ soát **trong** từng Untyped nên lọt.
        // * **Untyped con** (`Retype(Untyped)`, `Meta.untyped = Some(cha)`): vùng của nó **nằm
        //   trong** vùng của cha (byte cấp từ arena cha, đúng một sổ). Bản đầu của luật so **mọi
        //   cặp** Untyped sống nên báo oan đúng trường hợp này (`loop_svc` cấp arena 4 KiB con
        //   trong `U0` ⇒ `IllegalOperation` sau `exec` của ảnh sản phẩm). Luật đúng: **chứa
        //   trong cha**, không phải "rời mọi Untyped khác".
        {
            let mut i = 0usize;
            while i < self.n_objects {
                if !self.objects[i].alive || self.objects[i].ty != ObjType::Untyped {
                    i += 1;
                    continue;
                }
                let Some(ri) = self.objects[i].region else {
                    return Err(KError::IllegalOperation);
                };
                let a = self.regions[usize::from(ri)];
                let a0 = a.base;
                let a1 = a.base + a.capacity as u64;
                match self.objects[i].untyped {
                    // Gốc: rời mọi Untyped **gốc** khác.
                    None => {
                        let mut j = i + 1;
                        while j < self.n_objects {
                            if self.objects[j].alive
                                && self.objects[j].ty == ObjType::Untyped
                                && self.objects[j].untyped.is_none()
                            {
                                let Some(rj) = self.objects[j].region else {
                                    return Err(KError::IllegalOperation);
                                };
                                let b = self.regions[usize::from(rj)];
                                let b0 = b.base;
                                let b1 = b.base + b.capacity as u64;
                                if a0 < b1 && b0 < a1 {
                                    return Err(KError::IllegalOperation);
                                }
                            }
                            j += 1;
                        }
                    }
                    // Con: phải **nằm trong** arena của cha (cha là Untyped sống — đã kiểm ở
                    // nhánh `ObjType::Untyped` phía trên).
                    Some(parent) => {
                        let p = usize::from(parent);
                        let Some(rp) = self.objects[p].region else {
                            return Err(KError::IllegalOperation);
                        };
                        let pb = self.regions[usize::from(rp)];
                        let p0 = pb.base;
                        let p1 = pb.base + pb.capacity as u64;
                        if a0 < p0 || a1 > p1 {
                            return Err(KError::IllegalOperation);
                        }
                    }
                }
                i += 1;
            }
        }
        Ok(())
    }
}
