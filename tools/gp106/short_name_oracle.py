#!/usr/bin/env python3
"""Execute 580.178.04's GPU short-name lookup in Unicorn on synthetic inputs.

Runs the original instructions of `_nv030699rm` -> `_nv000078rm` -> `_nv019378rm`
-> `_nv019379rm` (plus `_nv035583rm`, `_nv017008rm`, `_nv017006rm`, `_nv046890rm`,
`_nv046891rm`, `_nv046892rm`, `_nv000076rm`) from `nv-kernel.o_binary` in private
emulator RAM using synthetic `(tag, key)` pairs. Never touches hardware or real keys.

Generates `src/nvidia/src/gpu/short_name_vectors.rs` (Evidence class [E]).

  short_name_oracle.py          write src/nvidia/src/gpu/short_name_vectors.rs
  short_name_oracle.py --check  fail if that file differs
"""
from __future__ import annotations

import argparse
import hashlib
import hmac as py_hmac
from pathlib import Path
import struct
import subprocess
import sys

from unicorn import UC_ARCH_X86, UC_MODE_64, UC_HOOK_CODE, Uc
from unicorn.x86_const import (
    UC_X86_REG_RAX, UC_X86_REG_RBP, UC_X86_REG_RCX, UC_X86_REG_RDI,
    UC_X86_REG_RDX, UC_X86_REG_RIP, UC_X86_REG_RSI, UC_X86_REG_RSP,
)

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tools'))
from _binary_path import resolve_580_binary  # noqa: E402
from generate_pascal_device_names import relocations, rodata_target  # noqa: E402
from generate_pf_board_ids import find_rustfmt, load_symbols, parse_elf64  # noqa: E402

OUTPUT = ROOT / 'src/nvidia/src/gpu/short_name_vectors.rs'

TEXT_BASE = 0x10000000
RODATA_BASE = 0x18000000
DATA_BASE = 0x28000000
BSS_BASE = 0x29000000
STUB_BASE = 0x30000000
GPU_BASE = 0x31000000
HEAP_BASE = 0x32000000
OUT_BUF = 0x33000000
SYNTH_DATA = 0x34000000
STACK_BASE = 0x40000000
RMSTACK_BASE = 0x41000000
STOP_ADDR = 0x50000000

TABLE1_OFF = 0x4cd8140
TABLE1_COUNT = 0x4de
TABLE2_START = 0x4cc8fe8
TABLE2_END = 0x4cd8138

R_X86_64_64 = 1
R_X86_64_PC32 = 2
R_X86_64_32S = 11

# Minimal pure-Python AES-128-ECB encryption for constructing synthetic test vectors.
_AES_SBOX = (
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
)
_RCON = (0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36)


def _xtime(a: int) -> int:
    return ((a << 1) ^ 0x1b) & 0xff if (a & 0x80) else (a << 1) & 0xff


def aes128_encrypt_block(key: bytes, block: bytes) -> bytes:
    rk = list(key)
    for r in range(10):
        t = rk[-4:]
        t = [_AES_SBOX[t[1]] ^ _RCON[r], _AES_SBOX[t[2]], _AES_SBOX[t[3]], _AES_SBOX[t[0]]]
        for i in range(4):
            w_prev = rk[-16:-12]
            t = [w_prev[j] ^ t[j] for j in range(4)]
            rk.extend(t)
    s = [block[i] ^ rk[i] for i in range(16)]
    for rnd in range(1, 11):
        s = [_AES_SBOX[b] for b in s]
        # ShiftRows (column-major 4x4)
        s = [
            s[0], s[5], s[10], s[15],
            s[4], s[9], s[14], s[3],
            s[8], s[13], s[2], s[7],
            s[12], s[1], s[6], s[11],
        ]
        if rnd < 10:
            ns = []
            for c in range(4):
                a0, a1, a2, a3 = s[4 * c:4 * c + 4]
                t = a0 ^ a1 ^ a2 ^ a3
                ns.extend([
                    a0 ^ t ^ _xtime(a0 ^ a1),
                    a1 ^ t ^ _xtime(a1 ^ a2),
                    a2 ^ t ^ _xtime(a2 ^ a3),
                    a3 ^ t ^ _xtime(a3 ^ a0),
                ])
            s = ns
        s = [s[i] ^ rk[16 * rnd + i] for i in range(16)]
    return bytes(s)


def align_up(n: int, align: int = 0x1000) -> int:
    return (n + align - 1) & ~(align - 1)


