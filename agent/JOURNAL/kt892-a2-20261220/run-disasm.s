
target-task/kt892/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64:	file format elf64-littleriscv

Disassembly of section .text:

0000000080203bc0 <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt3run>:
80203bc0:      	addi	sp, sp, -0x1f0
80203bc2:      	sd	ra, 0x1e8(sp)
80203bc4:      	sd	s0, 0x1e0(sp)
80203bc6:      	sd	s1, 0x1d8(sp)
80203bc8:      	sd	s2, 0x1d0(sp)
80203bca:      	sd	s3, 0x1c8(sp)
80203bcc:      	sd	s4, 0x1c0(sp)
80203bce:      	sd	s5, 0x1b8(sp)
80203bd0:      	sd	s6, 0x1b0(sp)
80203bd2:      	sd	s7, 0x1a8(sp)
80203bd4:      	sd	s8, 0x1a0(sp)
80203bd6:      	sd	s9, 0x198(sp)
80203bd8:      	sd	s10, 0x190(sp)
80203bda:      	sd	s11, 0x188(sp)
80203bdc:      	lui	a2, 0x2
80203bde:      	addi	a2, a2, 0x570
80203be2:      	sub	sp, sp, a2
80203be6:      	lui	a2, 0x1
80203be8:      	addi	a2, a2, 0x660
80203bec:      	add	s7, sp, a2
80203bf0:      	fence	rw, w

0000000080203bf4 <.Lpcrel_hi213>:
80203bf4:      	auipc	a2, 0x113
80203bf8:      	addi	s8, a2, 0x47c
80203bfc:      	li	s0, 0x1
80203bfe:      	sd	s0, 0x1e0(s8)
80203c02:      	fence	rw, rw
80203c06:      	auipc	ra, 0x6
80203c0a:      	jalr	-0x77e(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_boot4boot>

0000000080203c0e <.Lpcrel_hi214>:
80203c0e:      	auipc	a0, 0xf1
80203c12:      	lui	a1, 0x2
80203c14:      	addi	s10, a0, 0x57a
80203c18:      	add	a1, a1, s10
80203c1a:      	lw	a0, 0x38(a1)
80203c1c:      	sd	a0, 0xe8(sp)
80203c1e:      	lbu	s3, 0x3c(a1)
80203c22:      	lbu	a0, 0x3d(a1)
80203c26:      	sd	a0, 0x58(sp)
80203c28:      	lbu	s2, 0x3e(a1)
80203c2c:      	mv	a2, s10
80203c2e:      	ld	a0, 0x0(a2)
80203c30:      	sd	a0, 0xf8(sp)
80203c32:      	ld	a0, 0x8(a2)
80203c34:      	sd	a0, 0x100(sp)
80203c36:      	ld	a0, 0x10(a2)
80203c38:      	sd	a0, 0x128(sp)
80203c3a:      	ld	a0, 0x18(a2)
80203c3c:      	sd	a0, 0x130(sp)
80203c3e:      	addi	a2, s10, 0x600
80203c42:      	lw	a0, 0x68(a2)
80203c44:      	sd	a0, 0x180(sp)
80203c46:      	lw	a0, 0x6c(a2)
80203c48:      	sd	a0, 0x178(sp)
80203c4a:      	lw	a0, 0x70(a2)
80203c4c:      	sd	a0, 0xb8(sp)
80203c4e:      	lw	a0, 0x74(a2)
80203c50:      	sd	a0, 0xb0(sp)
80203c52:      	lw	a0, 0x78(a2)
80203c54:      	sd	a0, 0xa8(sp)
80203c56:      	lw	a0, 0x7c(a2)
80203c58:      	sd	a0, 0xa0(sp)
80203c5a:      	lbu	a0, 0x3f(a1)
80203c5e:      	sd	a0, 0x50(sp)
80203c60:      	addi	a0, sp, 0x238
80203c62:      	sd	zero, 0x228(sp)
80203c66:      	li	a2, 0x3a
80203c6a:      	li	a1, 0x0
80203c6c:      	auipc	ra, 0x3d
80203c70:      	jalr	0x730(ra) <memset>
80203c74:      	lui	a0, 0x1
80203c76:      	addi	a0, a0, 0x6a0
80203c7a:      	add	a0, a0, sp
80203c7c:      	auipc	ra, 0x30
80203c80:      	jalr	0x7cc(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineNtNtCsOumGHrL1FS_11vifast_core2vm9ObjCountsNCNvMNtB4_9obj_layerNtB1P_11ObjectLayer6counts0EB4_>
80203c84:      	ld	a0, 0x70(s7)
80203c88:      	sd	a0, 0x1b8(sp)
80203c8a:      	rdtime	a0
80203c8e:      	sd	a0, 0x1a0(sp)
80203c90:      	sw	s0, 0xc0(s8)
80203c94:      	fence	rw, w
80203c98:      	sw	s0, 0xe4(s8)
80203c9c:      	fence	rw, rw
80203ca0:      	ld	a0, 0x1f0(s8)
80203ca4:      	fence	r, rw
80203ca8:      	addi	a1, a0, -0x1
80203cac:      	and	a0, a0, a1
80203cae:      	snez	a0, a0
80203cb2:      	fence	rw, w
80203cb6:      	sb	a0, 0xf(s8)
80203cba:      	addi	a0, sp, 0x278
80203cbc:      	auipc	ra, 0x37
80203cc0:      	jalr	-0x312(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv645timer4init>
80203cc4:      	li	a0, 0x2
80203cc6:      	li	a1, 0x200
80203cca:      	csrc	sstatus, a0
80203cce:      	csrc	sie, a1
80203cd2:      	csrs	sie, a0
80203cd6:      	csrs	sstatus, a0
80203cda:      	csrr	a0, sie
80203cde:      	andi	a0, a0, 0x2
80203ce0:      	beqz	a0, 0x80203ce6 <.Lpcrel_hi214+0xd8>
80203ce2:      	csrr	a0, sstatus
80203ce6:      	lui	a0, 0x2
80203ce8:      	addi	a0, a0, 0x6a0
80203cec:      	add	s5, sp, a0
80203cf0:      	addi	s11, sp, 0x7ff
80203cf4:      	addi	s11, s11, 0x399
80203cf8:      	fence	rw, w
80203cfc:      	sw	s0, 0x20(s8)
80203d00:      	fence	rw, w
80203d04:      	sd	s0, 0x1e0(s8)
80203d08:      	fence	rw, rw
80203d0c:      	fence	rw, w
80203d10:      	sw	s0, 0xa8(s8)
80203d14:      	addi	a0, sp, 0x200
80203d16:      	sd	zero, 0x90(a0)
80203d1a:      	li	a1, 0x0
80203d1c:      	sd	a1, 0x98(a0)
80203d1e:      	sd	a1, 0xa0(a0)
80203d20:      	sd	a1, 0xa8(a0)
80203d22:      	sd	a1, 0xb0(a0)
80203d24:      	sd	a1, 0xb8(a0)
80203d26:      	sd	a1, 0xc0(a0)
80203d28:      	addi	a0, sp, 0x2c8
80203d2a:      	li	a2, 0x120
80203d2e:      	li	a1, 0x0
80203d30:      	auipc	ra, 0x3d
80203d34:      	jalr	0x66c(ra) <memset>
80203d38:      	li	a0, 0x0
80203d3a:      	addi	a1, s8, 0x738
80203d3e:      	addi	s9, s8, 0x7c0
80203d42:      	ld	a2, 0x0(a1)
80203d44:      	addi	a1, a1, 0x8
80203d46:      	add	a0, a0, a2
80203d48:      	bne	a1, s9, 0x80203d42 <.Lpcrel_hi214+0x134>
80203d4c:      	sd	zero, 0x48(sp)
80203d4e:      	addi	s0, sp, 0x200
80203d50:      	sd	zero, 0x10(s0)
80203d54:      	sd	zero, 0x158(sp)
80203d56:      	sd	zero, 0x1c0(sp)
80203d58:      	sd	zero, 0x1d0(sp)
80203d5a:      	sd	zero, 0x1c8(sp)
80203d5c:      	lui	a1, 0x10
80203d5e:      	addi	a1, a1, -0x1
80203d60:      	sd	a1, 0x80(sp)
80203d62:      	lui	s1, 0x1
80203d64:      	ld	a1, 0x38(s0)
80203d66:      	ld	a2, 0x40(s0)
80203d68:      	ld	a3, 0x48(s0)
80203d6a:      	ld	a4, 0x58(s0)
80203d6c:      	fence	rw, rw
80203d70:      	ld	a5, 0x188(s8)
80203d74:      	addi	s1, s1, -0x1
80203d76:      	sd	s1, 0xf0(sp)
80203d78:      	fence	r, rw
80203d7c:      	ld	s1, 0x2f0(s8)
80203d80:      	add	a0, a0, a1
80203d82:      	add	a2, a2, a3
80203d84:      	add	a0, a0, a2
80203d86:      	add	a4, a4, a5
80203d88:      	add	a0, a0, a4
80203d8a:      	add	a0, a0, s1
80203d8c:      	sd	a0, 0x1a8(sp)
80203d8e:      	sd	s2, 0x60(sp)
80203d90:      	ld	a0, 0x180(sp)
80203d92:      	and	a0, s2, a0
80203d96:      	lui	a1, 0xac
80203d9a:      	xori	a0, a0, 0x1
80203d9e:      	sd	a0, 0x168(sp)
80203da0:      	addi	a0, a1, -0x278
80203da4:      	sd	a0, 0x18(s0)
80203da6:      	lui	a0, 0x3b9ad
80203daa:      	lui	a1, 0x1000
80203dae:      	addi	a0, a0, -0x600
80203db2:      	sd	a0, 0x68(sp)
80203db4:      	addi	a0, a1, 0x101
80203db8:      	sd	a0, 0x190(sp)
80203dba:      	li	a0, 0x19
80203dbc:      	li	a1, 0x1f
80203dbe:      	slli	a0, a0, 0x8
80203dc0:      	sd	a0, 0x90(sp)
80203dc2:      	slli	a1, a1, 0x8
80203dc4:      	sd	a1, 0x70(sp)
80203dc6:      	lui	a0, 0x400ff
80203dca:      	lui	a1, 0x59683
80203dce:      	addi	a0, a0, 0x400
80203dd2:      	sd	a0, 0x88(sp)
80203dd4:      	slli	a1, a1, 0x2
80203dd6:      	addi	a0, a1, -0x400
80203dda:      	sd	a0, 0x160(sp)
80203ddc:      	lui	a0, 0x1
80203dde:      	addi	a0, a0, 0x6c0
80203de2:      	add	s0, sp, a0
80203de6:      	lui	s6, 0x2
80203de8:      	li	s4, 0x2
80203dea:      	lui	a0, 0x10000
80203dee:      	addi	a0, a0, 0x1
80203df0:      	sd	a0, 0x150(sp)
80203df2:      	lui	a0, 0x400e0
80203df6:      	addi	a0, a0, 0x280
80203dfa:      	sd	a0, 0x98(sp)
80203dfc:      	lui	a0, 0x9c
80203e00:      	addi	a0, a0, 0x392
80203e04:      	sd	a0, 0x78(sp)
80203e06:      	sd	s8, 0x1f8(sp)
80203e08:      	sd	s10, 0x1e8(sp)
80203e0a:      	sd	s3, 0x170(sp)
80203e0c:      	li	a0, 0x0
80203e0e:      	ld	s2, 0x298(sp)
80203e12:      	addi	a1, s8, 0x738
80203e16:      	ld	a2, 0x0(a1)
80203e18:      	addi	a1, a1, 0x8
80203e1a:      	add	a0, a0, a2
80203e1c:      	bne	a1, s9, 0x80203e16 <.Lpcrel_hi214+0x208>
80203e20:      	addi	a5, sp, 0x200
80203e22:      	ld	a1, 0x38(a5)
80203e24:      	ld	a2, 0x40(a5)
80203e26:      	ld	a3, 0x48(a5)
80203e28:      	ld	a4, 0x58(a5)
80203e2a:      	fence	rw, rw
80203e2e:      	ld	a5, 0x188(s8)
80203e32:      	fence	r, rw
80203e36:      	ld	s1, 0x2f0(s8)
80203e3a:      	add	a0, a0, s2
80203e3c:      	add	a0, a0, a1
80203e3e:      	add	a2, a2, a3
80203e40:      	add	a0, a0, a2
80203e42:      	add	a4, a4, a5
80203e44:      	add	a0, a0, a4
80203e46:      	add	a0, a0, s1
80203e48:      	ld	a1, 0x1a8(sp)
80203e4a:      	beq	a0, a1, 0x80203e56 <.Lpcrel_hi214+0x248>
80203e4e:      	rdtime	a1
80203e52:      	sd	a1, 0x1a0(sp)
80203e54:      	sd	a0, 0x1a8(sp)
80203e56:      	ld	a0, 0x180(sp)
80203e58:      	andi	a0, a0, 0x1
80203e5a:      	li	a1, -0x1
80203e5c:      	sd	a1, 0x0(s11)
80203e60:      	beqz	a0, 0x80203e74 <.Lpcrel_hi214+0x266>
80203e62:      	ld	a0, 0x178(sp)
80203e64:      	sw	a0, 0x0(s11)
80203e68:      	li	a0, 0x1
80203e6a:      	addi	a1, sp, 0x7ff
80203e6e:      	addi	a1, a1, 0x39d
80203e72:      	j	0x80203e7c <.Lpcrel_hi214+0x26e>
80203e74:      	addi	a1, sp, 0x7ff
80203e78:      	addi	a1, a1, 0x399
80203e7c:      	add	a2, s10, s6
80203e80:      	sd	a2, 0x208(sp)
80203e84:      	beqz	s3, 0x80203ea4 <.Lpcrel_hi214+0x296>
80203e88:      	lw	a2, 0x658(s10)
80203e8c:      	andi	a2, a2, 0x1
80203e8e:      	beqz	a2, 0x80203ea4 <.Lpcrel_hi214+0x296>
80203e90:      	ld	a2, 0x208(sp)
80203e94:      	lbu	a2, -0x740(a2)
80203e98:      	andi	a2, a2, 0x1
80203e9a:      	bnez	a2, 0x80203ea4 <.Lpcrel_hi214+0x296>
80203e9c:      	lw	a2, 0x65c(s10)
80203ea0:      	sw	a2, 0x0(a1)
80203ea2:      	addi	a0, a0, 0x1
80203ea4:      	lui	a1, 0x1
80203ea6:      	addi	a1, a1, 0x6a0
80203eaa:      	add	a1, a1, sp
80203eac:      	sw	zero, 0x0(a1)
80203eb0:      	addi	a1, a1, 0x8
80203eb2:      	bne	a1, s0, 0x80203eac <.Lpcrel_hi214+0x29e>
80203eb6:      	beqz	a0, 0x80203f5a <.Lpcrel_hi214+0x34c>
80203eb8:      	li	s3, 0x0
80203eba:      	slli	s1, a0, 0x2
80203ebe:      	addi	s0, sp, 0x7ff
80203ec2:      	addi	s0, s0, 0x399
80203ec6:      	li	a0, 0x4
80203ec8:      	beq	s3, a0, 0x80203f04 <.Lpcrel_hi214+0x2f6>
80203ecc:      	lw	a0, 0x0(s0)
80203ece:      	auipc	ra, 0x5
80203ed2:      	jalr	0x4a0(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv648proc_irq15notification_of>
80203ed6:      	andi	a0, a0, 0x1
80203ed8:      	beqz	a0, 0x80203efa <.Lpcrel_hi214+0x2ec>
80203eda:      	li	a0, 0x4
80203edc:      	bltu	s3, a0, 0x80203ee4 <.Lpcrel_hi214+0x2d6>
80203ee0:      	j	0x80208426 <.Lpcrel_hi215>
80203ee4:      	slli	a0, s3, 0x3
80203ee8:      	addi	s3, s3, 0x1
80203eea:      	lui	a2, 0x1
80203eec:      	addi	a2, a2, 0x6a0
80203ef0:      	add	a2, a2, sp
80203ef2:      	add	a0, a0, a2
80203ef4:      	li	a2, 0x1
80203ef6:      	sw	a2, 0x0(a0)
80203ef8:      	sw	a1, 0x4(a0)
80203efa:      	addi	s1, s1, -0x4
80203efc:      	addi	s0, s0, 0x4
80203efe:      	bnez	s1, 0x80203ec6 <.Lpcrel_hi214+0x2b8>
80203f00:      	beqz	s3, 0x80203f5a <.Lpcrel_hi214+0x34c>
80203f04:      	ld	a0, 0x290(sp)
80203f08:      	addi	a0, a0, 0x1
80203f0a:      	sd	a0, 0x290(sp)
80203f0e:      	auipc	ra, 0x5
80203f12:      	jalr	0x2de(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv648proc_irq10any_window>
80203f16:      	andi	a0, a0, 0x1
80203f18:      	beqz	a0, 0x80203f22 <.Lpcrel_hi214+0x314>
80203f1a:      	addi	s2, s2, 0x1
80203f1c:      	sd	s2, 0x298(sp)
80203f20:      	j	0x80203f5a <.Lpcrel_hi214+0x34c>
80203f22:      	ld	s2, 0x2a0(sp)
80203f26:      	li	s1, 0x0
80203f28:      	li	s0, 0x20
80203f2c:      	lui	a0, 0x1
80203f2e:      	addi	a0, a0, 0x698
80203f32:      	add	a0, a0, sp
80203f34:      	add	a0, a0, s1
80203f36:      	beq	s1, s0, 0x80203f56 <.Lpcrel_hi214+0x348>
80203f3a:      	lw	a2, 0x8(a0)
80203f3c:      	addi	a1, a0, 0x8
80203f40:      	addi	s1, s1, 0x8
80203f42:      	mv	a0, a1
80203f44:      	beqz	a2, 0x80203f36 <.Lpcrel_hi214+0x328>
80203f46:      	lw	a0, 0x4(a1)
80203f48:      	auipc	ra, 0x5
80203f4c:      	jalr	0x31c(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv648proc_irq15deadline_signal>
80203f50:      	beqz	a0, 0x80203f2c <.Lpcrel_hi214+0x31e>
80203f52:      	addi	s2, s2, 0x1
80203f54:      	j	0x80203f2c <.Lpcrel_hi214+0x31e>
80203f56:      	sd	s2, 0x2a0(sp)
80203f5a:      	li	s2, 0x0
80203f5c:      	li	a0, 0x0
80203f5e:      	sd	s4, 0x648(s11)
80203f62:      	sd	s4, 0x650(s11)
80203f66:      	li	a1, 0x3
80203f68:      	sd	a1, 0x658(s11)
80203f6c:      	lui	s3, 0x10
80203f6e:      	addi	s3, s3, -0x1
80203f70:      	slli	a0, a0, 0x3
80203f72:      	lui	a1, 0x1
80203f74:      	addi	a1, a1, 0x1e8
80203f78:      	add	a1, a1, sp
80203f7a:      	add	a0, a0, a1
80203f7c:      	ld	a0, 0x0(a0)
80203f7e:      	li	a1, 0x4
80203f80:      	bltu	a0, a1, 0x80203f88 <.Lpcrel_hi214+0x37a>
80203f84:      	j	0x80208320 <.Lpcrel_hi438>
80203f88:      	slli	a0, a0, 0x2
80203f8a:      	add	a0, a0, s10
80203f8c:      	add	a0, a0, s6
80203f8e:      	lw	s0, -0xe0(a0)
80203f92:      	mv	a0, tp
80203f94:      	sltiu	a1, a0, 0x8
80203f98:      	neg	a1, a1
80203f9c:      	and	a0, a0, a1
80203f9e:      	li	a1, 0x158
80203fa2:      	mul	a1, a0, a1

0000000080203fa6 <.Lpcrel_hi433>:
80203fa6:      	auipc	a2, 0xf4
80203faa:      	addi	a2, a2, -0x65e
80203fae:      	sd	a0, 0x20(s5)
80203fb2:      	sd	a2, 0x220(sp)
80203fb6:      	add	a1, a1, a2
80203fb8:      	lw	a0, 0x150(a1)
80203fbc:      	fence	r, rw
80203fc0:      	beqz	a0, 0x80203fce <.Lpcrel_hi433+0x28>
80203fc2:      	j	0x802080e8 <.Lpcrel_hi255+0x64>
80203fc6:      	auipc	ra, 0x13
80203fca:      	jalr	-0x3ac(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80203fce:      	addi	a0, sp, 0x7ff
80203fd2:      	addi	a0, a0, 0x399
80203fd6:      	auipc	ra, 0x13
80203fda:      	jalr	-0x50e(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80203fde:      	lbu	a0, 0x18(s11)
80203fe2:      	beq	a0, s4, 0x80203fc6 <.Lpcrel_hi433+0x20>
80203fe6:      	mv	a4, s11
80203fe8:      	ld	a0, 0x0(a4)
80203fea:      	ld	a1, 0x8(a4)
80203fec:      	ld	a2, 0x10(a4)
80203fee:      	ld	a3, 0x18(a4)
80203ff0:      	addi	a4, sp, 0x500
80203ff4:      	sd	a0, 0x80(a4)
80203ff6:      	sd	a1, 0x88(a4)
80203ff8:      	sd	a2, 0x90(a4)
80203ffa:      	sd	a3, 0x98(a4)
80203ffc:      	ld	s1, 0x140(s8)
80204000:      	fence	r, rw
80204004:      	bnez	s1, 0x8020400e <.Lpcrel_hi437+0x8>

0000000080204006 <.Lpcrel_hi437>:
80204006:      	auipc	s1, 0x115
8020400a:      	addi	s1, s1, -0x6
8020400e:      	rdtime	a0
80204012:      	li	a1, 0x64
80204016:      	mul	a1, a0, a1
8020401a:      	mv	a0, s1
8020401c:      	auipc	ra, 0x13
80204020:      	jalr	-0x4ae(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80204024:      	mv	a0, tp
80204026:      	li	a1, 0x7
80204028:      	bltu	a0, a1, 0x8020402e <.Lpcrel_hi437+0x28>
8020402c:      	li	a0, 0x7
8020402e:      	ld	a1, 0x218(sp)
80204032:      	add	a1, a1, s1
80204034:      	ld	a2, 0x0(a1)
80204036:      	and	a2, a2, s3
8020403a:      	bgeu	a0, a2, 0x80204042 <.Lpcrel_hi437+0x3c>
8020403e:      	sh	a0, 0x3c(a1)
80204042:      	lui	a0, 0x1
80204044:      	addi	a0, a0, 0x6a0
80204048:      	add	a0, a0, sp
8020404a:      	mv	a1, s1
8020404c:      	mv	a2, s0
8020404e:      	auipc	ra, 0x13
80204052:      	jalr	0x4f2(ra) <_RNvMs_NtCsOumGHrL1FS_11vifast_core8core_tcbINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE8tcb_dataCs5RlLUJYNp1_19vifast_plat_riscv64>
80204056:      	lbu	a0, 0x40(s7)
8020405a:      	bnez	a0, 0x80204084 <.Lpcrel_hi437+0x7e>
8020405c:      	ld	a0, 0x48(s7)
80204060:      	lbu	a0, 0xc0(a0)
80204064:      	li	a1, 0x1
80204066:      	bne	a0, a1, 0x80204084 <.Lpcrel_hi437+0x7e>
8020406a:      	sb	zero, 0x40(s7)
8020406e:      	lui	a0, 0x1
80204070:      	addi	a0, a0, 0x6a0
80204074:      	add	a2, sp, a0
80204078:      	mv	a0, s1
8020407a:      	mv	a1, s0
8020407c:      	auipc	ra, 0x19
80204080:      	jalr	-0x292(ra) <_RNvMs_NtCsOumGHrL1FS_11vifast_core11state_writeINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE14transition_tcbCs5RlLUJYNp1_19vifast_plat_riscv64>
80204084:      	addi	a0, sp, 0x580
80204088:      	auipc	ra, 0xffffd
8020408c:      	jalr	-0x1f4(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80204090:      	andi	a1, s2, 0x1
80204094:      	li	a0, 0x1
80204096:      	li	s2, 0x1
80204098:      	beqz	a1, 0x80203f70 <.Lpcrel_hi214+0x362>
8020409c:      	fence	rw, rw
802040a0:      	ld	s6, 0x160(s8)
802040a4:      	fence	r, rw
802040a8:      	fence	rw, rw
802040ac:      	ld	zero, 0x168(s8)
802040b0:      	fence	r, rw
802040b4:      	fence	rw, rw
802040b8:      	ld	zero, 0x170(s8)
802040bc:      	fence	r, rw
802040c0:      	fence	rw, rw
802040c4:      	ld	zero, 0x190(s8)
802040c8:      	fence	r, rw
802040cc:      	fence	rw, rw
802040d0:      	ld	zero, 0x150(s8)
802040d4:      	fence	r, rw
802040d8:      	fence	rw, rw
802040dc:      	ld	zero, 0x180(s8)
802040e0:      	fence	r, rw
802040e4:      	fence	rw, rw
802040e8:      	ld	zero, 0x158(s8)
802040ec:      	fence	r, rw
802040f0:      	lbu	a0, 0x8(s8)
802040f4:      	li	s5, 0x270
802040f8:      	beqz	a0, 0x80204152 <.Lpcrel_hi437+0x14c>
802040fa:      	li	a0, 0x1
802040fc:      	sb	a0, 0x9(s8)
80204100:      	ld	a0, 0x2d8(s8)
80204104:      	fence	r, rw
80204108:      	bnez	a0, 0x8020410e <.Lpcrel_hi437+0x108>
8020410a:      	ld	a0, 0x150(sp)
8020410c:      	j	0x80204110 <.Lpcrel_hi437+0x10a>
8020410e:      	addi	a0, a0, 0x1
80204110:      	li	a1, 0x1
80204112:      	sb	a1, 0x0(a0)
80204116:      	fence	rw, rw
8020411a:      	ld	a0, 0x2d8(s8)
8020411e:      	fence	r, rw
80204122:      	bnez	a0, 0x80204128 <.Lpcrel_hi437+0x122>
80204124:      	ld	a0, 0x150(sp)
80204126:      	j	0x8020412a <.Lpcrel_hi437+0x124>
80204128:      	addi	a0, a0, 0x1
8020412a:      	lbu	zero, 0x0(a0)
8020412e:      	li	a0, 0xa
80204130:      	auipc	ra, 0x2b
80204134:      	jalr	-0x15c(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv644plic10enable_irq>
80204138:      	li	a0, 0x200
8020413c:      	csrs	sie, a0
80204140:      	csrs	sstatus, s4
80204144:      	csrr	a0, sie
80204148:      	andi	a0, a0, 0x200
8020414c:      	beqz	a0, 0x80204152 <.Lpcrel_hi437+0x14c>
8020414e:      	csrr	a0, sstatus
80204152:      	rdtime	s1
80204156:      	mv	a0, tp
80204158:      	sltiu	a1, a0, 0x8
8020415c:      	neg	a1, a1
80204160:      	and	a0, a0, a1
80204162:      	li	a1, 0x158
80204166:      	mul	a1, a0, a1
8020416a:      	sd	a0, 0x580(sp)
8020416e:      	ld	a0, 0x220(sp)
80204172:      	add	a1, a1, a0
80204174:      	lw	a0, 0x150(a1)
80204178:      	fence	r, rw
8020417c:      	beqz	a0, 0x80204182 <.Lpcrel_hi437+0x17c>
8020417e:      	j	0x8020815a <.Lpcrel_hi303+0x1c>
80204182:      	lui	a0, 0x1
80204184:      	addi	a0, a0, 0x6a0
80204188:      	add	a0, a0, sp
8020418a:      	auipc	ra, 0x13
8020418e:      	jalr	-0x6c2(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80204192:      	lbu	a0, 0x58(s7)
80204196:      	bne	a0, s4, 0x802041a4 <.Lpcrel_hi437+0x19e>
8020419a:      	auipc	ra, 0x13
8020419e:      	jalr	-0x580(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
802041a2:      	j	0x80204182 <.Lpcrel_hi437+0x17c>
802041a4:      	mv	a4, s7
802041a6:      	ld	a0, 0x40(a4)
802041a8:      	ld	a1, 0x48(a4)
802041aa:      	ld	a2, 0x50(a4)
802041ac:      	ld	a3, 0x58(a4)
802041ae:      	mv	a4, s11
802041b0:      	sd	a0, 0x0(a4)
802041b2:      	sd	a1, 0x8(a4)
802041b4:      	sd	a2, 0x10(a4)
802041b6:      	sd	a3, 0x18(a4)
802041b8:      	ld	s0, 0x140(s8)
802041bc:      	fence	r, rw
802041c0:      	bnez	s0, 0x802041ca <.Lpcrel_hi219+0x8>

00000000802041c2 <.Lpcrel_hi219>:
802041c2:      	auipc	s0, 0x115
802041c6:      	addi	s0, s0, -0x1c2
802041ca:      	rdtime	a0
802041ce:      	li	a1, 0x64
802041d2:      	mul	a1, a0, a1
802041d6:      	mv	a0, s0
802041d8:      	auipc	ra, 0x13
802041dc:      	jalr	-0x66a(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
802041e0:      	mv	a0, tp
802041e2:      	li	a1, 0x7
802041e4:      	bltu	a0, a1, 0x802041ea <.Lpcrel_hi219+0x28>
802041e8:      	li	a0, 0x7
802041ea:      	ld	a1, 0x218(sp)
802041ee:      	add	a1, a1, s0
802041f0:      	ld	a2, 0x0(a1)
802041f2:      	and	a2, a2, s3
802041f6:      	bgeu	a0, a2, 0x802041fe <.Lpcrel_hi219+0x3c>
802041fa:      	sh	a0, 0x3c(a1)
802041fe:      	mv	a0, s0
80204200:      	auipc	ra, 0xffffd
80204204:      	jalr	-0x1ca(ra) <_RNvMNtCsOumGHrL1FS_11vifast_core13core_deadlineINtNtB4_7machine7MachineNtNtB4_5store12UntypedStoreNtNtB4_8observer12NoopObserverE16has_runnable_tcbCscopu1BiSp6p_19vifast_kbin_riscv64>
80204208:      	mv	s0, a0
8020420a:      	addi	a0, sp, 0x7ff
8020420e:      	addi	a0, a0, 0x399
80204212:      	auipc	ra, 0xffffd
80204216:      	jalr	-0x37e(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
8020421a:      	lbu	a0, 0x8(s8)
8020421e:      	ld	a1, 0x178(s8)
80204222:      	andi	a2, a0, 0x1
80204226:      	beqz	a2, 0x8020423c <.Lpcrel_hi219+0x7a>
80204228:      	ld	zero, 0x10(a1)
8020422c:      	ld	zero, 0x20(a1)
80204230:      	ld	a2, 0x28(a1)
80204232:      	ld	a3, 0x30(a1)
80204234:      	ld	zero, 0x38(a1)
80204238:      	bne	a2, a3, 0x80204328 <.Lpcrel_hi223+0x6a>
8020423c:      	rdtime	a2
80204240:      	sub	a2, a2, s1
80204242:      	srli	a2, a2, 0x5
80204244:      	bltu	s5, a2, 0x80204324 <.Lpcrel_hi223+0x66>
80204248:      	beqz	s0, 0x80204250 <.Lpcrel_hi219+0x8e>
8020424a:      	pause
8020424e:      	j	0x80204222 <.Lpcrel_hi219+0x60>
80204250:      	mv	a0, tp
80204252:      	sltiu	a1, a0, 0x8
80204256:      	neg	a1, a1
8020425a:      	and	a0, a0, a1
8020425c:      	li	a1, 0x158
80204260:      	mul	a1, a0, a1
80204264:      	sd	a0, 0x580(sp)
80204268:      	ld	a0, 0x220(sp)
8020426c:      	add	a1, a1, a0
8020426e:      	lw	a0, 0x150(a1)
80204272:      	fence	r, rw
80204276:      	beqz	a0, 0x8020427c <.Lpcrel_hi219+0xba>
80204278:      	j	0x802081ea <.Lpcrel_hi240+0xe>
8020427c:      	lui	a0, 0x1
8020427e:      	addi	a0, a0, 0x6a0
80204282:      	add	a0, a0, sp
80204284:      	auipc	ra, 0x13
80204288:      	jalr	-0x7bc(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
8020428c:      	lbu	a0, 0x58(s7)
80204290:      	bne	a0, s4, 0x8020429e <.Lpcrel_hi219+0xdc>
80204294:      	auipc	ra, 0x13
80204298:      	jalr	-0x67a(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
8020429c:      	j	0x8020427c <.Lpcrel_hi219+0xba>
8020429e:      	mv	a4, s7
802042a0:      	ld	a0, 0x40(a4)
802042a2:      	ld	a1, 0x48(a4)
802042a4:      	ld	a2, 0x50(a4)
802042a6:      	ld	a3, 0x58(a4)
802042a8:      	mv	a4, s11
802042aa:      	sd	a0, 0x0(a4)
802042ac:      	sd	a1, 0x8(a4)
802042ae:      	sd	a2, 0x10(a4)
802042b0:      	sd	a3, 0x18(a4)
802042b2:      	ld	s2, 0x140(s8)
802042b6:      	fence	r, rw
802042ba:      	bnez	s2, 0x802042c6 <.Lpcrel_hi223+0x8>

00000000802042be <.Lpcrel_hi223>:
802042be:      	auipc	s2, 0x115
802042c2:      	addi	s2, s2, -0x2be
802042c6:      	rdtime	a0
802042ca:      	li	a1, 0x64
802042ce:      	mul	a1, a0, a1
802042d2:      	mv	a0, s2
802042d4:      	auipc	ra, 0x13
802042d8:      	jalr	-0x766(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
802042dc:      	mv	a0, tp
802042de:      	li	a1, 0x7
802042e0:      	bltu	a0, a1, 0x802042e6 <.Lpcrel_hi223+0x28>
802042e4:      	li	a0, 0x7
802042e6:      	ld	a1, 0x218(sp)
802042ea:      	add	a1, a1, s2
802042ec:      	ld	a2, 0x0(a1)
802042ee:      	and	a2, a2, s3
802042f2:      	bgeu	a0, a2, 0x802042fa <.Lpcrel_hi223+0x3c>
802042f6:      	sh	a0, 0x3c(a1)
802042fa:      	mv	a0, s2
802042fc:      	auipc	ra, 0xffffd
80204300:      	jalr	-0x2c6(ra) <_RNvMNtCsOumGHrL1FS_11vifast_core13core_deadlineINtNtB4_7machine7MachineNtNtB4_5store12UntypedStoreNtNtB4_8observer12NoopObserverE16has_runnable_tcbCscopu1BiSp6p_19vifast_kbin_riscv64>
80204304:      	mv	s2, a0
80204306:      	addi	a0, sp, 0x7ff
8020430a:      	addi	a0, a0, 0x399
8020430e:      	auipc	ra, 0xffffd
80204312:      	jalr	-0x47a(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80204316:      	lbu	a0, 0x8(s8)
8020431a:      	bnez	s2, 0x80204324 <.Lpcrel_hi223+0x66>
8020431e:      	wfi
80204322:      	j	0x8020421e <.Lpcrel_hi219+0x5c>
80204324:      	andi	a0, a0, 0x1
80204326:      	beqz	a0, 0x80204352 <.Lpcrel_hi223+0x94>
80204328:      	li	a0, 0x200
8020432c:      	csrc	sstatus, s4
80204330:      	csrc	sie, a0
80204334:      	li	a0, 0xa
80204336:      	auipc	ra, 0x2b
8020433a:      	jalr	-0x3dc(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv644plic11disable_irq>
8020433e:      	ld	a1, 0x2d8(s8)
80204342:      	fence	r, rw
80204346:      	lui	a0, 0x10000
8020434a:      	addi	a0, a0, 0x1
8020434c:      	bnez	a1, 0x80204356 <.Lpcrel_hi223+0x98>
8020434e:      	mv	a1, a0
80204350:      	j	0x80204358 <.Lpcrel_hi223+0x9a>
80204352:      	li	s3, 0x0
80204354:      	j	0x80204380 <.Lpcrel_hi223+0xc2>
80204356:      	addi	a1, a1, 0x1
80204358:      	sb	zero, 0x0(a1)
8020435c:      	fence	rw, rw
80204360:      	ld	a1, 0x2d8(s8)
80204364:      	fence	r, rw
80204368:      	beqz	a1, 0x8020436e <.Lpcrel_hi223+0xb0>
8020436a:      	addi	a0, a1, 0x1
8020436e:      	lbu	zero, 0x0(a0)
80204372:      	auipc	ra, 0x33
80204376:      	jalr	-0x50c(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv6412uart_console9drain_rbr>
8020437a:      	mv	s3, a0
8020437c:      	sb	zero, 0x9(s8)
80204380:      	fence	rw, rw
80204384:      	ld	s2, 0x160(s8)
80204388:      	fence	r, rw
8020438c:      	fence	rw, rw
80204390:      	ld	zero, 0x168(s8)
80204394:      	fence	r, rw
80204398:      	fence	rw, rw
8020439c:      	ld	zero, 0x170(s8)
802043a0:      	fence	r, rw
802043a4:      	fence	rw, rw
802043a8:      	ld	zero, 0x190(s8)
802043ac:      	fence	r, rw
802043b0:      	fence	rw, rw
802043b4:      	ld	zero, 0x150(s8)
802043b8:      	fence	r, rw
802043bc:      	fence	rw, rw
802043c0:      	ld	zero, 0x180(s8)
802043c4:      	fence	r, rw
802043c8:      	fence	rw, rw
802043cc:      	ld	zero, 0x158(s8)
802043d0:      	fence	r, rw
802043d4:      	lui	a0, 0x1
802043d6:      	add	a0, a0, s10

00000000802043d8 <.Lpcrel_hi224>:
802043d8:      	auipc	a1, 0xf5
802043dc:      	sd	a0, 0x200(sp)
802043e0:      	lbu	a0, 0x2a8(a0)
802043e4:      	addi	a1, a1, -0x678
802043e8:      	fence	rw, rw
802043ec:      	sd	a1, 0x198(sp)
802043ee:      	lw	s1, 0x0(a1)
802043f0:      	fence	r, rw
802043f4:      	li	a1, -0x1
802043f6:      	beq	s1, a1, 0x8020456c <.Lpcrel_hi228+0xcc>
802043fa:      	andi	a0, a0, 0x1
802043fc:      	bnez	a0, 0x8020456c <.Lpcrel_hi228+0xcc>
80204400:      	fence	rw, rw
80204404:      	ld	a0, 0x188(s8)
80204408:      	fence	r, rw
8020440c:      	fence	rw, rw
80204410:      	ld	a1, 0xe8(s8)
80204414:      	fence	r, rw
80204418:      	beq	a0, a1, 0x8020456c <.Lpcrel_hi228+0xcc>
8020441c:      	fence	rw, w
80204420:      	sd	a0, 0xe8(s8)
80204424:      	fence	rw, rw
80204428:      	fence	rw, rw
8020442c:      	ld	a0, 0x198(sp)
8020442e:      	lw	s5, 0x4(a0)
80204432:      	fence	r, rw
80204436:      	mv	a0, tp
80204438:      	sltiu	a1, a0, 0x8
8020443c:      	neg	a1, a1
80204440:      	and	a0, a0, a1
80204442:      	li	a1, 0x158
80204446:      	mul	a1, a0, a1
8020444a:      	sd	a0, 0x640(s11)
8020444e:      	ld	a0, 0x220(sp)
80204452:      	add	a1, a1, a0
80204454:      	lw	a0, 0x150(a1)
80204458:      	fence	r, rw
8020445c:      	beqz	a0, 0x8020446a <.Lpcrel_hi224+0x92>
8020445e:      	j	0x802082a6 <.Lpcrel_hi373+0x14>
80204462:      	auipc	ra, 0x12
80204466:      	jalr	0x7b8(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
8020446a:      	lui	a0, 0x1
8020446c:      	addi	a0, a0, 0x6a0
80204470:      	add	a0, a0, sp
80204472:      	auipc	ra, 0x12
80204476:      	jalr	0x656(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
8020447a:      	lbu	a0, 0x58(s7)
8020447e:      	beq	a0, s4, 0x80204462 <.Lpcrel_hi224+0x8a>
80204482:      	mv	a4, s7
80204484:      	ld	a0, 0x40(a4)
80204486:      	ld	a1, 0x48(a4)
80204488:      	ld	a2, 0x50(a4)
8020448a:      	ld	a3, 0x58(a4)
8020448c:      	mv	a4, s11
8020448e:      	sd	a0, 0x0(a4)
80204490:      	sd	a1, 0x8(a4)
80204492:      	sd	a2, 0x10(a4)
80204494:      	sd	a3, 0x18(a4)
80204496:      	ld	s0, 0x140(s8)
8020449a:      	fence	r, rw
8020449e:      	bnez	s0, 0x802044a8 <.Lpcrel_hi228+0x8>

00000000802044a0 <.Lpcrel_hi228>:
802044a0:      	auipc	s0, 0x115
802044a4:      	addi	s0, s0, -0x4a0
802044a8:      	rdtime	a0
802044ac:      	li	a1, 0x64
802044b0:      	mul	a1, a0, a1
802044b4:      	mv	a0, s0
802044b6:      	auipc	ra, 0x12
802044ba:      	jalr	0x6b8(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
802044be:      	mv	a0, tp
802044c0:      	li	a1, 0x7
802044c2:      	bltu	a0, a1, 0x802044c8 <.Lpcrel_hi228+0x28>
802044c6:      	li	a0, 0x7
802044c8:      	ld	a1, 0x218(sp)
802044cc:      	add	a1, a1, s0
802044ce:      	ld	a2, 0x0(a1)
802044d0:      	lui	a3, 0x10
802044d2:      	addi	a3, a3, -0x1
802044d4:      	and	a2, a2, a3
802044d6:      	bgeu	a0, a2, 0x802044de <.Lpcrel_hi228+0x3e>
802044da:      	sh	a0, 0x3c(a1)
802044de:      	addi	a0, sp, 0x580
802044e2:      	mv	a1, s0
802044e4:      	mv	a2, s5
802044e6:      	auipc	ra, 0x13
802044ea:      	jalr	0x5a(ra) <_RNvMs_NtCsOumGHrL1FS_11vifast_core8core_tcbINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE8tcb_dataCs5RlLUJYNp1_19vifast_plat_riscv64>
802044ee:      	lbu	a0, 0x580(sp)
802044f2:      	beqz	a0, 0x802044f8 <.Lpcrel_hi228+0x58>
802044f4:      	li	s5, 0x0
802044f6:      	j	0x8020450c <.Lpcrel_hi228+0x6c>
802044f8:      	ld	a0, 0x588(sp)
802044fc:      	lbu	a1, 0xc0(a0)
80204500:      	lw	a0, 0xc4(a0)
80204504:      	sd	a0, 0x148(sp)
80204506:      	addi	a1, a1, -0x6
80204508:      	seqz	s5, a1
8020450c:      	li	a2, 0x1
8020450e:      	mv	a0, s0
80204510:      	mv	a1, s1
80204512:      	auipc	ra, 0x27
80204516:      	jalr	-0x702(ra) <_RNvMNtCsOumGHrL1FS_11vifast_core9core_syncINtNtB4_7machine7MachineNtNtB4_5store12UntypedStoreNtNtB4_8observer12NoopObserverE19notification_signalCs5RlLUJYNp1_19vifast_plat_riscv64>
8020451a:      	zext.b	a0, a0
8020451e:      	li	a1, 0xff
80204522:      	beq	a0, a1, 0x8020452a <.Lpcrel_hi228+0x8a>
80204526:      	li	s0, 0x2
80204528:      	j	0x80204538 <.Lpcrel_hi228+0x98>
8020452a:      	lw	a0, 0x148(sp)
8020452e:      	xor	a0, a0, s1
80204530:      	seqz	a0, a0
80204534:      	and	s0, s5, a0
80204538:      	addi	a0, sp, 0x7ff
8020453c:      	addi	a0, a0, 0x399
80204540:      	auipc	ra, 0xffffd
80204544:      	jalr	-0x6ac(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80204548:      	beqz	s0, 0x80204552 <.Lpcrel_hi228+0xb2>
8020454a:      	bne	s0, s4, 0x80204556 <.Lpcrel_hi228+0xb6>
8020454e:      	li	a0, 0x18
80204550:      	j	0x80204562 <.Lpcrel_hi228+0xc2>
80204552:      	li	a0, 0x10
80204554:      	j	0x80204558 <.Lpcrel_hi228+0xb8>
80204556:      	li	a0, 0x8
80204558:      	ld	a1, 0x2a8(sp)
8020455c:      	addi	a1, a1, 0x1
8020455e:      	sd	a1, 0x2a8(sp)
80204562:      	addi	a1, sp, 0x2a8
80204564:      	add	a0, a0, a1
80204566:      	ld	a1, 0x0(a0)
80204568:      	addi	a1, a1, 0x1
8020456a:      	sd	a1, 0x0(a0)
8020456c:      	mv	a0, tp
8020456e:      	sltiu	a1, a0, 0x8
80204572:      	neg	a1, a1
80204576:      	and	a0, a0, a1
80204578:      	li	a1, 0x158
8020457c:      	mul	a1, a0, a1
80204580:      	sd	a0, 0x580(sp)
80204584:      	ld	a0, 0x220(sp)
80204588:      	add	a1, a1, a0
8020458a:      	lw	a0, 0x150(a1)
8020458e:      	fence	r, rw
80204592:      	beqz	a0, 0x80204598 <.Lpcrel_hi228+0xf8>
80204594:      	j	0x80208188 <.Lpcrel_hi218+0xe>
80204598:      	sub	a0, s2, s6
8020459c:      	sltu	a1, s2, a0
802045a0:      	addi	a1, a1, -0x1
802045a2:      	and	a0, a0, a1
802045a4:      	ld	a1, 0x1c8(sp)
802045a6:      	addi	a1, a1, 0x1
802045a8:      	sd	a1, 0x1c8(sp)
802045aa:      	ld	a1, 0x1d0(sp)
802045ac:      	add	a1, a1, a0
802045ae:      	sd	a1, 0x1d0(sp)
802045b0:      	ld	a0, 0x1c0(sp)
802045b2:      	add	a0, a0, s3
802045b4:      	sd	a0, 0x1c0(sp)
802045b6:      	lui	s3, 0x10
802045b8:      	addi	s3, s3, -0x1
802045ba:      	lui	s6, 0x2
802045bc:      	li	s2, 0xff
802045c0:      	lui	a0, 0x1
802045c2:      	addi	a0, a0, 0x6a0
802045c6:      	add	a0, a0, sp
802045c8:      	auipc	ra, 0x12
802045cc:      	jalr	0x500(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
802045d0:      	lbu	a0, 0x58(s7)
802045d4:      	bne	a0, s4, 0x802045e2 <.Lpcrel_hi228+0x142>
802045d8:      	auipc	ra, 0x12
802045dc:      	jalr	0x642(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
802045e0:      	j	0x802045c0 <.Lpcrel_hi228+0x120>
802045e2:      	mv	a4, s7
802045e4:      	ld	a0, 0x40(a4)
802045e6:      	ld	a1, 0x48(a4)
802045e8:      	ld	a2, 0x50(a4)
802045ea:      	ld	a3, 0x58(a4)
802045ec:      	mv	a4, s11
802045ee:      	sd	a0, 0x0(a4)
802045f0:      	sd	a1, 0x8(a4)
802045f2:      	sd	a2, 0x10(a4)
802045f4:      	sd	a3, 0x18(a4)
802045f6:      	ld	s0, 0x140(s8)
802045fa:      	fence	r, rw
802045fe:      	bnez	s0, 0x80204608 <.Lpcrel_hi232+0x8>

0000000080204600 <.Lpcrel_hi232>:
80204600:      	auipc	s0, 0x115
80204604:      	addi	s0, s0, -0x600
80204608:      	rdtime	a0
8020460c:      	li	a1, 0x64
80204610:      	mul	a1, a0, a1
80204614:      	mv	a0, s0
80204616:      	auipc	ra, 0x12
8020461a:      	jalr	0x558(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
8020461e:      	mv	a0, tp
80204620:      	li	a1, 0x7
80204622:      	bltu	a0, a1, 0x80204628 <.Lpcrel_hi232+0x28>
80204626:      	li	a0, 0x7
80204628:      	ld	a1, 0x218(sp)
8020462c:      	add	a1, a1, s0
8020462e:      	ld	a2, 0x0(a1)
80204630:      	and	a2, a2, s3
80204634:      	bgeu	a0, a2, 0x8020463c <.Lpcrel_hi232+0x3c>
80204638:      	sh	a0, 0x3c(a1)
8020463c:      	fence	rw, rw
80204640:      	ld	a0, 0x208(s8)
80204644:      	fence	r, rw
80204648:      	ld	a1, 0x0(a1)
8020464a:      	and	a2, a0, s3
8020464e:      	bgeu	a2, a1, 0x8020466e <.Lpcrel_hi232+0x6e>
80204652:      	slli	a0, a0, 0x30
80204654:      	srli	a1, a0, 0x30
80204658:      	mv	a0, s0
8020465a:      	auipc	ra, 0x1a
8020465e:      	jalr	0x41c(ra) <_RNvMNtCsOumGHrL1FS_11vifast_core10core_schedINtNtB4_7machine7MachineNtNtB4_5store12UntypedStoreNtNtB4_8observer12NoopObserverE15drain_mail_fifoCs5RlLUJYNp1_19vifast_plat_riscv64>
80204662:      	mv	a0, s0
80204664:      	li	a1, 0x0
80204666:      	auipc	ra, 0x19
8020466a:      	jalr	-0x7ec(ra) <_RNvMNtCsOumGHrL1FS_11vifast_core10core_schedINtNtB4_7machine7MachineNtNtB4_5store12UntypedStoreNtNtB4_8observer12NoopObserverE14sched_after_opCs5RlLUJYNp1_19vifast_plat_riscv64>
8020466e:      	addi	a0, sp, 0x7ff
80204672:      	addi	a0, a0, 0x399
80204676:      	auipc	ra, 0xffffd
8020467a:      	jalr	-0x7e2(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
8020467e:      	sd	zero, 0x1e0(sp)
80204680:      	li	a0, 0x0
80204682:      	sd	s4, 0x3f0(sp)
80204686:      	sd	zero, 0x3f8(sp)
8020468a:      	li	a1, 0x1
8020468c:      	sd	a1, 0x400(sp)
80204690:      	slli	a1, a0, 0x3
80204694:      	addi	a2, sp, 0x3f8
80204696:      	add	a1, a1, a2
80204698:      	ld	s0, 0x0(a1)
8020469a:      	addi	s5, a0, 0x1
8020469e:      	sd	s5, 0x3e8(sp)
802046a2:      	sd	s0, 0x408(sp)
802046a6:      	li	a0, 0x1
802046a8:      	bne	s0, a0, 0x802046ba <.Lpcrel_hi232+0xba>
802046ac:      	ld	a0, 0x210(sp)
802046b0:      	beqz	a0, 0x802046c0 <.Lpcrel_hi232+0xc0>
802046b2:      	li	a0, 0x1
802046b4:      	sd	a0, 0x210(sp)
802046b8:      	j	0x80204d24 <.Lpcrel_hi409+0x24>
802046ba:      	beqz	s0, 0x802046c0 <.Lpcrel_hi232+0xc0>
802046bc:      	j	0x80208332 <.Lpcrel_hi297>
802046c0:      	li	a0, 0x618
802046c4:      	mul	a0, s0, a0
802046c8:      	add	a0, a0, s10
802046ca:      	addi	a1, a0, 0x680
802046ce:      	lbu	a0, 0x610(a1)
802046d2:      	bnez	a0, 0x80204d24 <.Lpcrel_hi409+0x24>
802046d6:      	slli	a0, s0, 0x2
802046da:      	add	a0, a0, s10
802046dc:      	addi	s1, s6, -0xe0
802046e0:      	add	s1, s1, a0
802046e2:      	lw	a2, 0x0(s1)
802046e4:      	lui	a0, 0x1
802046e6:      	addi	a0, a0, 0x1d8
802046ea:      	add	a0, a0, sp
802046ec:      	auipc	ra, 0x4
802046f0:      	jalr	0x59c(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4turn>
802046f4:      	lbu	a0, 0x640(s11)
802046f8:      	beq	a0, s2, 0x8020472e <.Lpcrel_hi298+0x22>
802046fc:      	li	a1, 0xa
802046fe:      	bltu	a1, a0, 0x80204706 <.Lpcrel_hi232+0x106>
80204702:      	li	a0, 0x2
80204704:      	j	0x80204708 <.Lpcrel_hi232+0x108>
80204706:      	addi	a0, a0, -0xb
80204708:      	zext.b	a0, a0

000000008020470c <.Lpcrel_hi298>:
8020470c:      	auipc	a1, 0x3e
80204710:      	slli	a0, a0, 0x3
80204712:      	addi	a1, a1, -0x24c
80204716:      	add	a0, a0, a1
80204718:      	ld	a0, 0x0(a0)
8020471a:      	jr	a0
8020471c:      	addi	a0, sp, 0x228
8020471e:      	auipc	ra, 0xffffc
80204722:      	jalr	0x520(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineuNCNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt3runs1_0EB1a_>
80204726:      	li	a0, 0x1
80204728:      	beq	s0, a0, 0x80204764 <.Lpcrel_hi298+0x58>
8020472c:      	j	0x80204d24 <.Lpcrel_hi409+0x24>
8020472e:      	li	a0, 0x1
80204730:      	beq	s0, a0, 0x8020475a <.Lpcrel_hi298+0x4e>
80204734:      	addi	a0, sp, 0x228
80204736:      	auipc	ra, 0xffffc
8020473a:      	jalr	0x508(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineuNCNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt3runs1_0EB1a_>
8020473e:      	j	0x80204d24 <.Lpcrel_hi409+0x24>
80204740:      	li	a0, 0x1
80204742:      	beq	s0, a0, 0x8020474a <.Lpcrel_hi298+0x3e>
80204746:      	j	0x8020844c <.Lpcrel_hi300>
8020474a:      	ld	a0, 0x648(s11)
8020474e:      	sd	a0, 0x1d8(sp)
80204750:      	li	a0, 0x1
80204752:      	sd	a0, 0x210(sp)
80204756:      	li	a0, 0x1
80204758:      	sd	a0, 0x1e0(sp)
8020475a:      	addi	a0, sp, 0x228
8020475c:      	auipc	ra, 0xffffc
80204760:      	jalr	0x4e2(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineuNCNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt3runs1_0EB1a_>
80204764:      	mv	a0, tp
80204766:      	sltiu	a1, a0, 0x8
8020476a:      	neg	a1, a1
8020476e:      	and	a0, a0, a1
80204770:      	li	a1, 0x158
80204774:      	mul	a1, a0, a1
80204778:      	sd	a0, 0x640(s11)
8020477c:      	ld	a0, 0x220(sp)
80204780:      	add	a1, a1, a0
80204782:      	lw	a0, 0x150(a1)
80204786:      	fence	r, rw
8020478a:      	beqz	a0, 0x80204790 <.Lpcrel_hi298+0x84>
8020478c:      	j	0x8020811a <.Lpcrel_hi436+0xe>
80204790:      	lui	a0, 0x1
80204792:      	addi	a0, a0, 0x6a0
80204796:      	add	a0, a0, sp
80204798:      	auipc	ra, 0x12
8020479c:      	jalr	0x330(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
802047a0:      	lbu	a0, 0x58(s7)
802047a4:      	bne	a0, s4, 0x802047b2 <.Lpcrel_hi298+0xa6>
802047a8:      	auipc	ra, 0x12
802047ac:      	jalr	0x472(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
802047b0:      	j	0x80204790 <.Lpcrel_hi298+0x84>
802047b2:      	mv	a4, s7
802047b4:      	ld	a0, 0x40(a4)
802047b6:      	ld	a1, 0x48(a4)
802047b8:      	ld	a2, 0x50(a4)
802047ba:      	ld	a3, 0x58(a4)
802047bc:      	addi	a4, sp, 0x500
802047c0:      	sd	a0, 0x80(a4)
802047c2:      	sd	a1, 0x88(a4)
802047c4:      	sd	a2, 0x90(a4)
802047c6:      	sd	a3, 0x98(a4)
802047c8:      	ld	s0, 0x140(s8)
802047cc:      	fence	r, rw
802047d0:      	bnez	s0, 0x802047da <.Lpcrel_hi304+0x8>

00000000802047d2 <.Lpcrel_hi304>:
802047d2:      	auipc	s0, 0x115
802047d6:      	addi	s0, s0, -0x7d2
802047da:      	rdtime	a0
802047de:      	li	a1, 0x64
802047e2:      	mul	a1, a0, a1
802047e6:      	mv	a0, s0
802047e8:      	auipc	ra, 0x12
802047ec:      	jalr	0x386(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
802047f0:      	mv	a0, tp
802047f2:      	li	a1, 0x7
802047f4:      	bltu	a0, a1, 0x802047fa <.Lpcrel_hi304+0x28>
802047f8:      	li	a0, 0x7
802047fa:      	ld	a1, 0x218(sp)
802047fe:      	add	a1, a1, s0
80204800:      	ld	a2, 0x0(a1)
80204802:      	and	a2, a2, s3
80204806:      	bgeu	a0, a2, 0x8020480e <.Lpcrel_hi304+0x3c>
8020480a:      	sh	a0, 0x3c(a1)
8020480e:      	ld	a0, 0x208(sp)
80204812:      	lw	s2, -0xd4(a0)
80204816:      	ld	s6, -0xa0(a0)
8020481a:      	lw	s3, -0x98(a0)
8020481e:      	ld	a3, -0x60(a0)
80204822:      	lw	a4, -0x58(a0)
80204826:      	lui	a0, 0x1
80204828:      	addi	a0, a0, 0x6a0
8020482c:      	add	a0, a0, sp
8020482e:      	mv	a1, s0
80204830:      	mv	a2, s2
80204832:      	auipc	ra, 0x23
80204836:      	jalr	-0x53a(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_ipc4recvINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE7nb_recvCs5RlLUJYNp1_19vifast_plat_riscv64>
8020483a:      	ld	a0, 0x40(s7)
8020483e:      	beq	a0, s4, 0x80204848 <.Lpcrel_hi304+0x76>
80204842:      	li	a1, -0x1
80204844:      	bne	a0, a1, 0x80204864 <.Lpcrel_hi304+0x92>
80204848:      	lui	s3, 0x10
8020484a:      	addi	s3, s3, -0x1
8020484c:      	lui	s6, 0x2
8020484e:      	li	s2, 0xff
80204852:      	addi	a0, sp, 0x580
80204856:      	auipc	ra, 0xffffc
8020485a:      	jalr	0x63e(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
8020485e:      	sb	s4, 0x63c(sp)
80204862:      	j	0x80204d24 <.Lpcrel_hi409+0x24>
80204864:      	addi	a0, sp, 0x7ff
80204868:      	addi	a0, a0, 0x399
8020486c:      	lui	a1, 0x1
8020486e:      	addi	a1, a1, 0x6a0
80204872:      	add	a1, a1, sp
80204874:      	li	a2, 0x100
80204878:      	auipc	ra, 0x3c
8020487c:      	jalr	0x5de(ra) <memcpy>
80204880:      	ld	s1, 0x140(s7)
80204884:      	li	a2, 0x228
80204888:      	addi	a0, sp, 0x7ff
8020488c:      	addi	a0, a0, 0x4a1
80204890:      	lui	a1, 0x1
80204892:      	addi	a1, a1, 0x7a8
80204896:      	add	a1, a1, sp
80204898:      	auipc	ra, 0x3c
8020489c:      	jalr	0x5be(ra) <memcpy>
802048a0:      	sd	s1, 0x100(s11)
802048a4:      	addi	a0, sp, 0x7ff
802048a8:      	addi	a0, a0, 0x399
802048ac:      	auipc	ra, 0x10
802048b0:      	jalr	0x22e(ra) <_RNvMs4_NtCsOumGHrL1FS_11vifast_core3ipcNtB5_7Message5words>
802048b4:      	beqz	a1, 0x802048ba <.Lpcrel_hi304+0xe8>
802048b6:      	ld	a2, 0x0(a0)
802048b8:      	j	0x802048bc <.Lpcrel_hi304+0xea>
802048ba:      	li	a2, 0x0
802048bc:      	sext.w	a3, s1
802048c0:      	addi	a3, a3, -0x622
802048c4:      	li	a4, 0x4
802048c6:      	bltu	a4, a3, 0x80204acc <.Lpcrel_hi307+0x56>

00000000802048ca <.Lpcrel_hi305>:
802048ca:      	auipc	a4, 0x3e
802048ce:      	slli	a3, a3, 0x3
802048d0:      	addi	a4, a4, -0x3da
802048d4:      	add	a3, a3, a4
802048d6:      	ld	a3, 0x0(a3)
802048d8:      	jr	a3
802048da:      	slli	s1, s1, 0x20
802048dc:      	srli	s1, s1, 0x20
802048de:      	addi	a3, s1, -0x626
802048e2:      	seqz	a3, a3
802048e6:      	fence	rw, w
802048ea:      	sd	a3, 0x108(s8)
802048ee:      	fence	rw, w
802048f2:      	sd	zero, 0x100(s8)
802048f6:      	fence	rw, w
802048fa:      	sd	zero, 0xf8(s8)
802048fe:      	fence	rw, w
80204902:      	sd	zero, 0xf0(s8)
80204906:      	fence	rw, w
8020490a:      	sd	zero, 0x120(s8)
8020490e:      	bltu	a1, s4, 0x80204aac <.Lpcrel_hi307+0x36>
80204912:      	ld	a4, 0x8(a0)
80204914:      	zext.b	a3, a4
80204918:      	srli	a4, a4, 0x8
8020491a:      	beq	a1, s4, 0x80204ab0 <.Lpcrel_hi307+0x3a>
8020491e:      	ld	a0, 0x10(a0)
80204920:      	bnez	a2, 0x80204ab6 <.Lpcrel_hi307+0x40>
80204924:      	lui	a0, 0x1
80204926:      	addi	a0, a0, 0x6a0
8020492a:      	add	a0, a0, sp
8020492c:      	li	a5, 0x7
8020492e:      	j	0x80204c1c <.Lpcrel_hi375+0x52>
80204930:      	ld	a4, 0x120(s8)
80204934:      	fence	r, rw
80204938:      	ld	a5, 0x108(s8)
8020493c:      	zext.b	a7, a2
80204940:      	fence	r, rw
80204944:      	beqz	a7, 0x80204aee <.Lpcrel_hi307+0x78>
80204948:      	slli	a2, a2, 0x30
8020494a:      	srli	a3, a2, 0x38
8020494e:      	addi	a2, a3, -0x19
80204952:      	li	s1, -0x18
80204954:      	bltu	a2, s1, 0x80204aee <.Lpcrel_hi307+0x78>
80204958:      	seqz	a2, a5
8020495c:      	addi	a2, a2, 0x7
8020495e:      	bltu	a2, a7, 0x80204aee <.Lpcrel_hi307+0x78>
80204962:      	add	a6, a4, a3
80204966:      	sltu	a2, a6, a4
8020496a:      	neg	a2, a2
8020496e:      	or	a2, a2, a6
80204972:      	li	a5, 0x40
80204976:      	bltu	a5, a2, 0x80204aee <.Lpcrel_hi307+0x78>
8020497a:      	li	s1, 0x0
8020497c:      	li	a5, 0x0
8020497e:      	addi	s0, s8, 0x3b8
80204982:      	lui	s3, 0x10
80204984:      	addi	s3, s3, -0x1
80204986:      	lui	s6, 0x2
80204988:      	li	s2, 0xff
8020498c:      	bnez	a4, 0x802049ce <.Lpcrel_hi305+0x104>
8020498e:      	li	a2, 0x40
80204992:      	beq	a5, a2, 0x80204b02 <.Lpcrel_hi307+0x8c>
80204996:      	srli	a4, s1, 0x3
8020499a:      	addi	a4, a4, 0x1
8020499c:      	bgeu	a4, a1, 0x802049a8 <.Lpcrel_hi305+0xde>
802049a0:      	slli	a4, a4, 0x3
802049a2:      	add	a4, a4, a0
802049a4:      	ld	s0, 0x0(a4)
802049a6:      	j	0x802049aa <.Lpcrel_hi305+0xe0>
802049a8:      	li	s0, 0x0
802049aa:      	li	a4, 0x0
802049ac:      	addi	a3, a3, -0x1
802049ae:      	slli	a2, s1, 0x3
802049b2:      	srl	a2, s0, a2
802049b6:      	add	s0, s8, a5
802049ba:      	addi	a5, a5, 0x1
802049bc:      	addi	s1, s1, 0x1
802049be:      	sb	a2, 0x3b8(s0)
802049c2:      	add	a2, s8, a5
802049c6:      	addi	s0, a2, 0x3b8
802049ca:      	bnez	a3, 0x8020498c <.Lpcrel_hi305+0xc2>
802049cc:      	j	0x80204b02 <.Lpcrel_hi307+0x8c>
802049ce:      	sub	a2, s8, s0
802049d2:      	addi	a2, a2, 0x3f8
802049d6:      	bgeu	a4, a2, 0x80204b02 <.Lpcrel_hi307+0x8c>
802049da:      	add	a5, a5, a4
802049dc:      	j	0x80204996 <.Lpcrel_hi305+0xcc>
802049de:      	zext.b	a5, a2
802049e2:      	li	a3, 0x18
802049e4:      	mv	t0, a5
802049e6:      	bltu	a5, a3, 0x802049ec <.Lpcrel_hi305+0x122>
802049ea:      	li	t0, 0x18
802049ec:      	ld	a3, 0x100(s8)
802049f0:      	fence	r, rw
802049f4:      	ld	a4, 0x110(s8)
802049f8:      	add	a6, a3, t0
802049fc:      	sltu	s1, a6, a3
80204a00:      	neg	s1, s1
80204a04:      	or	s1, s1, a6
80204a08:      	fence	r, rw
80204a0c:      	lui	a2, 0x10
80204a0e:      	addi	s3, a2, -0x1
80204a12:      	lui	s6, 0x2
80204a14:      	li	s2, 0xff
80204a18:      	bltu	a4, s1, 0x80204b14 <.Lpcrel_hi307+0x9e>
80204a1c:      	addi	a7, a2, -0x400
80204a20:      	bltu	a7, s1, 0x80204b14 <.Lpcrel_hi307+0x9e>
80204a24:      	beqz	a5, 0x80204b20 <.Lpcrel_hi307+0xaa>
80204a26:      	li	a2, 0x0
80204a28:      	li	a5, 0x0

0000000080204a2a <.Lpcrel_hi306>:
80204a2a:      	auipc	s1, 0xf6
80204a2e:      	addi	s1, s1, 0xd6
80204a32:      	bnez	a3, 0x80204a76 <.Lpcrel_hi307>
80204a34:      	beq	a5, a7, 0x80204b20 <.Lpcrel_hi307+0xaa>
80204a38:      	srli	a3, a2, 0x3
80204a3c:      	addi	a3, a3, 0x1
80204a3e:      	bgeu	a3, a1, 0x80204a4a <.Lpcrel_hi306+0x20>
80204a42:      	slli	a3, a3, 0x3
80204a44:      	add	a3, a3, a0
80204a46:      	ld	s1, 0x0(a3)
80204a48:      	j	0x80204a4c <.Lpcrel_hi306+0x22>
80204a4a:      	li	s1, 0x0
80204a4c:      	li	a3, 0x0
80204a4e:      	addi	t0, t0, -0x1

0000000080204a50 <.Lpcrel_hi308>:
80204a50:      	auipc	a4, 0xf6
80204a54:      	slli	s0, a2, 0x3
80204a58:      	addi	a4, a4, 0xb0
80204a5c:      	srl	s1, s1, s0
80204a60:      	add	s0, a4, a5
80204a64:      	addi	a5, a5, 0x1
80204a66:      	addi	a2, a2, 0x1
80204a68:      	sb	s1, 0x0(s0)
80204a6c:      	add	s1, a4, a5
80204a70:      	bnez	t0, 0x80204a32 <.Lpcrel_hi306+0x8>
80204a74:      	j	0x80204b20 <.Lpcrel_hi307+0xaa>

0000000080204a76 <.Lpcrel_hi307>:
80204a76:      	auipc	a4, 0xf6
80204a7a:      	addi	a4, a4, 0x8a
80204a7e:      	sub	a4, a4, s1
80204a80:      	add	a4, a4, a7
80204a82:      	bgeu	a3, a4, 0x80204b20 <.Lpcrel_hi307+0xaa>
80204a86:      	add	a5, a5, a3
80204a88:      	j	0x80204a38 <.Lpcrel_hi306+0xe>
80204a8a:      	ld	s1, 0x100(s8)
80204a8e:      	fence	r, rw
80204a92:      	ld	a0, 0x110(s8)
80204a96:      	fence	r, rw
80204a9a:      	ld	a1, 0xf8(s8)
80204a9e:      	fence	r, rw
80204aa2:      	beqz	a1, 0x80204b2a <.Lpcrel_hi307+0xb4>
80204aa4:      	bne	a1, s4, 0x80204c12 <.Lpcrel_hi375+0x48>
80204aa8:      	li	a5, 0xa
80204aaa:      	j	0x80204c14 <.Lpcrel_hi375+0x4a>
80204aac:      	li	a3, 0x0
80204aae:      	li	a4, 0x0
80204ab0:      	li	a0, 0x0
80204ab2:      	beqz	a2, 0x80204924 <.Lpcrel_hi305+0x5a>
80204ab6:      	lui	a1, 0x10
80204ab8:      	addi	a1, a1, -0x400
80204abc:      	bgeu	a1, a2, 0x80204ad8 <.Lpcrel_hi307+0x62>
80204ac0:      	lui	a0, 0x1
80204ac2:      	addi	a0, a0, 0x6a0
80204ac6:      	add	a0, a0, sp
80204ac8:      	li	a5, 0x3
80204aca:      	j	0x80204c1c <.Lpcrel_hi375+0x52>
80204acc:      	lui	a0, 0x1
80204ace:      	addi	a0, a0, 0x6a0
80204ad2:      	add	a0, a0, sp
80204ad4:      	li	a5, 0xf
80204ad6:      	j	0x80204c1c <.Lpcrel_hi375+0x52>
80204ad8:      	addi	a1, a3, -0x11
80204adc:      	li	a5, -0x10
80204ade:      	bgeu	a1, a5, 0x80204d2e <.Lpcrel_hi409+0x2e>
80204ae2:      	lui	a0, 0x1
80204ae4:      	addi	a0, a0, 0x6a0
80204ae8:      	add	a0, a0, sp
80204aea:      	li	a5, 0x8
80204aec:      	j	0x80204c1c <.Lpcrel_hi375+0x52>
80204aee:      	fence	rw, w
80204af2:      	sd	s4, 0xf8(s8)
80204af6:      	lui	a0, 0x1
80204af8:      	addi	a0, a0, 0x6a0
80204afc:      	add	a0, a0, sp
80204afe:      	li	a5, 0xa
80204b00:      	j	0x80204c1c <.Lpcrel_hi375+0x52>
80204b02:      	fence	rw, w
80204b06:      	sd	a7, 0xf0(s8)
80204b0a:      	fence	rw, w
80204b0e:      	sd	a6, 0x120(s8)
80204b12:      	j	0x80204852 <.Lpcrel_hi304+0x80>
80204b14:      	fence	rw, w
80204b18:      	li	a0, 0x1
80204b1a:      	sd	a0, 0xf8(s8)
80204b1e:      	j	0x80204852 <.Lpcrel_hi304+0x80>
80204b20:      	fence	rw, w
80204b24:      	sd	a6, 0x100(s8)
80204b28:      	j	0x80204852 <.Lpcrel_hi304+0x80>
80204b2a:      	beqz	s1, 0x80204d76 <.Lpcrel_hi409+0x76>
80204b2e:      	bne	s1, a0, 0x80204d76 <.Lpcrel_hi409+0x76>
80204b32:      	ld	s0, 0x108(s8)
80204b36:      	fence	r, rw
80204b3a:      	addi	a0, sp, 0x580
80204b3e:      	auipc	ra, 0xffffc
80204b42:      	jalr	0x356(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80204b46:      	sd	s1, 0x1f0(sp)
80204b48:      	bnez	s0, 0x802054c6 <.Lpcrel_hi388+0x1a>
80204b4c:      	ld	a0, 0x208(sp)
80204b50:      	ld	s2, -0x110(a0)
80204b54:      	lw	s1, -0x108(a0)
80204b58:      	lw	a3, -0xd4(a0)
80204b5c:      	ld	a2, -0xa0(a0)
80204b60:      	lw	s3, -0x98(a0)
80204b64:      	lw	s0, 0x30(a0)
80204b66:      	ld	a1, 0x118(s8)
80204b6a:      	fence	r, rw
80204b6e:      	lui	s6, 0x2
80204b70:      	li	a0, 0x11
80204b72:      	bltu	a1, a0, 0x80204b7a <.Lpcrel_hi307+0x104>
80204b76:      	j	0x80208292 <.Lpcrel_hi373>
80204b7a:      	sd	a3, 0x188(sp)
80204b7c:      	sd	a2, 0x1b0(sp)
80204b7e:      	li	a0, 0xc
80204b80:      	bne	a1, a0, 0x80204ba0 <.Lpcrel_hi374+0x18>
80204b84:      	addi	a0, s8, 0x318

0000000080204b88 <.Lpcrel_hi374>:
80204b88:      	auipc	a1, 0x76
80204b8c:      	mv	a1, a1
80204b90:      	li	a2, 0xc
80204b92:      	auipc	ra, 0x3c
80204b96:      	jalr	0x2a4(ra) <memcmp>
80204b9a:      	sext.w	a0, a0
80204b9c:      	beqz	a0, 0x80205272 <.Lpcrel_hi380+0x112>
80204ba0:      	sd	s3, 0x140(sp)
80204ba2:      	sd	s1, 0x110(sp)
80204ba4:      	sd	s2, 0x118(sp)
80204ba6:      	sd	s0, 0x120(sp)
80204ba8:      	lui	a0, 0x2
80204baa:      	addi	a0, a0, 0x6c0
80204bae:      	add	a0, a0, sp
80204bb0:      	auipc	ra, 0x30
80204bb4:      	jalr	-0x768(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineNtNtCsOumGHrL1FS_11vifast_core2vm9ObjCountsNCNvMNtB4_9obj_layerNtB1P_11ObjectLayer6counts0EB4_>
80204bb8:      	addi	s3, s10, 0x7ff
80204bbc:      	ld	a0, 0x200(sp)
80204bc0:      	lw	a0, 0x298(a0)
80204bc4:      	sd	a0, 0x138(sp)
80204bc6:      	ld	s1, 0x5c9(s3)

0000000080204bca <.Lpcrel_hi375>:
80204bca:      	auipc	a1, 0xf6
80204bce:      	li	a5, 0x1
80204bd0:      	slli	a5, a5, 0x1f
80204bd2:      	lui	a0, 0x1
80204bd4:      	addi	a0, a0, 0x6a0
80204bd8:      	add	a0, a0, sp
80204bda:      	addi	a1, a1, -0xca
80204bde:      	li	a3, 0xf3
80204be2:      	lui	a4, 0x40000
80204be6:      	li	a6, 0x1
80204be8:      	ld	a2, 0x1f0(sp)
80204bea:      	auipc	ra, 0x10
80204bee:      	jalr	0x2ae(ra) <_RNvCs9dTnuV0iPNR_10vifast_elf10parse_impl>
80204bf2:      	ld	s0, 0x40(s7)
80204bf6:      	lbu	s2, 0x48(s7)
80204bfa:      	bne	s0, s4, 0x80204f4a <.Lpcrel_hi320+0x3a>
80204bfe:      	li	a0, 0x0
80204c00:      	sb	zero, 0x640(s11)
80204c04:      	sb	s2, 0x641(s11)
80204c08:      	sb	s4, 0x6e4(s11)
80204c0c:      	lui	s3, 0x10
80204c0e:      	addi	s3, s3, -0x1
80204c10:      	j	0x80204ff6 <.Lpcrel_hi320+0xe6>
80204c12:      	li	a5, 0x6
80204c14:      	lui	a0, 0x1
80204c16:      	addi	a0, a0, 0x6a0
80204c1a:      	add	a0, a0, sp
80204c1c:      	mv	a1, s0
80204c1e:      	mv	a2, s2
80204c20:      	mv	a3, s6
80204c22:      	mv	a4, s3
80204c24:      	auipc	ra, 0xa
80204c28:      	jalr	-0x386(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec11reply_error>
80204c2c:      	lbu	a0, 0xfc(s7)
80204c30:      	ld	a1, 0x40(s7)
80204c34:      	addi	a0, a0, -0x4
80204c36:      	snez	a0, a0
80204c3a:      	addi	a0, a0, -0x1
80204c3c:      	and	s0, a0, a1
80204c40:      	addi	a0, sp, 0x580
80204c44:      	auipc	ra, 0xffffc
80204c48:      	jalr	0x250(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80204c4c:      	sd	s0, 0x580(sp)
80204c50:      	li	a0, 0x4
80204c52:      	sb	a0, 0x63c(sp)
80204c56:      	lui	s3, 0x10
80204c58:      	addi	s3, s3, -0x1
80204c5a:      	lui	s6, 0x2
80204c5c:      	li	s2, 0xff
80204c60:      	mv	s1, s7
80204c62:      	sd	s0, 0x0(s1)
80204c64:      	addi	a0, sp, 0x7ff
80204c68:      	addi	a0, a0, 0x399
80204c6c:      	auipc	ra, 0x2f
80204c70:      	jalr	0x7dc(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineNtNtCsOumGHrL1FS_11vifast_core2vm9ObjCountsNCNvMNtB4_9obj_layerNtB1P_11ObjectLayer6counts0EB4_>

0000000080204c74 <.Lpcrel_hi405>:
80204c74:      	auipc	a0, 0x41
80204c78:      	addi	a0, a0, 0x70c
80204c7c:      	lui	a1, 0x2
80204c7e:      	addi	a1, a1, 0x6a0
80204c82:      	add	a1, a1, sp
80204c84:      	sd	a0, 0x20(a1)
80204c86:      	mv	a0, s0
80204c88:      	auipc	ra, 0xa
80204c8c:      	jalr	0x27e(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec8err_name>
80204c90:      	sd	a0, 0x640(s11)
80204c94:      	sd	a1, 0x648(s11)

0000000080204c98 <.Lpcrel_hi406>:
80204c98:      	auipc	a0, 0xf

0000000080204c9c <.Lpcrel_hi407>:
80204c9c:      	auipc	a1, 0x3c
80204ca0:      	addi	a0, a0, -0x558
80204ca4:      	addi	a1, a1, 0x140
80204ca8:      	lui	a2, 0x1
80204caa:      	addi	a2, a2, 0x660
80204cae:      	add	a2, a2, sp
80204cb0:      	sd	a2, 0x40(s1)
80204cb2:      	sd	a0, 0x48(s1)
80204cb4:      	lui	a2, 0x1
80204cb6:      	addi	a2, a2, 0x1d8
80204cba:      	add	a2, a2, sp
80204cbc:      	sd	a2, 0x50(s1)
80204cbe:      	sd	a1, 0x58(s1)
80204cc0:      	addi	a1, sp, 0x7ff
80204cc4:      	addi	a1, a1, 0x3c9
80204cc8:      	sd	a1, 0x60(s1)
80204cca:      	sd	a0, 0x68(s1)
80204ccc:      	addi	a1, sp, 0x7ff
80204cd0:      	addi	a1, a1, 0x3b9
80204cd4:      	sd	a1, 0x70(s1)
80204cd6:      	sd	a0, 0x78(s1)
80204cd8:      	addi	a1, sp, 0x7ff
80204cdc:      	addi	a1, a1, 0x399
80204ce0:      	sd	a1, 0x80(s1)
80204ce2:      	sd	a0, 0x88(s1)
80204ce4:      	addi	a1, sp, 0x7ff
80204ce8:      	addi	a1, a1, 0x3a1
80204cec:      	sd	a1, 0x90(s1)
80204cee:      	sd	a0, 0x98(s1)
80204cf0:      	addi	a1, sp, 0x7ff
80204cf4:      	addi	a1, a1, 0x3c1
80204cf8:      	sd	a1, 0xa0(s1)
80204cfa:      	sd	a0, 0xa8(s1)

0000000080204cfc <.Lpcrel_hi408>:
80204cfc:      	auipc	a0, 0xed

0000000080204d00 <.Lpcrel_hi409>:
80204d00:      	auipc	a2, 0x3f
80204d04:      	addi	a1, a0, 0x444
80204d08:      	addi	a2, a2, -0x641
80204d0c:      	lui	a0, 0x2
80204d0e:      	addi	a0, a0, 0x6c0
80204d12:      	add	a0, a0, sp
80204d14:      	lui	a3, 0x1
80204d16:      	addi	a3, a3, 0x6a0
80204d1a:      	add	a3, a3, sp
80204d1c:      	auipc	ra, 0xe
80204d20:      	jalr	-0x80(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
80204d24:      	li	a0, 0x1
80204d26:      	bne	s5, s4, 0x80204690 <.Lpcrel_hi232+0x90>
80204d2a:      	j	0x80207392 <.Lpcrel_hi363+0x4e>
80204d2e:      	li	a5, 0x0
80204d30:      	li	a1, 0x0
80204d32:      	lui	s3, 0x10
80204d34:      	addi	s3, s3, -0x1
80204d36:      	lui	s6, 0x2
80204d38:      	li	s2, 0xff
80204d3c:      	addi	s1, a5, 0x8
80204d40:      	li	s0, 0x7
80204d42:      	bltu	a1, s0, 0x80204d50 <.Lpcrel_hi409+0x50>
80204d46:      	andi	a5, s1, 0x38
80204d4a:      	srl	a5, a0, a5
80204d4e:      	j	0x80204d54 <.Lpcrel_hi409+0x54>
80204d50:      	srl	a5, a4, a5
80204d54:      	add	s0, s8, a1
80204d58:      	addi	a1, a1, 0x1
80204d5a:      	sb	a5, 0x318(s0)
80204d5e:      	mv	a5, s1
80204d60:      	bne	a3, a1, 0x80204d3c <.Lpcrel_hi409+0x3c>
80204d64:      	fence	rw, w
80204d68:      	sd	a3, 0x118(s8)
80204d6c:      	fence	rw, w
80204d70:      	sd	a2, 0x110(s8)
80204d74:      	j	0x80204852 <.Lpcrel_hi304+0x80>
80204d76:      	lui	a0, 0x1
80204d78:      	addi	a0, a0, 0x6a0
80204d7c:      	add	a0, a0, sp
80204d7e:      	li	a5, 0x6
80204d80:      	j	0x80204c1c <.Lpcrel_hi375+0x52>
80204d82:      	ld	a0, 0x258(sp)
80204d86:      	bnez	a0, 0x80204d8c <.Lpcrel_hi409+0x8c>
80204d88:      	j	0x80208aea <.Lpcrel_hi309>
80204d8c:      	lw	s0, 0x0(s1)
80204d8e:      	sw	s0, 0x0(s7)
80204d92:      	mv	a0, tp
80204d94:      	sltiu	a1, a0, 0x8
80204d98:      	neg	a1, a1
80204d9c:      	and	a0, a0, a1
80204d9e:      	li	a1, 0x158
80204da2:      	mul	a1, a0, a1
80204da6:      	lui	a2, 0x2
80204da8:      	addi	a2, a2, 0x6a0
80204dac:      	add	a2, a2, sp
80204dae:      	sd	a0, 0x20(a2)
80204db0:      	ld	a0, 0x220(sp)
80204db4:      	add	a1, a1, a0
80204db6:      	lw	a0, 0x150(a1)
80204dba:      	fence	r, rw
80204dbe:      	beqz	a0, 0x80204dc4 <.Lpcrel_hi409+0xc4>
80204dc0:      	j	0x802082d8 <.Lpcrel_hi227+0xe>
80204dc4:      	addi	a0, sp, 0x7ff
80204dc8:      	addi	a0, a0, 0x399
80204dcc:      	auipc	ra, 0x12
80204dd0:      	jalr	-0x304(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80204dd4:      	lbu	a0, 0x18(s11)
80204dd8:      	bne	a0, s4, 0x80204de6 <.Lpcrel_hi409+0xe6>
80204ddc:      	auipc	ra, 0x12
80204de0:      	jalr	-0x1c2(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80204de4:      	j	0x80204dc4 <.Lpcrel_hi409+0xc4>
80204de6:      	mv	a4, s11
80204de8:      	ld	a0, 0x0(a4)
80204dea:      	ld	a1, 0x8(a4)
80204dec:      	ld	a2, 0x10(a4)
80204dee:      	ld	a3, 0x18(a4)
80204df0:      	addi	a4, sp, 0x500
80204df4:      	sd	a0, 0x80(a4)
80204df6:      	sd	a1, 0x88(a4)
80204df8:      	sd	a2, 0x90(a4)
80204dfa:      	sd	a3, 0x98(a4)
80204dfc:      	ld	s1, 0x140(s8)
80204e00:      	fence	r, rw
80204e04:      	bnez	s1, 0x80204e0e <.Lpcrel_hi313+0x8>

0000000080204e06 <.Lpcrel_hi313>:
80204e06:      	auipc	s1, 0x114
80204e0a:      	addi	s1, s1, 0x1fa
80204e0e:      	rdtime	a0
80204e12:      	li	a1, 0x64
80204e16:      	mul	a1, a0, a1
80204e1a:      	mv	a0, s1
80204e1c:      	auipc	ra, 0x12
80204e20:      	jalr	-0x2ae(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80204e24:      	mv	a0, tp
80204e26:      	li	a1, 0x7
80204e28:      	bltu	a0, a1, 0x80204e2e <.Lpcrel_hi313+0x28>
80204e2c:      	li	a0, 0x7
80204e2e:      	ld	a1, 0x218(sp)
80204e32:      	add	a1, a1, s1
80204e34:      	ld	a2, 0x0(a1)
80204e36:      	and	a2, a2, s3
80204e3a:      	bgeu	a0, a2, 0x80204e42 <.Lpcrel_hi313+0x3c>
80204e3e:      	sh	a0, 0x3c(a1)
80204e42:      	sb	zero, 0x40(s7)
80204e46:      	lui	a0, 0x1
80204e48:      	addi	a0, a0, 0x6a0
80204e4c:      	add	a2, sp, a0
80204e50:      	mv	a0, s1
80204e52:      	mv	a1, s0
80204e54:      	auipc	ra, 0x18
80204e58:      	jalr	-0x6a(ra) <_RNvMs_NtCsOumGHrL1FS_11vifast_core11state_writeINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE14transition_tcbCs5RlLUJYNp1_19vifast_plat_riscv64>
80204e5c:      	zext.b	s0, a0
80204e60:      	addi	a0, s0, -0xff
80204e64:      	seqz	s1, a0
80204e68:      	addi	a0, sp, 0x580
80204e6c:      	auipc	ra, 0xffffc
80204e70:      	jalr	0x28(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80204e74:      	addi	a0, sp, 0x7ff
80204e78:      	addi	a0, a0, 0x399
80204e7c:      	auipc	ra, 0x2f
80204e80:      	jalr	0x5cc(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineNtNtCsOumGHrL1FS_11vifast_core2vm9ObjCountsNCNvMNtB4_9obj_layerNtB1P_11ObjectLayer6counts0EB4_>

0000000080204e84 <.Lpcrel_hi314>:
80204e84:      	auipc	a0, 0x41
80204e88:      	lui	a1, 0x2
80204e8a:      	addi	a1, a1, 0x6a0
80204e8e:      	add	a1, a1, sp
80204e90:      	sb	s1, 0x20(a1)

0000000080204e94 <.Lpcrel_hi315>:
80204e94:      	auipc	a1, 0xf
80204e98:      	addi	a0, a0, 0x4fc

0000000080204e9c <.Lpcrel_hi316>:
80204e9c:      	auipc	a2, 0xf
80204ea0:      	sd	a0, 0x580(sp)
80204ea4:      	addi	a0, a1, -0xbc
80204ea8:      	addi	a1, a2, -0x75c

0000000080204eac <.Lpcrel_hi317>:
80204eac:      	auipc	a2, 0xf
80204eb0:      	lui	a3, 0x2
80204eb2:      	addi	a3, a3, 0x6c0
80204eb6:      	add	a3, a3, sp
80204eb8:      	mv	a4, s7
80204eba:      	sd	a3, 0x40(a4)
80204ebc:      	sd	a0, 0x48(a4)
80204ebe:      	addi	a0, sp, 0x408
80204ec2:      	sd	a0, 0x50(a4)
80204ec4:      	sd	a1, 0x58(a4)
80204ec6:      	addi	a0, a2, -0x312
80204eca:      	lui	a2, 0x1
80204ecc:      	addi	a2, a2, 0x660
80204ed0:      	add	a2, a2, sp
80204ed2:      	sd	a2, 0x60(a4)
80204ed4:      	sd	a0, 0x68(a4)
80204ed6:      	addi	a0, sp, 0x258
80204ed8:      	sd	a0, 0x70(a4)
80204eda:      	sd	a1, 0x78(a4)

0000000080204edc <.Lpcrel_hi318>:
80204edc:      	auipc	a0, 0x3d
80204ee0:      	addi	a2, sp, 0x7ff
80204ee4:      	addi	a2, a2, 0x399
80204ee8:      	sd	a2, 0x80(a4)
80204eea:      	sd	a1, 0x88(a4)
80204eec:      	addi	a2, sp, 0x7ff
80204ef0:      	addi	a2, a2, 0x3a1
80204ef4:      	sd	a2, 0x90(a4)
80204ef6:      	sd	a1, 0x98(a4)
80204ef8:      	addi	a0, a0, 0x19c
80204efc:      	addi	a2, sp, 0x7ff
80204f00:      	addi	a2, a2, 0x3c9
80204f04:      	sd	a2, 0xa0(a4)
80204f06:      	sd	a1, 0xa8(a4)
80204f08:      	sd	a0, 0xb0(a4)
80204f0a:      	sd	a1, 0xb8(a4)

0000000080204f0c <.Lpcrel_hi319>:
80204f0c:      	auipc	a0, 0xed

0000000080204f10 <.Lpcrel_hi320>:
80204f10:      	auipc	a2, 0x3f
80204f14:      	addi	a1, a0, 0x234
80204f18:      	addi	a2, a2, -0x28a
80204f1c:      	addi	a0, sp, 0x580
80204f20:      	lui	a3, 0x1
80204f22:      	addi	a3, a3, 0x6a0
80204f26:      	add	a3, a3, sp
80204f28:      	auipc	ra, 0xe
80204f2c:      	jalr	-0x28c(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
80204f30:      	beq	s0, s2, 0x80204f38 <.Lpcrel_hi320+0x28>
80204f34:      	j	0x80208afc <.Lpcrel_hi321>
80204f38:      	li	a0, 0x1
80204f3a:      	sd	a0, 0x210(sp)
80204f3e:      	li	a0, 0x8b
80204f42:      	sd	a0, 0x1d8(sp)
80204f44:      	li	a0, 0x1
80204f46:      	sd	a0, 0x1e0(sp)
80204f48:      	j	0x80204d24 <.Lpcrel_hi409+0x24>
80204f4a:      	sd	s3, 0x108(sp)
80204f4c:      	sd	s1, 0xe0(sp)
80204f4e:      	lbu	s3, 0x49(s7)
80204f52:      	li	a2, 0x30e
80204f56:      	addi	a0, sp, 0x7ff
80204f5a:      	addi	a0, a0, 0x3a3
80204f5e:      	lui	a1, 0x1
80204f60:      	addi	a1, a1, 0x6aa
80204f64:      	add	a1, a1, sp
80204f66:      	auipc	ra, 0x3c
80204f6a:      	jalr	-0x110(ra) <memcpy>
80204f6e:      	li	a1, 0x0
80204f70:      	li	a0, 0x0
80204f72:      	sd	s0, 0x0(s11)
80204f76:      	sb	s2, 0x8(s11)
80204f7a:      	sb	s3, 0x9(s11)
80204f7e:      	lui	s3, 0x10
80204f80:      	addi	s3, s3, -0x1
80204f82:      	li	a5, 0x300
80204f86:      	ld	s1, 0x138(sp)
80204f88:      	addi	a2, sp, 0x7ff
80204f8c:      	addi	a2, a2, 0x369
80204f90:      	add	a2, a2, a1
80204f92:      	beq	a1, a5, 0x80204fbe <.Lpcrel_hi320+0xae>
80204f96:      	ld	a4, 0x30(a2)
80204f98:      	addi	a3, a2, 0x30
80204f9c:      	addi	a1, a1, 0x30
80204fa0:      	mv	a2, a3
80204fa2:      	beqz	a4, 0x80204f92 <.Lpcrel_hi320+0x82>
80204fa4:      	ld	a2, 0x20(a3)
80204fa6:      	ld	a3, 0x18(a3)
80204fa8:      	ld	a4, 0xf0(sp)
80204faa:      	and	a2, a2, a4
80204fac:      	add	a2, a2, a3
80204fae:      	srli	a3, a2, 0xc
80204fb2:      	and	a2, a2, a4
80204fb4:      	snez	a2, a2
80204fb8:      	add	a0, a0, a3
80204fba:      	add	a0, a0, a2
80204fbc:      	j	0x80204f88 <.Lpcrel_hi320+0x78>
80204fbe:      	lui	a1, 0x2
80204fc0:      	addi	a1, a1, 0x6a0
80204fc4:      	add	a1, a1, sp
80204fc6:      	ld	a1, 0x50(a1)
80204fc8:      	lui	a2, 0x1
80204fca:      	sub	a1, a2, a1
80204fce:      	ld	a3, 0x200(sp)
80204fd2:      	ld	s0, 0x290(a3)
80204fd6:      	sltu	a2, a2, a1
80204fda:      	addi	a2, a2, -0x1
80204fdc:      	and	a1, a1, a2
80204fde:      	addi	a0, a0, 0x2
80204fe0:      	add	a1, a1, s0
80204fe2:      	bgeu	a1, a0, 0x80205024 <.Lpcrel_hi320+0x114>
80204fe6:      	li	a0, 0x401
80204fea:      	sh	a0, 0x640(s11)
80204fee:      	sb	s4, 0x6e4(s11)
80204ff2:      	li	a0, 0x1
80204ff4:      	li	s2, 0x4
80204ff6:      	ld	a2, 0x1b0(sp)
80204ff8:      	ld	a1, 0x188(sp)
80204ffa:      	zext.b	a3, s2
80204ffe:      	addi	a3, a3, -0x4
80205000:      	seqz	a3, a3
80205004:      	and	a0, a0, a3
80205006:      	bnez	a0, 0x8020500c <.Lpcrel_hi320+0xfc>
80205008:      	li	a4, 0x3
8020500a:      	j	0x8020500e <.Lpcrel_hi320+0xfe>
8020500c:      	li	a4, 0x9
8020500e:      	li	s2, 0xff
80205012:      	addi	a0, sp, 0x580
80205016:      	ld	a3, 0x140(sp)
80205018:      	auipc	ra, 0xa
8020501c:      	jalr	-0x690(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec13reply_outside>
80205020:      	j	0x80205d6a <.Lpcrel_hi403+0xde>
80205024:      	lui	a0, 0x1
80205026:      	addi	a0, a0, 0x6a0
8020502a:      	add	a0, a0, sp
8020502c:      	li	a2, 0x124
80205030:      	li	a1, 0x0
80205032:      	auipc	ra, 0x3c
80205036:      	jalr	0x36a(ra) <memset>
8020503a:      	lw	a0, 0xbc(s8)
8020503e:      	li	a1, 0x128
80205042:      	mul	a0, a0, a1

0000000080205046 <.Lpcrel_hi376>:
80205046:      	auipc	a1, 0x10f
8020504a:      	addi	a1, a1, -0x40e
8020504e:      	sd	a1, 0xc0(sp)
80205050:      	add	a0, a0, a1
80205052:      	lui	a1, 0x1
80205054:      	addi	a1, a1, 0x6a0
80205058:      	add	a1, a1, sp
8020505a:      	auipc	ra, 0x35
8020505e:      	jalr	-0x70c(ra) <_RNvMNtCs5RlLUJYNp1_19vifast_plat_riscv6411user_rangesNtB2_10UserRanges13snapshot_into>
80205062:      	addi	a0, sp, 0x7ff
80205066:      	addi	a0, a0, 0x399
8020506a:      	lui	a1, 0x1
8020506c:      	addi	a1, a1, 0x6a0
80205070:      	add	a1, a1, sp
80205072:      	li	a2, 0x128
80205076:      	auipc	ra, 0x3c
8020507a:      	jalr	-0x220(ra) <memcpy>

000000008020507e <.Lpcrel_hi377>:
8020507e:      	auipc	a0, 0xf3
80205082:      	addi	a0, a0, 0x3ca
80205086:      	sd	a0, 0xd0(sp)
80205088:      	addi	a0, a0, 0x7ff
8020508c:      	sd	a0, 0xc8(sp)
8020508e:      	sw	s1, 0x109(a0)
80205092:      	sd	s0, 0xd8(sp)
80205094:      	beqz	s0, 0x80205154 <.Lpcrel_hi377+0xd6>
80205096:      	ld	a0, 0xd8(sp)
80205098:      	addi	a0, a0, -0x1
8020509a:      	li	s10, 0x60
8020509e:      	bltu	a0, s10, 0x802050a6 <.Lpcrel_hi377+0x28>
802050a2:      	li	a0, 0x60
802050a6:      	slli	a0, a0, 0x3
802050a8:      	ld	a1, 0x1e8(sp)
802050aa:      	add	a0, a0, a1
802050ac:      	lui	s8, 0x1
802050ae:      	addi	s8, s8, 0x110
802050b2:      	addi	a0, a0, 0x7ff
802050b6:      	add	s8, s8, a1
802050b8:      	addi	s2, a0, 0x619
802050bc:      	ld	s6, 0xd0(sp)
802050be:      	addi	s6, s6, 0xc
802050c0:      	ld	a0, 0x108(sp)
802050c2:      	addi	s3, a0, 0x611
802050c6:      	bnez	s10, 0x802050ce <.Lpcrel_hi377+0x50>
802050ca:      	j	0x80208a80 <.Lpcrel_hi378>
802050ce:      	ld	s0, 0x0(s3)
802050d2:      	lui	a0, 0x1
802050d4:      	addi	a0, a0, 0x6a0
802050d8:      	add	a0, a0, sp
802050da:      	mv	a1, s1
802050dc:      	mv	a2, s0
802050de:      	auipc	ra, 0x2c
802050e2:      	jalr	0x268(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineINtNtCs7iMXh4TC98U_4core6result6ResultNtNtCsOumGHrL1FS_11vifast_core2vm8WalkInfoNtB1H_8ObjErrorENCNvMNtB4_9obj_layerNtB2G_11ObjectLayer4walk0EB4_>
802050e6:      	lbu	a1, 0x52(s7)
802050ea:      	ld	a0, 0x190(sp)
802050ec:      	li	a2, 0x1
802050ee:      	bne	a1, a2, 0x80205120 <.Lpcrel_hi377+0xa2>
802050f2:      	lbu	a0, 0x51(s7)
802050f6:      	andi	a1, a0, 0x1
802050fa:      	ld	a0, 0x190(sp)
802050fc:      	beqz	a1, 0x80205120 <.Lpcrel_hi377+0xa2>
802050fe:      	lbu	a0, 0x48(s7)
80205102:      	slli	a1, a0, 0x3e
80205106:      	andi	a2, a0, 0x10
8020510a:      	andi	a3, a0, 0x8
8020510e:      	slli	a0, a0, 0x6
80205110:      	srli	a1, a1, 0x3f
80205112:      	slli	a2, a2, 0x14
80205114:      	slli	a3, a3, 0xd
80205116:      	andi	a0, a0, 0x100
8020511a:      	or	a2, a2, a3
8020511c:      	or	a0, a0, a1
8020511e:      	or	a0, a0, a2
80205120:      	lw	a1, 0x0(s8)
80205124:      	sd	s0, -0xc(s6)
80205128:      	sw	a1, -0x4(s6)
8020512c:      	sw	a0, 0x0(s6)
80205130:      	sb	zero, 0x4(s6)
80205134:      	mv	a0, s1
80205136:      	mv	a1, s0
80205138:      	auipc	ra, 0x2d
8020513c:      	jalr	-0x4d2(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineINtNtCs7iMXh4TC98U_4core6result6ResultuNtNtCsOumGHrL1FS_11vifast_core2vm8ObjErrorENCNvMNtB4_9obj_layerNtB2s_11ObjectLayer5unmap0EB4_>
80205140:      	auipc	ra, 0x11
80205144:      	jalr	0x790(ra) <_RINvMNtCs5RlLUJYNp1_19vifast_plat_riscv649obj_layerNtB3_11ObjectLayer13drain_flushesNvNtB5_3obj9run_flushEB5_>
80205148:      	addi	s3, s3, 0x8
8020514a:      	addi	s8, s8, 0x4
8020514c:      	addi	s6, s6, 0x18
8020514e:      	addi	s10, s10, -0x1
80205150:      	bne	s3, s2, 0x802050c6 <.Lpcrel_hi377+0x48>
80205154:      	ld	s0, 0xc8(sp)
80205156:      	ld	a0, 0xd8(sp)
80205158:      	sd	a0, 0x101(s0)

000000008020515c <.Lpcrel_hi379>:
8020515c:      	auipc	a0, 0xf6

0000000080205160 <.Lpcrel_hi380>:
80205160:      	auipc	a1, 0x10e
80205164:      	addi	a0, a0, -0x65c
80205168:      	addi	a5, a1, 0x5f0
8020516c:      	li	a3, 0x1
8020516e:      	li	a4, 0x1
80205170:      	ld	a1, 0x1f0(sp)
80205172:      	ld	a2, 0xe8(sp)
80205174:      	auipc	ra, 0x35
80205178:      	jalr	-0x7ce(ra) <_RNvNtNtCs5RlLUJYNp1_19vifast_plat_riscv644user4load30load_init_slot_with_stack_into>
8020517c:      	mv	s1, a0
8020517e:      	zext.b	a0, a0
80205182:      	mv	s2, a1
80205184:      	li	a1, 0xff
80205188:      	beq	a0, a1, 0x8020528e <.Lpcrel_hi380+0x12e>
8020518c:      	ld	a0, 0x101(s0)
80205190:      	ld	s8, 0x1f8(sp)
80205192:      	ld	s10, 0x1e8(sp)
80205194:      	beqz	a0, 0x802053aa <.Lpcrel_hi386+0x50>
80205198:      	sd	s1, 0x1f0(sp)
8020519a:      	addi	a0, a0, -0x1
8020519c:      	li	s1, 0x60
802051a0:      	bltu	a0, s1, 0x802051a8 <.Lpcrel_hi380+0x48>
802051a4:      	li	a0, 0x60
802051a8:      	slli	a1, a0, 0x3
802051ac:      	slli	a0, a0, 0x4
802051ae:      	lw	s3, 0x109(s0)
802051b2:      	add	a0, a0, a1
802051b4:      	ld	s0, 0xd0(sp)
802051b6:      	add	a0, a0, s0
802051b8:      	addi	s6, a0, 0x24
802051bc:      	addi	s0, s0, 0xc
802051be:      	li	s8, 0x1
802051c0:      	bnez	s1, 0x802051c6 <.Lpcrel_hi380+0x66>
802051c2:      	j	0x80208aba <.Lpcrel_hi381>
802051c6:      	ld	a0, -0xc(s0)
802051ca:      	lw	a1, -0x4(s0)
802051ce:      	lw	a2, 0x0(s0)
802051d0:      	lbu	a3, 0x4(s0)
802051d4:      	sw	s3, 0x410(sp)
802051d8:      	mv	a4, s7
802051da:      	sd	a0, 0x0(a4)
802051dc:      	lui	a0, 0x2
802051de:      	addi	a0, a0, 0x6a0
802051e2:      	add	a0, a0, sp
802051e4:      	sw	a1, 0x8(a0)
802051e6:      	sw	a2, 0x618(s11)
802051ea:      	sb	a3, 0x61c(s11)
802051ee:      	addi	a0, sp, 0x410
802051f2:      	sd	a0, 0x40(a4)
802051f4:      	lui	a0, 0x1
802051f6:      	addi	a0, a0, 0x660
802051fa:      	add	a0, a0, sp
802051fc:      	sd	a0, 0x48(a4)
802051fe:      	lui	a0, 0x2
80205200:      	addi	a0, a0, 0x6a8
80205204:      	add	a0, a0, sp
80205206:      	sd	a0, 0x50(a4)
80205208:      	lui	a0, 0x1
8020520a:      	addi	a0, a0, 0x1b0
8020520e:      	add	a0, a0, sp
80205210:      	sd	a0, 0x58(a4)
80205212:      	lui	a0, 0x1
80205214:      	addi	a0, a0, 0x6a0
80205218:      	add	a0, a0, sp
8020521a:      	auipc	ra, 0x2c
8020521e:      	jalr	0x646(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineINtNtCs7iMXh4TC98U_4core6result6ResultuNtNtCsOumGHrL1FS_11vifast_core2vm8ObjErrorENCNvMNtB4_9obj_layerNtB2s_11ObjectLayer3map0EB4_>
80205222:      	zext.b	a0, a0
80205226:      	addi	a0, a0, -0xff
8020522a:      	seqz	a0, a0
8020522e:      	and	s8, a0, s8
80205232:      	auipc	ra, 0x11
80205236:      	jalr	0x69e(ra) <_RINvMNtCs5RlLUJYNp1_19vifast_plat_riscv649obj_layerNtB3_11ObjectLayer13drain_flushesNvNtB5_3obj9run_flushEB5_>
8020523a:      	addi	s0, s0, 0x18
8020523c:      	addi	s1, s1, -0x1
8020523e:      	bne	s0, s6, 0x802051c0 <.Lpcrel_hi380+0x60>
80205242:      	ld	a0, 0x1f8(sp)
80205244:      	lw	a0, 0xbc(a0)
80205248:      	li	a1, 0x128
8020524c:      	mul	a1, a0, a1
80205250:      	ld	a0, 0xc0(sp)
80205252:      	add	a1, a1, a0
80205254:      	addi	a0, sp, 0x7ff
80205258:      	addi	a0, a0, 0x399
8020525c:      	auipc	ra, 0x34
80205260:      	jalr	0x6f2(ra) <_RNvMNtCs5RlLUJYNp1_19vifast_plat_riscv6411user_rangesNtB2_10UserRanges13snapshot_into>
80205264:      	ld	s1, 0x1f0(sp)
80205266:      	bnez	s8, 0x8020526e <.Lpcrel_hi380+0x10e>
8020526a:      	li	s1, 0x1
8020526c:      	li	s2, 0xc
8020526e:      	ld	s8, 0x1f8(sp)
80205270:      	j	0x802053ca <.Lpcrel_hi386+0x70>
80205272:      	addi	a0, sp, 0x580
80205276:      	li	a4, 0x8
80205278:      	ld	a1, 0x188(sp)
8020527a:      	ld	a2, 0x1b0(sp)
8020527c:      	mv	a3, s3
8020527e:      	auipc	ra, 0x9
80205282:      	jalr	0x70a(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec13reply_outside>
80205286:      	lui	s3, 0x10
80205288:      	addi	s3, s3, -0x1
8020528a:      	j	0x80205d66 <.Lpcrel_hi403+0xda>
8020528e:      	mv	a0, tp
80205290:      	sltiu	a1, a0, 0x8
80205294:      	neg	a1, a1
80205298:      	and	a0, a0, a1
8020529a:      	li	a1, 0x158
8020529e:      	mul	a1, a0, a1
802052a2:      	sd	a0, 0x0(s7)
802052a6:      	ld	a0, 0x220(sp)
802052aa:      	add	a1, a1, a0
802052ac:      	lw	a0, 0x150(a1)
802052b0:      	fence	r, rw
802052b4:      	ld	s3, 0x1f8(sp)
802052b6:      	lui	s2, 0x10
802052b8:      	beqz	a0, 0x802052c6 <.Lpcrel_hi380+0x166>
802052ba:      	j	0x80208390 <.Lpcrel_hi404+0xe>
802052be:      	auipc	ra, 0x12
802052c2:      	jalr	-0x6a4(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
802052c6:      	lui	a0, 0x1
802052c8:      	addi	a0, a0, 0x6a0
802052cc:      	add	a0, a0, sp
802052ce:      	auipc	ra, 0x11
802052d2:      	jalr	0x7fa(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
802052d6:      	lbu	a0, 0x58(s7)
802052da:      	beq	a0, s4, 0x802052be <.Lpcrel_hi380+0x15e>
802052de:      	ld	s0, 0x140(s3)
802052e2:      	fence	r, rw
802052e6:      	bnez	s0, 0x802052f0 <.Lpcrel_hi385+0x8>

00000000802052e8 <.Lpcrel_hi385>:
802052e8:      	auipc	s0, 0x114
802052ec:      	addi	s0, s0, -0x2e8
802052f0:      	rdtime	a0
802052f4:      	li	a1, 0x64
802052f8:      	mul	a1, a0, a1
802052fc:      	mv	a0, s0
802052fe:      	auipc	ra, 0x12
80205302:      	jalr	-0x790(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80205306:      	mv	a0, tp
80205308:      	li	a1, 0x7
8020530a:      	bltu	a0, a1, 0x80205310 <.Lpcrel_hi385+0x28>
8020530e:      	li	a0, 0x7
80205310:      	ld	a1, 0x218(sp)
80205314:      	add	a1, a1, s0
80205316:      	ld	a2, 0x0(a1)
80205318:      	addi	a3, s2, -0x1
8020531c:      	and	a2, a2, a3
8020531e:      	bgeu	a0, a2, 0x80205326 <.Lpcrel_hi385+0x3e>
80205322:      	sh	a0, 0x3c(a1)
80205326:      	mv	a0, s0
80205328:      	ld	s1, 0x118(sp)
8020532a:      	mv	a1, s1
8020532c:      	ld	a2, 0x110(sp)
8020532e:      	li	a3, 0x0
80205330:      	auipc	ra, 0x2a
80205334:      	jalr	-0x5a4(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE11tcb_set_tlsCs5RlLUJYNp1_19vifast_plat_riscv64>
80205338:      	lui	a0, 0x1
8020533a:      	addi	a0, a0, 0x6a0
8020533e:      	add	a0, a0, sp
80205340:      	auipc	ra, 0x12
80205344:      	jalr	-0x19e(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEEB1E_>
80205348:      	ld	s0, 0x108(sp)
8020534a:      	addi	a1, s0, 0x611
8020534e:      	ld	a0, 0x138(sp)
80205350:      	auipc	ra, 0x31
80205354:      	jalr	-0x58a(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv6410init_pages12release_with>
80205358:      	mv	s2, a0

000000008020535a <.Lpcrel_hi386>:
8020535a:      	auipc	a1, 0x10e
8020535e:      	addi	a0, s0, 0x5c1
80205362:      	addi	a1, a1, 0x3f6
80205366:      	sd	a0, 0x188(sp)
80205368:      	auipc	ra, 0x31
8020536c:      	jalr	-0x4ee(ra) <_RNvMs0_NtCs5RlLUJYNp1_19vifast_plat_riscv6410init_pagesNtB5_10LoadedInit9copy_from>
80205370:      	lui	a0, 0x1
80205372:      	addi	a0, a0, 0x230
80205376:      	add	a0, a0, sp
80205378:      	auipc	ra, 0x2f
8020537c:      	jalr	0xd0(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineNtNtCsOumGHrL1FS_11vifast_core2vm9ObjCountsNCNvMNtB4_9obj_layerNtB1P_11ObjectLayer6counts0EB4_>
80205380:      	lui	a0, 0x1
80205382:      	addi	a0, a0, 0x6a0
80205386:      	add	a0, a0, sp
80205388:      	auipc	ra, 0x2b
8020538c:      	jalr	-0x74(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineINtNtCs7iMXh4TC98U_4core6result6ResultNtNtCsOumGHrL1FS_11vifast_core2vm8ObjStatsNtB1H_8ObjErrorENCNvMNtB4_9obj_layerNtB2G_11ObjectLayer12check_objmem0EB4_>
80205390:      	addi	a0, s3, 0xb4
80205394:      	lbu	s3, 0x40(s7)
80205398:      	li	a1, 0x1
8020539a:      	amoadd.w	a0, a1, (a0)
8020539e:      	srli	a1, s1, 0x20
802053a2:      	beqz	a1, 0x802053ec <.Lpcrel_hi386+0x92>
802053a4:      	li	a1, 0x201
802053a8:      	j	0x802053f0 <.Lpcrel_hi386+0x96>
802053aa:      	lw	a0, 0xbc(s8)
802053ae:      	li	a1, 0x128
802053b2:      	mul	a1, a0, a1
802053b6:      	ld	a0, 0xc0(sp)
802053b8:      	add	a1, a1, a0
802053ba:      	addi	a0, sp, 0x7ff
802053be:      	addi	a0, a0, 0x399
802053c2:      	auipc	ra, 0x34
802053c6:      	jalr	0x58c(ra) <_RNvMNtCs5RlLUJYNp1_19vifast_plat_riscv6411user_rangesNtB2_10UserRanges13snapshot_into>
802053ca:      	lui	s3, 0x10
802053cc:      	addi	s3, s3, -0x1
802053ce:      	lui	s6, 0x2
802053d0:      	ld	a2, 0x1b0(sp)
802053d2:      	ld	a1, 0x188(sp)
802053d4:      	zext.b	a0, s1
802053d8:      	sb	s1, 0x640(s11)
802053dc:      	sb	s2, 0x641(s11)
802053e0:      	addi	a0, a0, -0x1
802053e2:      	sb	s4, 0x6e4(s11)
802053e6:      	seqz	a0, a0
802053ea:      	j	0x80204ffa <.Lpcrel_hi320+0xea>
802053ec:      	slli	a1, s1, 0x20
802053f0:      	ld	a2, 0x200(sp)
802053f4:      	ld	s8, 0x290(a2)
802053f8:      	lw	s6, 0x298(a2)
802053fc:      	ld	a2, 0x108(sp)
802053fe:      	ld	s1, 0x5c9(a2)
80205402:      	andi	a2, a1, 0x1
80205406:      	srli	a1, a1, 0x20
80205408:      	addi	a2, a2, -0x1
8020540a:      	and	s0, a2, a1
8020540e:      	addi	s10, a0, 0x1
80205412:      	lui	a0, 0x2
80205414:      	addi	a0, a0, 0x6c0
80205418:      	add	a1, sp, a0
8020541c:      	li	a2, 0x38
80205420:      	lui	a0, 0x1
80205422:      	addi	a0, a0, 0x1f8
80205426:      	add	a0, a0, sp
80205428:      	auipc	ra, 0x3c
8020542c:      	jalr	-0x5d2(ra) <memcpy>
80205430:      	xori	a0, s3, 0x1
80205434:      	ld	a1, 0xe0(sp)
80205436:      	sd	a1, 0x640(s11)
8020543a:      	sd	s1, 0x1b0(sp)
8020543c:      	sd	s1, 0x648(s11)
80205440:      	sd	s2, 0x650(s11)
80205444:      	sd	s8, 0x658(s11)
80205448:      	li	a1, 0x1
8020544a:      	addi	a2, s11, 0x680
8020544e:      	sw	a1, 0x50(a2)
80205450:      	sw	s0, 0x54(a2)
80205452:      	ld	a1, 0x138(sp)
80205454:      	sw	a1, 0x58(a2)
80205456:      	sw	s6, 0x6dc(s11)
8020545a:      	sw	s10, 0x6e0(s11)
8020545e:      	sb	a0, 0x6e4(s11)
80205462:      	lui	a0, 0x1
80205464:      	addi	a0, a0, 0x6a0
80205468:      	add	a0, a0, sp
8020546a:      	li	a2, 0x98
8020546e:      	lui	a1, 0x1
80205470:      	addi	a1, a1, 0x1e8
80205474:      	add	a1, a1, sp
80205476:      	auipc	ra, 0x3c
8020547a:      	jalr	-0x620(ra) <memcpy>
8020547e:      	ld	s8, 0x1f8(sp)
80205480:      	ld	a1, 0x118(s8)
80205484:      	fence	r, rw
80205488:      	li	a0, 0x10
8020548a:      	bgeu	a0, a1, 0x80205492 <.Lpcrel_hi386+0x138>
8020548e:      	j	0x80208378 <.Lpcrel_hi387>
80205492:      	li	a0, 0xf
80205494:      	sd	a1, 0x138(sp)
80205496:      	beq	a1, a0, 0x80205610 <.Lpcrel_hi327+0x5c>
8020549a:      	lui	s10, 0x10
8020549c:      	addi	s3, s10, -0x1
802054a0:      	lui	s6, 0x2
802054a2:      	li	a0, 0xc
802054a4:      	bne	a1, a0, 0x80205996 <.Lpcrel_hi345+0xd8>
802054a8:      	addi	a0, s8, 0x318

00000000802054ac <.Lpcrel_hi388>:
802054ac:      	auipc	a1, 0xd2
802054b0:      	addi	a1, a1, -0x56f
802054b4:      	li	a2, 0xc
802054b6:      	auipc	ra, 0x3c
802054ba:      	jalr	-0x680(ra) <memcmp>
802054be:      	sext.w	a0, a0
802054c0:      	beqz	a0, 0x80205634 <.Lpcrel_hi389+0x20>
802054c4:      	j	0x80205996 <.Lpcrel_hi345+0xd8>
802054c6:      	ld	a0, 0x208(sp)
802054ca:      	lw	s3, 0x30(a0)
802054ce:      	addi	a2, a0, -0x100
802054d2:      	lw	a1, 0x2c(a2)
802054d4:      	sd	a1, 0x138(sp)
802054d6:      	ld	a1, 0x30(a2)
802054d8:      	sd	a1, 0x118(sp)
802054da:      	lw	a1, 0x38(a2)
802054dc:      	sd	a1, 0x110(sp)
802054de:      	ld	a1, 0x60(a2)
802054e0:      	sd	a1, 0x188(sp)
802054e2:      	lw	a0, 0x68(a2)
802054e4:      	sd	a0, 0x140(sp)
802054e6:      	auipc	ra, 0xffffc
802054ea:      	jalr	0x682(ra) <_RNvMs1_NtCs5aGneNl0xFg_11vifast_sync3mcsINtB5_7McsLockNtNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool4PoolE4lockBU_>

00000000802054ee <.Lpcrel_hi322>:
802054ee:      	auipc	a1, 0xee
802054f2:      	addi	a3, a1, 0x26a
802054f6:      	lui	s6, 0x2
802054f8:      	add	s2, a3, s6
802054fc:      	lbu	a1, -0x5dc(s2)
80205500:      	sd	a0, 0x1b0(sp)
80205502:      	beqz	a1, 0x80205508 <.Lpcrel_hi322+0x1a>
80205504:      	j	0x80206462 <.Lpcrel_hi341+0x26>
80205508:      	sd	a3, 0x120(sp)
8020550a:      	mv	a0, tp
8020550c:      	sltiu	a1, a0, 0x8
80205510:      	neg	a1, a1
80205514:      	and	a0, a0, a1
80205516:      	li	a1, 0x158
8020551a:      	mul	a1, a0, a1
8020551e:      	sd	a0, 0x640(s11)
80205522:      	ld	a0, 0x220(sp)
80205526:      	add	a1, a1, a0
80205528:      	lw	a0, 0x150(a1)
8020552c:      	fence	r, rw
80205530:      	beqz	a0, 0x8020553e <.Lpcrel_hi322+0x50>
80205532:      	j	0x802084f2 <.Lpcrel_hi392+0xe>
80205536:      	auipc	ra, 0x11
8020553a:      	jalr	0x6e4(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
8020553e:      	lui	a0, 0x1
80205540:      	addi	a0, a0, 0x6a0
80205544:      	add	a0, a0, sp
80205546:      	auipc	ra, 0x11
8020554a:      	jalr	0x582(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
8020554e:      	lbu	a0, 0x58(s7)
80205552:      	beq	a0, s4, 0x80205536 <.Lpcrel_hi322+0x48>
80205556:      	mv	a4, s7
80205558:      	ld	a0, 0x40(a4)
8020555a:      	ld	a1, 0x48(a4)
8020555c:      	ld	a2, 0x50(a4)
8020555e:      	ld	a3, 0x58(a4)
80205560:      	mv	a4, s11
80205562:      	sd	a0, 0x0(a4)
80205564:      	sd	a1, 0x8(a4)
80205566:      	sd	a2, 0x10(a4)
80205568:      	sd	a3, 0x18(a4)
8020556a:      	ld	s6, 0x140(s8)
8020556e:      	fence	r, rw
80205572:      	bnez	s6, 0x8020557e <.Lpcrel_hi326+0x8>

0000000080205576 <.Lpcrel_hi326>:
80205576:      	auipc	s6, 0x114
8020557a:      	addi	s6, s6, -0x576
8020557e:      	rdtime	a0
80205582:      	li	a1, 0x64
80205586:      	mul	a1, a0, a1
8020558a:      	mv	a0, s6
8020558c:      	auipc	ra, 0x11
80205590:      	jalr	0x5e2(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80205594:      	mv	a0, tp
80205596:      	li	a1, 0x7
80205598:      	bltu	a0, a1, 0x8020559e <.Lpcrel_hi326+0x28>
8020559c:      	li	a0, 0x7
8020559e:      	ld	a1, 0x218(sp)
802055a2:      	add	a1, a1, s6
802055a4:      	ld	a2, 0x0(a1)
802055a6:      	lui	a3, 0x10
802055a8:      	addi	a3, a3, -0x1
802055aa:      	and	a2, a2, a3
802055ac:      	bgeu	a0, a2, 0x802055b4 <.Lpcrel_hi327>
802055b0:      	sh	a0, 0x3c(a1)

00000000802055b4 <.Lpcrel_hi327>:
802055b4:      	auipc	a0, 0x40
802055b8:      	li	s8, 0x4
802055ba:      	addi	s1, a0, 0x76c
802055be:      	li	a4, 0xc
802055c0:      	mv	a0, s6
802055c2:      	li	a1, 0x0
802055c4:      	mv	a2, s3
802055c6:      	li	a3, 0x0
802055c8:      	auipc	ra, 0x2d
802055cc:      	jalr	0x474(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine9lifecycleINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE6retypeCs5RlLUJYNp1_19vifast_plat_riscv64>
802055d0:      	mv	s0, a0
802055d2:      	andi	a0, a0, 0x1
802055d4:      	bnez	a0, 0x80205748 <.Lpcrel_hi393+0x98>
802055d8:      	ld	a2, 0x0(s1)
802055da:      	srai	a3, s0, 0x20
802055de:      	mv	a0, s6
802055e0:      	mv	a1, s3
802055e2:      	auipc	ra, 0x2a
802055e6:      	jalr	-0x384(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE7put_capCs5RlLUJYNp1_19vifast_plat_riscv64>
802055ea:      	zext.b	a0, a0
802055ee:      	li	a1, 0xff
802055f2:      	bne	a0, a1, 0x8020588e <.Lpcrel_hi331+0x8c>
802055f6:      	addi	s8, s8, -0x1
802055f8:      	addi	s1, s1, 0x8
802055fa:      	bnez	s8, 0x802055be <.Lpcrel_hi327+0xa>
802055fe:      	addi	a0, sp, 0x7ff
80205602:      	addi	a0, a0, 0x399
80205606:      	auipc	ra, 0xffffc
8020560a:      	jalr	-0x772(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
8020560e:      	j	0x8020576c <.Lpcrel_hi393+0xbc>
80205610:      	addi	a0, s8, 0x318

0000000080205614 <.Lpcrel_hi389>:
80205614:      	auipc	a1, 0xd2
80205618:      	addi	a1, a1, -0x6cb
8020561c:      	li	a2, 0xf
8020561e:      	auipc	ra, 0x3c
80205622:      	jalr	-0x7e8(ra) <memcmp>
80205626:      	sext.w	a0, a0
80205628:      	lui	s10, 0x10
8020562a:      	addi	s3, s10, -0x1
8020562e:      	lui	s6, 0x2
80205630:      	bnez	a0, 0x80205996 <.Lpcrel_hi345+0xd8>
80205634:      	mv	a0, tp
80205636:      	sltiu	a1, a0, 0x8
8020563a:      	neg	a1, a1
8020563e:      	and	a0, a0, a1
80205640:      	li	a1, 0x158
80205644:      	mul	a1, a0, a1
80205648:      	sd	a0, 0x618(s11)
8020564c:      	ld	a0, 0x220(sp)
80205650:      	add	a1, a1, a0
80205652:      	lw	a0, 0x150(a1)
80205656:      	fence	r, rw
8020565a:      	beqz	a0, 0x80205668 <.Lpcrel_hi389+0x54>
8020565c:      	j	0x802084c0 <.Lpcrel_hi248+0xe>
80205660:      	auipc	ra, 0x11
80205664:      	jalr	0x5ba(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80205668:      	lui	a0, 0x2
8020566a:      	addi	a0, a0, 0x6c0
8020566e:      	add	a0, a0, sp
80205670:      	auipc	ra, 0x11
80205674:      	jalr	0x458(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80205678:      	lui	a0, 0x2
8020567a:      	addi	a0, a0, 0x6a0
8020567e:      	add	a0, a0, sp
80205680:      	lbu	a0, 0x38(a0)
80205684:      	beq	a0, s4, 0x80205660 <.Lpcrel_hi389+0x4c>
80205688:      	lui	a0, 0x2
8020568a:      	addi	a0, a0, 0x6a0
8020568e:      	add	a3, sp, a0
80205692:      	ld	a0, 0x20(a3)
80205694:      	ld	a1, 0x28(a3)
80205696:      	ld	a2, 0x30(a3)
80205698:      	ld	a3, 0x38(a3)
8020569a:      	mv	a4, s7
8020569c:      	sd	a0, 0x0(a4)
8020569e:      	sd	a1, 0x8(a4)
802056a0:      	sd	a2, 0x10(a4)
802056a2:      	sd	a3, 0x18(a4)
802056a4:      	ld	s2, 0x140(s8)
802056a8:      	fence	r, rw
802056ac:      	bnez	s2, 0x802056b8 <.Lpcrel_hi393+0x8>

00000000802056b0 <.Lpcrel_hi393>:
802056b0:      	auipc	s2, 0x114
802056b4:      	addi	s2, s2, -0x6b0
802056b8:      	rdtime	a0
802056bc:      	li	a1, 0x64
802056c0:      	mul	a1, a0, a1
802056c4:      	mv	a0, s2
802056c6:      	auipc	ra, 0x11
802056ca:      	jalr	0x4a8(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
802056ce:      	mv	a0, tp
802056d0:      	li	a1, 0x7
802056d2:      	bltu	a0, a1, 0x802056d8 <.Lpcrel_hi393+0x28>
802056d6:      	li	a0, 0x7
802056d8:      	ld	a1, 0x218(sp)
802056dc:      	add	a1, a1, s2
802056de:      	ld	a2, 0x0(a1)
802056e0:      	and	a2, a2, s3
802056e4:      	bgeu	a0, a2, 0x802056ec <.Lpcrel_hi393+0x3c>
802056e8:      	sh	a0, 0x3c(a1)
802056ec:      	ld	a0, 0x200(sp)
802056f0:      	lw	a3, 0x298(a0)
802056f4:      	lw	s6, 0x28(s8)
802056f8:      	fence	r, rw
802056fc:      	beqz	s6, 0x80205984 <.Lpcrel_hi345+0xc6>
80205700:      	li	a2, 0x23
80205704:      	mv	a0, s2
80205706:      	ld	s0, 0x140(sp)
80205708:      	mv	a1, s0
8020570a:      	auipc	ra, 0x2a
8020570e:      	jalr	-0x4ac(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE7put_capCs5RlLUJYNp1_19vifast_plat_riscv64>
80205712:      	lw	s3, 0x24(s8)
80205716:      	fence	r, rw
8020571a:      	lw	a3, 0x2c(s8)
8020571e:      	fence	r, rw
80205722:      	beqz	a3, 0x80205906 <.Lpcrel_hi345+0x48>
80205726:      	li	a2, 0x24
8020572a:      	mv	a0, s2
8020572c:      	mv	a1, s0
8020572e:      	auipc	ra, 0x2a
80205732:      	jalr	-0x4d0(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE7put_capCs5RlLUJYNp1_19vifast_plat_riscv64>
80205736:      	zext.b	a0, a0
8020573a:      	beqz	s3, 0x80205920 <.Lpcrel_hi345+0x62>
8020573e:      	li	a1, 0xff
80205742:      	bne	a0, a1, 0x8020590a <.Lpcrel_hi345+0x4c>
80205746:      	j	0x80205920 <.Lpcrel_hi345+0x62>
80205748:      	addi	a0, sp, 0x7ff
8020574c:      	addi	a0, a0, 0x399
80205750:      	auipc	ra, 0xffffb
80205754:      	jalr	0x744(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80205758:      	lui	a1, 0x10
8020575a:      	addi	a0, a1, -0x1
8020575e:      	addi	a0, a0, -0xff
80205762:      	and	a0, a0, s0
80205764:      	addi	a1, a1, -0x100
80205768:      	bne	a0, a1, 0x8020589e <.Lpcrel_hi331+0x9c>
8020576c:      	sw	s3, -0x5e0(s2)
80205770:      	li	a0, 0x1
80205772:      	sb	a0, -0x5dc(s2)
80205776:      	lui	a0, 0x1
80205778:      	addi	a0, a0, 0x6a0
8020577c:      	add	a0, a0, sp
8020577e:      	lui	a2, 0x1
80205780:      	li	a1, 0x0
80205782:      	auipc	ra, 0x3c
80205786:      	jalr	-0x3e6(ra) <memset>
8020578a:      	mv	a0, tp
8020578c:      	sltiu	a1, a0, 0x8
80205790:      	neg	a1, a1
80205794:      	and	a0, a0, a1
80205796:      	li	a1, 0x158
8020579a:      	mul	a1, a0, a1
8020579e:      	lui	a2, 0x2
802057a0:      	addi	a2, a2, 0x6a0
802057a4:      	add	a2, a2, sp
802057a6:      	sd	a0, 0x8(a2)
802057a8:      	ld	a0, 0x220(sp)
802057ac:      	add	a1, a1, a0
802057ae:      	lw	a0, 0x150(a1)
802057b2:      	fence	r, rw
802057b6:      	ld	s0, 0x1f8(sp)
802057b8:      	beqz	a0, 0x802057be <.Lpcrel_hi393+0x10e>
802057ba:      	j	0x80208a18 <.Lpcrel_hi292+0x10>
802057be:      	addi	a0, sp, 0x7ff
802057c2:      	addi	a0, a0, 0x399
802057c6:      	auipc	ra, 0x11
802057ca:      	jalr	0x302(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
802057ce:      	lbu	a0, 0x18(s11)
802057d2:      	bne	a0, s4, 0x802057e0 <.Lpcrel_hi393+0x130>
802057d6:      	auipc	ra, 0x11
802057da:      	jalr	0x444(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
802057de:      	j	0x802057be <.Lpcrel_hi393+0x10e>
802057e0:      	mv	a4, s11
802057e2:      	ld	a0, 0x0(a4)
802057e4:      	ld	a1, 0x8(a4)
802057e6:      	ld	a2, 0x10(a4)
802057e8:      	ld	a3, 0x18(a4)
802057ea:      	addi	a4, s11, 0x600
802057ee:      	sd	a0, 0x40(a4)
802057f0:      	sd	a1, 0x48(a4)
802057f2:      	sd	a2, 0x50(a4)
802057f4:      	sd	a3, 0x58(a4)
802057f6:      	ld	s6, 0x140(s0)
802057fa:      	fence	r, rw
802057fe:      	bnez	s6, 0x8020580a <.Lpcrel_hi331+0x8>

0000000080205802 <.Lpcrel_hi331>:
80205802:      	auipc	s6, 0x113
80205806:      	addi	s6, s6, 0x7fe
8020580a:      	rdtime	a0
8020580e:      	li	a1, 0x64
80205812:      	mul	a1, a0, a1
80205816:      	mv	a0, s6
80205818:      	auipc	ra, 0x11
8020581c:      	jalr	0x356(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80205820:      	mv	a0, tp
80205822:      	li	a1, 0x7
80205824:      	bltu	a0, a1, 0x8020582a <.Lpcrel_hi331+0x28>
80205828:      	li	a0, 0x7
8020582a:      	ld	a1, 0x218(sp)
8020582e:      	add	a1, a1, s6
80205830:      	ld	a2, 0x0(a1)
80205832:      	lui	a3, 0x10
80205834:      	addi	a3, a3, -0x1
80205836:      	and	a2, a2, a3
80205838:      	bgeu	a0, a2, 0x80205840 <.Lpcrel_hi331+0x3e>
8020583c:      	sh	a0, 0x3c(a1)
80205840:      	li	s0, 0x0
80205842:      	ld	s2, 0x78(sp)
80205844:      	add	s2, s2, s6
80205846:      	csrr	a0, satp
8020584a:      	sd	a0, 0x618(s11)
8020584e:      	lui	a0, 0x1
80205850:      	addi	a0, a0, 0x6a0
80205854:      	add	s1, sp, a0
80205858:      	lui	a0, 0x1
8020585a:      	addi	a0, a0, 0x1b0
8020585e:      	add	a1, sp, a0
80205862:      	li	a3, 0xa
80205864:      	li	a4, 0xc
80205866:      	mv	a0, s6
80205868:      	ld	a2, 0xe8(sp)
8020586a:      	auipc	ra, 0x1d
8020586e:      	jalr	-0x19c(ra) <_RINvMNtNtCsOumGHrL1FS_11vifast_core2vm6singleINtNtB7_7machine7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE18retype_vm_from_capNtNtCs5RlLUJYNp1_19vifast_plat_riscv647arch_vm16KernelRootArchVmEB2p_>
80205872:      	andi	a1, a0, 0x1
80205876:      	bnez	a1, 0x802061e6 <.Lpcrel_hi431+0x34>
8020587a:      	srli	a0, a0, 0x20
8020587c:      	addi	s0, s0, 0x1
8020587e:      	li	s8, 0x400
80205882:      	sw	a0, 0x0(s1)
80205884:      	addi	s1, s1, 0x4
80205886:      	bne	s0, s8, 0x80205858 <.Lpcrel_hi331+0x56>
8020588a:      	j	0x802061ec <.Lpcrel_hi431+0x3a>
8020588e:      	addi	a0, sp, 0x7ff
80205892:      	addi	a0, a0, 0x399
80205896:      	auipc	ra, 0xffffb
8020589a:      	jalr	0x5fe(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
8020589e:      	li	a0, 0x1
802058a0:      	sd	a0, 0x0(s11)

00000000802058a4 <.Lpcrel_hi342>:
802058a4:      	auipc	a0, 0x3d

00000000802058a8 <.Lpcrel_hi343>:
802058a8:      	auipc	a1, 0xe
802058ac:      	addi	a0, a0, -0x644
802058b0:      	addi	a1, a1, -0x168
802058b4:      	mv	a2, s7
802058b6:      	sd	a0, 0x40(a2)
802058b8:      	sd	a1, 0x48(a2)

00000000802058ba <.Lpcrel_hi344>:
802058ba:      	auipc	a0, 0xed

00000000802058be <.Lpcrel_hi345>:
802058be:      	auipc	a2, 0x3e
802058c2:      	addi	a1, a0, -0x77a
802058c6:      	addi	a2, a2, 0x64d
802058ca:      	addi	a0, sp, 0x7ff
802058ce:      	addi	a0, a0, 0x399
802058d2:      	lui	a3, 0x1
802058d4:      	addi	a3, a3, 0x6a0
802058d8:      	add	a3, a3, sp
802058da:      	auipc	ra, 0xd
802058de:      	jalr	0x3c2(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
802058e2:      	li	a3, 0x9
802058e4:      	ld	a0, 0x138(sp)
802058e6:      	ld	a1, 0x188(sp)
802058e8:      	ld	a2, 0x140(sp)
802058ea:      	li	a4, 0x0
802058ec:      	li	s1, 0x9
802058ee:      	auipc	ra, 0xffffc
802058f2:      	jalr	0x58a(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn9reply_msg>
802058f6:      	ld	s8, 0x1f8(sp)
802058f8:      	lui	s3, 0x10
802058fa:      	addi	s3, s3, -0x1
802058fc:      	lui	s6, 0x2
802058fe:      	li	s2, 0xff
80205902:      	j	0x80206728 <.Lpcrel_hi350+0x1a6>
80205906:      	beqz	s3, 0x80205928 <.Lpcrel_hi345+0x6a>
8020590a:      	li	a2, 0x24
8020590e:      	mv	a0, s2
80205910:      	ld	a1, 0x140(sp)
80205912:      	mv	a3, s3
80205914:      	auipc	ra, 0x2a
80205918:      	jalr	-0x6b6(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE7put_capCs5RlLUJYNp1_19vifast_plat_riscv64>
8020591c:      	zext.b	a0, a0
80205920:      	li	a1, 0xff
80205924:      	beq	a0, a1, 0x80205940 <.Lpcrel_hi345+0x82>
80205928:      	li	a1, 0x24
8020592c:      	li	a3, 0x24
80205930:      	mv	a0, s2
80205932:      	mv	a2, s6
80205934:      	ld	a4, 0x140(sp)
80205936:      	li	a5, 0x0
80205938:      	auipc	ra, 0x2a
8020593c:      	jalr	-0x4f8(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine9lifecycleINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE11copy_rightsCs5RlLUJYNp1_19vifast_plat_riscv64>
80205940:      	li	a0, 0x25
80205944:      	mv	a1, s11
80205946:      	sd	a0, 0x10(a1)
80205948:      	li	a0, 0x26
8020594c:      	sd	a0, 0x18(a1)
8020594e:      	li	a0, 0x27
80205952:      	sd	a0, 0x20(a1)
80205954:      	addi	s0, sp, 0x7ff
80205958:      	addi	s0, s0, 0x3a9
8020595c:      	addi	s3, sp, 0x7ff
80205960:      	addi	s3, s3, 0x3c1
80205964:      	ld	s1, 0x140(sp)
80205966:      	ld	a1, 0x0(s0)
80205968:      	mv	a0, s2
8020596a:      	mv	a2, s6
8020596c:      	mv	a3, a1
8020596e:      	mv	a4, s1
80205970:      	li	a5, 0x0
80205972:      	auipc	ra, 0x2a
80205976:      	jalr	-0x532(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine9lifecycleINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE11copy_rightsCs5RlLUJYNp1_19vifast_plat_riscv64>
8020597a:      	addi	s0, s0, 0x8
8020597c:      	bne	s0, s3, 0x80205966 <.Lpcrel_hi345+0xa8>
80205980:      	addi	s3, s10, -0x1
80205984:      	lui	a0, 0x1
80205986:      	addi	a0, a0, 0x660
8020598a:      	add	a0, a0, sp
8020598c:      	auipc	ra, 0xffffb
80205990:      	jalr	0x508(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80205994:      	lui	s6, 0x2
80205996:      	mv	a0, tp
80205998:      	sltiu	a1, a0, 0x8
8020599c:      	neg	a1, a1
802059a0:      	and	a0, a0, a1
802059a2:      	li	a1, 0x158
802059a6:      	mul	a1, a0, a1
802059aa:      	sd	a0, 0x0(s7)
802059ae:      	ld	a0, 0x220(sp)
802059b2:      	add	a1, a1, a0
802059b4:      	lw	a0, 0x150(a1)
802059b8:      	fence	r, rw
802059bc:      	beqz	a0, 0x802059c2 <.Lpcrel_hi345+0x104>
802059be:      	j	0x802083c2 <.Lpcrel_hi384+0xe>
802059c2:      	lui	s10, 0x400e0
802059c6:      	addi	a0, sp, 0x7ff
802059ca:      	addi	a0, a0, 0x399
802059ce:      	auipc	ra, 0x11
802059d2:      	jalr	0xfa(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
802059d6:      	lbu	a0, 0x18(s11)
802059da:      	bne	a0, s4, 0x802059e8 <.Lpcrel_hi345+0x12a>
802059de:      	auipc	ra, 0x11
802059e2:      	jalr	0x23c(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
802059e6:      	j	0x802059c6 <.Lpcrel_hi345+0x108>
802059e8:      	mv	a4, s11
802059ea:      	ld	a0, 0x0(a4)
802059ec:      	ld	a1, 0x8(a4)
802059ee:      	ld	a2, 0x10(a4)
802059f0:      	ld	a3, 0x18(a4)
802059f2:      	lui	a4, 0x2
802059f4:      	addi	a4, a4, 0x6a0
802059f8:      	add	a4, a4, sp
802059fa:      	sd	a0, 0x20(a4)
802059fc:      	sd	a1, 0x28(a4)
802059fe:      	sd	a2, 0x30(a4)
80205a00:      	lui	a0, 0x2
80205a02:      	addi	a0, a0, 0x6a0
80205a06:      	add	s2, sp, a0
80205a0a:      	sd	a3, 0x38(a4)
80205a0c:      	ld	s0, 0x140(s8)
80205a10:      	fence	r, rw
80205a14:      	bnez	s0, 0x80205a1e <.Lpcrel_hi397+0x8>

0000000080205a16 <.Lpcrel_hi397>:
80205a16:      	auipc	s0, 0x113
80205a1a:      	addi	s0, s0, 0x5ea
80205a1e:      	rdtime	a0
80205a22:      	li	a1, 0x64
80205a26:      	mul	a1, a0, a1
80205a2a:      	mv	a0, s0
80205a2c:      	auipc	ra, 0x11
80205a30:      	jalr	0x142(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80205a34:      	mv	a0, tp
80205a36:      	li	a1, 0x7
80205a38:      	bltu	a0, a1, 0x80205a3e <.Lpcrel_hi397+0x28>
80205a3c:      	li	a0, 0x7
80205a3e:      	ld	a1, 0x218(sp)
80205a42:      	add	a1, a1, s0
80205a44:      	ld	a2, 0x0(a1)
80205a46:      	and	a2, a2, s3
80205a4a:      	bgeu	a0, a2, 0x80205a52 <.Lpcrel_hi397+0x3c>
80205a4e:      	sh	a0, 0x3c(a1)
80205a52:      	li	a2, 0x31
80205a56:      	mv	a0, s0
80205a58:      	ld	s1, 0x120(sp)
80205a5a:      	mv	a1, s1
80205a5c:      	auipc	ra, 0x23
80205a60:      	jalr	-0x314(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE6cap_atCs5RlLUJYNp1_19vifast_plat_riscv64>
80205a64:      	mv	s3, a0
80205a66:      	li	a2, 0x2a
80205a6a:      	mv	a0, s0
80205a6c:      	mv	a1, s1
80205a6e:      	auipc	ra, 0x23
80205a72:      	jalr	-0x326(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE6cap_atCs5RlLUJYNp1_19vifast_plat_riscv64>
80205a76:      	zext.b	a0, a0
80205a7a:      	beqz	a0, 0x80205a80 <.Lpcrel_hi397+0x6a>
80205a7c:      	li	s0, 0x0
80205a7e:      	j	0x80205a98 <.Lpcrel_hi397+0x82>
80205a80:      	li	a2, 0x2c
80205a84:      	mv	a0, s0
80205a86:      	mv	a1, s1
80205a88:      	auipc	ra, 0x23
80205a8c:      	jalr	-0x340(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE6cap_atCs5RlLUJYNp1_19vifast_plat_riscv64>
80205a90:      	zext.b	a0, a0
80205a94:      	seqz	s0, a0
80205a98:      	zext.b	s3, s3
80205a9c:      	lui	a0, 0x2
80205a9e:      	addi	a0, a0, 0x6c0
80205aa2:      	add	a0, a0, sp
80205aa4:      	auipc	ra, 0xffffb
80205aa8:      	jalr	0x3f0(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80205aac:      	beqz	s3, 0x80205afc <.Lpcrel_hi397+0xe6>
80205ab0:      	ld	a0, 0xe8(sp)
80205ab2:      	sw	a0, 0x20(s2)
80205ab6:      	li	a0, 0x1
80205ab8:      	sb	a0, 0x618(s11)
80205abc:      	li	a0, 0xc
80205abe:      	sb	a0, 0x0(s7)
80205ac2:      	lui	a0, 0x2
80205ac4:      	addi	a0, a0, 0x6c0
80205ac8:      	add	a0, a0, sp
80205aca:      	mv	a1, s11
80205acc:      	sd	a0, 0x0(a1)
80205ace:      	lui	a0, 0x1
80205ad0:      	addi	a0, a0, 0x1b0
80205ad4:      	add	a0, a0, sp
80205ad6:      	sd	a0, 0x8(a1)
80205ad8:      	lui	a0, 0x1
80205ada:      	addi	a0, a0, 0x660
80205ade:      	add	a0, a0, sp
80205ae0:      	sd	a0, 0x10(a1)
80205ae2:      	addi	a0, sp, 0x7ff
80205ae6:      	addi	a0, a0, 0x399
80205aea:      	auipc	ra, 0x2c
80205aee:      	jalr	-0x3ea(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineINtNtCs7iMXh4TC98U_4core6result6ResultmNtNtCsOumGHrL1FS_11vifast_core2vm8ObjErrorENCNvMNtB4_9obj_layerNtB2s_11ObjectLayer6retype0EB4_>
80205af2:      	xori	a2, a0, 0x1
80205af6:      	srli	s2, a0, 0x20
80205afa:      	j	0x80205afe <.Lpcrel_hi397+0xe8>
80205afc:      	li	a2, 0x0
80205afe:      	li	s1, 0x60
80205b02:      	sb	zero, 0x0(s8)
80205b06:      	mv	a0, tp
80205b08:      	sltiu	a1, a0, 0x8
80205b0c:      	neg	a1, a1
80205b10:      	and	a0, a0, a1
80205b12:      	li	a1, 0x158
80205b16:      	mul	a1, a0, a1
80205b1a:      	sd	a0, 0x618(s11)
80205b1e:      	ld	a0, 0x220(sp)
80205b22:      	add	a1, a1, a0
80205b24:      	lw	a0, 0x150(a1)
80205b28:      	fence	r, rw
80205b2c:      	beqz	a0, 0x80205b32 <.Lpcrel_hi397+0x11c>
80205b2e:      	j	0x802083f4 <.Lpcrel_hi396+0xe>
80205b32:      	sd	a2, 0x140(sp)
80205b34:      	addi	a0, sp, 0x7ff
80205b38:      	addi	a0, a0, 0x399
80205b3c:      	auipc	ra, 0x11
80205b40:      	jalr	-0x74(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80205b44:      	lbu	a0, 0x18(s11)
80205b48:      	bne	a0, s4, 0x80205b56 <.Lpcrel_hi397+0x140>
80205b4c:      	auipc	ra, 0x11
80205b50:      	jalr	0xce(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80205b54:      	j	0x80205b34 <.Lpcrel_hi397+0x11e>
80205b56:      	sd	s0, 0xd8(sp)
80205b58:      	mv	a4, s11
80205b5a:      	ld	a0, 0x0(a4)
80205b5c:      	ld	a1, 0x8(a4)
80205b5e:      	ld	a2, 0x10(a4)
80205b60:      	ld	a3, 0x18(a4)
80205b62:      	lui	a4, 0x2
80205b64:      	addi	a4, a4, 0x6a0
80205b68:      	add	a4, a4, sp
80205b6a:      	sd	a0, 0x20(a4)
80205b6c:      	sd	a1, 0x28(a4)
80205b6e:      	sd	a2, 0x30(a4)
80205b70:      	sd	a3, 0x38(a4)
80205b72:      	ld	s0, 0x140(s8)
80205b76:      	fence	r, rw
80205b7a:      	bnez	s0, 0x80205b84 <.Lpcrel_hi401+0x8>

0000000080205b7c <.Lpcrel_hi401>:
80205b7c:      	auipc	s0, 0x113
80205b80:      	addi	s0, s0, 0x484
80205b84:      	rdtime	a0
80205b88:      	li	a1, 0x64
80205b8c:      	mul	a1, a0, a1
80205b90:      	mv	a0, s0
80205b92:      	auipc	ra, 0x11
80205b96:      	jalr	-0x24(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80205b9a:      	mv	a0, tp
80205b9c:      	li	a1, 0x7
80205b9e:      	bltu	a0, a1, 0x80205ba4 <.Lpcrel_hi401+0x28>
80205ba2:      	li	a0, 0x7
80205ba4:      	ld	a1, 0x218(sp)
80205ba8:      	add	a1, a1, s0
80205baa:      	ld	a2, 0x0(a1)
80205bac:      	lui	a3, 0x10
80205bae:      	addi	a3, a3, -0x1
80205bb0:      	and	a2, a2, a3
80205bb2:      	bgeu	a0, a2, 0x80205bba <.Lpcrel_hi401+0x3e>
80205bb6:      	sh	a0, 0x3c(a1)
80205bba:      	ld	a0, 0x200(sp)
80205bbe:      	ld	a0, 0x290(a0)
80205bc2:      	beqz	a0, 0x80205c68 <.Lpcrel_hi401+0xec>
80205bc4:      	li	a1, 0x0
80205bc6:      	li	a2, 0x0
80205bc8:      	slli	a3, a1, 0x3
80205bcc:      	ld	a4, 0x1e8(sp)
80205bce:      	add	a3, a3, a4
80205bd0:      	addi	a3, a3, 0x7ff
80205bd4:      	addi	a3, a3, 0x611
80205bd8:      	bne	a1, s1, 0x80205be0 <.Lpcrel_hi401+0x64>
80205bdc:      	j	0x80208ad2 <.Lpcrel_hi381+0x18>
80205be0:      	ld	a4, 0x0(a3)
80205be2:      	beq	a4, s10, 0x80205bf0 <.Lpcrel_hi401+0x74>
80205be6:      	addi	a1, a1, 0x1
80205be8:      	addi	a3, a3, 0x8
80205bea:      	bne	a0, a1, 0x80205bd8 <.Lpcrel_hi401+0x5c>
80205bee:      	j	0x80205c0a <.Lpcrel_hi401+0x8e>
80205bf0:      	slli	a2, a1, 0x2
80205bf4:      	ld	a3, 0x1e8(sp)
80205bf6:      	add	a2, a2, a3
80205bf8:      	lui	a3, 0x1
80205bfa:      	add	a2, a2, a3
80205bfc:      	lw	s8, 0x110(a2)
80205c00:      	addi	a1, a1, 0x1
80205c02:      	li	a2, 0x1
80205c04:      	bne	a1, a0, 0x80205bc8 <.Lpcrel_hi401+0x4c>
80205c08:      	j	0x80205c0e <.Lpcrel_hi401+0x92>
80205c0a:      	andi	a2, a2, 0x1
80205c0c:      	beqz	a2, 0x80205c68 <.Lpcrel_hi401+0xec>
80205c0e:      	sd	s2, 0xc8(sp)
80205c10:      	sd	s3, 0xd0(sp)
80205c12:      	ld	s2, 0x1f8(sp)
80205c14:      	li	a0, 0x1
80205c16:      	sb	a0, 0x0(s2)
80205c1a:      	ld	a0, 0x200(sp)
80205c1e:      	lw	a3, 0x298(a0)
80205c22:      	li	a2, 0x23
80205c26:      	mv	a0, s0
80205c28:      	ld	s3, 0x120(sp)
80205c2a:      	mv	a1, s3
80205c2c:      	auipc	ra, 0x9
80205c30:      	jalr	0x30e(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec9place_cap>
80205c34:      	mv	s1, a0
80205c36:      	zext.b	a0, a0
80205c3a:      	li	s10, 0xff
80205c3e:      	bne	a0, s10, 0x80205c64 <.Lpcrel_hi401+0xe8>
80205c42:      	sb	s4, 0x0(s2)
80205c46:      	sext.w	a3, s8
80205c4a:      	li	a2, 0x32
80205c4e:      	mv	a0, s0
80205c50:      	mv	a1, s3
80205c52:      	auipc	ra, 0x9
80205c56:      	jalr	0x2e8(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec9place_cap>
80205c5a:      	mv	s1, a0
80205c5c:      	zext.b	a0, a0
80205c60:      	beq	a0, s10, 0x80206668 <.Lpcrel_hi350+0xe6>
80205c64:      	mv	s8, s2
80205c66:      	j	0x80205c6c <.Lpcrel_hi401+0xf0>
80205c68:      	li	s1, 0x0
80205c6a:      	ld	s8, 0x1f8(sp)
80205c6c:      	ld	s10, 0x1e8(sp)
80205c6e:      	lui	a0, 0x2
80205c70:      	addi	a0, a0, 0x6c0
80205c74:      	add	a0, a0, sp
80205c76:      	auipc	ra, 0xffffb
80205c7a:      	jalr	0x21e(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80205c7e:      	lui	s3, 0x10
80205c80:      	addi	s3, s3, -0x1
80205c82:      	zext.b	a0, s1
80205c86:      	slli	a1, a0, 0x3
80205c8a:      	slli	a0, a0, 0x4

0000000080205c8c <.Lpcrel_hi403>:
80205c8c:      	auipc	a2, 0xd2
80205c90:      	add	a0, a0, a1
80205c92:      	addi	a1, a2, -0x694
80205c96:      	add	a0, a0, a1
80205c98:      	lbu	a1, 0x10(a0)
80205c9c:      	li	a2, 0x2
80205c9e:      	ld	a3, 0xf0(s8)
80205ca2:      	fence	r, rw
80205ca6:      	ld	a4, 0x120(s8)
80205caa:      	fence	r, rw
80205cae:      	li	a0, 0x41
80205cb2:      	bltu	a4, a0, 0x80205cba <.Lpcrel_hi403+0x2e>
80205cb6:      	j	0x80208382 <.Lpcrel_hi404>
80205cba:      	ld	a0, 0x188(sp)
80205cbc:      	sd	a1, 0x188(sp)
80205cbe:      	li	a1, 0x0
80205cc0:      	sd	a2, 0x140(sp)
80205cc2:      	auipc	ra, 0x9
80205cc6:      	jalr	-0x220(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec21write_argv_block_with>
80205cca:      	neg	a0, a0
80205cce:      	ld	s0, 0x98(sp)
80205cd0:      	and	s0, s0, a0
80205cd2:      	ld	s2, 0x108(sp)
80205cd4:      	addi	a0, s2, 0x499
80205cd8:      	li	a2, 0x120
80205cdc:      	li	a1, 0x0
80205cde:      	auipc	ra, 0x3b
80205ce2:      	jalr	0x6be(ra) <memset>
80205ce6:      	lui	a0, 0x40100
80205cea:      	sd	a0, 0x4a9(s2)
80205cee:      	sd	s0, 0x4e9(s2)
80205cf2:      	ld	s1, 0x1b0(sp)
80205cf4:      	sd	s1, 0x599(s2)
80205cf8:      	sd	zero, 0x0(s11)
80205cfc:      	sd	zero, 0x8(s11)
80205d00:      	addi	a1, s8, 0x318
80205d04:      	addi	a0, sp, 0x7ff
80205d08:      	addi	a0, a0, 0x399
80205d0c:      	ld	s0, 0x138(sp)
80205d0e:      	mv	a2, s0
80205d10:      	auipc	ra, 0x3b
80205d14:      	jalr	0x146(ra) <memcpy>
80205d18:      	mv	a2, s11
80205d1a:      	ld	a0, 0x0(a2)
80205d1c:      	ld	a1, 0x8(a2)
80205d1e:      	sd	a0, 0x580(sp)
80205d22:      	sd	a1, 0x588(sp)
80205d26:      	lb	s2, 0x0(s8)
80205d2a:      	lui	a0, 0x1
80205d2c:      	addi	a0, a0, 0x6a0
80205d30:      	add	a1, sp, a0
80205d34:      	li	a2, 0x98
80205d38:      	addi	a0, sp, 0x5a8
80205d3c:      	auipc	ra, 0x3b
80205d40:      	jalr	0x11a(ra) <memcpy>
80205d44:      	ld	a0, 0x1f0(sp)
80205d46:      	addi	a1, sp, 0x500
80205d4a:      	sd	a0, 0x90(a1)
80205d4c:      	ld	a0, 0xe0(sp)
80205d4e:      	sd	a0, 0x98(a1)
80205d50:      	sd	s1, 0xa0(a1)
80205d52:      	sb	s0, 0x640(sp)
80205d56:      	ld	a0, 0x140(sp)
80205d58:      	sb	a0, 0x641(sp)
80205d5c:      	ld	a0, 0x188(sp)
80205d5e:      	sb	a0, 0x642(sp)
80205d62:      	sb	s2, 0x643(sp)
80205d66:      	li	s2, 0xff
80205d6a:      	lbu	a1, 0x63c(sp)
80205d6e:      	li	a0, 0x1
80205d70:      	bltu	a0, a1, 0x80205d78 <.Lpcrel_hi403+0xec>
80205d74:      	li	a1, 0x1
80205d76:      	j	0x80205d7a <.Lpcrel_hi403+0xee>
80205d78:      	addi	a1, a1, -0x2
80205d7a:      	zext.b	a1, a1
80205d7e:      	blt	a0, a1, 0x80205e08 <.Lpcrel_hi403+0x17c>
80205d82:      	bnez	a1, 0x80205d88 <.Lpcrel_hi403+0xfc>
80205d84:      	j	0x80204d24 <.Lpcrel_hi409+0x24>
80205d88:      	addi	a0, sp, 0x7ff
80205d8c:      	addi	a0, a0, 0x399
80205d90:      	addi	a1, sp, 0x580
80205d94:      	li	a2, 0xc8
80205d98:      	auipc	ra, 0x3b
80205d9c:      	jalr	0xbe(ra) <memcpy>
80205da0:      	ld	a0, 0x258(sp)
80205da4:      	lbu	a1, 0x650(s10)
80205da8:      	addi	a0, a0, 0x1
80205daa:      	sd	a0, 0x258(sp)
80205dae:      	bnez	a1, 0x80205ee0 <.Lpcrel_hi414+0x1c>
80205db2:      	ld	a0, 0x208(sp)
80205db6:      	lw	s2, 0x30(a0)
80205dba:      	mv	a0, tp
80205dbc:      	sltiu	a1, a0, 0x8
80205dc0:      	neg	a1, a1
80205dc4:      	and	a0, a0, a1
80205dc6:      	li	a1, 0x158
80205dca:      	mul	a1, a0, a1
80205dce:      	sd	a0, 0x0(s7)
80205dd2:      	ld	a0, 0x220(sp)
80205dd6:      	add	a1, a1, a0
80205dd8:      	lw	a0, 0x150(a1)
80205ddc:      	fence	r, rw
80205de0:      	beqz	a0, 0x80205de6 <.Lpcrel_hi403+0x15a>
80205de2:      	j	0x80208346 <.Lpcrel_hi297+0x14>
80205de6:      	lui	a0, 0x1
80205de8:      	addi	a0, a0, 0x6a0
80205dec:      	add	a0, a0, sp
80205dee:      	auipc	ra, 0x11
80205df2:      	jalr	-0x326(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80205df6:      	lbu	a0, 0x58(s7)
80205dfa:      	bne	a0, s4, 0x80205e18 <.Lpcrel_hi403+0x18c>
80205dfe:      	auipc	ra, 0x11
80205e02:      	jalr	-0x1e4(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80205e06:      	j	0x80205de6 <.Lpcrel_hi403+0x15a>
80205e08:      	beq	a1, s4, 0x80205e10 <.Lpcrel_hi403+0x184>
80205e0c:      	j	0x80208b06 <.Lpcrel_hi432>
80205e10:      	ld	s0, 0x580(sp)
80205e14:      	j	0x80204c60 <.Lpcrel_hi375+0x96>
80205e18:      	mv	a4, s7
80205e1a:      	ld	a0, 0x40(a4)
80205e1c:      	ld	a1, 0x48(a4)
80205e1e:      	ld	a2, 0x50(a4)
80205e20:      	ld	a3, 0x58(a4)
80205e22:      	addi	a4, s11, 0x600
80205e26:      	sd	a0, 0x40(a4)
80205e28:      	sd	a1, 0x48(a4)
80205e2a:      	sd	a2, 0x50(a4)
80205e2c:      	sd	a3, 0x58(a4)
80205e2e:      	ld	s1, 0x140(s8)
80205e32:      	fence	r, rw
80205e36:      	bnez	s1, 0x80205e40 <.Lpcrel_hi413+0x8>

0000000080205e38 <.Lpcrel_hi413>:
80205e38:      	auipc	s1, 0x113
80205e3c:      	addi	s1, s1, 0x1c8
80205e40:      	lui	s0, 0x10000
80205e44:      	rdtime	a0
80205e48:      	li	a1, 0x64
80205e4c:      	mul	a1, a0, a1
80205e50:      	mv	a0, s1
80205e52:      	auipc	ra, 0x11
80205e56:      	jalr	-0x2e4(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80205e5a:      	mv	a0, tp
80205e5c:      	li	a1, 0x7
80205e5e:      	bltu	a0, a1, 0x80205e64 <.Lpcrel_hi413+0x2c>
80205e62:      	li	a0, 0x7
80205e64:      	ld	a1, 0x218(sp)
80205e68:      	add	a1, a1, s1
80205e6a:      	ld	a2, 0x0(a1)
80205e6c:      	and	a2, a2, s3
80205e70:      	bgeu	a0, a2, 0x80205e78 <.Lpcrel_hi413+0x40>
80205e74:      	sh	a0, 0x3c(a1)
80205e78:      	lui	a0, 0x2
80205e7a:      	addi	a0, a0, 0x6c0
80205e7e:      	add	a0, a0, sp
80205e80:      	mv	a1, s1
80205e82:      	mv	a2, s2
80205e84:      	mv	a3, s2
80205e86:      	auipc	ra, 0xffffc
80205e8a:      	jalr	0x2a8(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6412proc_namesrv3rig>
80205e8e:      	lui	a0, 0x1
80205e90:      	addi	a0, a0, 0x1d8
80205e94:      	add	a0, a0, sp
80205e96:      	auipc	ra, 0xffffb
80205e9a:      	jalr	-0x2(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80205e9e:      	lui	a0, 0x2
80205ea0:      	addi	a0, a0, 0x6a0
80205ea4:      	add	a1, sp, a0
80205ea8:      	lw	a0, 0x20(a1)
80205eaa:      	beqz	a0, 0x80205ec4 <.Lpcrel_hi414>
80205eac:      	lw	a5, 0x28(a1)
80205eae:      	mv	a0, s2
80205eb0:      	ld	a1, 0xb8(sp)
80205eb2:      	ld	a2, 0xb0(sp)
80205eb4:      	ld	a3, 0xa8(sp)
80205eb6:      	ld	a4, 0xa0(sp)
80205eb8:      	li	a6, 0x0
80205eba:      	auipc	ra, 0xffffc
80205ebe:      	jalr	0x300(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6412proc_namesrv4load>
80205ec2:      	j	0x80205ee0 <.Lpcrel_hi414+0x1c>

0000000080205ec4 <.Lpcrel_hi414>:
80205ec4:      	auipc	a0, 0x40
80205ec8:      	addi	a0, a0, 0x520
80205ecc:      	mv	a1, a0
80205ece:      	lbu	a2, 0x0(a1)
80205ed2:      	addi	a1, a1, 0x1
80205ed4:      	addi	a3, a0, 0x3b
80205ed8:      	sb	a2, 0x0(s0)
80205edc:      	bne	a1, a3, 0x80205ece <.Lpcrel_hi414+0xa>
80205ee0:      	lui	a0, 0x1
80205ee2:      	addi	a0, a0, 0x1d8
80205ee6:      	add	a0, a0, sp
80205ee8:      	li	a2, 0xa8
80205eec:      	addi	a1, sp, 0x7ff
80205ef0:      	addi	a1, a1, 0x3b1
80205ef4:      	auipc	ra, 0x3b
80205ef8:      	jalr	-0x9e(ra) <memcpy>
80205efc:      	lbu	a4, 0xc0(s11)
80205f00:      	li	a0, 0x11
80205f02:      	bltu	a4, a0, 0x80205f0a <.Lpcrel_hi414+0x46>
80205f06:      	j	0x8020830a <.Lpcrel_hi415>
80205f0a:      	lui	a0, 0x1
80205f0c:      	addi	a0, a0, 0x6a0
80205f10:      	add	a0, a0, sp
80205f12:      	addi	a1, sp, 0x7ff
80205f16:      	addi	a1, a1, 0x399
80205f1a:      	mv	a2, a4
80205f1c:      	auipc	ra, 0xe
80205f20:      	jalr	-0x6a2(ra) <_RNvNtNtCs7iMXh4TC98U_4core3str8converts9from_utf8>
80205f24:      	ld	a0, 0x40(s7)
80205f28:      	bnez	a0, 0x80205f32 <.Lpcrel_hi416>
80205f2a:      	mv	a2, s7
80205f2c:      	ld	a1, 0x48(a2)
80205f2e:      	ld	a0, 0x50(a2)
80205f30:      	j	0x80205f3c <.Lpcrel_hi416+0xa>

0000000080205f32 <.Lpcrel_hi416>:
80205f32:      	auipc	a1, 0xbb
80205f36:      	li	a0, 0x1
80205f38:      	addi	a1, a1, 0xa6
80205f3c:      	lbu	a2, 0x6e4(s11)

0000000080205f40 <.Lpcrel_hi417>:
80205f40:      	auipc	a3, 0x40

0000000080205f44 <.Lpcrel_hi418>:
80205f44:      	auipc	a4, 0x3b
80205f48:      	addi	s6, a3, 0x440
80205f4c:      	addi	s3, a4, -0x168
80205f50:      	lui	a3, 0x2
80205f52:      	addi	a3, a3, 0x6a0
80205f56:      	add	a3, a3, sp
80205f58:      	sd	s6, 0x8(a3)
80205f5c:      	sb	a2, 0x20(a3)
80205f60:      	sd	a1, 0x0(s7)
80205f64:      	sd	a0, 0x8(s7)
80205f68:      	lui	a0, 0x1
80205f6a:      	addi	a0, a0, 0x660
80205f6e:      	add	a0, a0, sp
80205f70:      	sd	a0, 0x40(s7)
80205f74:      	sd	s3, 0x48(s7)

0000000080205f78 <.Lpcrel_hi419>:
80205f78:      	auipc	a0, 0xd

0000000080205f7c <.Lpcrel_hi420>:
80205f7c:      	auipc	a1, 0xe
80205f80:      	addi	s1, a0, 0x7c8
80205f84:      	addi	a0, a1, -0x3e2

0000000080205f88 <.Lpcrel_hi421>:
80205f88:      	auipc	a1, 0xe
80205f8c:      	addi	a2, sp, 0x7ff
80205f90:      	addi	a2, a2, 0x3a9
80205f94:      	sd	a2, 0x50(s7)
80205f98:      	sd	s1, 0x58(s7)
80205f9c:      	lui	a2, 0x1
80205f9e:      	addi	a2, a2, 0x268
80205fa2:      	add	a2, a2, sp
80205fa4:      	sd	a2, 0x60(s7)
80205fa8:      	sd	a0, 0x68(s7)
80205fac:      	addi	s8, a1, -0x20e
80205fb0:      	lui	a1, 0x1
80205fb2:      	addi	a1, a1, 0x26c
80205fb6:      	add	a1, a1, sp
80205fb8:      	sd	a1, 0x70(s7)
80205fbc:      	sd	a0, 0x78(s7)
80205fc0:      	lui	a1, 0x1
80205fc2:      	addi	a1, a1, 0x1d8
80205fc6:      	add	a1, a1, sp
80205fc8:      	sd	a1, 0x80(s7)
80205fcc:      	sd	s8, 0x88(s7)
80205fd0:      	lui	a1, 0x1
80205fd2:      	addi	a1, a1, 0x1e0
80205fd6:      	add	a1, a1, sp
80205fd8:      	sd	a1, 0x90(s7)
80205fdc:      	sd	s8, 0x98(s7)
80205fe0:      	lui	a1, 0x1
80205fe2:      	addi	a1, a1, 0x270
80205fe6:      	add	a1, a1, sp
80205fe8:      	sd	a1, 0xa0(s7)
80205fec:      	sd	a0, 0xa8(s7)
80205ff0:      	lui	a1, 0x1
80205ff2:      	addi	a1, a1, 0x274
80205ff6:      	add	a1, a1, sp
80205ff8:      	sd	a1, 0xb0(s7)
80205ffc:      	sd	a0, 0xb8(s7)
80206000:      	lui	a0, 0x1
80206002:      	addi	a0, a0, 0x1e8
80206006:      	add	a0, a0, sp
80206008:      	sd	a0, 0xc0(s7)
8020600c:      	sd	s1, 0xc8(s7)
80206010:      	lui	a0, 0x1
80206012:      	addi	a0, a0, 0x1f0
80206016:      	add	a0, a0, sp
80206018:      	sd	a0, 0xd0(s7)
8020601c:      	sd	s1, 0xd8(s7)
80206020:      	lui	a0, 0x1
80206022:      	addi	a0, a0, 0x218
80206026:      	add	a0, a0, sp
80206028:      	sd	a0, 0xe0(s7)
8020602c:      	sd	s1, 0xe8(s7)
80206030:      	lui	a0, 0x1
80206032:      	addi	a0, a0, 0x250
80206036:      	add	a0, a0, sp
80206038:      	sd	a0, 0xf0(s7)
8020603c:      	sd	s1, 0xf8(s7)
80206040:      	lui	a0, 0x1
80206042:      	addi	a0, a0, 0x1f8
80206046:      	add	a0, a0, sp
80206048:      	sd	a0, 0x100(s7)
8020604c:      	sd	s1, 0x108(s7)
80206050:      	lui	a0, 0x1
80206052:      	addi	a0, a0, 0x230
80206056:      	add	a0, a0, sp
80206058:      	sd	a0, 0x110(s7)
8020605c:      	sd	s1, 0x118(s7)
80206060:      	li	a0, 0x9
80206062:      	slli	a0, a0, 0x9
80206064:      	add	a0, a0, sp
80206066:      	sd	a0, 0x120(s7)
8020606a:      	sd	s1, 0x128(s7)

000000008020606e <.Lpcrel_hi422>:
8020606e:      	auipc	a0, 0xe
80206072:      	lui	a1, 0x1
80206074:      	addi	a1, a1, 0x238
80206078:      	add	a1, a1, sp
8020607a:      	sd	a1, 0x130(s7)
8020607e:      	sd	s1, 0x138(s7)
80206082:      	lui	a1, 0x1
80206084:      	addi	a1, a1, 0x228
80206088:      	add	a1, a1, sp
8020608a:      	sd	a1, 0x140(s7)
8020608e:      	sd	s1, 0x148(s7)
80206092:      	addi	s0, a0, -0x296
80206096:      	lui	a0, 0x1
80206098:      	addi	a0, a0, 0x260
8020609c:      	add	a0, a0, sp
8020609e:      	sd	a0, 0x150(s7)
802060a2:      	sd	s1, 0x158(s7)
802060a6:      	lui	a0, 0x2
802060a8:      	addi	a0, a0, 0x6c0
802060ac:      	add	a0, a0, sp
802060ae:      	sd	a0, 0x160(s7)
802060b2:      	sd	s0, 0x168(s7)

00000000802060b6 <.Lpcrel_hi423>:
802060b6:      	auipc	a0, 0xec

00000000802060ba <.Lpcrel_hi424>:
802060ba:      	auipc	a1, 0x3e
802060be:      	addi	s2, a0, 0x8a
802060c2:      	addi	a2, a1, 0x126
802060c6:      	lui	a0, 0x2
802060c8:      	addi	a0, a0, 0x6a8
802060cc:      	add	a0, a0, sp
802060ce:      	lui	a1, 0x1
802060d0:      	addi	a1, a1, 0x6a0
802060d4:      	add	a3, sp, a1
802060d8:      	mv	a1, s2
802060da:      	auipc	ra, 0xd
802060de:      	jalr	-0x43e(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
802060e2:      	lui	a0, 0x2
802060e4:      	addi	a0, a0, 0x6c0
802060e8:      	add	a0, a0, sp
802060ea:      	auipc	ra, 0x2e
802060ee:      	jalr	0x35e(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineNtNtCsOumGHrL1FS_11vifast_core2vm9ObjCountsNCNvMNtB4_9obj_layerNtB1P_11ObjectLayer6counts0EB4_>
802060f2:      	sd	s6, 0x618(s11)
802060f6:      	lbu	a0, 0xc1(s11)

00000000802060fa <.Lpcrel_hi425>:
802060fa:      	auipc	a1, 0x3c
802060fe:      	addi	a1, a1, 0x15e
80206102:      	lui	a2, 0x1
80206104:      	addi	a2, a2, 0x660
80206108:      	add	a2, a2, sp
8020610a:      	mv	a3, s7
8020610c:      	sd	a2, 0x40(a3)
8020610e:      	sd	s3, 0x48(s7)
80206112:      	sd	a1, 0x50(a3)
80206114:      	sd	s1, 0x58(a3)

0000000080206116 <.Lpcrel_hi426>:
80206116:      	auipc	a1, 0x3c
8020611a:      	addi	a0, a0, -0x1
8020611c:      	addi	a1, a1, 0x172
80206120:      	seqz	a0, a0

0000000080206124 <.Lpcrel_hi427>:
80206124:      	auipc	a2, 0x3c
80206128:      	sb	a0, 0x410(sp)
8020612c:      	addi	a0, a2, -0xa4
80206130:      	sd	a1, 0x60(a3)
80206132:      	sd	s1, 0x68(a3)
80206134:      	sd	a0, 0x70(a3)
80206136:      	sd	s1, 0x78(a3)

0000000080206138 <.Lpcrel_hi428>:
80206138:      	auipc	a0, 0x3c

000000008020613c <.Lpcrel_hi429>:
8020613c:      	auipc	a1, 0x3c
80206140:      	addi	a0, a0, -0x70
80206144:      	addi	a1, a1, -0x8c

0000000080206148 <.Lpcrel_hi430>:
80206148:      	auipc	a2, 0x3c
8020614c:      	sd	a0, 0x80(a3)
8020614e:      	sd	s1, 0x88(a3)
80206150:      	sd	a1, 0x90(a3)
80206152:      	sd	s1, 0x98(a3)
80206154:      	addi	a0, a2, 0x10
80206158:      	sd	a0, 0xa0(a3)
8020615a:      	sd	s8, 0xa8(s7)
8020615e:      	addi	a0, sp, 0x410
80206162:      	sd	a0, 0xb0(a3)
80206164:      	sd	s0, 0xb8(a3)
80206166:      	addi	a0, sp, 0x7ff
8020616a:      	addi	a0, a0, 0x45b
8020616e:      	sd	a0, 0xc0(a3)
80206170:      	sd	s0, 0xc8(a3)
80206172:      	addi	a0, sp, 0x7ff
80206176:      	addi	a0, a0, 0x45c
8020617a:      	sd	a0, 0xd0(a3)
8020617c:      	sd	s0, 0xd8(a3)
8020617e:      	lui	a0, 0x2
80206180:      	addi	a0, a0, 0x6f0
80206184:      	add	a0, a0, sp
80206186:      	sd	a0, 0xe0(a3)
80206188:      	sd	s1, 0xe8(a3)
8020618a:      	lui	a0, 0x2
8020618c:      	addi	a0, a0, 0x6c0
80206190:      	add	a0, a0, sp
80206192:      	sd	a0, 0xf0(a3)
80206194:      	sd	s1, 0xf8(a3)
80206196:      	lui	a0, 0x2
80206198:      	addi	a0, a0, 0x6e0
8020619c:      	add	a0, a0, sp
8020619e:      	addi	a1, s7, 0x100
802061a2:      	sd	a0, 0x0(a1)
802061a4:      	sd	s1, 0x8(a1)
802061a6:      	lui	a0, 0x2
802061a8:      	addi	a0, a0, 0x6c8
802061ac:      	add	a0, a0, sp
802061ae:      	sd	a0, 0x10(a1)
802061b0:      	sd	s1, 0x18(a1)

00000000802061b2 <.Lpcrel_hi431>:
802061b2:      	auipc	a2, 0x3d
802061b6:      	addi	a2, a2, 0x13a
802061ba:      	lui	a0, 0x1
802061bc:      	addi	a0, a0, 0x1b0
802061c0:      	add	a0, a0, sp
802061c2:      	lui	a1, 0x1
802061c4:      	addi	a1, a1, 0x6a0
802061c8:      	add	a3, sp, a1
802061cc:      	mv	a1, s2
802061ce:      	auipc	ra, 0xd
802061d2:      	jalr	-0x532(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
802061d6:      	ld	s8, 0x1f8(sp)
802061d8:      	lui	s3, 0x10
802061da:      	addi	s3, s3, -0x1
802061dc:      	lui	s6, 0x2
802061de:      	li	s2, 0xff
802061e2:      	j	0x80204d24 <.Lpcrel_hi409+0x24>
802061e6:      	mv	s8, s0
802061e8:      	beqz	s0, 0x802067da <.Lpcrel_hi372+0x16>
802061ec:      	slli	s0, s8, 0x2
802061f0:      	lui	a0, 0x1
802061f2:      	addi	a0, a0, 0x69c
802061f6:      	add	s1, sp, a0
802061fa:      	add	s0, s0, s1
802061fc:      	lw	a3, 0x0(s0)
802061fe:      	lui	a0, 0x1
80206200:      	addi	a0, a0, 0x660
80206204:      	add	a0, a0, sp
80206206:      	lui	a1, 0x1
80206208:      	addi	a1, a1, 0x1b0
8020620c:      	add	a2, sp, a1
80206210:      	mv	a1, s6
80206212:      	auipc	ra, 0x1d
80206216:      	jalr	0x728(ra) <_RINvMNtNtCsOumGHrL1FS_11vifast_core2vm6compatINtNtB7_7machine7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE18revoke_cap_with_vmNtNtCs5RlLUJYNp1_19vifast_plat_riscv647arch_vm16KernelRootArchVmEB2p_>
8020621a:      	addi	s0, s0, -0x4
8020621c:      	bne	s0, s1, 0x802061fc <.Lpcrel_hi431+0x4a>
80206220:      	lbu	a1, 0x1fd(s2)
80206224:      	beqz	a1, 0x80206276 <.Lpcrel_hi431+0xc4>
80206226:      	addi	a1, a1, -0x1
80206228:      	li	a0, 0x20
8020622c:      	bltu	a1, a0, 0x80206234 <.Lpcrel_hi431+0x82>
80206230:      	li	a1, 0x20
80206234:      	slli	a1, a1, 0x4
80206236:      	add	a1, a1, s6
80206238:      	lui	a2, 0x9c
8020623c:      	addi	a2, a2, 0x3a2
80206240:      	add	a1, a1, a2
80206242:      	mv	a2, s2
80206244:      	bnez	a0, 0x8020624a <.Lpcrel_hi431+0x98>
80206246:      	j	0x80208b18 <.Lpcrel_hi332>
8020624a:      	lbu	a4, 0x0(a2)
8020624e:      	lhu	a3, -0x2(a2)
80206252:      	li	a5, 0x1
80206254:      	beq	a4, a5, 0x80206264 <.Lpcrel_hi431+0xb2>
80206258:      	bnez	a4, 0x8020626a <.Lpcrel_hi431+0xb8>
8020625a:      	ld	a4, -0xa(a2)
8020625e:      	sfence.vma	a4, a3
80206262:      	j	0x8020626e <.Lpcrel_hi431+0xbc>
80206264:      	sfence.vma	zero, a3
80206268:      	j	0x8020626e <.Lpcrel_hi431+0xbc>
8020626a:      	sfence.vma
8020626e:      	addi	a2, a2, 0x10
80206270:      	addi	a0, a0, -0x1
80206272:      	bne	a2, a1, 0x80206244 <.Lpcrel_hi431+0x92>
80206276:      	lui	a0, 0x9c
8020627a:      	addi	a0, a0, 0x388
8020627e:      	add	a0, a0, s6
80206280:      	li	a2, 0x200
80206284:      	li	a1, 0x0
80206286:      	auipc	ra, 0x3b
8020628a:      	jalr	0x116(ra) <memset>
8020628e:      	sb	zero, 0x1fd(s2)
80206292:      	lui	a0, 0x1
80206294:      	addi	a0, a0, 0x1d8
80206298:      	add	a0, a0, sp
8020629a:      	auipc	ra, 0xffffb
8020629e:      	jalr	-0x406(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
802062a2:      	sd	s8, 0x618(s11)
802062a6:      	addi	a0, sp, 0x7ff
802062aa:      	addi	a0, a0, 0x399
802062ae:      	auipc	ra, 0x2e
802062b2:      	jalr	0x19a(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineNtNtCsOumGHrL1FS_11vifast_core2vm9ObjCountsNCNvMNtB4_9obj_layerNtB1P_11ObjectLayer6counts0EB4_>
802062b6:      	mv	a0, tp
802062b8:      	sltiu	a1, a0, 0x8
802062bc:      	neg	a1, a1
802062c0:      	and	a0, a0, a1
802062c2:      	li	a1, 0x158
802062c6:      	mul	a1, a0, a1
802062ca:      	sd	a0, 0x0(s7)
802062ce:      	ld	a0, 0x220(sp)
802062d2:      	add	a1, a1, a0
802062d4:      	lw	a0, 0x150(a1)
802062d8:      	fence	r, rw
802062dc:      	beqz	a0, 0x802062e2 <.Lpcrel_hi431+0x130>
802062de:      	j	0x80208a4a <.Lpcrel_hi330+0xe>
802062e2:      	ld	s8, 0x1f8(sp)
802062e4:      	lui	s6, 0x2
802062e6:      	lui	a0, 0x1
802062e8:      	addi	a0, a0, 0x6a0
802062ec:      	add	a0, a0, sp
802062ee:      	auipc	ra, 0x10
802062f2:      	jalr	0x7da(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
802062f6:      	lbu	a0, 0x58(s7)
802062fa:      	bne	a0, s4, 0x80206308 <.Lpcrel_hi431+0x156>
802062fe:      	auipc	ra, 0x11
80206302:      	jalr	-0x6e4(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80206306:      	j	0x802062e6 <.Lpcrel_hi431+0x134>
80206308:      	mv	a4, s7
8020630a:      	ld	a0, 0x40(a4)
8020630c:      	ld	a1, 0x48(a4)
8020630e:      	ld	a2, 0x50(a4)
80206310:      	ld	a3, 0x58(a4)
80206312:      	addi	a4, s11, 0x600
80206316:      	sd	a0, 0x40(a4)
80206318:      	sd	a1, 0x48(a4)
8020631a:      	sd	a2, 0x50(a4)
8020631c:      	sd	a3, 0x58(a4)
8020631e:      	ld	s1, 0x140(s8)
80206322:      	fence	r, rw
80206326:      	bnez	s1, 0x80206330 <.Lpcrel_hi336+0x8>

0000000080206328 <.Lpcrel_hi336>:
80206328:      	auipc	s1, 0x113
8020632c:      	addi	s1, s1, -0x328
80206330:      	rdtime	a0
80206334:      	li	a1, 0x64
80206338:      	mul	a1, a0, a1
8020633c:      	mv	a0, s1
8020633e:      	auipc	ra, 0x11
80206342:      	jalr	-0x7d0(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80206346:      	mv	a0, tp
80206348:      	li	a1, 0x7
8020634a:      	bltu	a0, a1, 0x80206350 <.Lpcrel_hi336+0x28>
8020634e:      	li	a0, 0x7
80206350:      	ld	a1, 0x218(sp)
80206354:      	add	a1, a1, s1
80206356:      	ld	a2, 0x0(a1)
80206358:      	lui	a3, 0x10
8020635a:      	addi	a3, a3, -0x1
8020635c:      	and	a2, a2, a3
8020635e:      	bgeu	a0, a2, 0x80206366 <.Lpcrel_hi336+0x3e>
80206362:      	sh	a0, 0x3c(a1)
80206366:      	mv	a0, s1
80206368:      	auipc	ra, 0xffffb
8020636c:      	jalr	-0x36(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE10total_usedCscopu1BiSp6p_19vifast_kbin_riscv64>
80206370:      	mv	s0, a0
80206372:      	lui	a0, 0x1
80206374:      	addi	a0, a0, 0x1d8
80206378:      	add	a0, a0, sp
8020637a:      	auipc	ra, 0xffffb
8020637e:      	jalr	-0x4e6(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80206382:      	mv	s1, s7
80206384:      	sd	s0, 0x0(s1)
80206386:      	lui	a0, 0x1
80206388:      	addi	a0, a0, 0x6a0
8020638c:      	add	a0, a0, sp
8020638e:      	auipc	ra, 0x2a
80206392:      	jalr	-0x7a(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineINtNtCs7iMXh4TC98U_4core6result6ResultNtNtCsOumGHrL1FS_11vifast_core2vm8ObjStatsNtB1H_8ObjErrorENCNvMNtB4_9obj_layerNtB2G_11ObjectLayer12check_objmem0EB4_>
80206396:      	lbu	a0, 0x40(s7)
8020639a:      	li	a1, 0x1
8020639c:      	sd	a1, 0x640(s11)

00000000802063a0 <.Lpcrel_hi337>:
802063a0:      	auipc	a1, 0x3c

00000000802063a4 <.Lpcrel_hi338>:
802063a4:      	auipc	a2, 0xd
802063a8:      	addi	a1, a1, -0x140
802063ac:      	addi	a2, a2, 0x39c
802063b0:      	xori	a0, a0, 0x1
802063b4:      	sd	a1, 0x40(s1)
802063b6:      	sd	a2, 0x48(s1)
802063b8:      	lui	a1, 0x1
802063ba:      	addi	a1, a1, 0x1b0
802063be:      	add	a1, a1, sp
802063c0:      	sd	a1, 0x50(s1)
802063c2:      	sd	a2, 0x58(s1)
802063c4:      	lui	a1, 0x2
802063c6:      	addi	a1, a1, 0x6a0
802063ca:      	add	a1, a1, sp
802063cc:      	sb	a0, 0x8(a1)
802063d0:      	addi	a0, sp, 0x7ff
802063d4:      	addi	a0, a0, 0x399
802063d8:      	sd	a0, 0x60(s1)
802063da:      	sd	a2, 0x68(s1)
802063dc:      	addi	a0, sp, 0x7ff
802063e0:      	addi	a0, a0, 0x3a1
802063e4:      	sd	a0, 0x70(s1)
802063e6:      	sd	a2, 0x78(s1)
802063e8:      	addi	a0, sp, 0x7ff
802063ec:      	addi	a0, a0, 0x3c9
802063f0:      	sd	a0, 0x80(s1)
802063f2:      	sd	a2, 0x88(s1)
802063f4:      	addi	a0, sp, 0x7ff
802063f8:      	addi	a0, a0, 0x3c1
802063fc:      	sd	a0, 0x90(s1)
802063fe:      	sd	a2, 0x98(s1)

0000000080206400 <.Lpcrel_hi339>:
80206400:      	auipc	a0, 0xe
80206404:      	addi	a1, sp, 0x7ff
80206408:      	addi	a1, a1, 0x3b9
8020640c:      	sd	a1, 0xa0(s1)
8020640e:      	sd	a2, 0xa8(s1)
80206410:      	addi	a1, sp, 0x7ff
80206414:      	addi	a1, a1, 0x3b1
80206418:      	sd	a1, 0xb0(s1)
8020641a:      	sd	a2, 0xb8(s1)
8020641c:      	addi	a0, a0, -0x628
80206420:      	lui	a1, 0x1
80206422:      	addi	a1, a1, 0x660
80206426:      	add	a1, a1, sp
80206428:      	sd	a1, 0xc0(s1)
8020642a:      	sd	a2, 0xc8(s1)
8020642c:      	lui	a1, 0x2
8020642e:      	addi	a1, a1, 0x6a8
80206432:      	add	a1, a1, sp
80206434:      	sd	a1, 0xd0(s1)
80206436:      	sd	a0, 0xd8(s1)

0000000080206438 <.Lpcrel_hi340>:
80206438:      	auipc	a0, 0xec

000000008020643c <.Lpcrel_hi341>:
8020643c:      	auipc	a2, 0x3f
80206440:      	addi	a1, a0, -0x2f8
80206444:      	addi	a2, a2, -0x3b7
80206448:      	lui	a0, 0x1
8020644a:      	addi	a0, a0, 0x1d8
8020644e:      	add	a0, a0, sp
80206450:      	lui	a3, 0x1
80206452:      	addi	a3, a3, 0x6a0
80206456:      	add	a3, a3, sp
80206458:      	auipc	ra, 0xd
8020645c:      	jalr	-0x7bc(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
80206460:      	ld	a3, 0x120(sp)
80206462:      	li	s0, 0x0
80206464:      	addi	a0, a3, 0x75c
80206468:      	ld	a1, 0x90(sp)
8020646a:      	li	s2, 0xff
8020646e:      	lbu	a2, 0x0(a0)
80206472:      	beq	a2, s4, 0x8020649c <.Lpcrel_hi341+0x60>
80206476:      	addi	a1, a1, -0x640
8020647a:      	addi	s0, s0, 0x1
8020647c:      	addi	a0, a0, 0x640
80206480:      	bnez	a1, 0x8020646e <.Lpcrel_hi341+0x32>
80206482:      	li	a3, 0xe
80206484:      	ld	a0, 0x138(sp)
80206486:      	ld	a1, 0x188(sp)
80206488:      	ld	a2, 0x140(sp)
8020648a:      	li	a4, 0x0
8020648c:      	li	s1, 0xe
8020648e:      	auipc	ra, 0xffffc
80206492:      	jalr	-0x616(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn9reply_msg>
80206496:      	lui	s3, 0x10
80206498:      	addi	s3, s3, -0x1
8020649a:      	j	0x80206728 <.Lpcrel_hi350+0x1a6>
8020649c:      	sd	a3, 0x120(sp)
8020649e:      	sd	zero, 0x40(s7)
802064a2:      	sd	zero, 0x48(s7)
802064a6:      	ld	a1, 0x118(s8)
802064aa:      	li	a0, 0x10
802064ac:      	fence	r, rw
802064b0:      	mv	s1, a1
802064b2:      	sd	a1, 0x108(sp)
802064b4:      	bltu	a1, a0, 0x802064ba <.Lpcrel_hi341+0x7e>
802064b8:      	li	s1, 0x10
802064ba:      	addi	a1, s8, 0x318
802064be:      	lui	a0, 0x1
802064c0:      	addi	a0, a0, 0x6a0
802064c4:      	add	a0, a0, sp
802064c6:      	mv	a2, s1
802064c8:      	auipc	ra, 0x3b
802064cc:      	jalr	-0x672(ra) <memcpy>
802064d0:      	mv	a2, s7
802064d2:      	ld	a0, 0x40(a2)
802064d4:      	ld	a1, 0x48(a2)
802064d6:      	addi	a2, s11, 0x600
802064da:      	sd	a0, 0x18(a2)
802064dc:      	sd	a1, 0x20(a2)
802064de:      	ld	s6, 0xf0(s8)
802064e2:      	fence	r, rw
802064e6:      	ld	a1, 0x120(s8)
802064ea:      	fence	r, rw
802064ee:      	sd	s1, 0xe0(sp)
802064f0:      	sd	s1, 0x28(a2)
802064f2:      	sd	s6, 0x630(s11)
802064f6:      	sd	a1, 0x38(a2)
802064f8:      	ld	a0, 0x108(sp)
802064fa:      	beqz	a0, 0x80206510 <.Lpcrel_hi341+0xd4>
802064fc:      	li	a0, 0x8
802064fe:      	bltu	s6, a0, 0x8020652c <.Lpcrel_hi341+0xf0>
80206502:      	li	a3, 0xa
80206504:      	ld	a0, 0x138(sp)
80206506:      	ld	a1, 0x188(sp)
80206508:      	ld	a2, 0x140(sp)
8020650a:      	li	a4, 0x0
8020650c:      	li	s1, 0xa
8020650e:      	j	0x8020651c <.Lpcrel_hi341+0xe0>
80206510:      	li	a3, 0x8
80206512:      	ld	a0, 0x138(sp)
80206514:      	ld	a1, 0x188(sp)
80206516:      	ld	a2, 0x140(sp)
80206518:      	li	a4, 0x0
8020651a:      	li	s1, 0x8
8020651c:      	auipc	ra, 0xffffc
80206520:      	jalr	-0x6a4(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn9reply_msg>
80206524:      	lui	s3, 0x10
80206526:      	addi	s3, s3, -0x1
80206528:      	lui	s6, 0x2
8020652a:      	j	0x80206728 <.Lpcrel_hi350+0x1a6>
8020652c:      	sd	a1, 0xd0(sp)
8020652e:      	slli	a0, s0, 0x3

0000000080206532 <.Lpcrel_hi346>:
80206532:      	auipc	a1, 0x3f

0000000080206536 <.Lpcrel_hi347>:
80206536:      	auipc	a2, 0x3f
8020653a:      	addi	a1, a1, 0x7ae
8020653e:      	addi	a2, a2, 0x70a
80206542:      	add	a1, a1, a0
80206544:      	add	a2, a2, a0
80206546:      	ld	s1, 0x0(a1)
80206548:      	ld	a1, 0x0(a2)
8020654a:      	sd	a1, 0xc8(sp)

000000008020654c <.Lpcrel_hi348>:
8020654c:      	auipc	a1, 0x3f

0000000080206550 <.Lpcrel_hi349>:
80206550:      	auipc	a2, 0x3f
80206554:      	addi	a1, a1, 0x734
80206558:      	addi	a2, a2, 0x7d0
8020655c:      	add	a1, a1, a0
8020655e:      	add	a0, a0, a2
80206560:      	ld	a1, 0x0(a1)
80206562:      	sd	a1, 0xc0(sp)
80206564:      	ld	a0, 0x0(a0)
80206566:      	sd	a0, 0xd8(sp)
80206568:      	li	a2, 0x492
8020656c:      	lui	a0, 0x1
8020656e:      	addi	a0, a0, 0x6f0
80206572:      	add	s2, sp, a0
80206576:      	mv	a0, s2
80206578:      	li	a1, 0x0
8020657a:      	auipc	ra, 0x3b
8020657e:      	jalr	-0x1de(ra) <memset>

0000000080206582 <.Lpcrel_hi350>:
80206582:      	auipc	a0, 0xf4
80206586:      	li	a4, 0x1
80206588:      	lui	a1, 0x1
8020658a:      	addi	a1, a1, 0x6a0
8020658e:      	add	a5, sp, a1
80206592:      	addi	a0, a0, 0x57e
80206596:      	ld	a1, 0x1f0(sp)
80206598:      	ld	a2, 0xe8(sp)
8020659a:      	mv	a3, s1
8020659c:      	auipc	ra, 0x33
802065a0:      	jalr	0x40a(ra) <_RNvNtNtCs5RlLUJYNp1_19vifast_plat_riscv644user4load30load_init_slot_with_stack_into>
802065a4:      	zext.b	a2, a0
802065a8:      	li	a3, 0xff
802065ac:      	bne	a2, a3, 0x80206646 <.Lpcrel_hi350+0xc4>
802065b0:      	sd	s1, 0x28(sp)
802065b2:      	ld	s1, 0x40(s7)
802065b6:      	ld	a0, 0x48(s7)
802065ba:      	sd	a0, 0x40(sp)
802065bc:      	lui	a0, 0x1
802065be:      	addi	a0, a0, 0x660
802065c2:      	add	a0, a0, sp
802065c4:      	li	a2, 0x38
802065c8:      	lui	a1, 0x1
802065ca:      	addi	a1, a1, 0x6b0
802065ce:      	add	a1, a1, sp
802065d0:      	auipc	ra, 0x3b
802065d4:      	jalr	-0x77a(ra) <memcpy>
802065d8:      	ld	a0, 0x88(s7)
802065dc:      	sd	a0, 0x38(sp)
802065de:      	lui	a0, 0x1
802065e0:      	addi	a0, a0, 0x1d8
802065e4:      	add	a0, a0, sp
802065e6:      	li	a2, 0x488
802065ea:      	mv	a1, s2
802065ec:      	auipc	ra, 0x3b
802065f0:      	jalr	-0x796(ra) <memcpy>
802065f4:      	lbu	a6, 0x520(s7)
802065f8:      	lbu	a4, 0x521(s7)
802065fc:      	lui	a0, 0x2
802065fe:      	addi	a0, a0, -0x47e
80206602:      	add	a2, sp, a0
80206606:      	lh	a0, 0x2(a2)
8020660a:      	lhu	a1, 0x0(a2)
8020660e:      	lh	a2, 0x4(a2)
80206612:      	lw	a3, 0x518(s7)
80206616:      	lhu	a5, 0x51c(s7)
8020661a:      	lbu	s8, 0x51e(s7)
8020661e:      	lbu	s10, 0x51f(s7)
80206622:      	slli	a0, a0, 0x10
80206624:      	or	a0, a0, a1
80206626:      	lui	a1, 0x2
80206628:      	addi	a1, a1, 0x6a0
8020662c:      	add	s2, sp, a1
80206630:      	sw	a0, 0x8(s2)
80206634:      	sh	a2, 0xc(s2)
80206638:      	bne	a4, s4, 0x802067de <.Lpcrel_hi372+0x1a>
8020663c:      	srli	a1, s1, 0x8
80206640:      	ld	s8, 0x1f8(sp)
80206642:      	ld	s10, 0x1e8(sp)
80206644:      	mv	a0, s1
80206646:      	xori	a0, a0, 0x1
8020664a:      	xori	a1, a1, 0x4
8020664e:      	or	a0, a0, a1
80206650:      	zext.b	a1, a0
80206654:      	lui	s3, 0x10
80206656:      	addi	s3, s3, -0x1
80206658:      	lui	s6, 0x2
8020665a:      	li	s2, 0xff
8020665e:      	ld	a2, 0x140(sp)
80206660:      	ld	a0, 0x138(sp)
80206662:      	beqz	a1, 0x80206718 <.Lpcrel_hi350+0x196>
80206664:      	li	s1, 0x3
80206666:      	j	0x8020671a <.Lpcrel_hi350+0x198>
80206668:      	li	a0, 0x3
8020666a:      	sb	a0, 0x0(s2)
8020666e:      	li	a0, 0x1
80206670:      	mv	a2, s7
80206672:      	sd	a0, 0x0(a2)
80206674:      	li	a1, 0x14
80206676:      	sd	a1, 0x8(a2)
80206678:      	sw	s3, 0x10(s7)
8020667c:      	mv	a1, s11
8020667e:      	sd	a0, 0x0(a1)
80206680:      	li	a0, 0x32
80206684:      	sd	a0, 0x8(a1)
80206686:      	sw	s3, 0x10(s11)
8020668a:      	lui	a0, 0x400e0
8020668e:      	sd	a0, 0x18(a1)
80206690:      	lui	a0, 0x1
80206692:      	addi	a0, a0, 0x660
80206696:      	add	a3, sp, a0
8020669a:      	addi	a4, sp, 0x7ff
8020669e:      	addi	a4, a4, 0x399
802066a2:      	mv	a0, s0
802066a4:      	ld	a1, 0x118(sp)
802066a6:      	ld	a2, 0x110(sp)
802066a8:      	auipc	ra, 0x2d
802066ac:      	jalr	-0x78a(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE29tcb_configure_with_ipc_bufferCs5RlLUJYNp1_19vifast_plat_riscv64>
802066b0:      	mv	s1, a0
802066b2:      	zext.b	a0, a0
802066b6:      	mv	s8, s2
802066b8:      	li	s2, 0xff
802066bc:      	bne	a0, s2, 0x80205c6c <.Lpcrel_hi401+0xf0>
802066c0:      	li	a0, 0x4
802066c2:      	sb	a0, 0x0(s8)
802066c6:      	ld	a0, 0xd0(sp)
802066c8:      	beqz	a0, 0x802066ee <.Lpcrel_hi350+0x16c>
802066ca:      	ld	a0, 0x140(sp)
802066cc:      	andi	a0, a0, 0x1
802066ce:      	beqz	a0, 0x80206958 <.Lpcrel_hi372+0x194>
802066d2:      	lw	a3, 0xc8(sp)
802066d4:      	li	a2, 0x31
802066d8:      	mv	a0, s0
802066da:      	ld	a1, 0x120(sp)
802066dc:      	auipc	ra, 0x9
802066e0:      	jalr	-0x7a2(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec9place_cap>
802066e4:      	mv	s1, a0
802066e6:      	zext.b	a0, a0
802066ea:      	bne	a0, s2, 0x80205c6c <.Lpcrel_hi401+0xf0>
802066ee:      	ld	a0, 0xd8(sp)
802066f0:      	beqz	a0, 0x8020698a <.Lpcrel_hi372+0x1c6>
802066f4:      	li	a0, 0xb
802066f6:      	sb	a0, 0x0(s8)
802066fa:      	lui	a0, 0x2
802066fc:      	addi	a0, a0, 0x6c0
80206700:      	add	a0, a0, sp
80206702:      	auipc	ra, 0xffffa
80206706:      	jalr	0x792(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
8020670a:      	li	a1, 0x0
8020670c:      	li	a2, 0x1
8020670e:      	ld	s10, 0x1e8(sp)
80206710:      	lui	s3, 0x10
80206712:      	addi	s3, s3, -0x1
80206714:      	j	0x80205c9e <.Lpcrel_hi403+0x12>
80206718:      	li	s1, 0x9
8020671a:      	ld	a1, 0x188(sp)
8020671c:      	mv	a3, s1
8020671e:      	li	a4, 0x0
80206720:      	auipc	ra, 0xffffb
80206724:      	jalr	0x758(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn9reply_msg>
80206728:      	ld	a0, 0x1b0(sp)
8020672a:      	auipc	ra, 0xffffa
8020672e:      	jalr	0x6c0(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCs5aGneNl0xFg_11vifast_sync3mcs5GuardNtNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool4PoolEEB1l_>
80206732:      	lui	a0, 0x2
80206734:      	addi	a0, a0, 0x6a0
80206738:      	add	a0, a0, sp
8020673a:      	sd	s1, 0x20(a0)
8020673c:      	addi	a0, sp, 0x7ff
80206740:      	addi	a0, a0, 0x399
80206744:      	auipc	ra, 0x2e
80206748:      	jalr	-0x2fc(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineNtNtCsOumGHrL1FS_11vifast_core2vm9ObjCountsNCNvMNtB4_9obj_layerNtB1P_11ObjectLayer6counts0EB4_>

000000008020674c <.Lpcrel_hi368>:
8020674c:      	auipc	a0, 0x40
80206750:      	addi	a0, a0, -0x3cc
80206754:      	sd	a0, 0x640(s11)
80206758:      	mv	a0, s1
8020675a:      	auipc	ra, 0x8
8020675e:      	jalr	0x7ac(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec8err_name>
80206762:      	sd	a0, 0x580(sp)
80206766:      	sd	a1, 0x588(sp)

000000008020676a <.Lpcrel_hi369>:
8020676a:      	auipc	a0, 0xd

000000008020676e <.Lpcrel_hi370>:
8020676e:      	auipc	a1, 0x3a
80206772:      	addi	a0, a0, -0x2a
80206776:      	addi	a1, a1, 0x66e
8020677a:      	lui	a2, 0x2
8020677c:      	addi	a2, a2, 0x6c0
80206780:      	add	a2, a2, sp
80206782:      	mv	a3, s7
80206784:      	sd	a2, 0x40(a3)
80206786:      	sd	a0, 0x48(a3)
80206788:      	addi	a2, sp, 0x580
8020678c:      	sd	a2, 0x50(a3)
8020678e:      	sd	a1, 0x58(a3)
80206790:      	addi	a1, sp, 0x7ff
80206794:      	addi	a1, a1, 0x399
80206798:      	sd	a1, 0x60(a3)
8020679a:      	sd	a0, 0x68(a3)
8020679c:      	addi	a1, sp, 0x7ff
802067a0:      	addi	a1, a1, 0x3a1
802067a4:      	sd	a1, 0x70(a3)
802067a6:      	sd	a0, 0x78(a3)
802067a8:      	addi	a1, sp, 0x7ff
802067ac:      	addi	a1, a1, 0x3c9
802067b0:      	sd	a1, 0x80(a3)
802067b2:      	sd	a0, 0x88(a3)
802067b4:      	addi	a1, sp, 0x7ff
802067b8:      	addi	a1, a1, 0x3c1
802067bc:      	sd	a1, 0x90(a3)
802067be:      	sd	a0, 0x98(a3)

00000000802067c0 <.Lpcrel_hi371>:
802067c0:      	auipc	a0, 0xec

00000000802067c4 <.Lpcrel_hi372>:
802067c4:      	auipc	a2, 0x3f
802067c8:      	addi	a1, a0, -0x680
802067cc:      	addi	a2, a2, 0x229
802067d0:      	lui	a0, 0x1
802067d2:      	addi	a0, a0, 0x1d8
802067d6:      	j	0x80204d12 <.Lpcrel_hi409+0x12>
802067da:      	li	s8, 0x0
802067dc:      	j	0x80206220 <.Lpcrel_hi431+0x6e>
802067de:      	lui	a0, 0x2
802067e0:      	addi	a0, a0, 0x6c0
802067e4:      	add	a0, a0, sp
802067e6:      	lui	a1, 0x1
802067e8:      	addi	a1, a1, 0x660
802067ec:      	add	a1, a1, sp
802067ee:      	li	a2, 0x38
802067f2:      	sd	a3, 0x30(sp)
802067f4:      	sd	a4, 0x20(sp)
802067f6:      	sd	a5, 0x18(sp)
802067f8:      	sd	a6, 0x10(sp)
802067fa:      	auipc	ra, 0x3a
802067fe:      	jalr	0x65c(ra) <memcpy>
80206802:      	addi	a0, sp, 0x580
80206806:      	lui	a1, 0x1
80206808:      	addi	a1, a1, 0x1d8
8020680c:      	add	a1, a1, sp
8020680e:      	li	a2, 0x488
80206812:      	auipc	ra, 0x3a
80206816:      	jalr	0x644(ra) <memcpy>
8020681a:      	lw	a0, 0x8(s2)
8020681e:      	lh	a1, 0xc(s2)
80206822:      	sw	a0, 0x38(s7)
80206826:      	sh	a1, 0x3c(s7)
8020682a:      	sd	s1, 0x8(sp)
8020682c:      	sd	s1, 0x0(s11)
80206830:      	ld	a0, 0x40(sp)
80206832:      	sd	a0, 0x8(s11)
80206836:      	lui	a0, 0x1
80206838:      	addi	a0, a0, 0x660
8020683c:      	add	a1, sp, a0
80206840:      	li	a2, 0x38
80206844:      	addi	a0, sp, 0x7ff
80206848:      	addi	a0, a0, 0x3a9
8020684c:      	auipc	ra, 0x3a
80206850:      	jalr	0x60a(ra) <memcpy>
80206854:      	ld	s1, 0x38(sp)
80206856:      	sd	s1, 0x48(s11)
8020685a:      	lui	a0, 0x1
8020685c:      	addi	a0, a0, 0x1d8
80206860:      	add	a1, sp, a0
80206864:      	li	a2, 0x488
80206868:      	addi	a0, sp, 0x7ff
8020686c:      	addi	a0, a0, 0x3e9
80206870:      	auipc	ra, 0x3a
80206874:      	jalr	0x5e6(ra) <memcpy>
80206878:      	ld	a6, 0x10(sp)
8020687a:      	ld	a0, 0x30(sp)
8020687c:      	lh	a5, 0x8(s2)
80206880:      	lh	a1, 0xa(s2)
80206884:      	lh	a2, 0xc(s2)
80206888:      	sw	a0, 0x4d8(s11)
8020688c:      	ld	a3, 0x18(sp)
8020688e:      	sh	a3, 0x4dc(s11)
80206892:      	sb	s8, 0x4de(s11)
80206896:      	sb	s10, 0x4df(s11)
8020689a:      	sb	a6, 0x4e0(s11)
8020689e:      	ld	a3, 0x20(sp)
802068a0:      	sb	a3, 0x4e1(s11)
802068a4:      	andi	a3, s8, 0x1
802068a8:      	lui	a4, 0x1
802068aa:      	addi	a4, a4, 0x7a
802068ae:      	add	a4, a4, sp
802068b0:      	sh	a5, 0x0(a4)
802068b4:      	sh	a1, 0x2(a4)
802068b8:      	sh	a2, 0x4(a4)
802068bc:      	beqz	a3, 0x8020695e <.Lpcrel_hi372+0x19a>
802068be:      	bnez	s1, 0x8020695e <.Lpcrel_hi372+0x19a>
802068c0:      	andi	a1, s10, 0x1
802068c4:      	beqz	a1, 0x8020695e <.Lpcrel_hi372+0x19a>
802068c6:      	andi	a1, a6, 0x1
802068ca:      	beqz	a1, 0x8020695e <.Lpcrel_hi372+0x19a>
802068cc:      	li	a0, 0x40
802068d0:      	ld	a4, 0xd0(sp)
802068d2:      	bltu	a4, a0, 0x802068da <.Lpcrel_hi372+0x116>
802068d6:      	li	a4, 0x40
802068da:      	addi	a0, sp, 0x7ff
802068de:      	addi	a0, a0, 0x399
802068e2:      	lui	a1, 0x1
802068e4:      	addi	a1, a1, 0x1b0
802068e8:      	add	a1, a1, sp
802068ea:      	ld	a2, 0xe0(sp)
802068ec:      	mv	a3, s6
802068ee:      	auipc	ra, 0x8
802068f2:      	jalr	0x1b4(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec21write_argv_block_with>
802068f6:      	ld	s8, 0x1f8(sp)
802068f8:      	ld	s10, 0x1e8(sp)
802068fa:      	li	s2, 0xff
802068fe:      	beqz	a0, 0x802069e4 <.Lpcrel_hi372+0x220>
80206900:      	mv	a0, tp
80206902:      	sltiu	a1, a0, 0x8
80206906:      	neg	a1, a1
8020690a:      	and	a0, a0, a1
8020690c:      	li	a1, 0x158
80206910:      	mul	a1, a0, a1
80206914:      	lui	a2, 0x2
80206916:      	addi	a2, a2, 0x6a0
8020691a:      	add	a2, a2, sp
8020691c:      	sd	a0, 0x0(a2)
8020691e:      	ld	a0, 0x220(sp)
80206922:      	add	a1, a1, a0
80206924:      	lw	a0, 0x150(a1)
80206928:      	fence	r, rw
8020692c:      	beqz	a0, 0x80206932 <.Lpcrel_hi372+0x16e>
8020692e:      	j	0x80208b30 <.Lpcrel_hi332+0x18>
80206932:      	addi	s1, s6, 0x1
80206936:      	lui	a0, 0x1
80206938:      	addi	a0, a0, 0x1d8
8020693c:      	add	a0, a0, sp
8020693e:      	auipc	ra, 0x10
80206942:      	jalr	0x18a(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80206946:      	lbu	a0, 0x658(s11)
8020694a:      	bne	a0, s4, 0x802069f8 <.Lpcrel_hi372+0x234>
8020694e:      	auipc	ra, 0x10
80206952:      	jalr	0x2cc(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80206956:      	j	0x80206936 <.Lpcrel_hi372+0x172>
80206958:      	li	s1, 0x8
8020695a:      	j	0x80205c6c <.Lpcrel_hi401+0xf0>
8020695e:      	addi	a1, sp, 0x7ff
80206962:      	addi	a1, a1, 0x3e9
80206966:      	auipc	ra, 0x2f
8020696a:      	jalr	0x460(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv6410init_pages12release_with>
8020696e:      	li	a3, 0x3
80206970:      	ld	a0, 0x138(sp)
80206972:      	ld	a1, 0x188(sp)
80206974:      	ld	a2, 0x140(sp)
80206976:      	li	a4, 0x0
80206978:      	li	s1, 0x3
8020697a:      	auipc	ra, 0xffffb
8020697e:      	jalr	0x4fe(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn9reply_msg>
80206982:      	ld	s8, 0x1f8(sp)
80206984:      	ld	s10, 0x1e8(sp)
80206986:      	j	0x802058f8 <.Lpcrel_hi345+0x3a>
8020698a:      	li	a3, 0x2
8020698c:      	mv	a0, s0
8020698e:      	li	a1, 0x0
80206990:      	ld	a2, 0x120(sp)
80206992:      	li	a4, 0x0
80206994:      	auipc	ra, 0x2c
80206998:      	jalr	0xa8(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine9lifecycleINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE6retypeCs5RlLUJYNp1_19vifast_plat_riscv64>
8020699c:      	mv	s3, a0
8020699e:      	andi	a0, a0, 0x1
802069a0:      	ld	s10, 0x1e8(sp)
802069a2:      	bnez	a0, 0x802069bc <.Lpcrel_hi372+0x1f8>
802069a4:      	srli	s1, s3, 0x20
802069a8:      	sext.w	s1, s1
802069aa:      	mv	a0, s0
802069ac:      	mv	a1, s1
802069ae:      	auipc	ra, 0x1d
802069b2:      	jalr	-0xae(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE7cap_objCs5RlLUJYNp1_19vifast_plat_riscv64>
802069b6:      	mv	s3, a0
802069b8:      	andi	a0, a0, 0x1
802069ba:      	beqz	a0, 0x80206a92 <.Lpcrel_hi354+0x78>
802069bc:      	srli	s1, s3, 0x8
802069c0:      	zext.b	s0, s1
802069c4:      	lui	a0, 0x2
802069c6:      	addi	a0, a0, 0x6c0
802069ca:      	add	a0, a0, sp
802069cc:      	auipc	ra, 0xffffa
802069d0:      	jalr	0x4c8(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
802069d4:      	lui	s3, 0x10
802069d6:      	addi	s3, s3, -0x1
802069d8:      	bne	s0, s2, 0x80205c82 <.Lpcrel_hi401+0x106>
802069dc:      	li	a1, 0x0
802069de:      	li	a2, 0x1
802069e0:      	j	0x80205c9e <.Lpcrel_hi403+0x12>
802069e4:      	ld	a0, 0x30(sp)
802069e6:      	addi	a1, sp, 0x7ff
802069ea:      	addi	a1, a1, 0x3e9
802069ee:      	auipc	ra, 0x2f
802069f2:      	jalr	0x3d8(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv6410init_pages12release_with>
802069f6:      	j	0x80206502 <.Lpcrel_hi341+0xc6>
802069f8:      	addi	a4, s11, 0x600
802069fc:      	ld	a0, 0x40(a4)
802069fe:      	ld	a1, 0x48(a4)
80206a00:      	ld	a2, 0x50(a4)
80206a02:      	ld	a3, 0x58(a4)
80206a04:      	mv	a4, s7
80206a06:      	sd	a0, 0x0(a4)
80206a08:      	sd	a1, 0x8(a4)
80206a0a:      	sd	a2, 0x10(a4)
80206a0c:      	sd	a3, 0x18(a4)
80206a0e:      	ld	s6, 0x140(s8)
80206a12:      	fence	r, rw
80206a16:      	bnez	s6, 0x80206a22 <.Lpcrel_hi354+0x8>

0000000080206a1a <.Lpcrel_hi354>:
80206a1a:      	auipc	s6, 0x112
80206a1e:      	addi	s6, s6, 0x5e6
80206a22:      	rdtime	a0
80206a26:      	li	a1, 0x64
80206a2a:      	mul	a1, a0, a1
80206a2e:      	mv	a0, s6
80206a30:      	auipc	ra, 0x10
80206a34:      	jalr	0x13e(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80206a38:      	mv	a0, tp
80206a3a:      	li	a1, 0x7
80206a3c:      	bltu	a0, a1, 0x80206a42 <.Lpcrel_hi354+0x28>
80206a40:      	li	a0, 0x7
80206a42:      	ld	a1, 0x218(sp)
80206a46:      	add	a4, s6, a1
80206a4a:      	ld	a2, 0x0(a4)
80206a4c:      	lui	a3, 0x10
80206a4e:      	addi	a3, a3, -0x1
80206a50:      	and	a2, a2, a3
80206a52:      	ld	a1, 0xd8(sp)
80206a54:      	bgeu	a0, a2, 0x80206a5c <.Lpcrel_hi354+0x42>
80206a58:      	sh	a0, 0x3c(a4)
80206a5c:      	li	a3, 0x2
80206a5e:      	mv	a0, s6
80206a60:      	mv	a2, s3
80206a62:      	li	a4, 0x0
80206a64:      	auipc	ra, 0x2c
80206a68:      	jalr	-0x28(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine9lifecycleINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE6retypeCs5RlLUJYNp1_19vifast_plat_riscv64>
80206a6c:      	andi	a1, a0, 0x1
80206a70:      	bnez	a1, 0x80206a8c <.Lpcrel_hi354+0x72>
80206a72:      	sd	s1, 0xd0(sp)
80206a74:      	srli	s1, a0, 0x20
80206a78:      	sext.w	s1, s1
80206a7a:      	mv	a0, s6
80206a7c:      	mv	a1, s1
80206a7e:      	auipc	ra, 0x1d
80206a82:      	jalr	-0x17e(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE7cap_objCs5RlLUJYNp1_19vifast_plat_riscv64>
80206a86:      	andi	a1, a0, 0x1
80206a8a:      	beqz	a1, 0x80206ad4 <.Lpcrel_hi354+0xba>
80206a8c:      	mv	s0, a0
80206a8e:      	lui	s6, 0x2
80206a90:      	j	0x80206ca4 <.Lpcrel_hi354+0x28a>
80206a92:      	li	a0, 0x5
80206a94:      	sb	a0, 0x0(s8)
80206a98:      	li	a2, 0x2a
80206a9c:      	mv	a0, s0
80206a9e:      	ld	a1, 0x120(sp)
80206aa0:      	mv	a3, s1
80206aa2:      	auipc	ra, 0x8
80206aa6:      	jalr	0x498(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec9place_cap>
80206aaa:      	mv	s1, a0
80206aac:      	zext.b	a0, a0
80206ab0:      	bne	a0, s2, 0x80205c6e <.Lpcrel_hi401+0xf2>
80206ab4:      	li	a3, 0x3
80206ab6:      	mv	a0, s0
80206ab8:      	li	a1, 0x0
80206aba:      	ld	s1, 0x120(sp)
80206abc:      	mv	a2, s1
80206abe:      	li	a4, 0x0
80206ac0:      	auipc	ra, 0x2c
80206ac4:      	jalr	-0x84(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine9lifecycleINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE6retypeCs5RlLUJYNp1_19vifast_plat_riscv64>
80206ac8:      	andi	a1, a0, 0x1
80206acc:      	beqz	a1, 0x80206dbe <.Lpcrel_hi367+0x80>
80206ad0:      	mv	s3, a0
80206ad2:      	j	0x802069bc <.Lpcrel_hi372+0x1f8>
80206ad4:      	sd	a0, 0x38(sp)
80206ad6:      	mv	a0, s6
80206ad8:      	mv	a1, s3
80206ada:      	ld	a2, 0xc8(sp)
80206adc:      	mv	a3, s1
80206ade:      	auipc	ra, 0xffffb
80206ae2:      	jalr	0x24a(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn5place>
80206ae6:      	zext.b	a1, a0
80206aea:      	beq	a1, s2, 0x80206af2 <.Lpcrel_hi354+0xd8>
80206aee:      	lui	s6, 0x2
80206af0:      	j	0x80206c9c <.Lpcrel_hi354+0x282>
80206af2:      	li	a3, 0x3
80206af4:      	mv	a0, s6
80206af6:      	ld	a1, 0xd8(sp)
80206af8:      	mv	a2, s3
80206afa:      	li	a4, 0x0
80206afc:      	auipc	ra, 0x2c
80206b00:      	jalr	-0xc0(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine9lifecycleINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE6retypeCs5RlLUJYNp1_19vifast_plat_riscv64>
80206b04:      	andi	a1, a0, 0x1
80206b08:      	bnez	a1, 0x80206a8c <.Lpcrel_hi354+0x72>
80206b0a:      	lui	a1, 0x1
80206b0c:      	addi	a1, a1, 0x660
80206b10:      	add	s1, sp, a1
80206b14:      	srai	a3, a0, 0x20
80206b18:      	mv	a0, s6
80206b1a:      	mv	a1, s3
80206b1c:      	ld	a2, 0xc0(sp)
80206b1e:      	auipc	ra, 0xffffb
80206b22:      	jalr	0x20a(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn5place>
80206b26:      	zext.b	a1, a0
80206b2a:      	li	s7, 0xff
80206b2e:      	bne	a1, s2, 0x80206c80 <.Lpcrel_hi354+0x266>
80206b32:      	lui	a0, 0x2
80206b34:      	addi	a0, a0, 0x6a0
80206b38:      	add	a0, a0, sp
80206b3a:      	li	a1, 0x1
80206b3c:      	sd	a1, 0x8(a0)
80206b3e:      	li	a1, 0x14
80206b40:      	sd	a1, 0x10(a0)
80206b42:      	sw	s3, 0x18(a0)
80206b46:      	sd	zero, 0x40(s1)
80206b4a:      	lui	a0, 0x2
80206b4c:      	addi	a0, a0, 0x6a8
80206b50:      	add	a3, sp, a0
80206b54:      	lui	a0, 0x1
80206b56:      	addi	a0, a0, 0x6a0
80206b5a:      	add	a4, sp, a0
80206b5e:      	mv	a0, s6
80206b60:      	ld	a1, 0xc8(sp)
80206b62:      	mv	a2, s3
80206b64:      	auipc	ra, 0x2c
80206b68:      	jalr	0x3ba(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE29tcb_configure_with_ipc_bufferCs5RlLUJYNp1_19vifast_plat_riscv64>
80206b6c:      	zext.b	a1, a0
80206b70:      	bne	a1, s7, 0x80206c80 <.Lpcrel_hi354+0x266>
80206b74:      	mv	a0, s6
80206b76:      	ld	a1, 0xc8(sp)
80206b78:      	mv	a2, s3
80206b7a:      	ld	a3, 0x118(sp)
80206b7c:      	ld	a4, 0x110(sp)
80206b7e:      	auipc	ra, 0xffffb
80206b82:      	jalr	-0x386(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE16tcb_set_fault_epCscopu1BiSp6p_19vifast_kbin_riscv64>
80206b86:      	zext.b	a1, a0
80206b8a:      	bne	a1, s7, 0x80206c80 <.Lpcrel_hi354+0x266>
80206b8e:      	mv	s2, tp
80206b90:      	li	a0, 0x7
80206b92:      	bltu	s2, a0, 0x80206b98 <.Lpcrel_hi354+0x17e>
80206b96:      	li	s2, 0x7
80206b98:      	fence	rw, rw
80206b9c:      	ld	a0, 0x1f8(sp)
80206b9e:      	ld	a0, 0x1f0(a0)
80206ba2:      	li	a1, 0x1
80206ba4:      	sll	s1, a1, s2
80206ba8:      	fence	r, rw
80206bac:      	mv	a3, s1
80206bae:      	beqz	a0, 0x80206bb2 <.Lpcrel_hi354+0x198>
80206bb0:      	mv	a3, a0
80206bb2:      	mv	a0, s6
80206bb4:      	ld	a1, 0xc8(sp)
80206bb6:      	mv	a2, s3
80206bb8:      	auipc	ra, 0xffffb
80206bbc:      	jalr	-0x4bc(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE16tcb_set_affinityCscopu1BiSp6p_19vifast_kbin_riscv64>
80206bc0:      	zext.b	a1, a0
80206bc4:      	bne	a1, s7, 0x80206c80 <.Lpcrel_hi354+0x266>
80206bc8:      	mv	a0, s6
80206bca:      	ld	a1, 0xc8(sp)
80206bcc:      	mv	a2, s3
80206bce:      	mv	a3, s2
80206bd0:      	auipc	ra, 0xffffb
80206bd4:      	jalr	-0x6be(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE12tcb_set_homeCscopu1BiSp6p_19vifast_kbin_riscv64>
80206bd8:      	zext.b	a1, a0
80206bdc:      	bne	a1, s7, 0x80206c80 <.Lpcrel_hi354+0x266>
80206be0:      	mv	a0, s6
80206be2:      	ld	a1, 0xc8(sp)
80206be4:      	mv	a2, s3
80206be6:      	mv	a3, s1
80206be8:      	auipc	ra, 0xffffb
80206bec:      	jalr	-0x4ec(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE16tcb_set_affinityCscopu1BiSp6p_19vifast_kbin_riscv64>
80206bf0:      	zext.b	a1, a0
80206bf4:      	bne	a1, s7, 0x80206c80 <.Lpcrel_hi354+0x266>
80206bf8:      	li	a1, 0x6
80206bfa:      	li	a5, 0x8
80206bfc:      	mv	a0, s6
80206bfe:      	mv	a2, s3
80206c00:      	ld	a3, 0xc0(sp)
80206c02:      	mv	a4, s3
80206c04:      	ld	a6, 0x68(sp)
80206c06:      	auipc	ra, 0xffffb
80206c0a:      	jalr	-0x35e(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE23sched_control_configureCscopu1BiSp6p_19vifast_kbin_riscv64>
80206c0e:      	zext.b	a1, a0
80206c12:      	bne	a1, s7, 0x80206c80 <.Lpcrel_hi354+0x266>
80206c16:      	li	a0, 0x1
80206c18:      	lui	a1, 0x1
80206c1a:      	addi	a1, a1, 0x660
80206c1e:      	add	a1, a1, sp
80206c20:      	sd	a0, 0x40(a1)
80206c22:      	ld	a0, 0xc0(sp)
80206c24:      	sd	a0, 0x48(a1)
80206c26:      	sw	s3, 0x50(a1)
80206c2a:      	lui	a0, 0x1
80206c2c:      	addi	a0, a0, 0x6a0
80206c30:      	add	a3, sp, a0
80206c34:      	mv	a0, s6
80206c36:      	ld	a1, 0xc8(sp)
80206c38:      	mv	a2, s3
80206c3a:      	auipc	ra, 0xffffb
80206c3e:      	jalr	-0x644(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE16set_sched_paramsCscopu1BiSp6p_19vifast_kbin_riscv64>
80206c42:      	zext.b	a1, a0
80206c46:      	bne	a1, s7, 0x80206c80 <.Lpcrel_hi354+0x266>
80206c4a:      	li	a3, 0x5
80206c4c:      	li	a4, 0xa
80206c4e:      	mv	a0, s6
80206c50:      	ld	a1, 0xc8(sp)
80206c52:      	mv	a2, s3
80206c54:      	auipc	ra, 0x28
80206c58:      	jalr	-0x77c(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE16tcb_set_priorityCs5RlLUJYNp1_19vifast_plat_riscv64>
80206c5c:      	zext.b	a1, a0
80206c60:      	bne	a1, s7, 0x80206c80 <.Lpcrel_hi354+0x266>
80206c64:      	ld	a0, 0x38(sp)
80206c66:      	srli	s8, a0, 0x20
80206c6a:      	sext.w	a1, s8
80206c6e:      	mv	a0, s6
80206c70:      	auipc	ra, 0x22
80206c74:      	jalr	-0x71e(ra) <_RNvMs_NtCsOumGHrL1FS_11vifast_core11state_writeINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE9start_tcbCs5RlLUJYNp1_19vifast_plat_riscv64>
80206c78:      	zext.b	a1, a0
80206c7c:      	beq	a1, s7, 0x80206f9c <.Lpcrel_hi367+0x25e>
80206c80:      	ld	s8, 0x1f8(sp)
80206c82:      	ld	s10, 0x1e8(sp)
80206c84:      	lui	s6, 0x2
80206c86:      	li	s2, 0xff
80206c8a:      	lui	a1, 0x1
80206c8c:      	addi	a1, a1, 0x660
80206c90:      	add	s7, sp, a1
80206c94:      	addi	s11, sp, 0x7ff
80206c98:      	addi	s11, s11, 0x399
80206c9c:      	zext.b	a0, a0
80206ca0:      	slli	s0, a0, 0x8
80206ca4:      	lui	a0, 0x1
80206ca6:      	addi	a0, a0, 0x660
80206caa:      	add	a0, a0, sp
80206cac:      	auipc	ra, 0xffffa
80206cb0:      	jalr	0x1e8(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80206cb4:      	ld	a0, 0x30(sp)
80206cb6:      	addi	a1, sp, 0x7ff
80206cba:      	addi	a1, a1, 0x3e9
80206cbe:      	auipc	ra, 0x2f
80206cc2:      	jalr	0x108(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv6410init_pages12release_with>
80206cc6:      	mv	a0, tp
80206cc8:      	sltiu	a1, a0, 0x8
80206ccc:      	neg	a1, a1
80206cd0:      	and	a0, a0, a1
80206cd2:      	li	a1, 0x158
80206cd6:      	mul	a1, a0, a1
80206cda:      	lui	a2, 0x2
80206cdc:      	addi	a2, a2, 0x6a0
80206ce0:      	add	a2, a2, sp
80206ce2:      	sd	a0, 0x8(a2)
80206ce4:      	ld	a0, 0x220(sp)
80206ce8:      	add	a1, a1, a0
80206cea:      	lw	a0, 0x150(a1)
80206cee:      	fence	r, rw
80206cf2:      	beqz	a0, 0x80206cf8 <.Lpcrel_hi354+0x2de>
80206cf4:      	j	0x80208b64 <.Lpcrel_hi353+0x10>
80206cf8:      	ld	a0, 0x70(sp)
80206cfa:      	and	s0, s0, a0
80206cfc:      	lui	a0, 0x1
80206cfe:      	addi	a0, a0, 0x6a0
80206d02:      	add	a0, a0, sp
80206d04:      	auipc	ra, 0x10
80206d08:      	jalr	-0x23c(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80206d0c:      	lbu	a0, 0x58(s7)
80206d10:      	bne	a0, s4, 0x80206d1e <.Lpcrel_hi354+0x304>
80206d14:      	auipc	ra, 0x10
80206d18:      	jalr	-0xfa(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80206d1c:      	j	0x80206cfc <.Lpcrel_hi354+0x2e2>
80206d1e:      	mv	a4, s7
80206d20:      	ld	a0, 0x40(a4)
80206d22:      	ld	a1, 0x48(a4)
80206d24:      	ld	a2, 0x50(a4)
80206d26:      	ld	a3, 0x58(a4)
80206d28:      	addi	a4, s11, 0x600
80206d2c:      	sd	a0, 0x40(a4)
80206d2e:      	sd	a1, 0x48(a4)
80206d30:      	sd	a2, 0x50(a4)
80206d32:      	sd	a3, 0x58(a4)
80206d34:      	ld	s1, 0x140(s8)
80206d38:      	fence	r, rw
80206d3c:      	bnez	s1, 0x80206d46 <.Lpcrel_hi367+0x8>

0000000080206d3e <.Lpcrel_hi367>:
80206d3e:      	auipc	s1, 0x112
80206d42:      	addi	s1, s1, 0x2c2
80206d46:      	rdtime	a0
80206d4a:      	li	a1, 0x64
80206d4e:      	mul	a1, a0, a1
80206d52:      	mv	a0, s1
80206d54:      	auipc	ra, 0x10
80206d58:      	jalr	-0x1e6(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80206d5c:      	mv	a0, tp
80206d5e:      	li	a1, 0x7
80206d60:      	bltu	a0, a1, 0x80206d66 <.Lpcrel_hi367+0x28>
80206d64:      	li	a0, 0x7
80206d66:      	ld	a1, 0x218(sp)
80206d6a:      	add	a1, a1, s1
80206d6c:      	ld	a2, 0x0(a1)
80206d6e:      	lui	a3, 0x10
80206d70:      	addi	a3, a3, -0x1
80206d72:      	and	a2, a2, a3
80206d74:      	ld	a4, 0xd8(sp)
80206d76:      	bgeu	a0, a2, 0x80206d7e <.Lpcrel_hi367+0x40>
80206d7a:      	sh	a0, 0x3c(a1)
80206d7e:      	lui	a0, 0x1
80206d80:      	addi	a0, a0, 0x660
80206d84:      	add	a0, a0, sp
80206d86:      	li	a3, 0x1
80206d88:      	mv	a1, s1
80206d8a:      	mv	a2, s3
80206d8c:      	auipc	ra, 0x29
80206d90:      	jalr	-0x4da(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine9lifecycleINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE6revokeCs5RlLUJYNp1_19vifast_plat_riscv64>
80206d94:      	lui	a0, 0x1
80206d96:      	addi	a0, a0, 0x1d8
80206d9a:      	add	a0, a0, sp
80206d9c:      	auipc	ra, 0xffffa
80206da0:      	jalr	0xf8(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80206da4:      	li	a0, 0x1
80206da6:      	slli	a0, a0, 0xb
80206da8:      	beq	s0, a0, 0x80206db0 <.Lpcrel_hi367+0x72>
80206dac:      	li	s1, 0x3
80206dae:      	j	0x80206db2 <.Lpcrel_hi367+0x74>
80206db0:      	li	s1, 0x9
80206db2:      	lui	s3, 0x10
80206db4:      	addi	s3, s3, -0x1
80206db6:      	ld	a2, 0x140(sp)
80206db8:      	ld	a1, 0x188(sp)
80206dba:      	ld	a0, 0x138(sp)
80206dbc:      	j	0x8020671c <.Lpcrel_hi350+0x19a>
80206dbe:      	li	a1, 0x6
80206dc0:      	sb	a1, 0x0(s8)
80206dc4:      	srai	a3, a0, 0x20
80206dc8:      	li	a2, 0x2c
80206dcc:      	mv	a0, s0
80206dce:      	mv	a1, s1
80206dd0:      	auipc	ra, 0x8
80206dd4:      	jalr	0x16a(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_exec9place_cap>
80206dd8:      	mv	s1, a0
80206dda:      	zext.b	a0, a0
80206dde:      	beq	a0, s2, 0x80206de6 <.Lpcrel_hi367+0xa8>
80206de2:      	j	0x80205c6e <.Lpcrel_hi401+0xf2>
80206de6:      	li	a0, 0x7
80206de8:      	sb	a0, 0x0(s8)
80206dec:      	li	a0, 0x1
80206dee:      	mv	a1, s7
80206df0:      	sd	a0, 0x0(a1)
80206df2:      	li	a0, 0x14
80206df4:      	sd	a0, 0x8(a1)
80206df6:      	ld	a2, 0x120(sp)
80206df8:      	sw	a2, 0x10(a1)
80206dfa:      	sd	zero, 0x0(s11)
80206dfe:      	li	a1, 0x2a
80206e02:      	lui	a0, 0x1
80206e04:      	addi	a0, a0, 0x660
80206e08:      	add	a3, sp, a0
80206e0c:      	addi	a4, sp, 0x7ff
80206e10:      	addi	a4, a4, 0x399
80206e14:      	mv	a0, s0
80206e16:      	auipc	ra, 0x2c
80206e1a:      	jalr	0x108(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE29tcb_configure_with_ipc_bufferCs5RlLUJYNp1_19vifast_plat_riscv64>
80206e1e:      	mv	s1, a0
80206e20:      	zext.b	a0, a0
80206e24:      	li	a1, 0xff
80206e28:      	bne	a0, a1, 0x80206f48 <.Lpcrel_hi367+0x20a>
80206e2c:      	mv	s6, tp
80206e2e:      	li	a0, 0x7
80206e30:      	bltu	s6, a0, 0x80206e36 <.Lpcrel_hi367+0xf8>
80206e34:      	li	s6, 0x7
80206e36:      	fence	rw, rw
80206e3a:      	ld	a0, 0x1f8(sp)
80206e3c:      	ld	a0, 0x1f0(a0)
80206e40:      	li	a1, 0x1
80206e42:      	sll	s2, a1, s6
80206e46:      	fence	r, rw
80206e4a:      	mv	a3, s2
80206e4c:      	beqz	a0, 0x80206e50 <.Lpcrel_hi367+0x112>
80206e4e:      	mv	a3, a0
80206e50:      	li	a1, 0x2a
80206e54:      	mv	a0, s0
80206e56:      	ld	a2, 0x120(sp)
80206e58:      	auipc	ra, 0xffffb
80206e5c:      	jalr	-0x75c(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE16tcb_set_affinityCscopu1BiSp6p_19vifast_kbin_riscv64>
80206e60:      	mv	s1, a0
80206e62:      	zext.b	a0, a0
80206e66:      	li	a1, 0xff
80206e6a:      	bne	a0, a1, 0x80206f48 <.Lpcrel_hi367+0x20a>
80206e6e:      	li	a1, 0x2a
80206e72:      	mv	a0, s0
80206e74:      	ld	a2, 0x120(sp)
80206e76:      	mv	a3, s6
80206e78:      	auipc	ra, 0xffffa
80206e7c:      	jalr	0x69a(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE12tcb_set_homeCscopu1BiSp6p_19vifast_kbin_riscv64>
80206e80:      	mv	s1, a0
80206e82:      	zext.b	a0, a0
80206e86:      	li	a1, 0xff
80206e8a:      	bne	a0, a1, 0x80206f48 <.Lpcrel_hi367+0x20a>
80206e8e:      	li	a1, 0x2a
80206e92:      	mv	a0, s0
80206e94:      	ld	a2, 0x120(sp)
80206e96:      	mv	a3, s2
80206e98:      	auipc	ra, 0xffffb
80206e9c:      	jalr	-0x79c(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE16tcb_set_affinityCscopu1BiSp6p_19vifast_kbin_riscv64>
80206ea0:      	mv	s1, a0
80206ea2:      	zext.b	a0, a0
80206ea6:      	li	a1, 0xff
80206eaa:      	bne	a0, a1, 0x80206f48 <.Lpcrel_hi367+0x20a>
80206eae:      	ld	a0, 0x1f8(sp)
80206eb0:      	li	a1, 0x8
80206eb2:      	sb	a1, 0x0(a0)
80206eb6:      	li	a1, 0x6
80206eb8:      	li	a3, 0x2c
80206ebc:      	li	a5, 0x8
80206ebe:      	mv	a0, s0
80206ec0:      	ld	a2, 0x120(sp)
80206ec2:      	mv	a4, a2
80206ec4:      	ld	a6, 0x68(sp)
80206ec6:      	auipc	ra, 0xffffb
80206eca:      	jalr	-0x61e(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE23sched_control_configureCscopu1BiSp6p_19vifast_kbin_riscv64>
80206ece:      	mv	s1, a0
80206ed0:      	zext.b	a0, a0
80206ed4:      	li	a1, 0xff
80206ed8:      	bne	a0, a1, 0x80206f48 <.Lpcrel_hi367+0x20a>
80206edc:      	ld	a0, 0x1f8(sp)
80206ede:      	li	a1, 0x9
80206ee0:      	sb	a1, 0x0(a0)
80206ee4:      	li	a0, 0x1
80206ee6:      	addi	a1, sp, 0x7ff
80206eea:      	addi	a1, a1, 0x399
80206eee:      	sd	a0, 0x0(a1)
80206ef0:      	li	a0, 0x2c
80206ef4:      	sd	a0, 0x8(a1)
80206ef6:      	ld	a2, 0x120(sp)
80206ef8:      	sw	a2, 0x10(a1)
80206efa:      	li	a1, 0x2a
80206efe:      	addi	a3, sp, 0x7ff
80206f02:      	addi	a3, a3, 0x399
80206f06:      	mv	a0, s0
80206f08:      	auipc	ra, 0xffffa
80206f0c:      	jalr	0x6ee(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE16set_sched_paramsCscopu1BiSp6p_19vifast_kbin_riscv64>
80206f10:      	mv	s1, a0
80206f12:      	zext.b	a0, a0
80206f16:      	li	a1, 0xff
80206f1a:      	bne	a0, a1, 0x80206f48 <.Lpcrel_hi367+0x20a>
80206f1e:      	ld	a0, 0x1f8(sp)
80206f20:      	li	a1, 0xa
80206f22:      	sb	a1, 0x0(a0)
80206f26:      	li	a1, 0x2a
80206f2a:      	li	a3, 0x5
80206f2c:      	li	a4, 0xa
80206f2e:      	mv	a0, s0
80206f30:      	ld	a2, 0x120(sp)
80206f32:      	auipc	ra, 0x27
80206f36:      	jalr	0x5a6(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE16tcb_set_priorityCs5RlLUJYNp1_19vifast_plat_riscv64>
80206f3a:      	mv	s1, a0
80206f3c:      	zext.b	a0, a0
80206f40:      	li	a1, 0xff
80206f44:      	beq	a0, a1, 0x80206f64 <.Lpcrel_hi367+0x226>
80206f48:      	ld	s8, 0x1f8(sp)
80206f4a:      	ld	s10, 0x1e8(sp)
80206f4c:      	lui	s6, 0x2
80206f4e:      	lui	a0, 0x1
80206f50:      	addi	a0, a0, 0x660
80206f54:      	add	s7, sp, a0
80206f58:      	addi	s11, sp, 0x7ff
80206f5c:      	addi	s11, s11, 0x399
80206f60:      	j	0x80205c6e <.Lpcrel_hi401+0xf2>
80206f64:      	srli	a1, s3, 0x20
80206f68:      	sext.w	a1, a1
80206f6a:      	mv	a0, s0
80206f6c:      	auipc	ra, 0x21
80206f70:      	jalr	0x5e6(ra) <_RNvMs_NtCsOumGHrL1FS_11vifast_core11state_writeINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE9start_tcbCs5RlLUJYNp1_19vifast_plat_riscv64>
80206f74:      	mv	s1, a0
80206f76:      	zext.b	a0, a0
80206f7a:      	ld	s8, 0x1f8(sp)
80206f7c:      	lui	s6, 0x2
80206f7e:      	li	a1, 0xff
80206f82:      	lui	a2, 0x1
80206f84:      	addi	a2, a2, 0x660
80206f88:      	add	s7, sp, a2
80206f8c:      	addi	s11, sp, 0x7ff
80206f90:      	addi	s11, s11, 0x399
80206f94:      	beq	a0, a1, 0x802066f4 <.Lpcrel_hi350+0x172>
80206f98:      	j	0x80205c6c <.Lpcrel_hi401+0xf0>
80206f9c:      	lui	a0, 0x1
80206f9e:      	addi	a0, a0, 0x660
80206fa2:      	add	a0, a0, sp
80206fa4:      	auipc	ra, 0xffffa
80206fa8:      	jalr	-0x110(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80206fac:      	ld	a0, 0x108(sp)
80206fae:      	sltiu	a0, a0, 0x10
80206fb2:      	li	a1, 0x10
80206fb4:      	ld	s6, 0xe0(sp)
80206fb6:      	sub	a1, a1, s6
80206fba:      	neg	a2, a0
80206fbe:      	and	a2, a2, a1
80206fc0:      	lui	a0, 0x1
80206fc2:      	addi	a0, a0, 0x6a0
80206fc6:      	add	a0, a0, sp
80206fc8:      	add	a0, a0, s6
80206fca:      	li	a1, 0x0
80206fcc:      	auipc	ra, 0x3a
80206fd0:      	jalr	0x3d0(ra) <memset>
80206fd4:      	lui	a0, 0x1
80206fd6:      	addi	a0, a0, 0x6a0
80206fda:      	add	a0, a0, sp
80206fdc:      	lui	a1, 0x1
80206fde:      	addi	a1, a1, 0x1b0
80206fe2:      	add	a1, a1, sp
80206fe4:      	mv	a2, s6
80206fe6:      	auipc	ra, 0x3a
80206fea:      	jalr	-0x190(ra) <memcpy>
80206fee:      	li	a0, 0x640
80206ff2:      	mul	s1, s0, a0
80206ff6:      	addi	s11, sp, 0x7ff
80206ffa:      	addi	s11, s11, 0x399
80206ffe:      	ld	a0, 0x4d0(s11)
80207002:      	sd	a0, 0x118(sp)
80207004:      	ld	a0, 0x120(sp)
80207006:      	add	s1, s1, a0
80207008:      	ld	s3, 0x28(sp)
8020700a:      	sd	s3, 0x120(s1)
8020700e:      	ld	a0, 0xc8(sp)
80207010:      	sd	a0, 0x128(s1)
80207014:      	ld	a0, 0xc0(sp)
80207016:      	sd	a0, 0x130(s1)
8020701a:      	ld	a0, 0xd8(sp)
8020701c:      	sd	a0, 0x138(s1)
80207020:      	sd	zero, 0x140(s1)
80207024:      	sd	zero, 0x148(s1)
80207028:      	lui	a0, 0x40100
8020702c:      	sd	a0, 0x150(s1)
80207030:      	addi	a0, s1, 0x158
80207034:      	li	a2, 0x38
80207038:      	li	a1, 0x0
8020703a:      	auipc	ra, 0x3a
8020703e:      	jalr	0x362(ra) <memset>
80207042:      	ld	a0, 0x98(sp)
80207044:      	sd	a0, 0x190(s1)
80207048:      	addi	a0, s1, 0x198
8020704c:      	li	a2, 0xa8
80207050:      	li	a1, 0x0
80207052:      	auipc	ra, 0x3a
80207056:      	jalr	0x34a(ra) <memset>
8020705a:      	ld	s2, 0x40(sp)
8020705c:      	sd	s2, 0x240(s1)
80207060:      	sd	zero, 0x248(s1)
80207064:      	sd	zero, 0x250(s1)
80207068:      	sd	zero, 0x258(s1)
8020706c:      	sd	s3, 0x260(s1)
80207070:      	ld	a0, 0x8(sp)
80207072:      	sd	a0, 0x268(s1)
80207076:      	sd	s2, 0x270(s1)
8020707a:      	addi	a0, s1, 0x278
8020707e:      	lui	a1, 0x2
80207080:      	addi	a1, a1, 0x6c0
80207084:      	add	a1, a1, sp
80207086:      	li	a2, 0x38
8020708a:      	auipc	ra, 0x3a
8020708e:      	jalr	-0x234(ra) <memcpy>
80207092:      	sd	zero, 0x2b0(s1)
80207096:      	addi	a0, s1, 0x2b8
8020709a:      	addi	a1, sp, 0x580
8020709e:      	li	a2, 0x488
802070a2:      	auipc	ra, 0x3a
802070a6:      	jalr	-0x24c(ra) <memcpy>
802070aa:      	li	s3, 0x1
802070ac:      	lui	a0, 0x1
802070ae:      	addi	a0, a0, 0x660
802070b2:      	add	s7, sp, a0
802070b6:      	lh	a0, 0x38(s7)
802070ba:      	lh	a1, 0x3a(s7)
802070be:      	lh	a2, 0x3c(s7)
802070c2:      	ld	s10, 0x30(sp)
802070c4:      	sw	s10, 0x740(s1)
802070c8:      	ld	a3, 0x18(sp)
802070ca:      	sh	a3, 0x744(s1)
802070ce:      	li	a3, 0x101
802070d2:      	sh	a3, 0x746(s1)
802070d6:      	sb	s3, 0x748(s1)
802070da:      	ld	a3, 0x20(sp)
802070dc:      	sb	a3, 0x749(s1)
802070e0:      	sh	a0, 0x74a(s1)
802070e4:      	sh	a1, 0x74c(s1)
802070e8:      	sh	a2, 0x74e(s1)
802070ec:      	sh	zero, 0x750(s1)
802070f0:      	sw	s8, 0x758(s1)
802070f4:      	sb	zero, 0x75c(s1)
802070f8:      	ld	a0, 0x138(sp)
802070fa:      	ld	a1, 0x188(sp)
802070fc:      	ld	a2, 0x140(sp)
802070fe:      	li	a3, 0x0
80207100:      	mv	a4, s8
80207102:      	auipc	ra, 0xffffb
80207106:      	jalr	-0x28a(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn9reply_msg>
8020710a:      	lbu	a0, 0x49(s7)
8020710e:      	lbu	a1, 0x4a(s7)
80207112:      	lbu	a2, 0x4b(s7)
80207116:      	lbu	a3, 0x48(s7)
8020711a:      	slli	a0, a0, 0x8
8020711c:      	slli	a1, a1, 0x10
8020711e:      	slli	a2, a2, 0x18
80207120:      	lbu	a6, 0x4c(s7)
80207124:      	lbu	a5, 0x4d(s7)
80207128:      	lbu	s1, 0x4e(s7)
8020712c:      	lbu	a4, 0x4f(s7)
80207130:      	or	a0, a0, a3
80207132:      	or	a1, a1, a2
80207134:      	or	a7, a1, a0
80207138:      	slli	a5, a5, 0x8
8020713a:      	lbu	a1, 0x41(s7)
8020713e:      	slli	s1, s1, 0x10
80207140:      	slli	a4, a4, 0x18
80207142:      	or	a6, a5, a6
80207146:      	or	t0, a4, s1
8020714a:      	lbu	t1, 0x40(s7)
8020714e:      	lbu	t2, 0x42(s7)
80207152:      	lbu	s1, 0x43(s7)
80207156:      	slli	a1, a1, 0x8
80207158:      	lbu	a0, 0x44(s7)
8020715c:      	lbu	a2, 0x45(s7)
80207160:      	lbu	a4, 0x46(s7)
80207164:      	lbu	a3, 0x47(s7)
80207168:      	or	a5, t0, a6
8020716c:      	or	a1, a1, t1
80207170:      	slli	t2, t2, 0x10
80207172:      	slli	s1, s1, 0x18
80207174:      	or	s1, s1, t2
80207178:      	slli	a2, a2, 0x8
8020717a:      	slli	a4, a4, 0x10
8020717c:      	slli	a3, a3, 0x18
8020717e:      	or	a0, a0, a2
80207180:      	or	a3, a3, a4
80207182:      	or	a1, a1, s1
80207184:      	or	a0, a0, a3
80207186:      	slli	a5, a5, 0x20
80207188:      	slli	a0, a0, 0x20
8020718a:      	or	a2, a5, a7
8020718e:      	or	a0, a0, a1
80207190:      	sd	a0, 0x410(sp)
80207194:      	sd	a2, 0x418(sp)
80207198:      	ld	a0, 0x1b0(sp)
8020719a:      	auipc	ra, 0xffffa
8020719e:      	jalr	-0x3b0(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCs5aGneNl0xFg_11vifast_sync3mcs5GuardNtNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool4PoolEEB1l_>
802071a2:      	ld	a0, 0x410(sp)
802071a6:      	ld	a2, 0x418(sp)
802071aa:      	sd	s6, 0x20(s11)
802071ae:      	ld	a1, 0xd0(sp)
802071b0:      	mv	a3, s11
802071b2:      	sd	a1, 0x28(a3)
802071b4:      	ld	a1, 0x118(sp)
802071b6:      	sd	a1, 0x30(a3)
802071b8:      	ld	a1, 0x28(sp)
802071ba:      	sd	a1, 0x38(a3)
802071bc:      	addi	a1, sp, 0x7ff
802071c0:      	addi	a1, a1, 0x3a9
802071c4:      	sd	a0, 0x0(a1)
802071c6:      	sd	a2, 0x8(a1)
802071c8:      	ld	a0, 0x1f0(sp)
802071ca:      	sd	a0, 0x0(a3)
802071cc:      	sd	s2, 0x8(s11)
802071d0:      	ld	a0, 0xc8(sp)
802071d2:      	sd	a0, 0x40(a3)
802071d4:      	ld	a0, 0xc0(sp)
802071d6:      	sd	a0, 0x48(a3)
802071d8:      	sd	s0, 0x50(a3)
802071da:      	sw	s8, 0x58(s11)
802071de:      	sw	s10, 0x5c(s11)
802071e2:      	sb	s3, 0x60(s11)
802071e6:      	lui	a0, 0x1
802071e8:      	addi	a0, a0, 0x6a0
802071ec:      	add	a0, a0, sp
802071ee:      	mv	a2, s6
802071f0:      	auipc	ra, 0xc
802071f4:      	jalr	0x68a(ra) <_RNvNtNtCs7iMXh4TC98U_4core3str8converts9from_utf8>
802071f8:      	ld	a0, 0x40(s7)
802071fc:      	bnez	a0, 0x80207210 <.Lpcrel_hi355>
802071fe:      	lui	a0, 0x1
80207200:      	addi	a0, a0, 0x660
80207204:      	add	a1, sp, a0
80207208:      	ld	a0, 0x48(a1)
8020720a:      	ld	s3, 0x50(a1)
8020720e:      	j	0x80207218 <.Lpcrel_hi355+0x8>

0000000080207210 <.Lpcrel_hi355>:
80207210:      	auipc	a0, 0xba
80207214:      	addi	a0, a0, -0x238
80207218:      	ld	a1, 0x48(sp)
8020721a:      	addi	a1, a1, 0x1
8020721c:      	sd	a1, 0x48(sp)
8020721e:      	addi	s11, sp, 0x7ff
80207222:      	addi	s11, s11, 0x399
80207226:      	sd	a0, 0x640(s11)
8020722a:      	sd	s3, 0x648(s11)
8020722e:      	addi	a0, sp, 0x580
80207232:      	auipc	ra, 0x2d
80207236:      	jalr	0x216(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineNtNtCsOumGHrL1FS_11vifast_core2vm9ObjCountsNCNvMNtB4_9obj_layerNtB1P_11ObjectLayer6counts0EB4_>
8020723a:      	lbu	a0, 0x60(s11)

000000008020723e <.Lpcrel_hi356>:
8020723e:      	auipc	a1, 0x3f
80207242:      	addi	a1, a1, 0x142

0000000080207246 <.Lpcrel_hi357>:
80207246:      	auipc	a2, 0x3a
8020724a:      	lui	a3, 0x2
8020724c:      	addi	a3, a3, 0x6a0
80207250:      	add	a3, a3, sp
80207252:      	sd	a1, 0x20(a3)

0000000080207254 <.Lpcrel_hi358>:
80207254:      	auipc	a1, 0xd
80207258:      	lui	a3, 0x1
8020725a:      	addi	a3, a3, 0x660
8020725e:      	add	s7, sp, a3
80207262:      	sb	a0, 0x0(s7)

0000000080207266 <.Lpcrel_hi359>:
80207266:      	auipc	a0, 0xc
8020726a:      	addi	a2, a2, -0x46a
8020726e:      	addi	a1, a1, -0x6ba
80207272:      	lui	a3, 0x1
80207274:      	addi	a3, a3, 0x1d8
80207278:      	add	a3, a3, sp
8020727a:      	mv	s0, s7
8020727c:      	sd	a3, 0x40(s0)
8020727e:      	sd	a2, 0x48(s0)
80207280:      	addi	a2, sp, 0x7ff
80207284:      	addi	a2, a2, 0x3f1
80207288:      	sd	a2, 0x50(s0)
8020728a:      	sd	a1, 0x58(s0)
8020728c:      	addi	a0, a0, 0x4da
80207290:      	sd	a2, 0x60(s0)
80207292:      	sd	a1, 0x68(s0)
80207294:      	addi	a2, sp, 0x7ff
80207298:      	addi	a2, a2, 0x3d1
8020729c:      	sd	a2, 0x70(s0)
8020729e:      	sd	a0, 0x78(s0)
802072a0:      	addi	a2, sp, 0x7ff
802072a4:      	addi	a2, a2, 0x3d9
802072a8:      	sd	a2, 0x80(s0)
802072aa:      	sd	a0, 0x88(s0)
802072ac:      	addi	a2, sp, 0x7ff
802072b0:      	addi	a2, a2, 0x3e1
802072b4:      	sd	a2, 0x90(s0)
802072b6:      	sd	a0, 0x98(s0)

00000000802072b8 <.Lpcrel_hi360>:
802072b8:      	auipc	a2, 0xd
802072bc:      	addi	a3, sp, 0x7ff
802072c0:      	addi	a3, a3, 0x3e9
802072c4:      	sd	a3, 0xa0(s0)
802072c6:      	sd	a0, 0xa8(s0)
802072c8:      	addi	a3, sp, 0x7ff
802072cc:      	addi	a3, a3, 0x399
802072d0:      	sd	a3, 0xb0(s0)
802072d2:      	sd	a0, 0xb8(s0)
802072d4:      	addi	a2, a2, -0x53e
802072d8:      	addi	a3, sp, 0x7ff
802072dc:      	addi	a3, a3, 0x3a1
802072e0:      	sd	a3, 0xc0(s0)
802072e2:      	sd	a2, 0xc8(s0)
802072e4:      	addi	a2, sp, 0x7ff
802072e8:      	addi	a2, a2, 0x3f5
802072ec:      	sd	a2, 0xd0(s0)
802072ee:      	sd	a1, 0xd8(s0)

00000000802072f0 <.Lpcrel_hi361>:
802072f0:      	auipc	a1, 0xd
802072f4:      	addi	a2, sp, 0x7ff
802072f8:      	addi	a2, a2, 0x3c1
802072fc:      	sd	a2, 0xe0(s0)
802072fe:      	sd	a0, 0xe8(s0)
80207300:      	addi	a2, sp, 0x7ff
80207304:      	addi	a2, a2, 0x3c9
80207308:      	sd	a2, 0xf0(s0)
8020730a:      	sd	a0, 0xf8(s0)
8020730c:      	addi	a1, a1, -0x518
80207310:      	lui	a2, 0x1
80207312:      	addi	a2, a2, 0x660
80207316:      	add	a2, a2, sp
80207318:      	addi	a3, s7, 0x100
8020731c:      	sd	a2, 0x0(a3)
8020731e:      	sd	a1, 0x8(a3)
80207320:      	addi	a1, sp, 0x580
80207324:      	sd	a1, 0x10(a3)
80207326:      	sd	a0, 0x18(a3)
80207328:      	addi	a1, sp, 0x588
8020732c:      	sd	a1, 0x20(a3)
8020732e:      	sd	a0, 0x28(a3)
80207330:      	addi	a1, sp, 0x5b0
80207334:      	sd	a1, 0x30(a3)
80207336:      	sd	a0, 0x38(a3)
80207338:      	addi	a1, sp, 0x5a8
8020733c:      	sd	a1, 0x40(a3)
8020733e:      	sd	a0, 0x48(a3)

0000000080207340 <.Lpcrel_hi362>:
80207340:      	auipc	a0, 0xeb

0000000080207344 <.Lpcrel_hi363>:
80207344:      	auipc	a2, 0x3e
80207348:      	addi	a1, a0, -0x200
8020734c:      	addi	a2, a2, -0x374
80207350:      	lui	a0, 0x2
80207352:      	addi	a0, a0, 0x6c0
80207356:      	add	a0, a0, sp
80207358:      	lui	a3, 0x1
8020735a:      	addi	a3, a3, 0x6a0
8020735e:      	add	a3, a3, sp
80207360:      	auipc	ra, 0xc
80207364:      	jalr	-0x6c4(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
80207368:      	lui	a0, 0x1
8020736a:      	addi	a0, a0, 0x6a0
8020736e:      	add	a0, a0, sp
80207370:      	auipc	ra, 0xffffb
80207374:      	jalr	0x3dc(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool4live>
80207378:      	lw	a0, 0x40(s0)
8020737a:      	lw	a1, 0x44(s0)
8020737c:      	lw	a2, 0x48(s0)
8020737e:      	lw	a3, 0x4c(s0)
80207380:      	addi	a4, sp, 0x260
80207382:      	sw	a0, 0x0(a4)
80207384:      	sw	a1, 0x4(a4)
80207386:      	sw	a2, 0x8(a4)
80207388:      	sw	a3, 0xc(a4)
8020738a:      	ld	s8, 0x1f8(sp)
8020738c:      	ld	s10, 0x1e8(sp)
8020738e:      	j	0x802061d8 <.Lpcrel_hi431+0x26>
80207392:      	ld	a0, 0x210(sp)
80207396:      	bnez	a0, 0x802074cc <.Lpcrel_hi245+0xb6>
8020739a:      	ld	a0, 0x258(sp)
8020739e:      	lui	a1, 0x2
802073a0:      	addi	a1, a1, 0x6a0
802073a4:      	add	s5, sp, a1
802073a8:      	beqz	a0, 0x802074d6 <.Lpcrel_hi245+0xc0>
802073ac:      	mv	a0, tp
802073ae:      	sltiu	a1, a0, 0x8
802073b2:      	neg	a1, a1
802073b6:      	and	a0, a0, a1
802073b8:      	li	a1, 0x158
802073bc:      	mul	a1, a0, a1
802073c0:      	sd	a0, 0x640(s11)
802073c4:      	ld	a0, 0x220(sp)
802073c8:      	add	a1, a1, a0
802073ca:      	lw	a0, 0x150(a1)
802073ce:      	fence	r, rw
802073d2:      	beqz	a0, 0x802073e0 <.Lpcrel_hi363+0x9c>
802073d4:      	j	0x80208252 <.Lpcrel_hi236+0xe>
802073d8:      	auipc	ra, 0x10
802073dc:      	jalr	-0x7be(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
802073e0:      	lui	a0, 0x1
802073e2:      	addi	a0, a0, 0x6a0
802073e6:      	add	a0, a0, sp
802073e8:      	auipc	ra, 0xf
802073ec:      	jalr	0x6e0(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
802073f0:      	lbu	a0, 0x58(s7)
802073f4:      	beq	a0, s4, 0x802073d8 <.Lpcrel_hi363+0x94>
802073f8:      	mv	a4, s7
802073fa:      	ld	a0, 0x40(a4)
802073fc:      	ld	a1, 0x48(a4)
802073fe:      	ld	a2, 0x50(a4)
80207400:      	ld	a3, 0x58(a4)
80207402:      	mv	a4, s11
80207404:      	sd	a0, 0x0(a4)
80207406:      	sd	a1, 0x8(a4)
80207408:      	sd	a2, 0x10(a4)
8020740a:      	sd	a3, 0x18(a4)
8020740c:      	ld	s1, 0x140(s8)
80207410:      	fence	r, rw
80207414:      	bnez	s1, 0x8020741e <.Lpcrel_hi245+0x8>

0000000080207416 <.Lpcrel_hi245>:
80207416:      	auipc	s1, 0x112
8020741a:      	addi	s1, s1, -0x416
8020741e:      	rdtime	a0
80207422:      	li	a1, 0x64
80207426:      	mul	a1, a0, a1
8020742a:      	mv	a0, s1
8020742c:      	auipc	ra, 0xf
80207430:      	jalr	0x742(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80207434:      	mv	a0, tp
80207436:      	li	a1, 0x7
80207438:      	bltu	a0, a1, 0x8020743e <.Lpcrel_hi245+0x28>
8020743c:      	li	a0, 0x7
8020743e:      	li	s2, 0xff
80207442:      	ld	a1, 0x218(sp)
80207446:      	add	a1, a1, s1
80207448:      	ld	a2, 0x0(a1)
8020744a:      	and	a2, a2, s3
8020744e:      	bgeu	a0, a2, 0x80207456 <.Lpcrel_hi245+0x40>
80207452:      	sh	a0, 0x3c(a1)
80207456:      	ld	a0, 0x208(sp)
8020745a:      	lw	a1, 0x30(a0)
8020745c:      	li	a2, 0x2a
80207460:      	mv	a0, s1
80207462:      	auipc	ra, 0x21
80207466:      	jalr	0x2e6(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE6cap_atCs5RlLUJYNp1_19vifast_plat_riscv64>
8020746a:      	andi	a1, a0, 0x1
8020746e:      	bnez	a1, 0x802074b0 <.Lpcrel_hi245+0x9a>
80207470:      	srai	a1, a0, 0x20
80207474:      	mv	a0, s1
80207476:      	auipc	ra, 0x1c
8020747a:      	jalr	0x48a(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core7machine4initINtB4_7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE7cap_objCs5RlLUJYNp1_19vifast_plat_riscv64>
8020747e:      	andi	a1, a0, 0x1
80207482:      	bnez	a1, 0x802074b0 <.Lpcrel_hi245+0x9a>
80207484:      	srli	s0, a0, 0x20
80207488:      	sext.w	a2, s0
8020748c:      	addi	a0, sp, 0x580
80207490:      	mv	a1, s1
80207492:      	sd	a2, 0x210(sp)
80207496:      	auipc	ra, 0x10
8020749a:      	jalr	0xaa(ra) <_RNvMs_NtCsOumGHrL1FS_11vifast_core8core_tcbINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE8tcb_dataCs5RlLUJYNp1_19vifast_plat_riscv64>
8020749e:      	lbu	a0, 0x580(sp)
802074a2:      	bnez	a0, 0x802074b0 <.Lpcrel_hi245+0x9a>
802074a4:      	ld	a0, 0x588(sp)
802074a8:      	lbu	s1, 0xc0(a0)
802074ac:      	bne	s1, s2, 0x80207bee <.Lpcrel_hi271+0x16>
802074b0:      	addi	a0, sp, 0x7ff
802074b4:      	addi	a0, a0, 0x399
802074b8:      	auipc	ra, 0xffffa
802074bc:      	jalr	-0x624(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
802074c0:      	sd	zero, 0x210(sp)
802074c4:      	sd	zero, 0x158(sp)
802074c6:      	li	s2, 0xff
802074ca:      	j	0x802074d6 <.Lpcrel_hi245+0xc0>
802074cc:      	lui	a0, 0x2
802074ce:      	addi	a0, a0, 0x6a0
802074d2:      	add	s5, sp, a0
802074d6:      	auipc	ra, 0xffffa
802074da:      	jalr	0x692(ra) <_RNvMs1_NtCs5aGneNl0xFg_11vifast_sync3mcsINtB5_7McsLockNtNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool4PoolE4lockBU_>

00000000802074de <.Lpcrel_hi233>:
802074de:      	auipc	s3, 0xec
802074e2:      	addi	s3, s3, 0x27a
802074e6:      	add	a1, s3, s6
802074ea:      	lbu	a1, -0x5dc(a1)
802074ee:      	sd	a0, 0x1b0(sp)
802074f0:      	beqz	a1, 0x80207a1c <.Lpcrel_hi241+0x158>
802074f4:      	li	s1, 0x0
802074f6:      	sd	s3, 0x1f0(sp)
802074f8:      	li	a0, 0x640
802074fc:      	mul	a0, s1, a0
80207500:      	add	a0, a0, s3
80207502:      	lbu	s0, 0x75c(a0)
80207506:      	beq	s0, s4, 0x80207a14 <.Lpcrel_hi241+0x150>
8020750a:      	lui	a1, 0x1
8020750c:      	addi	a1, a1, 0x660
80207510:      	add	s11, sp, a1
80207514:      	li	s5, 0xff
80207518:      	addi	s8, a0, 0x120
8020751c:      	ld	a0, 0x0(s8)
80207520:      	sd	a0, 0x200(sp)
80207524:      	ld	s10, 0x8(s8)
80207528:      	ld	s3, 0x10(s8)
8020752c:      	ld	s2, 0x18(s8)
80207530:      	addi	s7, s8, 0x20
80207534:      	addi	a0, sp, 0x580
80207538:      	li	a2, 0x618
8020753c:      	mv	a1, s7
8020753e:      	auipc	ra, 0x3a
80207542:      	jalr	-0x6e8(ra) <memcpy>
80207546:      	lbu	a0, 0x63e(s8)
8020754a:      	lbu	a1, 0x63d(s8)
8020754e:      	lbu	a2, 0x63f(s8)
80207552:      	lw	s6, 0x638(s8)
80207556:      	slli	a0, a0, 0x8
80207558:      	or	a0, a0, a1
8020755a:      	andi	s0, s0, 0x1
8020755c:      	sh	a0, 0x3e8(sp)
80207560:      	sb	a2, 0x3ea(sp)
80207564:      	beqz	s0, 0x80207608 <.Lpcrel_hi233+0x12a>
80207566:      	lui	a0, 0x1
80207568:      	addi	a0, a0, 0x6a0
8020756c:      	add	a0, a0, sp
8020756e:      	mv	a1, s6
80207570:      	auipc	ra, 0xffffb
80207574:      	jalr	0x708(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool9tcb_state>
80207578:      	lbu	a0, 0x40(s11)
8020757c:      	ld	s8, 0x1f8(sp)
8020757e:      	lui	a1, 0x2
80207580:      	addi	a1, a1, 0x6a0
80207584:      	add	s5, sp, a1
80207588:      	addi	s11, sp, 0x7ff
8020758c:      	addi	s11, s11, 0x399
80207590:      	bnez	a0, 0x80207a00 <.Lpcrel_hi241+0x13c>
80207594:      	lui	a0, 0x1
80207596:      	addi	a0, a0, 0x660
8020759a:      	add	s0, sp, a0
8020759e:      	ld	a0, 0x200(sp)
802075a2:      	sd	a0, 0x40(s0)
802075a4:      	sd	s10, 0x48(s0)
802075a8:      	sd	s3, 0x50(s0)
802075ac:      	sd	s2, 0x58(s0)
802075b0:      	addi	a1, sp, 0x580
802075b4:      	li	a2, 0x618
802075b8:      	lui	a0, 0x1
802075ba:      	addi	a0, a0, 0x6c0
802075be:      	add	a0, a0, sp
802075c0:      	auipc	ra, 0x3a
802075c4:      	jalr	-0x76a(ra) <memcpy>
802075c8:      	lbu	a0, 0x3e8(sp)
802075cc:      	lbu	a1, 0x3e9(sp)
802075d0:      	lbu	a2, 0x3ea(sp)
802075d4:      	sw	s6, 0x678(s0)
802075d8:      	li	a3, 0x1
802075da:      	sb	a3, 0x67c(s0)
802075de:      	lui	a3, 0x2
802075e0:      	addi	a3, a3, -0x323
802075e4:      	add	a3, a3, sp
802075e6:      	sb	a0, 0x0(a3)
802075ea:      	sb	a1, 0x1(a3)
802075ee:      	sb	a2, 0x2(a3)
802075f2:      	lui	a0, 0x1
802075f4:      	addi	a0, a0, 0x6a0
802075f8:      	add	a1, sp, a0
802075fc:      	mv	a0, s1
802075fe:      	auipc	ra, 0xffffb
80207602:      	jalr	0x1a4(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool4reap>
80207606:      	j	0x80207a00 <.Lpcrel_hi241+0x13c>
80207608:      	addi	a0, sp, 0x7ff
8020760c:      	addi	a0, a0, 0x399
80207610:      	li	a2, 0x618
80207614:      	mv	a1, s7
80207616:      	auipc	ra, 0x3a
8020761a:      	jalr	-0x7c0(ra) <memcpy>
8020761e:      	lui	a0, 0x1
80207620:      	addi	a0, a0, 0x660
80207624:      	add	a0, a0, sp
80207626:      	addi	a1, sp, 0x7ff
8020762a:      	addi	a1, a1, 0x399
8020762e:      	mv	a2, s6
80207630:      	auipc	ra, 0x1
80207634:      	jalr	0x658(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4turn>
80207638:      	addi	a0, sp, 0x228
8020763a:      	auipc	ra, 0xffffa
8020763e:      	jalr	-0x70e(ra) <_RNCNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt3runs8_0B5_>
80207642:      	lui	a0, 0x1
80207644:      	addi	a0, a0, 0x660
80207648:      	add	s0, sp, a0
8020764c:      	lbu	a1, 0x0(s0)
80207650:      	beq	a1, s5, 0x80207666 <.Lpcrel_hi233+0x188>
80207654:      	li	a0, 0xa
80207656:      	addi	s11, sp, 0x7ff
8020765a:      	addi	s11, s11, 0x399
8020765e:      	bltu	a0, a1, 0x80207690 <.Lpcrel_hi233+0x1b2>
80207662:      	li	a0, 0x2
80207664:      	j	0x80207694 <.Lpcrel_hi233+0x1b6>
80207666:      	lui	a0, 0x1
80207668:      	addi	a0, a0, 0x6a0
8020766c:      	add	a0, a0, sp
8020766e:      	mv	a1, s6
80207670:      	auipc	ra, 0xffffb
80207674:      	jalr	0x608(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool9tcb_state>
80207678:      	lbu	a0, 0x40(s0)
8020767c:      	addi	s11, sp, 0x7ff
80207680:      	addi	s11, s11, 0x399
80207684:      	beqz	a0, 0x802076fc <.Lpcrel_hi233+0x21e>
80207686:      	ld	a0, 0x200(sp)
8020768a:      	sd	a0, 0x0(s8)
8020768e:      	j	0x802076ac <.Lpcrel_hi233+0x1ce>
80207690:      	addi	a0, a1, -0xb
80207694:      	zext.b	a0, a0
80207698:      	ld	s5, 0x200(sp)
8020769c:      	li	a2, 0x26
802076a0:      	srl	a2, a2, a0
802076a4:      	andi	a2, a2, 0x1
802076a6:      	beqz	a2, 0x802076da <.Lpcrel_hi233+0x1fc>
802076a8:      	sd	s5, 0x0(s8)
802076ac:      	sd	s10, 0x8(s8)
802076b0:      	sd	s3, 0x10(s8)
802076b4:      	sd	s2, 0x18(s8)
802076b8:      	addi	a1, sp, 0x7ff
802076bc:      	addi	a1, a1, 0x399
802076c0:      	li	a2, 0x618
802076c4:      	mv	a0, s7
802076c6:      	auipc	ra, 0x39
802076ca:      	jalr	0x790(ra) <memcpy>
802076ce:      	sw	s6, 0x638(s8)
802076d2:      	sb	zero, 0x63c(s8)
802076d6:      	ld	s8, 0x1f8(sp)
802076d8:      	j	0x802079f6 <.Lpcrel_hi241+0x132>
802076da:      	li	a2, 0x18
802076dc:      	srl	a2, a2, a0
802076e0:      	andi	a2, a2, 0x1
802076e2:      	lui	a3, 0x1
802076e4:      	addi	a3, a3, 0x660
802076e8:      	add	s7, sp, a3
802076ec:      	beqz	a2, 0x8020783a <.Lpcrel_hi237+0xc8>
802076f0:      	li	a1, 0x3
802076f2:      	beq	a0, a1, 0x8020784a <.Lpcrel_hi237+0xd8>
802076f6:      	li	a2, 0x8b
802076fa:      	j	0x8020784e <.Lpcrel_hi237+0xdc>
802076fc:      	mv	a0, tp
802076fe:      	sltiu	a1, a0, 0x8
80207702:      	neg	a1, a1
80207706:      	and	a0, a0, a1
80207708:      	li	a1, 0x158
8020770c:      	mul	a1, a0, a1
80207710:      	sd	a0, 0x618(s11)
80207714:      	ld	a0, 0x220(sp)
80207718:      	add	a1, a1, a0
8020771a:      	lw	a0, 0x150(a1)
8020771e:      	fence	r, rw
80207722:      	bnez	a0, 0x80208218 <.Lpcrel_hi222+0xe>
80207726:      	ld	s8, 0x1f8(sp)
80207728:      	lui	a0, 0x2
8020772a:      	addi	a0, a0, 0x6a0
8020772e:      	add	s0, sp, a0
80207732:      	lui	a0, 0x1
80207734:      	addi	a0, a0, 0x1d8
80207738:      	add	a0, a0, sp
8020773a:      	auipc	ra, 0xf
8020773e:      	jalr	0x38e(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80207742:      	lbu	a0, 0x658(s11)
80207746:      	bne	a0, s4, 0x80207754 <.Lpcrel_hi233+0x276>
8020774a:      	auipc	ra, 0xf
8020774e:      	jalr	0x4d0(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80207752:      	j	0x80207732 <.Lpcrel_hi233+0x254>
80207754:      	addi	a4, s11, 0x600
80207758:      	ld	a0, 0x40(a4)
8020775a:      	ld	a1, 0x48(a4)
8020775c:      	ld	a2, 0x50(a4)
8020775e:      	ld	a3, 0x58(a4)
80207760:      	sd	a0, 0x20(s0)
80207762:      	sd	a1, 0x28(s0)
80207764:      	sd	a2, 0x30(s0)
80207766:      	sd	a3, 0x38(s0)
80207768:      	ld	s0, 0x140(s8)
8020776c:      	fence	r, rw
80207770:      	bnez	s0, 0x8020777a <.Lpcrel_hi237+0x8>

0000000080207772 <.Lpcrel_hi237>:
80207772:      	auipc	s0, 0x112
80207776:      	addi	s0, s0, -0x772
8020777a:      	rdtime	a0
8020777e:      	li	a1, 0x64
80207782:      	mul	a1, a0, a1
80207786:      	mv	a0, s0
80207788:      	auipc	ra, 0xf
8020778c:      	jalr	0x3e6(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80207790:      	mv	a0, tp
80207792:      	li	a1, 0x7
80207794:      	bltu	a0, a1, 0x8020779a <.Lpcrel_hi237+0x28>
80207798:      	li	a0, 0x7
8020779a:      	ld	a1, 0x218(sp)
8020779e:      	add	a1, a1, s0
802077a0:      	ld	a2, 0x0(a1)
802077a2:      	lui	a3, 0x10
802077a4:      	addi	a3, a3, -0x1
802077a6:      	and	a2, a2, a3
802077a8:      	bgeu	a0, a2, 0x802077b0 <.Lpcrel_hi237+0x3e>
802077ac:      	sh	a0, 0x3c(a1)
802077b0:      	lui	a0, 0x1
802077b2:      	addi	a0, a0, 0x6a0
802077b6:      	add	a0, a0, sp
802077b8:      	mv	a1, s0
802077ba:      	mv	a2, s6
802077bc:      	auipc	ra, 0x18
802077c0:      	jalr	0x38a(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE12tcb_info_objCs5RlLUJYNp1_19vifast_plat_riscv64>
802077c4:      	lui	a0, 0x1
802077c6:      	addi	a0, a0, 0x660
802077ca:      	add	a0, a0, sp
802077cc:      	ld	s0, 0x40(a0)
802077ce:      	ld	s5, 0x48(a0)
802077d2:      	lui	a0, 0x2
802077d4:      	addi	a0, a0, 0x6c0
802077d8:      	add	a0, a0, sp
802077da:      	auipc	ra, 0xffff9
802077de:      	jalr	0x6ba(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
802077e2:      	andi	s0, s0, 0x1
802077e4:      	bnez	s0, 0x802077ea <.Lpcrel_hi237+0x78>
802077e6:      	li	s5, 0x89
802077ea:      	li	a1, 0xb
802077ec:      	mv	a0, s6
802077ee:      	mv	a2, s5
802077f0:      	auipc	ra, 0xffffa
802077f4:      	jalr	0x5a2(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn9exit_line>
802077f8:      	addi	a1, sp, 0x7ff
802077fc:      	addi	a1, a1, 0x399
80207800:      	li	a2, 0x618
80207804:      	lui	a0, 0x1
80207806:      	addi	a0, a0, 0x6c0
8020780a:      	add	a0, a0, sp
8020780c:      	auipc	ra, 0x39
80207810:      	jalr	0x64a(ra) <memcpy>
80207814:      	lui	a0, 0x1
80207816:      	addi	a0, a0, 0x660
8020781a:      	add	a1, sp, a0
8020781e:      	ld	a0, 0x200(sp)
80207822:      	sd	a0, 0x40(a1)
80207824:      	sd	s10, 0x48(a1)
80207828:      	sd	s3, 0x50(a1)
8020782c:      	sd	s2, 0x58(a1)
80207830:      	sw	s6, 0x678(a1)
80207834:      	sb	zero, 0x67c(a1)
80207838:      	j	0x802079e2 <.Lpcrel_hi241+0x11e>
8020783a:      	ld	a2, 0x8(s7)
8020783e:      	mv	a0, s6
80207840:      	auipc	ra, 0xffffa
80207844:      	jalr	0x552(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn9exit_line>
80207848:      	j	0x80207956 <.Lpcrel_hi241+0x92>
8020784a:      	ld	a2, 0x8(s7)
8020784e:      	mv	a0, tp
80207850:      	sltiu	a1, a0, 0x8
80207854:      	neg	a1, a1
80207858:      	and	a0, a0, a1
8020785a:      	li	a1, 0x158
8020785e:      	mul	a1, a0, a1
80207862:      	sd	a0, 0x618(s11)
80207866:      	ld	a0, 0x220(sp)
8020786a:      	add	a1, a1, a0
8020786c:      	lw	a0, 0x150(a1)
80207870:      	fence	r, rw
80207874:      	bnez	a0, 0x802081b6 <.Lpcrel_hi231+0xe>
80207878:      	sd	a2, 0x188(sp)
8020787a:      	lui	a0, 0x1
8020787c:      	addi	a0, a0, 0x1d8
80207880:      	add	a0, a0, sp
80207882:      	auipc	ra, 0xf
80207886:      	jalr	0x246(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
8020788a:      	lbu	a0, 0x658(s11)
8020788e:      	bne	a0, s4, 0x8020789c <.Lpcrel_hi237+0x12a>
80207892:      	auipc	ra, 0xf
80207896:      	jalr	0x388(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
8020789a:      	j	0x8020787a <.Lpcrel_hi237+0x108>
8020789c:      	addi	a4, s11, 0x600
802078a0:      	ld	a0, 0x40(a4)
802078a2:      	ld	a1, 0x48(a4)
802078a4:      	ld	a2, 0x50(a4)
802078a6:      	ld	a3, 0x58(a4)
802078a8:      	lui	a4, 0x2
802078aa:      	addi	a4, a4, 0x6a0
802078ae:      	add	a4, a4, sp
802078b0:      	sd	a0, 0x20(a4)
802078b2:      	sd	a1, 0x28(a4)
802078b4:      	sd	a2, 0x30(a4)
802078b6:      	sd	a3, 0x38(a4)
802078b8:      	ld	a0, 0x1f8(sp)
802078ba:      	ld	s0, 0x140(a0)
802078be:      	fence	r, rw
802078c2:      	bnez	s0, 0x802078cc <.Lpcrel_hi241+0x8>

00000000802078c4 <.Lpcrel_hi241>:
802078c4:      	auipc	s0, 0x111
802078c8:      	addi	s0, s0, 0x73c
802078cc:      	rdtime	a0
802078d0:      	li	a1, 0x64
802078d4:      	mul	a1, a0, a1
802078d8:      	mv	a0, s0
802078da:      	auipc	ra, 0xf
802078de:      	jalr	0x294(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
802078e2:      	mv	a0, tp
802078e4:      	li	a1, 0x7
802078e6:      	bltu	a0, a1, 0x802078ec <.Lpcrel_hi241+0x28>
802078ea:      	li	a0, 0x7
802078ec:      	ld	a1, 0x218(sp)
802078f0:      	add	a1, a1, s0
802078f2:      	ld	a2, 0x0(a1)
802078f4:      	lui	a3, 0x10
802078f6:      	addi	a3, a3, -0x1
802078f8:      	and	a2, a2, a3
802078fa:      	bgeu	a0, a2, 0x80207902 <.Lpcrel_hi241+0x3e>
802078fe:      	sh	a0, 0x3c(a1)
80207902:      	lui	a0, 0x1
80207904:      	addi	a0, a0, 0x6a0
80207908:      	add	a0, a0, sp
8020790a:      	mv	a1, s0
8020790c:      	mv	a2, s6
8020790e:      	auipc	ra, 0x18
80207912:      	jalr	0x238(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_tcb9configureINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE12tcb_info_objCs5RlLUJYNp1_19vifast_plat_riscv64>
80207916:      	ld	a0, 0x40(s7)
8020791a:      	bnez	a0, 0x8020792a <.Lpcrel_hi241+0x66>
8020791c:      	mv	a0, s0
8020791e:      	mv	a1, s6
80207920:      	ld	a2, 0x188(sp)
80207922:      	auipc	ra, 0x1e
80207926:      	jalr	0x3e4(ra) <_RNvMNtNtCsOumGHrL1FS_11vifast_core8core_ipc5replyINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE4exitCs5RlLUJYNp1_19vifast_plat_riscv64>
8020792a:      	lui	a0, 0x2
8020792c:      	addi	a0, a0, 0x6c0
80207930:      	add	a0, a0, sp
80207932:      	auipc	ra, 0xffff9
80207936:      	jalr	0x562(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
8020793a:      	lbu	a1, 0x0(s7)
8020793e:      	ld	a2, 0x8(s7)
80207942:      	mv	a0, s6
80207944:      	auipc	ra, 0xffffa
80207948:      	jalr	0x44e(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6410proc_spawn9exit_line>
8020794c:      	addi	a0, sp, 0x228
8020794e:      	auipc	ra, 0xffff9
80207952:      	jalr	0x5de(ra) <_RNCNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt3runs8_0B5_>
80207956:      	sd	s5, 0x0(s8)
8020795a:      	sd	s10, 0x8(s8)
8020795e:      	sd	s3, 0x10(s8)
80207962:      	sd	s2, 0x18(s8)
80207966:      	addi	a1, sp, 0x7ff
8020796a:      	addi	a1, a1, 0x399
8020796e:      	li	a2, 0x618
80207972:      	addi	a0, s8, 0x20
80207976:      	auipc	ra, 0x39
8020797a:      	jalr	0x4e0(ra) <memcpy>
8020797e:      	sw	s6, 0x638(s8)
80207982:      	li	a0, 0x1
80207984:      	sb	a0, 0x63c(s8)
80207988:      	lui	a0, 0x1
8020798a:      	addi	a0, a0, 0x6a0
8020798e:      	add	a0, a0, sp
80207990:      	mv	a1, s6
80207992:      	auipc	ra, 0xffffb
80207996:      	jalr	0x2e6(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool9tcb_state>
8020799a:      	lbu	a0, 0x40(s7)
8020799e:      	ld	s8, 0x1f8(sp)
802079a0:      	bnez	a0, 0x802079f6 <.Lpcrel_hi241+0x132>
802079a2:      	addi	a1, sp, 0x7ff
802079a6:      	addi	a1, a1, 0x399
802079aa:      	li	a2, 0x618
802079ae:      	lui	a0, 0x1
802079b0:      	addi	a0, a0, 0x6c0
802079b4:      	add	a0, a0, sp
802079b6:      	auipc	ra, 0x39
802079ba:      	jalr	0x4a0(ra) <memcpy>
802079be:      	lui	a0, 0x1
802079c0:      	addi	a0, a0, 0x660
802079c4:      	add	a1, sp, a0
802079c8:      	sd	s5, 0x40(a1)
802079cc:      	sd	s10, 0x48(a1)
802079d0:      	sd	s3, 0x50(a1)
802079d4:      	sd	s2, 0x58(a1)
802079d8:      	sw	s6, 0x678(a1)
802079dc:      	li	a0, 0x1
802079de:      	sb	a0, 0x67c(a1)
802079e2:      	lui	a0, 0x1
802079e4:      	addi	a0, a0, 0x6a0
802079e8:      	add	a1, sp, a0
802079ec:      	mv	a0, s1
802079ee:      	auipc	ra, 0xffffb
802079f2:      	jalr	-0x24c(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool4reap>
802079f6:      	lui	a0, 0x2
802079f8:      	addi	a0, a0, 0x6a0
802079fc:      	add	s5, sp, a0
80207a00:      	ld	s10, 0x1e8(sp)
80207a02:      	lui	s6, 0x2
80207a04:      	li	s2, 0xff
80207a08:      	ld	s3, 0x1f0(sp)
80207a0a:      	lui	a0, 0x1
80207a0c:      	addi	a0, a0, 0x660
80207a10:      	add	s7, sp, a0
80207a14:      	addi	s1, s1, 0x1
80207a16:      	li	a0, 0x4
80207a18:      	bne	s1, a0, 0x802074f8 <.Lpcrel_hi233+0x1a>
80207a1c:      	ld	a0, 0x1b0(sp)
80207a1e:      	auipc	ra, 0xffff9
80207a22:      	jalr	0x3cc(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCs5aGneNl0xFg_11vifast_sync3mcs5GuardNtNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool4PoolEEB1l_>
80207a26:      	lui	a0, 0x1
80207a28:      	addi	a0, a0, 0x6a0
80207a2c:      	add	a0, a0, sp
80207a2e:      	auipc	ra, 0xffffb
80207a32:      	jalr	-0x2e2(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv6415proc_spawn_pool4live>
80207a36:      	ld	a0, 0x208(sp)
80207a3a:      	lbu	a0, -0x128(a0)
80207a3e:      	mv	a5, s7
80207a40:      	lw	a1, 0x40(a5)
80207a42:      	lw	a2, 0x44(a5)
80207a44:      	lw	a3, 0x48(a5)
80207a46:      	lw	a4, 0x4c(a5)
80207a48:      	ld	a5, 0x168(sp)
80207a4a:      	or	a0, a0, a5
80207a4c:      	andi	a0, a0, 0x1
80207a4e:      	addi	a5, sp, 0x260
80207a50:      	sw	a1, 0x0(a5)
80207a52:      	sw	a2, 0x4(a5)
80207a54:      	sw	a3, 0x8(a5)
80207a56:      	sw	a4, 0xc(a5)
80207a58:      	beqz	a0, 0x80207a5e <.Lpcrel_hi241+0x19a>
80207a5a:      	ld	s3, 0x170(sp)
80207a5c:      	j	0x80207ab2 <.Lpcrel_hi270+0x22>
80207a5e:      	addi	a1, s6, -0x738
80207a62:      	add	a1, a1, s10
80207a64:      	lui	a0, 0x1
80207a66:      	addi	a0, a0, 0x6a0
80207a6a:      	add	a0, a0, sp
80207a6c:      	ld	a2, 0x178(sp)
80207a6e:      	auipc	ra, 0x1
80207a72:      	jalr	0x21a(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4turn>
80207a76:      	lbu	a0, 0x40(s7)
80207a7a:      	ld	s3, 0x170(sp)
80207a7c:      	beq	a0, s2, 0x80207ab2 <.Lpcrel_hi270+0x22>
80207a80:      	li	a1, 0xa
80207a82:      	bltu	a1, a0, 0x80207a8a <.Lpcrel_hi241+0x1c6>
80207a86:      	li	a0, 0x2
80207a88:      	j	0x80207a8c <.Lpcrel_hi241+0x1c8>
80207a8a:      	addi	a0, a0, -0xb
80207a8c:      	zext.b	a0, a0

0000000080207a90 <.Lpcrel_hi270>:
80207a90:      	auipc	a1, 0x3b
80207a94:      	slli	a0, a0, 0x3
80207a96:      	addi	a1, a1, -0x578
80207a9a:      	add	a0, a0, a1
80207a9c:      	ld	a0, 0x0(a0)
80207a9e:      	jr	a0
80207aa0:      	ld	a0, 0x48(s7)
80207aa4:      	j	0x80207aac <.Lpcrel_hi270+0x1c>
80207aa6:      	li	a0, -0x1
80207aa8:      	j	0x80207aac <.Lpcrel_hi270+0x1c>
80207aaa:      	li	a0, -0x2
80207aac:      	sd	a0, 0x130(sp)
80207aae:      	li	a0, 0x1
80207ab0:      	sd	a0, 0x128(sp)
80207ab2:      	auipc	ra, 0xffff9
80207ab6:      	jalr	0x650(ra) <_RNvMNtCscopu1BiSp6p_19vifast_kbin_riscv6412proc_namesrvNtB2_7Namesrv5serve>
80207aba:      	auipc	ra, 0xffffa
80207abe:      	jalr	-0x7a(ra) <_RNvMs1_NtCs5aGneNl0xFg_11vifast_sync3mcsINtB5_7McsLockNtNtCscopu1BiSp6p_19vifast_kbin_riscv6412proc_termsrv6TermRtE4lockBU_>

0000000080207ac2 <.Lpcrel_hi269>:
80207ac2:      	auipc	s1, 0xeb
80207ac6:      	addi	s1, s1, 0x53e
80207aca:      	lbu	a1, 0x72c(s1)
80207ace:      	mv	s0, a0
80207ad0:      	beqz	a1, 0x80207b2c <.Lpcrel_hi269+0x6a>
80207ad2:      	ld	a0, 0x100(s1)
80207ad6:      	bnez	a0, 0x80207b2c <.Lpcrel_hi269+0x6a>
80207ad8:      	lw	a2, 0x728(s1)
80207adc:      	addi	a1, s1, 0x110
80207ae0:      	lui	a0, 0x1
80207ae2:      	addi	a0, a0, 0x6a0
80207ae6:      	add	a0, a0, sp
80207ae8:      	auipc	ra, 0x1
80207aec:      	jalr	0x1a0(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4turn>
80207af0:      	lbu	a0, 0x40(s7)
80207af4:      	beq	a0, s2, 0x80207b2c <.Lpcrel_hi269+0x6a>
80207af8:      	li	a1, 0xa
80207afa:      	bltu	a1, a0, 0x80207b02 <.Lpcrel_hi269+0x40>
80207afe:      	li	a0, 0x2
80207b00:      	j	0x80207b04 <.Lpcrel_hi269+0x42>
80207b02:      	addi	a0, a0, -0xb
80207b04:      	zext.b	a0, a0
80207b08:      	beqz	a0, 0x80207b1e <.Lpcrel_hi269+0x5c>
80207b0a:      	li	a1, 0x4
80207b0c:      	beq	a0, a1, 0x80207b1a <.Lpcrel_hi269+0x58>
80207b10:      	li	a1, 0x3
80207b12:      	bne	a0, a1, 0x80207b2c <.Lpcrel_hi269+0x6a>
80207b16:      	li	a0, -0x2
80207b18:      	j	0x80207b22 <.Lpcrel_hi269+0x60>
80207b1a:      	li	a0, -0x1
80207b1c:      	j	0x80207b22 <.Lpcrel_hi269+0x60>
80207b1e:      	ld	a0, 0x48(s7)
80207b22:      	li	a1, 0x1
80207b24:      	sd	a1, 0x100(s1)
80207b28:      	sd	a0, 0x108(s1)
80207b2c:      	mv	a0, s0
80207b2e:      	auipc	ra, 0xffff9
80207b32:      	jalr	0x212(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCs5aGneNl0xFg_11vifast_sync3mcs5GuardNtNtCscopu1BiSp6p_19vifast_kbin_riscv6412proc_termsrv6TermRtEEB1l_>
80207b36:      	beqz	s3, 0x80207b82 <.Lpcrel_hi269+0xc0>
80207b3a:      	lw	a0, 0x658(s10)
80207b3e:      	andi	a0, a0, 0x1
80207b40:      	beqz	a0, 0x80207b82 <.Lpcrel_hi269+0xc0>
80207b42:      	ld	a0, 0x210(sp)
80207b46:      	bnez	a0, 0x80207b82 <.Lpcrel_hi269+0xc0>
80207b48:      	ld	a0, 0x208(sp)
80207b4c:      	lbu	a0, -0x740(a0)
80207b50:      	andi	a0, a0, 0x1
80207b52:      	bnez	a0, 0x80207b82 <.Lpcrel_hi269+0xc0>
80207b54:      	lw	a2, 0x65c(s10)
80207b58:      	lui	a1, 0x1
80207b5a:      	addi	a1, a1, 0x2b0
80207b5e:      	add	a1, a1, s10
80207b60:      	lui	a0, 0x1
80207b62:      	addi	a0, a0, 0x6a0
80207b66:      	add	a0, a0, sp
80207b68:      	auipc	ra, 0x1
80207b6c:      	jalr	0x120(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4turn>
80207b70:      	lbu	a0, 0x40(s7)
80207b74:      	beq	a0, s2, 0x80207b82 <.Lpcrel_hi269+0xc0>
80207b78:      	li	a1, 0xa
80207b7a:      	bltu	a1, a0, 0x80207bd0 <.Lpcrel_hi269+0x10e>
80207b7e:      	li	a0, 0x2
80207b80:      	j	0x80207bd2 <.Lpcrel_hi269+0x110>
80207b82:      	ld	s1, 0x1e0(sp)
80207b84:      	lui	a0, 0x1
80207b86:      	addi	a0, a0, 0x6a0
80207b8a:      	add	a0, a0, sp
80207b8c:      	auipc	ra, 0x2d
80207b90:      	jalr	-0x744(ra) <_RINvNtCs5RlLUJYNp1_19vifast_plat_riscv6411core_bridge12with_machineNtNtCsOumGHrL1FS_11vifast_core2vm9ObjCountsNCNvMNtB4_9obj_layerNtB1P_11ObjectLayer6counts0EB4_>
80207b94:      	ld	s0, 0x70(s7)
80207b98:      	ld	a0, 0x1b8(sp)
80207b9a:      	bltu	a0, s0, 0x80207ba0 <.Lpcrel_hi269+0xde>
80207b9e:      	mv	s0, a0
80207ba0:      	andi	a0, s1, 0x1
80207ba4:      	bnez	a0, 0x80208524 <.Lpcrel_hi272>
80207ba8:      	rdtime	a1
80207bac:      	ld	a2, 0x160(sp)
80207bae:      	sd	a2, 0x20(s5)
80207bb2:      	ld	a0, 0x1a0(sp)
80207bb4:      	sub	a0, a1, a0
80207bb8:      	sd	a1, 0x0(s7)
80207bbc:      	bltu	a2, a0, 0x8020896c <.Lpcrel_hi293>
80207bc0:      	sd	s0, 0x1b8(sp)
80207bc2:      	lui	a0, 0x1
80207bc4:      	addi	a0, a0, 0x6c0
80207bc8:      	add	s0, sp, a0
80207bcc:      	j	0x80203e0c <.Lpcrel_hi214+0x1fe>
80207bd0:      	addi	a0, a0, -0xb
80207bd2:      	ld	s1, 0x1e0(sp)
80207bd4:      	zext.b	a0, a0

0000000080207bd8 <.Lpcrel_hi271>:
80207bd8:      	auipc	a1, 0x3b
80207bdc:      	slli	a0, a0, 0x3
80207bde:      	addi	a1, a1, -0x690
80207be2:      	add	a0, a0, a1
80207be4:      	ld	a0, 0x0(a0)
80207be6:      	jr	a0
80207be8:      	ld	a0, 0x48(s7)
80207bec:      	j	0x80207d40 <.Lpcrel_hi251+0x9e>
80207bee:      	addi	a0, sp, 0x7ff
80207bf2:      	addi	a0, a0, 0x399
80207bf6:      	auipc	ra, 0xffff9
80207bfa:      	jalr	0x29e(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80207bfe:      	li	a0, 0x1
80207c00:      	beq	s1, a0, 0x80207d48 <.Lpcrel_hi251+0xa6>
80207c04:      	bne	s1, s4, 0x80207d9a <.Lpcrel_hi251+0xf8>
80207c08:      	addi	a0, sp, 0x420
80207c0c:      	ld	a1, 0x210(sp)
80207c10:      	auipc	ra, 0x33
80207c14:      	jalr	0x37c(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv648user_run16take_parked_stop>
80207c18:      	lbu	s1, 0x420(sp)
80207c1c:      	bne	s1, s2, 0x80207e62 <.Lpcrel_hi249+0x8e>
80207c20:      	ld	a0, 0x158(sp)
80207c22:      	andi	a0, a0, 0x1
80207c24:      	sw	s0, 0x0(s7)
80207c28:      	bnez	a0, 0x80207c40 <.Lpcrel_hi271+0x68>
80207c2a:      	addi	a0, sp, 0x2c8
80207c2c:      	li	a2, 0x120
80207c30:      	li	a1, 0x0
80207c32:      	auipc	ra, 0x39
80207c36:      	jalr	0x76a(ra) <memset>
80207c3a:      	ld	a0, 0x88(sp)
80207c3c:      	sd	a0, 0x2d8(sp)
80207c40:      	mv	a0, tp
80207c42:      	li	s3, 0x7
80207c44:      	bltu	a0, s3, 0x80207c4a <.Lpcrel_hi250>
80207c48:      	li	a0, 0x7

0000000080207c4a <.Lpcrel_hi250>:
80207c4a:      	auipc	a1, 0x1c1
80207c4e:      	slli	a0, a0, 0x2
80207c50:      	addi	s1, a1, 0xb6
80207c54:      	add	a0, a0, s1
80207c56:      	li	a1, 0x1
80207c58:      	sw	a1, 0x20(a0)
80207c5a:      	mv	a0, tp
80207c5c:      	bltu	a0, s3, 0x80207c62 <.Lpcrel_hi250+0x18>
80207c60:      	li	a0, 0x7
80207c62:      	slli	a0, a0, 0x2
80207c64:      	add	a0, a0, s1
80207c66:      	fence	rw, w
80207c6a:      	sw	s0, 0x40(a0)
80207c6c:      	mv	a0, tp
80207c6e:      	bltu	a0, s3, 0x80207c74 <.Lpcrel_hi250+0x2a>
80207c72:      	li	a0, 0x7
80207c74:      	slli	a0, a0, 0x2
80207c76:      	add	a0, a0, s1
80207c78:      	fence	rw, w
80207c7c:      	sw	s0, 0x0(a0)
80207c7e:      	addi	s0, s10, 0x7ff
80207c82:      	addi	a1, s0, 0x5c1
80207c86:      	addi	a0, sp, 0x560
80207c8a:      	addi	a2, sp, 0x2c8
80207c8c:      	auipc	ra, 0x33
80207c90:      	jalr	0x49a(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv648user_run8run_task>
80207c94:      	mv	a0, tp
80207c96:      	bltu	a0, s3, 0x80207c9c <.Lpcrel_hi250+0x52>
80207c9a:      	li	a0, 0x7
80207c9c:      	slli	a1, a0, 0x5
80207ca0:      	slli	a0, a0, 0x8

0000000080207ca2 <.Lpcrel_hi251>:
80207ca2:      	auipc	a2, 0x1bf
80207ca6:      	or	a0, a0, a1
80207ca8:      	addi	a1, a2, 0x5de
80207cac:      	add	a1, a1, a0
80207cae:      	addi	a0, sp, 0x2c8
80207cb0:      	li	a2, 0x120
80207cb4:      	auipc	ra, 0x39
80207cb8:      	jalr	0x1a2(ra) <memcpy>
80207cbc:      	mv	a0, tp
80207cbe:      	bltu	a0, s3, 0x80207cc4 <.Lpcrel_hi251+0x22>
80207cc2:      	li	a0, 0x7
80207cc4:      	slli	a0, a0, 0x2
80207cc6:      	add	a0, a0, s1
80207cc8:      	lw	a0, 0x60(a0)
80207cca:      	fence	r, rw
80207cce:      	lbu	a2, 0x560(sp)
80207cd2:      	li	a1, -0x1
80207cd4:      	beq	a0, a1, 0x80207f6a <.Lpcrel_hi268+0x4c>
80207cd8:      	ld	a1, 0x210(sp)
80207cdc:      	bne	a0, a1, 0x80207f6a <.Lpcrel_hi268+0x4c>
80207ce0:      	li	a0, 0xc
80207ce2:      	bne	a2, a0, 0x80207f7e <.Lpcrel_hi268+0x60>
80207ce6:      	mv	a0, tp
80207ce8:      	sltiu	a1, a0, 0x8
80207cec:      	neg	a1, a1
80207cf0:      	and	a0, a0, a1
80207cf2:      	li	a1, 0x158
80207cf6:      	mul	a1, a0, a1
80207cfa:      	sd	a0, 0x580(sp)
80207cfe:      	ld	a0, 0x220(sp)
80207d02:      	add	a1, a1, a0
80207d04:      	lw	a0, 0x150(a1)
80207d08:      	fence	r, rw
80207d0c:      	lui	s1, 0x10
80207d0e:      	addi	s1, s1, -0x1
80207d10:      	bnez	a0, 0x80208a8a <.Lpcrel_hi378+0xa>
80207d14:      	li	s2, 0xff
80207d18:      	lui	a0, 0x1
80207d1a:      	addi	a0, a0, 0x6a0
80207d1e:      	add	a0, a0, sp
80207d20:      	auipc	ra, 0xf
80207d24:      	jalr	-0x258(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80207d28:      	lbu	a0, 0x58(s7)
80207d2c:      	bne	a0, s4, 0x80208066 <.Lpcrel_hi263+0x34>
80207d30:      	auipc	ra, 0xf
80207d34:      	jalr	-0x116(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80207d38:      	j	0x80207d18 <.Lpcrel_hi251+0x76>
80207d3a:      	li	a0, -0x1
80207d3c:      	j	0x80207d40 <.Lpcrel_hi251+0x9e>
80207d3e:      	li	a0, -0x2
80207d40:      	sd	a0, 0x100(sp)
80207d42:      	li	a0, 0x1
80207d44:      	sd	a0, 0xf8(sp)
80207d46:      	j	0x80207b84 <.Lpcrel_hi269+0xc2>
80207d48:      	ld	a0, 0x158(sp)
80207d4a:      	andi	a0, a0, 0x1
80207d4c:      	beqz	a0, 0x80207d9a <.Lpcrel_hi251+0xf8>
80207d4e:      	mv	a0, tp
80207d50:      	sltiu	a1, a0, 0x8
80207d54:      	neg	a1, a1
80207d58:      	and	a0, a0, a1
80207d5a:      	li	a1, 0x158
80207d5e:      	mul	a1, a0, a1
80207d62:      	sd	a0, 0x640(s11)
80207d66:      	ld	a0, 0x220(sp)
80207d6a:      	add	a1, a1, a0
80207d6c:      	lw	a0, 0x150(a1)
80207d70:      	fence	r, rw
80207d74:      	bnez	a0, 0x8020848e <.Lpcrel_hi267+0xe>
80207d78:      	addi	a0, sp, 0x7ff
80207d7c:      	addi	a0, a0, 0x399
80207d80:      	auipc	ra, 0xf
80207d84:      	jalr	-0x2b8(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80207d88:      	lbu	a0, 0x18(s11)
80207d8c:      	bne	a0, s4, 0x80207db4 <.Lpcrel_hi251+0x112>
80207d90:      	auipc	ra, 0xf
80207d94:      	jalr	-0x176(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80207d98:      	j	0x80207d78 <.Lpcrel_hi251+0xd6>
80207d9a:      	addi	a0, sp, 0x420
80207d9e:      	ld	a1, 0x210(sp)
80207da2:      	auipc	ra, 0x33
80207da6:      	jalr	0x1ea(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv648user_run16take_parked_stop>
80207daa:      	lbu	s1, 0x420(sp)
80207dae:      	beq	s1, s2, 0x802074c0 <.Lpcrel_hi245+0xaa>
80207db2:      	j	0x80207e62 <.Lpcrel_hi249+0x8e>
80207db4:      	mv	a4, s11
80207db6:      	ld	a0, 0x0(a4)
80207db8:      	ld	a1, 0x8(a4)
80207dba:      	ld	a2, 0x10(a4)
80207dbc:      	ld	a3, 0x18(a4)
80207dbe:      	addi	a4, sp, 0x500
80207dc2:      	sd	a0, 0x80(a4)
80207dc4:      	sd	a1, 0x88(a4)
80207dc6:      	sd	a2, 0x90(a4)
80207dc8:      	sd	a3, 0x98(a4)
80207dca:      	ld	s1, 0x140(s8)
80207dce:      	fence	r, rw
80207dd2:      	bnez	s1, 0x80207ddc <.Lpcrel_hi249+0x8>

0000000080207dd4 <.Lpcrel_hi249>:
80207dd4:      	auipc	s1, 0x111
80207dd8:      	addi	s1, s1, 0x22c
80207ddc:      	rdtime	a0
80207de0:      	li	a1, 0x64
80207de4:      	mul	a1, a0, a1
80207de8:      	mv	a0, s1
80207dea:      	auipc	ra, 0xf
80207dee:      	jalr	-0x27c(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80207df2:      	mv	a0, tp
80207df4:      	li	a1, 0x7
80207df6:      	bltu	a0, a1, 0x80207dfc <.Lpcrel_hi249+0x28>
80207dfa:      	li	a0, 0x7
80207dfc:      	ld	a1, 0x218(sp)
80207e00:      	add	a1, a1, s1
80207e02:      	ld	a2, 0x0(a1)
80207e04:      	and	a2, a2, s3
80207e08:      	bgeu	a0, a2, 0x80207e10 <.Lpcrel_hi249+0x3c>
80207e0c:      	sh	a0, 0x3c(a1)
80207e10:      	mv	a0, tp
80207e12:      	li	a1, 0x7
80207e14:      	bltu	a0, a1, 0x80207e1a <.Lpcrel_hi249+0x46>
80207e18:      	li	a0, 0x7
80207e1a:      	li	a1, 0x1
80207e1c:      	sb	a1, 0x40(s7)
80207e20:      	sh	a0, 0x42(s7)
80207e24:      	lui	a0, 0x1
80207e26:      	addi	a0, a0, 0x6a0
80207e2a:      	add	a2, sp, a0
80207e2e:      	mv	a0, s1
80207e30:      	ld	s1, 0x210(sp)
80207e34:      	mv	a1, s1
80207e36:      	auipc	ra, 0x15
80207e3a:      	jalr	-0x4c(ra) <_RNvMs_NtCsOumGHrL1FS_11vifast_core11state_writeINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE14transition_tcbCs5RlLUJYNp1_19vifast_plat_riscv64>
80207e3e:      	mv	s3, a0
80207e40:      	addi	a0, sp, 0x580
80207e44:      	auipc	ra, 0xffff9
80207e48:      	jalr	0x50(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
80207e4c:      	addi	a0, sp, 0x420
80207e50:      	mv	a1, s1
80207e52:      	auipc	ra, 0x33
80207e56:      	jalr	0x13a(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv648user_run16take_parked_stop>
80207e5a:      	lbu	s1, 0x420(sp)
80207e5e:      	beq	s1, s2, 0x80207f74 <.Lpcrel_hi268+0x56>
80207e62:      	addi	a0, sp, 0x2c8
80207e64:      	li	a2, 0x120
80207e68:      	addi	a1, sp, 0x440
80207e6c:      	auipc	ra, 0x39
80207e70:      	jalr	-0x16(ra) <memcpy>
80207e74:      	li	a0, 0xa
80207e76:      	bltu	a0, s1, 0x80207e7e <.Lpcrel_hi249+0xaa>
80207e7a:      	li	a0, 0x2
80207e7c:      	j	0x80207e82 <.Lpcrel_hi249+0xae>
80207e7e:      	addi	a0, s1, -0xb
80207e82:      	zext.b	a0, a0
80207e86:      	li	a1, 0x1
80207e88:      	beq	a0, a1, 0x80207eb0 <.Lpcrel_hi249+0xdc>
80207e8c:      	li	a1, 0x5
80207e8e:      	beq	a0, a1, 0x802074c0 <.Lpcrel_hi245+0xaa>
80207e92:      	addi	a0, s10, 0x7ff
80207e96:      	ld	a1, 0x4a9(a0)
80207e9a:      	ld	a3, 0x428(sp)
80207e9e:      	ld	a0, 0x210(sp)
80207ea2:      	mv	a2, s1
80207ea4:      	auipc	ra, 0xffffb
80207ea8:      	jalr	-0xf0(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_ev11thread_line>
80207eac:      	j	0x802074c0 <.Lpcrel_hi245+0xaa>
80207eb0:      	mv	a0, tp
80207eb2:      	sltiu	a1, a0, 0x8
80207eb6:      	neg	a1, a1
80207eba:      	and	a0, a0, a1
80207ebc:      	li	a1, 0x158
80207ec0:      	mul	a1, a0, a1
80207ec4:      	sd	a0, 0x580(sp)
80207ec8:      	ld	a0, 0x220(sp)
80207ecc:      	add	a1, a1, a0
80207ece:      	lw	a0, 0x150(a1)
80207ed2:      	fence	r, rw
80207ed6:      	bnez	a0, 0x80208460 <.Lpcrel_hi300+0x14>
80207eda:      	lui	s0, 0x10
80207edc:      	addi	s0, s0, -0x1
80207ede:      	lui	a0, 0x1
80207ee0:      	addi	a0, a0, 0x6a0
80207ee4:      	add	a0, a0, sp
80207ee6:      	auipc	ra, 0xf
80207eea:      	jalr	-0x41e(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
80207eee:      	lbu	a0, 0x58(s7)
80207ef2:      	bne	a0, s4, 0x80207f00 <.Lpcrel_hi249+0x12c>
80207ef6:      	auipc	ra, 0xf
80207efa:      	jalr	-0x2dc(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
80207efe:      	j	0x80207ede <.Lpcrel_hi249+0x10a>
80207f00:      	mv	a4, s7
80207f02:      	ld	a0, 0x40(a4)
80207f04:      	ld	a1, 0x48(a4)
80207f06:      	ld	a2, 0x50(a4)
80207f08:      	ld	a3, 0x58(a4)
80207f0a:      	mv	a4, s11
80207f0c:      	sd	a0, 0x0(a4)
80207f0e:      	sd	a1, 0x8(a4)
80207f10:      	sd	a2, 0x10(a4)
80207f12:      	sd	a3, 0x18(a4)
80207f14:      	ld	s1, 0x140(s8)
80207f18:      	fence	r, rw
80207f1c:      	bnez	s1, 0x80207f26 <.Lpcrel_hi268+0x8>

0000000080207f1e <.Lpcrel_hi268>:
80207f1e:      	auipc	s1, 0x111
80207f22:      	addi	s1, s1, 0xe2
80207f26:      	rdtime	a0
80207f2a:      	li	a1, 0x64
80207f2e:      	mul	a1, a0, a1
80207f32:      	mv	a0, s1
80207f34:      	auipc	ra, 0xf
80207f38:      	jalr	-0x3c6(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80207f3c:      	mv	a0, tp
80207f3e:      	li	a1, 0x7
80207f40:      	bltu	a0, a1, 0x80207f46 <.Lpcrel_hi268+0x28>
80207f44:      	li	a0, 0x7
80207f46:      	ld	a1, 0x218(sp)
80207f4a:      	add	a1, a1, s1
80207f4c:      	ld	a2, 0x0(a1)
80207f4e:      	and	a2, a2, s0
80207f50:      	bgeu	a0, a2, 0x80207f58 <.Lpcrel_hi268+0x3a>
80207f54:      	sh	a0, 0x3c(a1)
80207f58:      	mv	a0, s1
80207f5a:      	ld	a1, 0x210(sp)
80207f5e:      	auipc	ra, 0x22
80207f62:      	jalr	0x5ca(ra) <_RNvMs_NtCsOumGHrL1FS_11vifast_core11state_writeINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE14yield_to_readyCs5RlLUJYNp1_19vifast_plat_riscv64>
80207f66:      	j	0x802074b0 <.Lpcrel_hi245+0x9a>
80207f6a:      	li	a1, 0xa
80207f6c:      	bltu	a1, a2, 0x80207f8c <.Lpcrel_hi268+0x6e>
80207f70:      	li	a2, 0x2
80207f72:      	j	0x80207f8e <.Lpcrel_hi268+0x70>
80207f74:      	zext.b	a0, s3
80207f78:      	bne	a0, s2, 0x802074c0 <.Lpcrel_hi245+0xaa>
80207f7c:      	j	0x80207c20 <.Lpcrel_hi271+0x48>
80207f7e:      	ld	a1, 0x4a9(s0)
80207f82:      	ld	a3, 0x568(sp)
80207f86:      	ld	a0, 0x210(sp)
80207f8a:      	j	0x80207ea4 <.Lpcrel_hi249+0xd0>
80207f8c:      	addi	a2, a2, -0xb
80207f8e:      	li	s2, 0xff
80207f92:      	beqz	a2, 0x80207fa8 <.Lpcrel_hi268+0x8a>
80207f94:      	zext.b	a0, a2
80207f98:      	li	a1, 0x4
80207f9a:      	beq	a0, a1, 0x80208c2c <.Lpcrel_hi264>
80207f9e:      	sd	zero, 0x210(sp)
80207fa2:      	sd	zero, 0x158(sp)
80207fa4:      	j	0x802074d6 <.Lpcrel_hi245+0xc0>
80207fa8:      	slli	a1, a0, 0x20
80207fac:      	sltiu	a0, a0, -0x1
80207fb0:      	ld	a3, 0x568(sp)
80207fb4:      	srli	a1, a1, 0x20

0000000080207fb6 <.Lpcrel_hi256>:
80207fb6:      	auipc	a2, 0x3e
80207fba:      	addi	a2, a2, 0x3ca
80207fbe:      	addi	a0, a0, -0x1
80207fc0:      	sd	a2, 0x640(s11)
80207fc4:      	or	a0, a0, a1
80207fc6:      	sd	a3, 0x1d8(sp)
80207fc8:      	sd	a3, 0x20(s5)

0000000080207fcc <.Lpcrel_hi257>:
80207fcc:      	auipc	a1, 0x3e
80207fd0:      	sd	a0, 0x580(sp)
80207fd4:      	addi	a0, a1, -0x3bc
80207fd8:      	mv	a1, s11
80207fda:      	sd	a0, 0x0(a1)
80207fdc:      	li	a0, 0x4
80207fde:      	sd	a0, 0x8(a1)

0000000080207fe0 <.Lpcrel_hi258>:
80207fe0:      	auipc	a0, 0xc

0000000080207fe4 <.Lpcrel_hi259>:
80207fe4:      	auipc	a1, 0xc
80207fe8:      	addi	a0, a0, -0x446
80207fec:      	addi	a1, a1, -0x112
80207ff0:      	lui	a2, 0x1
80207ff2:      	addi	a2, a2, 0x660
80207ff6:      	add	a2, a2, sp
80207ff8:      	mv	a3, s7
80207ffa:      	sd	a2, 0x40(a3)
80207ffc:      	sd	a0, 0x48(a3)
80207ffe:      	addi	a0, sp, 0x580
80208002:      	sd	a0, 0x50(a3)
80208004:      	sd	a1, 0x58(a3)

0000000080208006 <.Lpcrel_hi260>:
80208006:      	auipc	a0, 0x39

000000008020800a <.Lpcrel_hi261>:
8020800a:      	auipc	a1, 0xb
8020800e:      	addi	a0, a0, -0x22a
80208012:      	addi	a1, a1, 0x736
80208016:      	addi	a2, sp, 0x7ff
8020801a:      	addi	a2, a2, 0x399
8020801e:      	sd	a2, 0x60(a3)
80208020:      	sd	a0, 0x68(a3)
80208022:      	lui	a0, 0x2
80208024:      	addi	a0, a0, 0x6c0
80208028:      	add	a0, a0, sp
8020802a:      	sd	a0, 0x70(a3)
8020802c:      	sd	a1, 0x78(a3)

000000008020802e <.Lpcrel_hi262>:
8020802e:      	auipc	a0, 0xea

0000000080208032 <.Lpcrel_hi263>:
80208032:      	auipc	a2, 0x3e
80208036:      	addi	a1, a0, 0x112
8020803a:      	addi	a2, a2, -0x73c
8020803e:      	lui	a0, 0x1
80208040:      	addi	a0, a0, 0x1d8
80208044:      	add	a0, a0, sp
80208046:      	lui	a3, 0x1
80208048:      	addi	a3, a3, 0x6a0
8020804c:      	add	a3, a3, sp
8020804e:      	auipc	ra, 0xb
80208052:      	jalr	-0x3b2(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
80208056:      	sd	zero, 0x158(sp)
80208058:      	li	a0, 0x1
8020805a:      	sd	a0, 0x210(sp)
8020805e:      	li	a0, 0x1
80208060:      	sd	a0, 0x1e0(sp)
80208062:      	j	0x802074d6 <.Lpcrel_hi245+0xc0>
80208066:      	mv	a4, s7
80208068:      	ld	a0, 0x40(a4)
8020806a:      	ld	a1, 0x48(a4)
8020806c:      	ld	a2, 0x50(a4)
8020806e:      	ld	a3, 0x58(a4)
80208070:      	mv	a4, s11
80208072:      	sd	a0, 0x0(a4)
80208074:      	sd	a1, 0x8(a4)
80208076:      	sd	a2, 0x10(a4)
80208078:      	sd	a3, 0x18(a4)
8020807a:      	ld	s0, 0x140(s8)
8020807e:      	fence	r, rw
80208082:      	bnez	s0, 0x8020808c <.Lpcrel_hi255+0x8>

0000000080208084 <.Lpcrel_hi255>:
80208084:      	auipc	s0, 0x111
80208088:      	addi	s0, s0, -0x84
8020808c:      	rdtime	a0
80208090:      	li	a1, 0x64
80208094:      	mul	a1, a0, a1
80208098:      	mv	a0, s0
8020809a:      	auipc	ra, 0xf
8020809e:      	jalr	-0x52c(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
802080a2:      	mv	a0, tp
802080a4:      	li	a1, 0x7
802080a6:      	bltu	a0, a1, 0x802080ac <.Lpcrel_hi255+0x28>
802080aa:      	li	a0, 0x7
802080ac:      	ld	a1, 0x218(sp)
802080b0:      	add	a1, a1, s0
802080b2:      	ld	a2, 0x0(a1)
802080b4:      	and	a2, a2, s1
802080b6:      	bgeu	a0, a2, 0x802080be <.Lpcrel_hi255+0x3a>
802080ba:      	sh	a0, 0x3c(a1)
802080be:      	lw	a1, 0x0(s7)
802080c2:      	mv	a0, s0
802080c4:      	auipc	ra, 0x22
802080c8:      	jalr	0x464(ra) <_RNvMs_NtCsOumGHrL1FS_11vifast_core11state_writeINtNtB6_7machine7MachineNtNtB6_5store12UntypedStoreNtNtB6_8observer12NoopObserverE14yield_to_readyCs5RlLUJYNp1_19vifast_plat_riscv64>
802080cc:      	addi	a0, sp, 0x7ff
802080d0:      	addi	a0, a0, 0x399
802080d4:      	auipc	ra, 0xffff9
802080d8:      	jalr	-0x240(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
802080dc:      	sd	zero, 0x210(sp)
802080e0:      	li	a0, 0x1
802080e2:      	sd	a0, 0x158(sp)
802080e4:      	j	0x802074d6 <.Lpcrel_hi245+0xc0>
802080e8:      	addi	a0, s8, 0xa4
802080ec:      	li	a1, 0x1
802080ee:      	amoadd.w	zero, a1, (a0)

00000000802080f2 <.Lpcrel_hi434>:
802080f2:      	auipc	a0, 0xb
802080f6:      	lui	a1, 0x2
802080f8:      	addi	a1, a1, 0x6c0
802080fc:      	add	a1, a1, sp
802080fe:      	addi	a0, a0, 0x64e
80208102:      	mv	a2, s7
80208104:      	sd	a1, 0x40(a2)
80208106:      	sd	a0, 0x48(a2)

0000000080208108 <.Lpcrel_hi435>:
80208108:      	auipc	a0, 0x3d

000000008020810c <.Lpcrel_hi436>:
8020810c:      	auipc	a1, 0xd0
80208110:      	addi	a0, a0, -0x1af
80208114:      	addi	a2, a1, 0x734
80208118:      	j	0x8020814a <.Lpcrel_hi303+0xc>
8020811a:      	addi	a0, s8, 0xa4
8020811e:      	li	a1, 0x1
80208120:      	amoadd.w	zero, a1, (a0)

0000000080208124 <.Lpcrel_hi301>:
80208124:      	auipc	a0, 0xb
80208128:      	lui	a1, 0x1
8020812a:      	addi	a1, a1, 0x1d8
8020812e:      	add	a1, a1, sp
80208130:      	addi	a0, a0, 0x61c
80208134:      	mv	a2, s7
80208136:      	sd	a1, 0x40(a2)
80208138:      	sd	a0, 0x48(a2)

000000008020813a <.Lpcrel_hi302>:
8020813a:      	auipc	a0, 0x3d

000000008020813e <.Lpcrel_hi303>:
8020813e:      	auipc	a1, 0xd0
80208142:      	addi	a0, a0, -0x1e1
80208146:      	addi	a2, a1, 0x702
8020814a:      	lui	a1, 0x1
8020814c:      	addi	a1, a1, 0x6a0
80208150:      	add	a1, a1, sp
80208152:      	auipc	ra, 0xb
80208156:      	jalr	-0x4ce(ra) <_RNvNtCs7iMXh4TC98U_4core9panicking9panic_fmt>
8020815a:      	addi	a0, s8, 0xa4
8020815e:      	li	a1, 0x1
80208160:      	amoadd.w	zero, a1, (a0)

0000000080208164 <.Lpcrel_hi216>:
80208164:      	auipc	a0, 0xb
80208168:      	addi	a1, sp, 0x580
8020816c:      	addi	a0, a0, 0x5dc
80208170:      	mv	a2, s7
80208172:      	sd	a1, 0x40(a2)
80208174:      	sd	a0, 0x48(a2)

0000000080208176 <.Lpcrel_hi217>:
80208176:      	auipc	a0, 0x3d

000000008020817a <.Lpcrel_hi218>:
8020817a:      	auipc	a1, 0xd0
8020817e:      	addi	a0, a0, -0x21d
80208182:      	addi	a2, a1, 0x6c6
80208186:      	j	0x8020814a <.Lpcrel_hi303+0xc>
80208188:      	addi	a0, s8, 0xa4
8020818c:      	li	a1, 0x1
8020818e:      	amoadd.w	zero, a1, (a0)

0000000080208192 <.Lpcrel_hi229>:
80208192:      	auipc	a0, 0xb
80208196:      	addi	a1, sp, 0x580
8020819a:      	addi	a0, a0, 0x5ae
8020819e:      	mv	a2, s7
802081a0:      	sd	a1, 0x40(a2)
802081a2:      	sd	a0, 0x48(a2)

00000000802081a4 <.Lpcrel_hi230>:
802081a4:      	auipc	a0, 0x3d

00000000802081a8 <.Lpcrel_hi231>:
802081a8:      	auipc	a1, 0xd0
802081ac:      	addi	a0, a0, -0x24b
802081b0:      	addi	a2, a1, 0x698
802081b4:      	j	0x8020814a <.Lpcrel_hi303+0xc>
802081b6:      	ld	a0, 0x1f8(sp)
802081b8:      	addi	a0, a0, 0xa4
802081bc:      	li	a1, 0x1
802081be:      	amoadd.w	zero, a1, (a0)

00000000802081c2 <.Lpcrel_hi238>:
802081c2:      	auipc	a0, 0xb
802081c6:      	lui	a1, 0x1
802081c8:      	addi	a1, a1, 0x1b0
802081cc:      	add	a1, a1, sp
802081ce:      	addi	a0, a0, 0x57e
802081d2:      	mv	a2, s7
802081d4:      	sd	a1, 0x40(a2)
802081d6:      	sd	a0, 0x48(a2)

00000000802081d8 <.Lpcrel_hi239>:
802081d8:      	auipc	a0, 0x3d

00000000802081dc <.Lpcrel_hi240>:
802081dc:      	auipc	a1, 0xd0
802081e0:      	addi	a0, a0, -0x27f
802081e4:      	addi	a2, a1, 0x664
802081e8:      	j	0x8020814a <.Lpcrel_hi303+0xc>
802081ea:      	addi	a0, s8, 0xa4
802081ee:      	li	a1, 0x1
802081f0:      	amoadd.w	zero, a1, (a0)

00000000802081f4 <.Lpcrel_hi220>:
802081f4:      	auipc	a0, 0xb
802081f8:      	addi	a1, sp, 0x580
802081fc:      	addi	a0, a0, 0x54c
80208200:      	mv	a2, s7
80208202:      	sd	a1, 0x40(a2)
80208204:      	sd	a0, 0x48(a2)

0000000080208206 <.Lpcrel_hi221>:
80208206:      	auipc	a0, 0x3d

000000008020820a <.Lpcrel_hi222>:
8020820a:      	auipc	a1, 0xd0
8020820e:      	addi	a0, a0, -0x2ad
80208212:      	addi	a2, a1, 0x636
80208216:      	j	0x8020814a <.Lpcrel_hi303+0xc>
80208218:      	ld	a0, 0x1f8(sp)
8020821a:      	addi	a0, a0, 0xa4
8020821e:      	li	a1, 0x1
80208220:      	amoadd.w	zero, a1, (a0)

0000000080208224 <.Lpcrel_hi234>:
80208224:      	auipc	a0, 0xb
80208228:      	lui	a1, 0x1
8020822a:      	addi	a1, a1, 0x1b0
8020822e:      	add	a1, a1, sp
80208230:      	addi	a0, a0, 0x51c
80208234:      	lui	a2, 0x1
80208236:      	addi	a2, a2, 0x660
8020823a:      	add	a2, a2, sp
8020823c:      	sd	a1, 0x40(a2)
8020823e:      	sd	a0, 0x48(a2)

0000000080208240 <.Lpcrel_hi235>:
80208240:      	auipc	a0, 0x3d

0000000080208244 <.Lpcrel_hi236>:
80208244:      	auipc	a1, 0xd0
80208248:      	addi	a0, a0, -0x2e7
8020824c:      	addi	a2, a1, 0x5fc
80208250:      	j	0x8020814a <.Lpcrel_hi303+0xc>
80208252:      	addi	a0, s8, 0xa4
80208256:      	li	a1, 0x1
80208258:      	amoadd.w	zero, a1, (a0)

000000008020825c <.Lpcrel_hi242>:
8020825c:      	auipc	a0, 0xb
80208260:      	lui	a1, 0x1
80208262:      	addi	a1, a1, 0x1d8
80208266:      	add	a1, a1, sp
80208268:      	addi	a0, a0, 0x4e4
8020826c:      	mv	a2, s11
8020826e:      	sd	a1, 0x0(a2)
80208270:      	sd	a0, 0x8(a2)

0000000080208272 <.Lpcrel_hi243>:
80208272:      	auipc	a0, 0x3d

0000000080208276 <.Lpcrel_hi244>:
80208276:      	auipc	a1, 0xd0
8020827a:      	addi	a0, a0, -0x319
8020827e:      	addi	a2, a1, 0x5ca
80208282:      	addi	a1, sp, 0x7ff
80208286:      	addi	a1, a1, 0x399
8020828a:      	auipc	ra, 0xb
8020828e:      	jalr	-0x606(ra) <_RNvNtCs7iMXh4TC98U_4core9panicking9panic_fmt>

0000000080208292 <.Lpcrel_hi373>:
80208292:      	auipc	a3, 0xcf
80208296:      	addi	a3, a3, -0x412
8020829a:      	li	a2, 0x10
8020829c:      	li	a0, 0x0
8020829e:      	auipc	ra, 0xb
802082a2:      	jalr	0x7f8(ra) <_RNvNtNtCs7iMXh4TC98U_4core5slice5index16slice_index_fail>
802082a6:      	addi	a0, s8, 0xa4
802082aa:      	li	a1, 0x1
802082ac:      	amoadd.w	zero, a1, (a0)

00000000802082b0 <.Lpcrel_hi225>:
802082b0:      	auipc	a0, 0xb
802082b4:      	lui	a1, 0x1
802082b6:      	addi	a1, a1, 0x1d8
802082ba:      	add	a1, a1, sp
802082bc:      	addi	a0, a0, 0x490
802082c0:      	mv	a2, s7
802082c2:      	sd	a1, 0x40(a2)
802082c4:      	sd	a0, 0x48(a2)

00000000802082c6 <.Lpcrel_hi226>:
802082c6:      	auipc	a0, 0x3d

00000000802082ca <.Lpcrel_hi227>:
802082ca:      	auipc	a1, 0xd0
802082ce:      	addi	a0, a0, -0x36d
802082d2:      	addi	a2, a1, 0x576
802082d6:      	j	0x8020814a <.Lpcrel_hi303+0xc>
802082d8:      	addi	a0, s8, 0xa4
802082dc:      	li	a1, 0x1
802082de:      	amoadd.w	zero, a1, (a0)

00000000802082e2 <.Lpcrel_hi310>:
802082e2:      	auipc	a0, 0xb
802082e6:      	lui	a1, 0x2
802082e8:      	addi	a1, a1, 0x6c0
802082ec:      	add	a1, a1, sp
802082ee:      	addi	a0, a0, 0x45e
802082f2:      	mv	a2, s7
802082f4:      	sd	a1, 0x40(a2)
802082f6:      	sd	a0, 0x48(a2)

00000000802082f8 <.Lpcrel_hi311>:
802082f8:      	auipc	a0, 0x3d

00000000802082fc <.Lpcrel_hi312>:
802082fc:      	auipc	a1, 0xd0
80208300:      	addi	a0, a0, -0x39f
80208304:      	addi	a2, a1, 0x544
80208308:      	j	0x8020814a <.Lpcrel_hi303+0xc>

000000008020830a <.Lpcrel_hi415>:
8020830a:      	auipc	a3, 0xb9
8020830e:      	addi	a3, a3, -0x10a
80208312:      	li	a2, 0x10
80208314:      	li	a0, 0x0
80208316:      	mv	a1, a4
80208318:      	auipc	ra, 0xb
8020831c:      	jalr	0x77e(ra) <_RNvNtNtCs7iMXh4TC98U_4core5slice5index16slice_index_fail>

0000000080208320 <.Lpcrel_hi438>:
80208320:      	auipc	a2, 0xb9
80208324:      	addi	a2, a2, -0xf0
80208328:      	li	a1, 0x4
8020832a:      	auipc	ra, 0xc
8020832e:      	jalr	-0x7ee(ra) <_RNvNtCs7iMXh4TC98U_4core9panicking18panic_bounds_check>

0000000080208332 <.Lpcrel_hi297>:
80208332:      	auipc	a2, 0xb9
80208336:      	addi	a2, a2, -0x1f2
8020833a:      	li	a1, 0x2
8020833c:      	mv	a0, s0
8020833e:      	auipc	ra, 0xb
80208342:      	jalr	0x7fe(ra) <_RNvNtCs7iMXh4TC98U_4core9panicking18panic_bounds_check>
80208346:      	addi	a0, s8, 0xa4
8020834a:      	li	a1, 0x1
8020834c:      	amoadd.w	zero, a1, (a0)

0000000080208350 <.Lpcrel_hi410>:
80208350:      	auipc	a0, 0xb
80208354:      	lui	a1, 0x1
80208356:      	addi	a1, a1, 0x660
8020835a:      	add	a1, a1, sp
8020835c:      	addi	a0, a0, 0x3f0
80208360:      	mv	a2, s7
80208362:      	sd	a1, 0x40(a2)
80208364:      	sd	a0, 0x48(a2)

0000000080208366 <.Lpcrel_hi411>:
80208366:      	auipc	a0, 0x3d

000000008020836a <.Lpcrel_hi412>:
8020836a:      	auipc	a1, 0xd0
8020836e:      	addi	a0, a0, -0x40d
80208372:      	addi	a2, a1, 0x4d6
80208376:      	j	0x8020814a <.Lpcrel_hi303+0xc>

0000000080208378 <.Lpcrel_hi387>:
80208378:      	auipc	a3, 0xcf
8020837c:      	addi	a3, a3, -0x4e0
80208380:      	j	0x8020829a <.Lpcrel_hi373+0x8>

0000000080208382 <.Lpcrel_hi404>:
80208382:      	auipc	a3, 0xcf
80208386:      	addi	a3, a3, -0x532
8020838a:      	li	a2, 0x40
8020838e:      	j	0x80208314 <.Lpcrel_hi415+0xa>
80208390:      	addi	a0, s3, 0xa4
80208394:      	li	a1, 0x1
80208396:      	amoadd.w	zero, a1, (a0)

000000008020839a <.Lpcrel_hi382>:
8020839a:      	auipc	a0, 0xb
8020839e:      	lui	a1, 0x1
802083a0:      	addi	a1, a1, 0x660
802083a4:      	add	a1, a1, sp
802083a6:      	addi	a0, a0, 0x3a6
802083aa:      	mv	a2, s7
802083ac:      	sd	a1, 0x40(a2)
802083ae:      	sd	a0, 0x48(a2)

00000000802083b0 <.Lpcrel_hi383>:
802083b0:      	auipc	a0, 0x3d

00000000802083b4 <.Lpcrel_hi384>:
802083b4:      	auipc	a1, 0xd0
802083b8:      	addi	a0, a0, -0x457
802083bc:      	addi	a2, a1, 0x48c
802083c0:      	j	0x8020814a <.Lpcrel_hi303+0xc>
802083c2:      	addi	a0, s8, 0xa4
802083c6:      	li	a1, 0x1
802083c8:      	amoadd.w	zero, a1, (a0)

00000000802083cc <.Lpcrel_hi394>:
802083cc:      	auipc	a0, 0xb
802083d0:      	lui	a1, 0x1
802083d2:      	addi	a1, a1, 0x660
802083d6:      	add	a1, a1, sp
802083d8:      	addi	a0, a0, 0x374
802083dc:      	mv	a2, s11
802083de:      	sd	a1, 0x0(a2)
802083e0:      	sd	a0, 0x8(a2)

00000000802083e2 <.Lpcrel_hi395>:
802083e2:      	auipc	a0, 0x3d

00000000802083e6 <.Lpcrel_hi396>:
802083e6:      	auipc	a1, 0xd0
802083ea:      	addi	a0, a0, -0x489
802083ee:      	addi	a2, a1, 0x45a
802083f2:      	j	0x80208282 <.Lpcrel_hi244+0xc>
802083f4:      	addi	a0, s8, 0xa4
802083f8:      	li	a1, 0x1
802083fa:      	amoadd.w	zero, a1, (a0)

00000000802083fe <.Lpcrel_hi398>:
802083fe:      	auipc	a0, 0xb
80208402:      	lui	a1, 0x1
80208404:      	addi	a1, a1, 0x1b0
80208408:      	add	a1, a1, sp
8020840a:      	addi	a0, a0, 0x342
8020840e:      	mv	a2, s11
80208410:      	sd	a1, 0x0(a2)
80208412:      	sd	a0, 0x8(a2)

0000000080208414 <.Lpcrel_hi399>:
80208414:      	auipc	a0, 0x3d

0000000080208418 <.Lpcrel_hi400>:
80208418:      	auipc	a1, 0xd0
8020841c:      	addi	a0, a0, -0x4bb
80208420:      	addi	a2, a1, 0x428
80208424:      	j	0x80208282 <.Lpcrel_hi244+0xc>

0000000080208426 <.Lpcrel_hi215>:
80208426:      	auipc	a2, 0xb9
8020842a:      	addi	a2, a2, -0xe6
8020842e:      	li	a1, 0x4
80208430:      	mv	a0, s3
80208432:      	auipc	ra, 0xb
80208436:      	jalr	0x70a(ra) <_RNvNtCs7iMXh4TC98U_4core9panicking18panic_bounds_check>

000000008020843a <.Lpcrel_hi299>:
8020843a:      	auipc	a0, 0xb9
8020843e:      	addi	a0, a0, -0x2aa
80208442:      	li	a1, 0x18
80208444:      	auipc	ra, 0x0
80208448:      	jalr	0x7fc(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4fail>

000000008020844c <.Lpcrel_hi300>:
8020844c:      	auipc	a0, 0xb9
80208450:      	addi	a0, a0, -0x2f4
80208454:      	li	a1, 0x38
80208458:      	auipc	ra, 0x0
8020845c:      	jalr	0x7e8(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4fail>
80208460:      	addi	a0, s8, 0xa4
80208464:      	li	a1, 0x1
80208466:      	amoadd.w	zero, a1, (a0)

000000008020846a <.Lpcrel_hi265>:
8020846a:      	auipc	a0, 0xb
8020846e:      	addi	a1, sp, 0x580
80208472:      	addi	a0, a0, 0x2d6
80208476:      	mv	a2, s7
80208478:      	sd	a1, 0x40(a2)
8020847a:      	sd	a0, 0x48(a2)

000000008020847c <.Lpcrel_hi266>:
8020847c:      	auipc	a0, 0x3d

0000000080208480 <.Lpcrel_hi267>:
80208480:      	auipc	a1, 0xd0
80208484:      	addi	a0, a0, -0x523
80208488:      	addi	a2, a1, 0x3c0
8020848c:      	j	0x8020814a <.Lpcrel_hi303+0xc>
8020848e:      	addi	a0, s8, 0xa4
80208492:      	li	a1, 0x1
80208494:      	amoadd.w	zero, a1, (a0)

0000000080208498 <.Lpcrel_hi246>:
80208498:      	auipc	a0, 0xb
8020849c:      	lui	a1, 0x1
8020849e:      	addi	a1, a1, 0x1d8
802084a2:      	add	a1, a1, sp
802084a4:      	addi	a0, a0, 0x2a8
802084a8:      	mv	a2, s7
802084aa:      	sd	a1, 0x40(a2)
802084ac:      	sd	a0, 0x48(a2)

00000000802084ae <.Lpcrel_hi247>:
802084ae:      	auipc	a0, 0x3d

00000000802084b2 <.Lpcrel_hi248>:
802084b2:      	auipc	a1, 0xd0
802084b6:      	addi	a0, a0, -0x555
802084ba:      	addi	a2, a1, 0x38e
802084be:      	j	0x8020814a <.Lpcrel_hi303+0xc>
802084c0:      	addi	a0, s8, 0xa4
802084c4:      	li	a1, 0x1
802084c6:      	amoadd.w	zero, a1, (a0)

00000000802084ca <.Lpcrel_hi390>:
802084ca:      	auipc	a0, 0xb
802084ce:      	lui	a1, 0x1
802084d0:      	addi	a1, a1, 0x1b0
802084d4:      	add	a1, a1, sp
802084d6:      	addi	a0, a0, 0x276
802084da:      	mv	a2, s11
802084dc:      	sd	a1, 0x0(a2)
802084de:      	sd	a0, 0x8(a2)

00000000802084e0 <.Lpcrel_hi391>:
802084e0:      	auipc	a0, 0x3d

00000000802084e4 <.Lpcrel_hi392>:
802084e4:      	auipc	a1, 0xd0
802084e8:      	addi	a0, a0, -0x587
802084ec:      	addi	a2, a1, 0x35c
802084f0:      	j	0x80208282 <.Lpcrel_hi244+0xc>
802084f2:      	addi	a0, s8, 0xa4
802084f6:      	li	a1, 0x1
802084f8:      	amoadd.w	zero, a1, (a0)

00000000802084fc <.Lpcrel_hi323>:
802084fc:      	auipc	a0, 0xb
80208500:      	lui	a1, 0x1
80208502:      	addi	a1, a1, 0x1d8
80208506:      	add	a1, a1, sp
80208508:      	addi	a0, a0, 0x244
8020850c:      	mv	a2, s11
8020850e:      	sd	a1, 0x0(a2)
80208510:      	sd	a0, 0x8(a2)

0000000080208512 <.Lpcrel_hi324>:
80208512:      	auipc	a0, 0x3d

0000000080208516 <.Lpcrel_hi325>:
80208516:      	auipc	a1, 0xd0
8020851a:      	addi	a0, a0, -0x5b9
8020851e:      	addi	a2, a1, 0x32a
80208522:      	j	0x80208282 <.Lpcrel_hi244+0xc>

0000000080208524 <.Lpcrel_hi272>:
80208524:      	auipc	s3, 0x3e
80208528:      	addi	s3, s3, -0x1a4
8020852c:      	sd	s3, 0x618(s11)
80208530:      	ld	a0, 0x2f0(s8)
80208534:      	sd	a0, 0x0(s7)
80208538:      	addi	a1, s8, 0x300
8020853c:      	ld	a0, 0x10(a1)
8020853e:      	sd	a0, 0x20(s5)
80208542:      	ld	a0, 0x8(a1)
80208544:      	sd	a0, 0x640(s11)
80208548:      	ld	a0, 0x0(a1)
8020854a:      	sd	a0, 0x580(sp)
8020854e:      	ld	a0, 0x2f8(s8)
80208552:      	lui	a1, 0x1
80208554:      	addi	a1, a1, 0x660
80208558:      	add	a3, sp, a1

000000008020855c <.Lpcrel_hi273>:
8020855c:      	auipc	a1, 0xb
80208560:      	lui	a2, 0x2
80208562:      	addi	a2, a2, 0x6c0
80208566:      	add	s6, sp, a2
8020856a:      	lui	a2, 0x1
8020856c:      	addi	a2, a2, 0x1d8
80208570:      	add	a2, a2, sp
80208572:      	lui	a4, 0x2
80208574:      	addi	a4, a4, 0x6a0
80208578:      	add	s2, sp, a4
8020857c:      	addi	s5, sp, 0x580
80208580:      	sd	a0, 0x0(s11)
80208584:      	mv	s1, s8
80208586:      	addi	s8, sp, 0x7ff
8020858a:      	addi	s8, s8, 0x399
8020858e:      	addi	s4, a1, 0x1e4
80208592:      	sd	a3, 0x40(s7)
80208596:      	sd	s4, 0x48(s7)
8020859a:      	sd	s6, 0x50(s7)
8020859e:      	sd	s4, 0x58(s7)
802085a2:      	sd	a2, 0x60(s7)
802085a6:      	sd	s4, 0x68(s7)
802085aa:      	sd	s5, 0x70(s7)
802085ae:      	sd	s4, 0x78(s7)
802085b2:      	sd	s8, 0x80(s7)
802085b6:      	sd	s4, 0x88(s7)

00000000802085ba <.Lpcrel_hi274>:
802085ba:      	auipc	a0, 0xea

00000000802085be <.Lpcrel_hi275>:
802085be:      	auipc	a1, 0x3b
802085c2:      	addi	s9, a0, -0x47a
802085c6:      	addi	a2, a1, 0x312
802085ca:      	lui	a0, 0x1
802085cc:      	addi	a0, a0, 0x1b0
802085d0:      	add	a0, a0, sp
802085d2:      	lui	a1, 0x1
802085d4:      	addi	a1, a1, 0x6a0
802085d8:      	add	a3, sp, a1
802085dc:      	mv	a1, s9
802085de:      	auipc	ra, 0xa
802085e2:      	jalr	0x6be(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
802085e6:      	ld	a0, 0x198(sp)
802085e8:      	lw	a0, 0xc(a0)
802085ea:      	fence	r, rw
802085ee:      	sd	s3, 0x618(s11)
802085f2:      	sltiu	a1, a0, -0x1
802085f6:      	slli	a0, a0, 0x20
802085f8:      	srli	a0, a0, 0x20
802085fa:      	addi	a1, a1, -0x1
802085fc:      	or	a0, a0, a1
802085fe:      	sd	a0, 0x3e8(sp)

0000000080208602 <.Lpcrel_hi276>:
80208602:      	auipc	a0, 0x3a
80208606:      	ld	a1, 0x248(s1)
8020860a:      	ld	a0, -0x55a(a0)

000000008020860e <.Lpcrel_hi277>:
8020860e:      	auipc	a2, 0x3a
80208612:      	ld	a2, -0x5b6(a2)
80208616:      	srli	a3, a1, 0x1
8020861a:      	and	a0, a0, a3
8020861c:      	sub	a1, a1, a0

000000008020861e <.Lpcrel_hi278>:
8020861e:      	auipc	a0, 0x3a
80208622:      	srli	a3, a1, 0x2
80208626:      	and	a1, a1, a2
80208628:      	and	a2, a2, a3

000000008020862a <.Lpcrel_hi279>:
8020862a:      	auipc	a3, 0x3a
8020862e:      	ld	a0, -0x5f6(a0)
80208632:      	ld	a3, -0x452(a3)
80208636:      	add	a1, a1, a2
80208638:      	srli	a2, a1, 0x4
8020863c:      	add	a1, a1, a2
8020863e:      	and	a0, a0, a1
80208640:      	mul	a0, a0, a3
80208644:      	srli	a0, a0, 0x38
80208646:      	fence	r, rw
8020864a:      	mv	a1, s2
8020864c:      	sw	a0, 0x8(a1)
8020864e:      	addi	a2, s1, 0x300
80208652:      	ld	a0, 0x8(a2)
80208654:      	sd	a0, 0x0(s7)
80208658:      	ld	a0, 0x2f0(s1)
8020865c:      	sd	a0, 0x20(a1)
8020865e:      	ld	a0, 0x10(a2)
80208660:      	sd	a0, 0x640(s11)
80208664:      	ld	a0, 0x0(a2)
80208666:      	lui	a1, 0x2
80208668:      	addi	a1, a1, 0x6a8
8020866c:      	add	a1, a1, sp

000000008020866e <.Lpcrel_hi280>:
8020866e:      	auipc	a2, 0xb
80208672:      	addi	a3, sp, 0x3e8

0000000080208674 <.Lpcrel_hi281>:
80208674:      	auipc	a4, 0xc
80208678:      	addi	a2, a2, 0x52c
8020867c:      	addi	a4, a4, -0x7a2
80208680:      	sd	a0, 0x580(sp)
80208684:      	ld	a0, 0x2f8(s1)
80208688:      	sd	a1, 0x40(s7)
8020868c:      	sd	a2, 0x48(s7)
80208690:      	lui	a1, 0x1
80208692:      	addi	a1, a1, 0x660
80208696:      	add	a1, a1, sp
80208698:      	sd	a1, 0x50(s7)
8020869c:      	sd	s4, 0x58(s7)
802086a0:      	sd	s6, 0x60(s7)
802086a4:      	sd	s4, 0x68(s7)
802086a8:      	lui	a1, 0x1
802086aa:      	addi	a1, a1, 0x1d8
802086ae:      	add	a1, a1, sp
802086b0:      	sd	a1, 0x70(s7)
802086b4:      	sd	s4, 0x78(s7)
802086b8:      	sd	s5, 0x80(s7)
802086bc:      	sd	s4, 0x88(s7)
802086c0:      	sd	s8, 0x90(s7)
802086c4:      	sd	s4, 0x98(s7)
802086c8:      	sd	a0, 0x0(s11)
802086cc:      	sd	a3, 0xa0(s7)
802086d0:      	sd	a4, 0xa8(s7)

00000000802086d4 <.Lpcrel_hi282>:
802086d4:      	auipc	a2, 0x3d
802086d8:      	addi	a2, a2, 0x1d5
802086dc:      	lui	a0, 0x1
802086de:      	addi	a0, a0, 0x1b0
802086e2:      	add	a0, a0, sp
802086e4:      	lui	a1, 0x1
802086e6:      	addi	a1, a1, 0x6a0
802086ea:      	add	a3, sp, a1
802086ee:      	mv	a1, s9
802086f0:      	auipc	ra, 0xa
802086f4:      	jalr	0x5ac(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>

00000000802086f8 <.Lpcrel_hi283>:
802086f8:      	auipc	a0, 0x1be

00000000802086fc <.Lpcrel_hi284>:
802086fc:      	auipc	a1, 0x1c8
80208700:      	addi	a0, a0, 0x788
80208704:      	addi	a1, a1, 0x504
80208708:      	sub	a2, a1, a0
8020870c:      	sd	a0, 0x640(s11)
80208710:      	sd	s3, 0x0(s11)
80208714:      	sltu	a0, a1, a2

0000000080208718 <.Lpcrel_hi285>:
80208718:      	auipc	a1, 0xb
8020871c:      	addi	a0, a0, -0x1
8020871e:      	addi	a1, a1, 0x662
80208722:      	and	a0, a0, a2

0000000080208724 <.Lpcrel_hi286>:
80208724:      	auipc	a2, 0x3a
80208728:      	sd	a0, 0x580(sp)
8020872c:      	addi	a0, a2, -0x4d4
80208730:      	lui	a2, 0x1
80208732:      	addi	a2, a2, 0x1d8
80208736:      	add	a2, a2, sp
80208738:      	sd	a2, 0x40(s7)
8020873c:      	lui	a2, 0x1
8020873e:      	addi	a2, a2, 0x1d8
80208742:      	add	s6, sp, a2
80208746:      	sd	a1, 0x48(s7)
8020874a:      	sd	a0, 0x50(s7)
8020874e:      	sd	s4, 0x58(s7)
80208752:      	sd	s5, 0x60(s7)
80208756:      	sd	s4, 0x68(s7)

000000008020875a <.Lpcrel_hi287>:
8020875a:      	auipc	a2, 0x3c
8020875e:      	addi	a2, a2, 0x767
80208762:      	addi	a0, sp, 0x7ff
80208766:      	addi	a0, a0, 0x399
8020876a:      	lui	a1, 0x1
8020876c:      	addi	a1, a1, 0x6a0
80208770:      	add	a3, sp, a1
80208774:      	mv	a1, s9
80208776:      	addi	s2, sp, 0x7ff
8020877a:      	addi	s2, s2, 0x399
8020877e:      	auipc	ra, 0xa
80208782:      	jalr	0x51e(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
80208786:      	lb	a0, 0xf(s1)
8020878a:      	fence	r, rw
8020878e:      	ld	a1, 0x230(s1)
80208792:      	fence	r, rw
80208796:      	ld	a2, 0x220(s1)
8020879a:      	fence	r, rw
8020879e:      	ld	a3, 0x210(s1)
802087a2:      	fence	r, rw
802087a6:      	ld	a4, 0x228(s1)
802087aa:      	fence	r, rw
802087ae:      	ld	a5, 0x218(s1)
802087b2:      	snez	a0, a0
802087b6:      	fence	r, rw
802087ba:      	mv	s1, s11
802087bc:      	sd	a5, 0x20(s1)
802087be:      	sb	a0, 0x28(s11)
802087c2:      	sd	a1, 0x0(s1)
802087c4:      	sd	a2, 0x8(s1)
802087c6:      	sd	a3, 0x10(s1)
802087c8:      	sd	a4, 0x18(s1)
802087ca:      	sd	s3, 0x580(sp)

00000000802087ce <.Lpcrel_hi288>:
802087ce:      	auipc	a1, 0xb
802087d2:      	sb	a0, 0x640(s11)
802087d6:      	addi	a0, a1, 0x60a
802087da:      	sd	s6, 0x40(s7)
802087de:      	mv	a1, s7
802087e0:      	sd	a0, 0x48(a1)
802087e2:      	sd	s2, 0x50(s7)
802087e6:      	sd	s4, 0x58(s7)
802087ea:      	addi	a0, sp, 0x7ff
802087ee:      	addi	a0, a0, 0x3a1
802087f2:      	sd	a0, 0x60(a1)
802087f4:      	sd	s4, 0x68(s7)
802087f8:      	addi	a0, sp, 0x7ff
802087fc:      	addi	a0, a0, 0x3a9
80208800:      	sd	a0, 0x70(a1)
80208802:      	sd	s4, 0x78(s7)
80208806:      	addi	a0, sp, 0x7ff
8020880a:      	addi	a0, a0, 0x3b1
8020880e:      	sd	a0, 0x80(a1)
80208810:      	sd	s4, 0x88(s7)
80208814:      	addi	a0, sp, 0x7ff
80208818:      	addi	a0, a0, 0x3b9
8020881c:      	sd	a0, 0x90(a1)
8020881e:      	sd	s4, 0x208(sp)
80208822:      	sd	s4, 0x98(s7)

0000000080208826 <.Lpcrel_hi289>:
80208826:      	auipc	a2, 0x3b
8020882a:      	addi	a2, a2, -0x61b
8020882e:      	addi	a0, sp, 0x580
80208832:      	lui	a1, 0x1
80208834:      	addi	a1, a1, 0x6a0
80208838:      	add	a3, sp, a1
8020883c:      	mv	a1, s9
8020883e:      	auipc	ra, 0xa
80208842:      	jalr	0x45e(ra) <_RNvNtCs7iMXh4TC98U_4core3fmt5write>
80208846:      	li	s5, 0x0
80208848:      	addi	a0, s10, 0x7ff
8020884c:      	sd	a0, 0x218(sp)
80208850:      	li	s9, 0x158

0000000080208854 <.Lpcrel_hi290>:
80208854:      	auipc	a0, 0x110
80208858:      	li	s1, 0x2
8020885a:      	addi	s2, a0, 0x7ac
8020885e:      	lui	a0, 0xac
80208862:      	lui	s8, 0x2
80208864:      	addi	s3, a0, -0x278
80208868:      	addi	s4, s8, -0x120
8020886c:      	li	s6, 0x64
80208870:      	add	s4, s4, s10
80208872:      	add	s8, s8, s10
80208874:      	addi	a0, s10, 0x680
80208878:      	sd	a0, 0x210(sp)
8020887c:      	li	a0, 0x6
8020887e:      	beq	s5, a0, 0x80208b98 <.Lpcrel_hi366+0x10>
80208882:      	ld	a0, 0x218(sp)
80208886:      	lbu	a0, 0x491(a0)
8020888a:      	bnez	a0, 0x802088a4 <.Lpcrel_hi290+0x50>
8020888c:      	lw	a2, -0xe0(s8)
80208890:      	lui	a0, 0x1
80208892:      	addi	a0, a0, 0x6a0
80208896:      	add	a0, a0, sp
80208898:      	ld	a1, 0x210(sp)
8020889c:      	auipc	ra, 0x0
802088a0:      	jalr	0x3ec(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4turn>
802088a4:      	mv	a0, tp
802088a6:      	sltiu	a1, a0, 0x8
802088aa:      	neg	a1, a1
802088ae:      	and	a0, a0, a1
802088b0:      	mul	a1, a0, s9
802088b4:      	sd	a0, 0x580(sp)
802088b8:      	ld	a0, 0x220(sp)
802088bc:      	add	a1, a1, a0
802088be:      	lw	a0, 0x150(a1)
802088c2:      	fence	r, rw
802088c6:      	bnez	a0, 0x802089ea <.Lpcrel_hi296+0x12>
802088ca:      	addiw	s5, s5, 0x1
802088cc:      	lui	a0, 0x1
802088ce:      	addi	a0, a0, 0x6a0
802088d2:      	add	a0, a0, sp
802088d4:      	auipc	ra, 0xe
802088d8:      	jalr	0x1f4(ra) <_RNvMNtCsZnbdlsuctR_18vifast_plat_common8irq_lockINtB2_10IrqMcsLockuNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateE20lock_irqsave_boundedB17_>
802088dc:      	lbu	a0, 0x58(s7)
802088e0:      	bne	a0, s1, 0x802088ee <.Lpcrel_hi290+0x9a>
802088e4:      	auipc	ra, 0xe
802088e8:      	jalr	0x336(ra) <_RNvNtCs5RlLUJYNp1_19vifast_plat_riscv643ipi18drain_hart_current>
802088ec:      	j	0x802088cc <.Lpcrel_hi290+0x78>
802088ee:      	mv	a4, s7
802088f0:      	ld	a0, 0x40(a4)
802088f2:      	ld	a1, 0x48(a4)
802088f4:      	ld	a2, 0x50(a4)
802088f6:      	ld	a3, 0x58(a4)
802088f8:      	mv	a4, s11
802088fa:      	sd	a0, 0x0(a4)
802088fc:      	sd	a1, 0x8(a4)
802088fe:      	sd	a2, 0x10(a4)
80208900:      	sd	a3, 0x18(a4)
80208902:      	ld	a0, 0x1f8(sp)
80208904:      	ld	a0, 0x140(a0)
80208908:      	fence	r, rw
8020890c:      	mv	s10, s2
8020890e:      	beqz	a0, 0x80208912 <.Lpcrel_hi290+0xbe>
80208910:      	mv	s10, a0
80208912:      	rdtime	a0
80208916:      	mul	a1, a0, s6
8020891a:      	mv	a0, s10
8020891c:      	auipc	ra, 0xe
80208920:      	jalr	0x252(ra) <_RNvMs0_NtCsOumGHrL1FS_11vifast_core7machineINtB5_7MachineNtNtB7_5store12UntypedStoreNtNtB7_8observer12NoopObserverE7set_nowCs5RlLUJYNp1_19vifast_plat_riscv64>
80208924:      	mv	a0, tp
80208926:      	li	a1, 0x7
80208928:      	bltu	a0, a1, 0x8020892e <.Lpcrel_hi290+0xda>
8020892c:      	li	a0, 0x7
8020892e:      	add	a1, s10, s3
80208932:      	ld	a2, 0x0(a1)
80208934:      	ld	a3, 0x80(sp)
80208936:      	and	a2, a2, a3
80208938:      	bgeu	a0, a2, 0x80208940 <.Lpcrel_hi290+0xec>
8020893c:      	sh	a0, 0x3c(a1)
80208940:      	addi	a2, sp, 0x228
80208942:      	mv	a0, s10
80208944:      	mv	a1, s4
80208946:      	auipc	ra, 0xffffa
8020894a:      	jalr	0x628(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_ev7service>
8020894e:      	addi	a0, sp, 0x7ff
80208952:      	addi	a0, a0, 0x399
80208956:      	auipc	ra, 0xffff8
8020895a:      	jalr	0x53e(ra) <_RINvNtCs7iMXh4TC98U_4core3ptr9drop_glueINtNtCsZnbdlsuctR_18vifast_plat_common8irq_lock11IrqMcsGuarduNtNtCs5RlLUJYNp1_19vifast_plat_riscv648irq_lock8IrqStateEECscopu1BiSp6p_19vifast_kbin_riscv64>
8020895e:      	ld	a0, 0x240(sp)
80208962:      	ld	a1, 0x228(sp)
80208966:      	beqz	a0, 0x8020887c <.Lpcrel_hi290+0x28>
80208968:      	beqz	a1, 0x8020887c <.Lpcrel_hi290+0x28>
8020896a:      	j	0x80208b9c <.Lpcrel_hi366+0x14>

000000008020896c <.Lpcrel_hi293>:
8020896c:      	auipc	a1, 0x3e
80208970:      	ld	a2, 0x1a0(sp)
80208972:      	sd	a2, 0x580(sp)
80208976:      	sd	a0, 0x0(s11)
8020897a:      	addi	a0, a1, -0x5ec
8020897e:      	addi	a1, sp, 0x580
80208982:      	sd	a0, 0x640(s11)

0000000080208986 <.Lpcrel_hi294>:
80208986:      	auipc	a0, 0xb
8020898a:      	addi	a0, a0, -0x246
8020898e:      	lui	a2, 0x1
80208990:      	addi	a2, a2, 0x660
80208994:      	add	a2, a2, sp
80208996:      	mv	a3, s7
80208998:      	sd	a1, 0x40(a3)
8020899a:      	sd	a0, 0x48(a3)
8020899c:      	sd	a2, 0x50(a3)
8020899e:      	sd	a0, 0x58(a3)
802089a0:      	addi	a1, sp, 0x7ff
802089a4:      	addi	a1, a1, 0x399
802089a8:      	lui	a2, 0x2
802089aa:      	addi	a2, a2, 0x6c0
802089ae:      	add	a2, a2, sp
802089b0:      	sd	a1, 0x60(a3)
802089b2:      	sd	a0, 0x68(a3)
802089b4:      	sd	a2, 0x70(a3)
802089b6:      	sd	a0, 0x78(a3)

00000000802089b8 <.Lpcrel_hi295>:
802089b8:      	auipc	a1, 0x3c
802089bc:      	addi	a1, a1, 0x269
802089c0:      	lui	a0, 0x1
802089c2:      	addi	a0, a0, 0x1d8
802089c6:      	add	a0, a0, sp
802089c8:      	lui	a2, 0x1
802089ca:      	addi	a2, a2, 0x6a0
802089ce:      	add	a2, a2, sp
802089d0:      	auipc	ra, 0xe
802089d4:      	jalr	-0x1d2(ra) <_RNvYINtCsZnbdlsuctR_18vifast_plat_common14PlatformWriterNtCs5RlLUJYNp1_19vifast_plat_riscv6411Riscv64VirtENtNtCs7iMXh4TC98U_4core3fmt5Write9write_fmtBU_>

00000000802089d8 <.Lpcrel_hi296>:
802089d8:      	auipc	a0, 0xb8
802089dc:      	addi	a0, a0, 0x746
802089e0:      	li	a1, 0x1b
802089e2:      	auipc	ra, 0x0
802089e6:      	jalr	0x25e(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4fail>
802089ea:      	ld	a0, 0x1f8(sp)
802089ec:      	addi	a0, a0, 0xa4
802089f0:      	li	a1, 0x1
802089f2:      	amoadd.w	zero, a1, (a0)
802089f6:      	addi	a0, sp, 0x580
802089fa:      	mv	a1, s7
802089fc:      	sd	a0, 0x40(a1)
802089fe:      	ld	a0, 0x208(sp)
80208a02:      	sd	a0, 0x48(a1)

0000000080208a04 <.Lpcrel_hi291>:
80208a04:      	auipc	a0, 0x3c

0000000080208a08 <.Lpcrel_hi292>:
80208a08:      	auipc	a1, 0xd0
80208a0c:      	addi	a0, a0, 0x555
80208a10:      	addi	a2, a1, -0x1c8
80208a14:      	j	0x8020814a <.Lpcrel_hi303+0xc>
80208a18:      	addi	a0, s0, 0xa4
80208a1c:      	li	a1, 0x1
80208a1e:      	amoadd.w	zero, a1, (a0)

0000000080208a22 <.Lpcrel_hi328>:
80208a22:      	auipc	a0, 0xb
80208a26:      	lui	a1, 0x2
80208a28:      	addi	a1, a1, 0x6a8
80208a2c:      	add	a1, a1, sp
80208a2e:      	addi	a0, a0, -0x2e2
80208a32:      	mv	a2, s11
80208a34:      	sd	a1, 0x0(a2)
80208a36:      	sd	a0, 0x8(a2)

0000000080208a38 <.Lpcrel_hi329>:
80208a38:      	auipc	a0, 0x3c

0000000080208a3c <.Lpcrel_hi330>:
80208a3c:      	auipc	a1, 0xd0
80208a40:      	addi	a0, a0, 0x521
80208a44:      	addi	a2, a1, -0x1fc
80208a48:      	j	0x80208282 <.Lpcrel_hi244+0xc>
80208a4a:      	ld	a0, 0x1f8(sp)
80208a4c:      	addi	a0, a0, 0xa4
80208a50:      	li	a1, 0x1
80208a52:      	amoadd.w	zero, a1, (a0)

0000000080208a56 <.Lpcrel_hi333>:
80208a56:      	auipc	a0, 0xb
80208a5a:      	lui	a1, 0x1
80208a5c:      	addi	a1, a1, 0x660
80208a60:      	add	a1, a1, sp
80208a62:      	addi	a0, a0, -0x316
80208a66:      	mv	a2, s7
80208a68:      	sd	a1, 0x40(a2)
80208a6a:      	sd	a0, 0x48(a2)

0000000080208a6c <.Lpcrel_hi334>:
80208a6c:      	auipc	a0, 0x3c

0000000080208a70 <.Lpcrel_hi335>:
80208a70:      	auipc	a1, 0xd0
80208a74:      	addi	a0, a0, 0x4ed
80208a78:      	addi	a2, a1, -0x230
80208a7c:      	j	0x8020814a <.Lpcrel_hi303+0xc>

0000000080208a80 <.Lpcrel_hi378>:
80208a80:      	auipc	a2, 0xe9
80208a84:      	addi	a2, a2, -0x358
80208a88:      	j	0x80208ac2 <.Lpcrel_hi381+0x8>
80208a8a:      	addi	a0, s8, 0xa4
80208a8e:      	li	a1, 0x1
80208a90:      	amoadd.w	zero, a1, (a0)

0000000080208a94 <.Lpcrel_hi252>:
80208a94:      	auipc	a0, 0xb
80208a98:      	addi	a1, sp, 0x580
80208a9c:      	addi	a0, a0, -0x354
80208aa0:      	mv	a2, s7
80208aa2:      	sd	a1, 0x40(a2)
80208aa4:      	sd	a0, 0x48(a2)

0000000080208aa6 <.Lpcrel_hi253>:
80208aa6:      	auipc	a0, 0x3c

0000000080208aaa <.Lpcrel_hi254>:
80208aaa:      	auipc	a1, 0xd0
80208aae:      	addi	a0, a0, 0x4b3
80208ab2:      	addi	a2, a1, -0x26a
80208ab6:      	j	0x8020814a <.Lpcrel_hi303+0xc>

0000000080208aba <.Lpcrel_hi381>:
80208aba:      	auipc	a2, 0xe9
80208abe:      	addi	a2, a2, 0x346
80208ac2:      	li	a0, 0x60
80208ac6:      	li	a1, 0x60
80208aca:      	auipc	ra, 0xb
80208ace:      	jalr	0x72(ra) <_RNvNtCs7iMXh4TC98U_4core9panicking18panic_bounds_check>
80208ad2:      	addi	a0, a0, -0x1
80208ad4:      	li	a1, 0x60
80208ad8:      	bltu	a0, a1, 0x80208ae0 <.Lpcrel_hi402>
80208adc:      	li	a0, 0x60

0000000080208ae0 <.Lpcrel_hi402>:
80208ae0:      	auipc	a2, 0xe9
80208ae4:      	addi	a2, a2, -0x3b8
80208ae8:      	j	0x80208ac6 <.Lpcrel_hi381+0xc>

0000000080208aea <.Lpcrel_hi309>:
80208aea:      	auipc	a0, 0xb8
80208aee:      	addi	a0, a0, 0x6be
80208af2:      	li	a1, 0x1c
80208af4:      	auipc	ra, 0x0
80208af8:      	jalr	0x14c(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4fail>

0000000080208afc <.Lpcrel_hi321>:
80208afc:      	auipc	a0, 0xb8
80208b00:      	addi	a0, a0, 0x6c8
80208b04:      	j	0x80208454 <.Lpcrel_hi300+0x8>

0000000080208b06 <.Lpcrel_hi432>:
80208b06:      	auipc	a0, 0xb8
80208b0a:      	addi	a0, a0, 0x712
80208b0e:      	li	a1, 0x14
80208b10:      	auipc	ra, 0x0
80208b14:      	jalr	0x130(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4fail>

0000000080208b18 <.Lpcrel_hi332>:
80208b18:      	auipc	a2, 0xe9
80208b1c:      	addi	a2, a2, 0x5f8
80208b20:      	li	a0, 0x20
80208b24:      	li	a1, 0x20
80208b28:      	auipc	ra, 0xb
80208b2c:      	jalr	0x14(ra) <_RNvNtCs7iMXh4TC98U_4core9panicking18panic_bounds_check>
80208b30:      	addi	a0, s8, 0xa4
80208b34:      	li	a1, 0x1
80208b36:      	amoadd.w	zero, a1, (a0)

0000000080208b3a <.Lpcrel_hi351>:
80208b3a:      	auipc	a0, 0xb
80208b3e:      	lui	a1, 0x2
80208b40:      	addi	a1, a1, 0x6a0
80208b44:      	add	a1, a1, sp
80208b46:      	addi	a0, a0, -0x3fa
80208b4a:      	mv	a2, s7
80208b4c:      	sd	a1, 0x40(a2)
80208b4e:      	sd	a0, 0x48(a2)

0000000080208b50 <.Lpcrel_hi352>:
80208b50:      	auipc	a0, 0x3c

0000000080208b54 <.Lpcrel_hi353>:
80208b54:      	auipc	a1, 0xd0
80208b58:      	addi	a0, a0, 0x409
80208b5c:      	addi	a2, a1, -0x314
80208b60:      	j	0x8020814a <.Lpcrel_hi303+0xc>
80208b64:      	addi	a0, s8, 0xa4
80208b68:      	li	a1, 0x1
80208b6a:      	amoadd.w	zero, a1, (a0)

0000000080208b6e <.Lpcrel_hi364>:
80208b6e:      	auipc	a0, 0xb
80208b72:      	lui	a1, 0x2
80208b74:      	addi	a1, a1, 0x6a8
80208b78:      	add	a1, a1, sp
80208b7a:      	addi	a0, a0, -0x42e
80208b7e:      	mv	a2, s7
80208b80:      	sd	a1, 0x40(a2)
80208b82:      	sd	a0, 0x48(a2)

0000000080208b84 <.Lpcrel_hi365>:
80208b84:      	auipc	a0, 0x3c

0000000080208b88 <.Lpcrel_hi366>:
80208b88:      	auipc	a1, 0xd0
80208b8c:      	addi	a0, a0, 0x3d5
80208b90:      	addi	a2, a1, -0x348
80208b94:      	j	0x8020814a <.Lpcrel_hi303+0xc>
80208b98:      	ld	a0, 0x240(sp)
80208b9c:      	lbu	t0, 0x270(sp)
80208ba0:      	lbu	a2, 0x271(sp)
80208ba4:      	addi	a1, sp, 0x200
80208ba6:      	ld	a3, 0x38(a1)
80208ba8:      	ld	a4, 0x48(a1)
80208baa:      	ld	a5, 0x50(a1)
80208bac:      	ld	a6, 0x58(a1)
80208bb0:      	addi	a7, sp, 0x290
80208bb4:      	addi	s1, sp, 0x2a8
80208bb6:      	ld	a1, 0x1e8(sp)
80208bb8:      	addi	a1, a1, 0x20
80208bbc:      	sd	a7, 0x60(s7)
80208bc0:      	sd	s1, 0x68(s7)
80208bc4:      	mv	s1, s7
80208bc6:      	sd	a1, 0x70(s1)
80208bc8:      	ld	a1, 0x1d8(sp)
80208bca:      	sd	a1, 0x78(s1)
80208bcc:      	sd	a0, 0x80(s1)
80208bce:      	sd	a3, 0x88(s1)
80208bd0:      	sd	a4, 0x90(s1)
80208bd2:      	sd	a5, 0x98(s1)
80208bd4:      	sd	s0, 0xc0(s1)
80208bd6:      	ld	a0, 0x1c0(sp)
80208bd8:      	sw	a0, 0xc8(s7)
80208bdc:      	sb	a2, 0xcc(s7)
80208be0:      	sb	t0, 0xcd(s7)
80208be4:      	ld	a0, 0xf8(sp)
80208be6:      	sd	a0, 0x40(s1)
80208be8:      	ld	a0, 0x100(sp)
80208bea:      	sd	a0, 0x48(s1)
80208bec:      	ld	a0, 0x128(sp)
80208bee:      	sd	a0, 0x50(s1)
80208bf0:      	ld	a0, 0x130(sp)
80208bf2:      	sd	a0, 0x58(s1)
80208bf4:      	ld	a0, 0x58(sp)
80208bf6:      	sb	a0, 0xce(s7)
80208bfa:      	ld	a0, 0x170(sp)
80208bfc:      	sb	a0, 0xcf(s7)
80208c00:      	ld	a0, 0x50(sp)
80208c02:      	sb	a0, 0xd0(s7)
80208c06:      	ld	a0, 0x60(sp)
80208c08:      	sb	a0, 0xd1(s7)
80208c0c:      	sd	a6, 0xa0(s7)
80208c10:      	ld	a0, 0x1c8(sp)
80208c12:      	sd	a0, 0xa8(s1)
80208c14:      	ld	a0, 0x1d0(sp)
80208c16:      	sd	a0, 0xb0(s1)
80208c18:      	ld	a0, 0x48(sp)
80208c1a:      	sd	a0, 0xb8(s1)
80208c1c:      	lui	a0, 0x1
80208c1e:      	addi	a0, a0, 0x6a0
80208c22:      	add	a0, a0, sp
80208c24:      	auipc	ra, 0x6
80208c28:      	jalr	0x380(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv649proc_halt8evidence>

0000000080208c2c <.Lpcrel_hi264>:
80208c2c:      	auipc	a0, 0xb8
80208c30:      	addi	a0, a0, 0x4cc
80208c34:      	li	a1, 0x26
80208c38:      	auipc	ra, 0x0
80208c3c:      	jalr	0x8(ra) <_RNvNtCscopu1BiSp6p_19vifast_kbin_riscv647proc_rt4fail>