class ShortNameOracle:
    def __init__(self) -> None:
        raw = resolve_580_binary(verify=True).read_bytes()
        sections, by_name = parse_elf64(raw)
        text_rel, symtab = relocations(raw, sections, by_name, '.rela.text')
        ro_rel, _ = relocations(raw, sections, by_name, '.rela.rodata')
        syms = load_symbols(raw, sections, symtab)
        self.by_name_sym = {s[0]: s for s in syms}

        text_h = sections[by_name['.text']][1]
        ro_h = sections[by_name['.rodata']][1]
        data_h = sections[by_name['.data']][1]
        bss_h = sections[by_name['.bss']][1]

        self.text = bytearray(raw[text_h[4]:text_h[4] + text_h[5]])
        self.rodata = bytearray(raw[ro_h[4]:ro_h[4] + ro_h[5]])
        self.data = bytearray(raw[data_h[4]:data_h[4] + data_h[5]])
        self.bss_size = bss_h[5]

        self.stubs = {
            '_nv049765rm': self._stub_ret0,
            '_nv052687rm': self._stub_alloc,
            '_nv052701rm': self._stub_ret0,
            '_nv052705rm': self._stub_memset,
            '_nv052694rm': self._stub_memcmp,
            '_nv052695rm': self._stub_memcpy,
            '_nv052714rm': self._stub_strcpy,
            '_nv052716rm': self._stub_strlen,
            '_nv000862rm': self._stub_snprintf_copy,
            '_nv047869rm': self._stub_ret0,
            '_nv046745rm': self._stub_ret0,
        }
        self.stub_addrs = {}
        stub_code = bytearray()
        for idx, name in enumerate(self.stubs):
            addr = STUB_BASE + idx * 16
            self.stub_addrs[addr] = self.stubs[name]
            self.stub_addrs[name] = addr
            stub_code.extend(b'\xc3' + b'\x90' * 15)  # ret

        # Indirect thunks: jmp rax / jmp rbx
        self.thunk_rax = STUB_BASE + len(self.stubs) * 16
        stub_code.extend(b'\xff\xe0' + b'\x90' * 14)
        self.thunk_rbx = self.thunk_rax + 16
        stub_code.extend(b'\xff\xe3' + b'\x90' * 14)

        sec_base = {
            '.text': TEXT_BASE,
            '.rodata': RODATA_BASE,
            '.data': DATA_BASE,
            '.bss': BSS_BASE,
        }

        # Patch relocations inside executed .text ranges.
        exec_ranges = [
            (0x0c12a0, 0x0c1670),  # _nv035583rm + _nv017008rm
            (0x0c2440, 0x0c3260),  # _nv017006rm
            (0x0c4c20, 0x0c50b0),  # _nv046890rm / 91 / 92 / compress
            (0x6033d0, 0x603ee0),  # _nv019378rm / 79 / 76 / 000078 / 030699 / wrappers
        ]
        for off, (rsym, rtype, radd) in text_rel.items():
            if not any(lo <= off < hi for lo, hi in exec_ranges):
                continue
            sym_name, sec_idx, sym_val = syms[rsym][:3]
            if sym_name == '__x86_indirect_thunk_rax':
                target = self.thunk_rax
            elif sym_name == '__x86_indirect_thunk_rbx':
                target = self.thunk_rbx
            elif sym_name in self.stub_addrs:
                target = self.stub_addrs[sym_name]
            else:
                sec_name = sections[sec_idx][0]
                target = sec_base[sec_name] + sym_val
            if rtype == R_X86_64_PC32:
                val = target + radd - (TEXT_BASE + off)
                struct.pack_into('<i', self.text, off, val)
            elif rtype == R_X86_64_32S:
                val = target + radd
                struct.pack_into('<i', self.text, off, val)
            elif rtype == R_X86_64_64:
                val = target + radd
                struct.pack_into('<Q', self.text, off, val)
            else:
                raise ValueError(f'unsupported text reloc {rtype} at {off:#x}')

        # Patch .rela.rodata for Table 1 and Table 2 pointers.
        for off, (rsym, rtype, radd) in ro_rel.items():
            if not (TABLE2_START <= off < TABLE1_OFF + TABLE1_COUNT * 0x18):
                continue
            if rtype == R_X86_64_64:
                target = RODATA_BASE + rodata_target((rsym, rtype, radd), syms, sections, R_X86_64_64)
                struct.pack_into('<Q', self.rodata, off, target)

        self.stub_code = bytes(stub_code)

    def _new_uc(self) -> Uc:
        uc = Uc(UC_ARCH_X86, UC_MODE_64)
        uc.mem_map(TEXT_BASE, align_up(len(self.text)))
        uc.mem_write(TEXT_BASE, bytes(self.text))
        uc.mem_map(RODATA_BASE, align_up(len(self.rodata)))
        uc.mem_write(RODATA_BASE, bytes(self.rodata))
        uc.mem_map(DATA_BASE, align_up(len(self.data)))
        uc.mem_write(DATA_BASE, bytes(self.data))
        uc.mem_map(BSS_BASE, align_up(self.bss_size))
        uc.mem_map(STUB_BASE, 0x1000)
        uc.mem_write(STUB_BASE, self.stub_code)
        uc.mem_map(GPU_BASE, 0x10000)
        uc.mem_map(HEAP_BASE, 0x10000)
        uc.mem_map(OUT_BUF, 0x1000)
        uc.mem_map(SYNTH_DATA, 0x1000)
        uc.mem_map(STACK_BASE, 0x10000)
        uc.mem_map(RMSTACK_BASE, 0x10000)
        uc.mem_map(STOP_ADDR, 0x1000)
        self.heap_ptr = HEAP_BASE

        def hook(uc_inst, addr, _size, _ud):
            fn = self.stub_addrs.get(addr)
            if fn is not None:
                fn(uc_inst)

        uc.hook_add(UC_HOOK_CODE, hook, begin=STUB_BASE, end=STUB_BASE + 0x1000)
        return uc

    def _stub_ret0(self, uc: Uc) -> None:
        uc.reg_write(UC_X86_REG_RAX, 0)

    def _stub_alloc(self, uc: Uc) -> None:
        size = uc.reg_read(UC_X86_REG_RDI)
        ptr = self.heap_ptr
        self.heap_ptr = align_up(ptr + max(size, 1), 16)
        uc.mem_write(ptr, b'\x00' * size)
        uc.reg_write(UC_X86_REG_RAX, ptr)

    def _stub_memset(self, uc: Uc) -> None:
        dst = uc.reg_read(UC_X86_REG_RDI)
        val = uc.reg_read(UC_X86_REG_RSI) & 0xff
        size = uc.reg_read(UC_X86_REG_RDX)
        uc.mem_write(dst, bytes([val]) * size)
        uc.reg_write(UC_X86_REG_RAX, dst)

    def _stub_memcmp(self, uc: Uc) -> None:
        a = uc.mem_read(uc.reg_read(UC_X86_REG_RDI), uc.reg_read(UC_X86_REG_RDX))
        b = uc.mem_read(uc.reg_read(UC_X86_REG_RSI), uc.reg_read(UC_X86_REG_RDX))
        uc.reg_write(UC_X86_REG_RAX, 0 if bytes(a) == bytes(b) else 1)

    def _stub_memcpy(self, uc: Uc) -> None:
        dst = uc.reg_read(UC_X86_REG_RDI)
        src = uc.reg_read(UC_X86_REG_RDX)
        size = uc.reg_read(UC_X86_REG_RCX)
        data = bytes(uc.mem_read(src, size))
        uc.mem_write(dst, data)
        uc.reg_write(UC_X86_REG_RAX, dst)

    def _stub_strcpy(self, uc: Uc) -> None:
        dst = uc.reg_read(UC_X86_REG_RDI)
        dst_max = uc.reg_read(UC_X86_REG_RSI)
        src = uc.reg_read(UC_X86_REG_RDX)
        src_max = uc.reg_read(UC_X86_REG_RCX)
        limit = min(dst_max, src_max)
        raw = bytes(uc.mem_read(src, limit))
        nul = raw.find(0)
        s = raw[:nul + 1] if nul != -1 else raw[:limit - 1] + b'\x00'
        uc.mem_write(dst, s)
        uc.reg_write(UC_X86_REG_RAX, dst)

    def _stub_strlen(self, uc: Uc) -> None:
        s = uc.reg_read(UC_X86_REG_RDI)
        limit = uc.reg_read(UC_X86_REG_RSI)
        raw = bytes(uc.mem_read(s, limit))
        nul = raw.find(0)
        uc.reg_write(UC_X86_REG_RAX, nul if nul != -1 else limit)

    def _stub_snprintf_copy(self, uc: Uc) -> None:
        uc.reg_write(UC_X86_REG_RAX, 0)

    def _call(self, uc: Uc, fn_name: str, rdi: int, rsi: int = 0) -> int:
        addr = TEXT_BASE + self.by_name_sym[fn_name][2]
        rsp = STACK_BASE + 0xf000 - 8
        uc.mem_write(rsp, struct.pack('<Q', STOP_ADDR))
        uc.reg_write(UC_X86_REG_RSP, rsp)
        uc.reg_write(UC_X86_REG_RBP, RMSTACK_BASE + 0xf000)
        uc.reg_write(UC_X86_REG_RDI, rdi)
        uc.reg_write(UC_X86_REG_RSI, rsi)
        uc.emu_start(addr, STOP_ADDR)
        return uc.reg_read(UC_X86_REG_RAX) & 0xffffffff

    def run_cases(self) -> list[dict]:
        cases = []

        # Case 1: Tag matches Table 1 entry 0, wrong key -> HMAC fail (0x1f).
        uc = self._new_uc()
        tag0_addr = struct.unpack('<Q', self.rodata[TABLE1_OFF:TABLE1_OFF + 8])[0] - RODATA_BASE
        tag0 = bytes(self.rodata[tag0_addr:tag0_addr + 16])
        wrong_key = bytes(range(0x11, 0x21))
        uc.mem_write(GPU_BASE + 0xcee, struct.pack('<H', 0x1c03))
        uc.mem_write(GPU_BASE + 0x6df0, struct.pack('<I', 1))
        uc.mem_write(GPU_BASE + 0x6e18, tag0)
        uc.mem_write(GPU_BASE + 0x6e28, wrong_key)
        uc.mem_write(OUT_BUF, b'\xaa' * 64)
        status = self._call(uc, '_nv030699rm', GPU_BASE, OUT_BUF)
        out = bytes(uc.mem_read(OUT_BUF, 64))
        state_after = struct.unpack('<I', bytes(uc.mem_read(GPU_BASE + 0x6df0, 4)))[0]
        assert status == 0x1f, hex(status)
        assert state_after == 0, state_after
        cases.append({
            'name': 'wrong_key_hmac_fail',
            'pci_dev_id': 0x1c03,
            'tag': tag0,
            'key': wrong_key,
            'synth': None,
            'status': status,
            'state_after': state_after,
            'reply': out,
        })

        # Case 2: Synthetic Table 1 entry injected at entry 1 -> decrypts and formats reply (0x0).
        uc = self._new_uc()
        synth_tag = b'SYNTH_TAG_000001'
        synth_key = bytes(range(0x10, 0x20))
        short_s = b'GP106-SYNTH'
        second_s = b'NVIDIA GeForce GTX 1060 Synthetic'
        pt = bytes([len(short_s), len(second_s)]) + struct.pack('<HH', 0x1c03, 0x0000) + short_s + second_s
        pt_padded = pt + b'\x00' * ((-len(pt)) % 16)
        n_blocks = len(pt_padded) // 16
        ct_blocks = b''.join(
            aes128_encrypt_block(synth_key, pt_padded[16 * i:16 * (i + 1)])
            for i in range(n_blocks)
        )
        ct_blob = bytes([n_blocks]) + ct_blocks
        mac = py_hmac.new(synth_key, ct_blob, hashlib.sha256).digest()

        # Write synthetic entry into SYNTH_DATA and point Table 1 entry 1 to it.
        uc.mem_write(SYNTH_DATA, synth_tag)
        uc.mem_write(SYNTH_DATA + 0x20, ct_blob)
        uc.mem_write(SYNTH_DATA + 0x100, mac)
        row1 = RODATA_BASE + TABLE1_OFF + 0x18
        uc.mem_write(row1, struct.pack('<QQQ', SYNTH_DATA, SYNTH_DATA + 0x20, SYNTH_DATA + 0x100))

        uc.mem_write(GPU_BASE + 0xcee, struct.pack('<H', 0x1c03))
        uc.mem_write(GPU_BASE + 0x6df0, struct.pack('<I', 1))
        uc.mem_write(GPU_BASE + 0x6e18, synth_tag)
        uc.mem_write(GPU_BASE + 0x6e28, synth_key)
        uc.mem_write(OUT_BUF, b'\xaa' * 64)
        status = self._call(uc, '_nv030699rm', GPU_BASE, OUT_BUF)
        out = bytes(uc.mem_read(OUT_BUF, 64))
        state_after = struct.unpack('<I', bytes(uc.mem_read(GPU_BASE + 0x6df0, 4)))[0]
        assert status == 0, hex(status)
        assert state_after == 2, state_after
        assert out.startswith(b'GP106-SYNTH\x00'), out
        cases.append({
            'name': 'synthetic_entry_match',
            'pci_dev_id': 0x1c03,
            'tag': synth_tag,
            'key': synth_key,
            'synth': (synth_tag, mac, ct_blob),
            'status': status,
            'state_after': state_after,
            'reply': out,
        })

        # Case 3: Unmatched tag -> scans Table 1 & 2, returns 0x57.
        uc = self._new_uc()
        no_tag = b'NO_MATCH_TAG_999'
        no_key = bytes(range(0x20, 0x30))
        uc.mem_write(GPU_BASE + 0xcee, struct.pack('<H', 0x1c03))
        uc.mem_write(GPU_BASE + 0x6df0, struct.pack('<I', 1))
        uc.mem_write(GPU_BASE + 0x6e18, no_tag)
        uc.mem_write(GPU_BASE + 0x6e28, no_key)
        uc.mem_write(OUT_BUF, b'\xaa' * 64)
        status = self._call(uc, '_nv030699rm', GPU_BASE, OUT_BUF)
        out = bytes(uc.mem_read(OUT_BUF, 64))
        state_after = struct.unpack('<I', bytes(uc.mem_read(GPU_BASE + 0x6df0, 4)))[0]
        assert status == 0x57, hex(status)
        assert state_after == 0, state_after
        cases.append({
            'name': 'no_match_tag',
            'pci_dev_id': 0x1c03,
            'tag': no_tag,
            'key': no_key,
            'synth': None,
            'status': status,
            'state_after': state_after,
            'reply': out,
        })

        return cases


def lit_bytes(data: bytes) -> str:
    return '[' + ', '.join(f'0x{b:02x}' for b in data) + ']'


def generate() -> str:
    cases = ShortNameOracle().run_cases()
    lines = [
        '// Generated by tools/gp106/short_name_oracle.py; do not edit',
        '// Stock 580.178.04 Unicorn oracle vectors for _nv030699rm -> _nv000078rm -> _nv019378rm.',
        '',
        'pub struct ShortNameVector {',
        '    pub name: &\'static str,',
        '    pub pci_dev_id: u16,',
        '    pub tag: [u8; 16],',
        '    pub key: [u8; 16],',
        '    pub synth_entry: Option<([u8; 16], [u8; 32], &\'static [u8])>,',
        '    pub expected_status: u32,',
        '    pub expected_state_after: u32,',
        '    pub expected_reply: [u8; 64],',
        '}',
        '',
        'pub const VECTORS: &[ShortNameVector] = &[',
    ]
    for c in cases:
        lines.append('    ShortNameVector {')
        lines.append(f'        name: "{c["name"]}",')
        lines.append(f'        pci_dev_id: {c["pci_dev_id"]:#06x},')
        lines.append(f'        tag: {lit_bytes(c["tag"])},')
        lines.append(f'        key: {lit_bytes(c["key"])},')
        if c['synth'] is None:
            lines.append('        synth_entry: None,')
        else:
            st, sm, sc = c['synth']
            lines.append(f'        synth_entry: Some(({lit_bytes(st)}, {lit_bytes(sm)}, &{lit_bytes(sc)})),')
        lines.append(f'        expected_status: {c["status"]:#x},')
        lines.append(f'        expected_state_after: {c["state_after"]},')
        lines.append(f'        expected_reply: {lit_bytes(c["reply"])},')
        lines.append('    },')
    lines.append('];')
    lines.append('')
    return subprocess.check_output(
        [find_rustfmt(), '--edition', '2024', '--emit', 'stdout'],
        input='\n'.join(lines),
        text=True,
    )


def main() -> None:
    parser = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    generated = generate()
    if args.check:
        if not OUTPUT.is_file() or OUTPUT.read_text() != generated:
            raise SystemExit(
                f'{OUTPUT.relative_to(ROOT)} is out of date; run {Path(__file__).name}'
            )
        print(f'{OUTPUT.relative_to(ROOT)} up to date')
        return
    OUTPUT.write_text(generated)
    print(f'wrote {OUTPUT.relative_to(ROOT)}')


if __name__ == '__main__':
    main()
