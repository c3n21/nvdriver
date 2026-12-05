//! 580.178.04 PMU-keyed GPU short-name lookup (`0x20800111`).
//!
//! Implements `_nv030699rm` -> `_nv000078rm` -> `_nv019378rm` -> `_nv019379rm`
//! from `nv-kernel.o_binary` [D] using integer-only `#![no_std]` SHA-256,
//! HMAC-SHA256 (`_nv035583rm`), and AES-128-ECB decryption (`_nv017008rm` /
//! `_nv017006rm`) with small stack frames and no SIMD or `memcpy`/`memset`.

use crate::gpu::short_name_table::{self, ShortNameEntry};
use nv_rs_abi::NvStatus;

/// Maximum AES-128 blocks in a single Table 1 ciphertext (580 Table 1 uses `2..=5`).
const MAX_CIPHER_BLOCKS: usize = 8;

const SHA256_H0: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

const AES_SBOX: [u8; 256] = [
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
];

const AES_INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7, 0xfb,
    0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e, 0x43, 0x44, 0xc4, 0xde, 0xe9, 0xcb,
    0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42, 0xfa, 0xc3, 0x4e,
    0x08, 0x2e, 0xa1, 0x66, 0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49, 0x6d, 0x8b, 0xd1, 0x25,
    0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c, 0xcc, 0x5d, 0x65, 0xb6, 0x92,
    0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15, 0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84,
    0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a, 0xf7, 0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06,
    0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02, 0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b,
    0x3a, 0x91, 0x11, 0x41, 0x4f, 0x67, 0xdc, 0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73,
    0x96, 0xac, 0x74, 0x22, 0xe7, 0xad, 0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8, 0x1c, 0x75, 0xdf, 0x6e,
    0x47, 0xf1, 0x1a, 0x71, 0x1d, 0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b,
    0xfc, 0x56, 0x3e, 0x4b, 0xc6, 0xd2, 0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4,
    0x1f, 0xdd, 0xa8, 0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f,
    0x60, 0x51, 0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef,
    0xa0, 0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb, 0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61,
    0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c, 0x7d,
];

const AES_RCON: [u32; 10] = [
    0x0100_0000,
    0x0200_0000,
    0x0400_0000,
    0x0800_0000,
    0x1000_0000,
    0x2000_0000,
    0x4000_0000,
    0x8000_0000,
    0x1b00_0000,
    0x3600_0000,
];

struct Sha256State {
    h: [u32; 8],
    blk: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256State {
    /// Inlined so the ~370-byte state is built in the caller's frame instead of returned
    /// by value (a by-value return of this size is lowered to memcpy, which the kernel
    /// object cannot link).
    #[inline(always)]
    fn new() -> Self {
        Self {
            h: SHA256_H0,
            blk: [core::hint::black_box(0u8); 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    #[inline(never)]
    fn reset(&mut self) {
        self.h = SHA256_H0;
        self.buf_len = 0;
        self.total_len = 0;
    }

    #[inline(never)]
    fn compress(&mut self) {
        // Message schedule: every word is written below before it is read.
        let mut w = [core::hint::black_box(0u32); 64];
        let mut i = 0usize;
        while i < 16 {
            w[i] = u32::from_be_bytes([
                self.blk[4 * i],
                self.blk[4 * i + 1],
                self.blk[4 * i + 2],
                self.blk[4 * i + 3],
            ]);
            i += 1;
        }
        while i < 64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
            i += 1;
        }
        let mut a = self.h[0];
        let mut b = self.h[1];
        let mut c = self.h[2];
        let mut d = self.h[3];
        let mut e = self.h[4];
        let mut f = self.h[5];
        let mut g = self.h[6];
        let mut h = self.h[7];
        let mut r = 0usize;
        while r < 64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[r])
                .wrapping_add(w[r]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
            r += 1;
        }
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
        self.h[5] = self.h[5].wrapping_add(f);
        self.h[6] = self.h[6].wrapping_add(g);
        self.h[7] = self.h[7].wrapping_add(h);
    }

    #[inline(never)]
    fn update(&mut self, data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        for &byte in data {
            self.blk[self.buf_len] = core::hint::black_box(byte);
            self.buf_len += 1;
            if self.buf_len == 64 {
                self.compress();
                self.buf_len = 0;
            }
        }
    }

    #[inline(never)]
    fn finalize(&mut self, out: &mut [u8; 32]) {
        let bit_len = self.total_len.wrapping_mul(8);
        self.blk[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            while self.buf_len < 64 {
                self.blk[self.buf_len] = core::hint::black_box(0);
                self.buf_len += 1;
            }
            self.compress();
            self.buf_len = 0;
        }
        while self.buf_len < 56 {
            self.blk[self.buf_len] = core::hint::black_box(0);
            self.buf_len += 1;
        }
        let lb = bit_len.to_be_bytes();
        let mut j = 0usize;
        while j < 8 {
            self.blk[56 + j] = lb[j];
            j += 1;
        }
        self.compress();
        let mut i = 0usize;
        while i < 8 {
            let hb = self.h[i].to_be_bytes();
            out[4 * i] = hb[0];
            out[4 * i + 1] = hb[1];
            out[4 * i + 2] = hb[2];
            out[4 * i + 3] = hb[3];
            i += 1;
        }
    }
}

/// Computes `HMAC-SHA256(key[16], msg)` matching `_nv035583rm` (`r8d = 0x10`).
#[inline(never)]
fn hmac_sha256(key: &[u8; 16], msg: &[u8], out: &mut [u8; 32]) {
    let mut sha = Sha256State::new();
    let mut pad = [core::hint::black_box(0u8); 64];
    let mut i = 0usize;
    while i < 64 {
        let kb = if i < 16 { key[i] } else { 0 };
        pad[i] = core::hint::black_box(kb ^ 0x36);
        i += 1;
    }
    sha.update(&pad);
    sha.update(msg);
    let mut inner_hash = [core::hint::black_box(0u8); 32];
    sha.finalize(&mut inner_hash);

    sha.reset();
    let mut j = 0usize;
    while j < 64 {
        let kb = if j < 16 { key[j] } else { 0 };
        pad[j] = core::hint::black_box(kb ^ 0x5c);
        j += 1;
    }
    sha.update(&pad);
    sha.update(&inner_hash);
    sha.finalize(out);
}

fn aes_sub_word(w: u32) -> u32 {
    ((AES_SBOX[((w >> 24) & 0xff) as usize] as u32) << 24)
        | ((AES_SBOX[((w >> 16) & 0xff) as usize] as u32) << 16)
        | ((AES_SBOX[((w >> 8) & 0xff) as usize] as u32) << 8)
        | (AES_SBOX[(w & 0xff) as usize] as u32)
}

#[inline(never)]
fn aes128_expand_key(key: &[u8; 16], rk: &mut [u32; 44]) {
    let mut i = 0usize;
    while i < 4 {
        rk[i] = u32::from_be_bytes([key[4 * i], key[4 * i + 1], key[4 * i + 2], key[4 * i + 3]]);
        i += 1;
    }
    while i < 44 {
        let mut temp = rk[i - 1];
        if i.is_multiple_of(4) {
            temp = aes_sub_word(temp.rotate_left(8)) ^ AES_RCON[(i / 4) - 1];
        }
        rk[i] = rk[i - 4] ^ temp;
        i += 1;
    }
}

fn xtime(x: u8) -> u8 {
    (x << 1) ^ (((x >> 7) & 1).wrapping_mul(0x1b))
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut res = 0u8;
    let mut bit = 0;
    while bit < 4 {
        if (b & 1) != 0 {
            res ^= a;
        }
        a = xtime(a);
        b >>= 1;
        bit += 1;
    }
    res
}

fn add_round_key(s: &mut [u8; 16], rk: &[u32; 44], round: usize) {
    let mut c = 0usize;
    while c < 4 {
        let kb = rk[round * 4 + c].to_be_bytes();
        s[4 * c] ^= kb[0];
        s[4 * c + 1] ^= kb[1];
        s[4 * c + 2] ^= kb[2];
        s[4 * c + 3] ^= kb[3];
        c += 1;
    }
}

/// Decrypts one 16-byte block with AES-128-ECB (`_nv017006rm`).
#[inline(never)]
fn aes128_decrypt_block(rk: &[u32; 44], input: &[u8; 16], output: &mut [u8; 16]) {
    let mut s = *input;
    add_round_key(&mut s, rk, 10);

    let mut round = 9usize;
    while round >= 1 {
        // InvShiftRows
        let t1 = s[13];
        s[13] = s[9];
        s[9] = s[5];
        s[5] = s[1];
        s[1] = t1;
        s.swap(2, 10);
        s.swap(6, 14);
        let t3 = s[3];
        s[3] = s[7];
        s[7] = s[11];
        s[11] = s[15];
        s[15] = t3;

        // InvSubBytes
        let mut b = 0usize;
        while b < 16 {
            s[b] = AES_INV_SBOX[s[b] as usize];
            b += 1;
        }

        add_round_key(&mut s, rk, round);

        // InvMixColumns
        let mut c = 0usize;
        while c < 4 {
            let a0 = s[4 * c];
            let a1 = s[4 * c + 1];
            let a2 = s[4 * c + 2];
            let a3 = s[4 * c + 3];
            s[4 * c] = gf_mul(a0, 0x0e) ^ gf_mul(a1, 0x0b) ^ gf_mul(a2, 0x0d) ^ gf_mul(a3, 0x09);
            s[4 * c + 1] =
                gf_mul(a0, 0x09) ^ gf_mul(a1, 0x0e) ^ gf_mul(a2, 0x0b) ^ gf_mul(a3, 0x0d);
            s[4 * c + 2] =
                gf_mul(a0, 0x0d) ^ gf_mul(a1, 0x09) ^ gf_mul(a2, 0x0e) ^ gf_mul(a3, 0x0b);
            s[4 * c + 3] =
                gf_mul(a0, 0x0b) ^ gf_mul(a1, 0x0d) ^ gf_mul(a2, 0x09) ^ gf_mul(a3, 0x0e);
            c += 1;
        }

        round -= 1;
    }

    // Final round (no InvMixColumns)
    let t1 = s[13];
    s[13] = s[9];
    s[9] = s[5];
    s[5] = s[1];
    s[1] = t1;
    s.swap(2, 10);
    s.swap(6, 14);
    let t3 = s[3];
    s[3] = s[7];
    s[7] = s[11];
    s[11] = s[15];
    s[15] = t3;

    let mut b = 0usize;
    while b < 16 {
        s[b] = AES_INV_SBOX[s[b] as usize];
        b += 1;
    }
    add_round_key(&mut s, rk, 0);

    let mut i = 0usize;
    while i < 16 {
        output[i] = core::hint::black_box(s[i]);
        i += 1;
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortNameStage {
    Unloaded = 0,
    KeyLoaded = 1,
    Decrypted = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortNameState {
    pub stage: ShortNameStage,
    tag: [u8; 16],
    key: [u8; 16],
    pub matched_index: Option<u16>,
    pci_dev_id: u16,
    subsys_dev_id: u16,
    short_name: [u8; 64],
    short_len: u8,
}

impl ShortNameState {
    pub const fn new() -> Self {
        Self {
            stage: ShortNameStage::Unloaded,
            tag: [core::hint::black_box(0u8); 16],
            key: [core::hint::black_box(0u8); 16],
            matched_index: None,
            pci_dev_id: 0,
            subsys_dev_id: 0,
            short_name: [core::hint::black_box(0u8); 64],
            short_len: 0,
        }
    }

    /// `_nv000079rm`: stores the 16-byte lookup tag and 16-byte key from PMU
    /// `UNIT_INIT` (`super_surface + 0x10624` / `+0x10634`) and marks `stage = KeyLoaded`.
    pub fn set_build_keys(&mut self, tag: [u8; 16], key: [u8; 16]) {
        if self.stage != ShortNameStage::Unloaded {
            return;
        }
        self.tag = tag;
        self.key = key;
        self.stage = ShortNameStage::KeyLoaded;
    }

    /// `_nv000076rm`: clears cached state and resets `stage` to `Unloaded`.
    pub fn reset(&mut self) {
        self.stage = ShortNameStage::Unloaded;
        self.matched_index = None;
        self.pci_dev_id = 0;
        self.subsys_dev_id = 0;
        self.short_len = 0;
        for b in &mut self.tag {
            *b = core::hint::black_box(0);
        }
        for b in &mut self.key {
            *b = core::hint::black_box(0);
        }
        for b in &mut self.short_name {
            *b = core::hint::black_box(0);
        }
    }

    /// `_nv019378rm` + `_nv019379rm` (Table 1): authenticate with HMAC-SHA256 and
    /// decrypt with AES-128-ECB on the first query.
    #[inline(never)]
    pub fn decrypt_with_table(&mut self, table: &[ShortNameEntry]) -> Result<(), NvStatus> {
        match self.stage {
            ShortNameStage::Decrypted => return Ok(()),
            ShortNameStage::Unloaded => return Err(NvStatus(0x40)),
            ShortNameStage::KeyLoaded => {}
        }

        for (index, entry) in table.iter().enumerate() {
            if entry.tag != self.tag {
                continue;
            }
            let ct = entry.ciphertext;
            if ct.is_empty() {
                self.reset();
                return Err(NvStatus(0x1f));
            }
            let n_blocks = ct[0] as usize;
            if ct.len() != 1 + 16 * n_blocks {
                self.reset();
                return Err(NvStatus(0x1f));
            }

            let mut mac = [core::hint::black_box(0u8); 32];
            hmac_sha256(&self.key, ct, &mut mac);
            let mut diff = 0u8;
            let mut i = 0usize;
            while i < 32 {
                diff |= mac[i] ^ entry.hmac[i];
                i += 1;
            }
            if diff != 0 {
                self.reset();
                return Err(NvStatus(0x1f));
            }

            if n_blocks > MAX_CIPHER_BLOCKS {
                self.reset();
                return Err(NvStatus(0x1a));
            }

            let mut rk = [core::hint::black_box(0u32); 44];
            aes128_expand_key(&self.key, &mut rk);

            let mut pt = [0u8; 16 * MAX_CIPHER_BLOCKS];
            let mut blk_idx = 0usize;
            while blk_idx < n_blocks {
                let mut ct_blk = [core::hint::black_box(0u8); 16];
                let mut pt_blk = [core::hint::black_box(0u8); 16];
                let src_off = 1 + 16 * blk_idx;
                let mut j = 0usize;
                while j < 16 {
                    ct_blk[j] = ct[src_off + j];
                    j += 1;
                }
                aes128_decrypt_block(&rk, &ct_blk, &mut pt_blk);
                let dst_off = 16 * blk_idx;
                let mut k = 0usize;
                while k < 16 {
                    pt[dst_off + k] = core::hint::black_box(pt_blk[k]);
                    k += 1;
                }
                blk_idx += 1;
            }

            let pt_len = 16 * n_blocks;
            if pt_len < 6 {
                self.reset();
                return Err(NvStatus(0x1f));
            }
            let short_len = pt[0] as usize;
            if 6 + short_len > pt_len {
                self.reset();
                return Err(NvStatus(0x1f));
            }

            self.pci_dev_id = u16::from_le_bytes([pt[2], pt[3]]);
            self.subsys_dev_id = u16::from_le_bytes([pt[4], pt[5]]);
            let copy_len = short_len.min(self.short_name.len().saturating_sub(1));
            for b in &mut self.short_name {
                *b = core::hint::black_box(0);
            }
            let mut s_i = 0usize;
            while s_i < copy_len {
                self.short_name[s_i] = core::hint::black_box(pt[6 + s_i]);
                s_i += 1;
            }
            self.short_name[copy_len] = 0;
            self.short_len = copy_len as u8;
            self.matched_index = Some(index as u16);
            self.stage = ShortNameStage::Decrypted;
            return Ok(());
        }

        self.reset();
        Err(NvStatus(0x57))
    }

    /// `_nv030699rm` -> `_nv000078rm`: formats the 64-byte `0x20800111` reply.
    pub fn lookup_with_table(
        &mut self,
        pci_dev_id: u16,
        subsys_dev_id: u16,
        table: &[ShortNameEntry],
        out: &mut [u8],
    ) -> NvStatus {
        if out.len() >= 5 {
            out[0] = b'N';
            out[1] = b'V';
            out[2] = b'x';
            out[3] = b'x';
            out[4] = 0;
        }
        if let Err(status) = self.decrypt_with_table(table) {
            return status;
        }
        if pci_dev_id != self.pci_dev_id {
            return NvStatus(0x56);
        }
        if self.subsys_dev_id != 0 && self.subsys_dev_id != subsys_dev_id {
            return NvStatus(0x56);
        }
        if out.is_empty() {
            return NvStatus::OK;
        }
        let max_copy = (self.short_len as usize).min(out.len().saturating_sub(1));
        let mut i = 0usize;
        while i < max_copy {
            out[i] = core::hint::black_box(self.short_name[i]);
            i += 1;
        }
        out[max_copy] = 0;
        NvStatus::OK
    }

    pub fn lookup(&mut self, pci_dev_id: u16, subsys_dev_id: u16, out: &mut [u8]) -> NvStatus {
        self.lookup_with_table(pci_dev_id, subsys_dev_id, short_name_table::ENTRIES, out)
    }
}

impl Default for ShortNameState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::short_name_vectors::VECTORS;

    fn sha256(msg: &[u8]) -> [u8; 32] {
        let mut st = Sha256State::new();
        st.update(msg);
        let mut out = [0u8; 32];
        st.finalize(&mut out);
        out
    }

    #[test]
    fn fips_180_4_sha256_vectors() {
        assert_eq!(
            sha256(b""),
            [
                0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14, 0x9a, 0xfb, 0xf4, 0xc8, 0x99, 0x6f,
                0xb9, 0x24, 0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c, 0xa4, 0x95, 0x99, 0x1b,
                0x78, 0x52, 0xb8, 0x55,
            ]
        );
        assert_eq!(
            sha256(b"abc"),
            [
                0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
                0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
                0xf2, 0x00, 0x15, 0xad,
            ]
        );
        assert_eq!(
            sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            [
                0x24, 0x8d, 0x6a, 0x61, 0xd2, 0x06, 0x38, 0xb8, 0xe5, 0xc0, 0x26, 0x93, 0x0c, 0x3e,
                0x60, 0x39, 0xa3, 0x3c, 0xe4, 0x59, 0x64, 0xff, 0x21, 0x67, 0xf6, 0xec, 0xed, 0xd4,
                0x19, 0xdb, 0x06, 0xc1,
            ]
        );
    }

    #[test]
    fn fips_197_aes128_decrypt_vector() {
        let key = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f,
        ];
        let ct = [
            0x69, 0xc4, 0xe0, 0xd8, 0x6a, 0x7b, 0x04, 0x30, 0xd8, 0xcd, 0xb7, 0x80, 0x70, 0xb4,
            0xc5, 0x5a,
        ];
        let expected_pt = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let mut rk = [0u32; 44];
        aes128_expand_key(&key, &mut rk);
        let mut pt = [0u8; 16];
        aes128_decrypt_block(&rk, &ct, &mut pt);
        assert_eq!(pt, expected_pt);
    }

    #[test]
    fn matches_580_unicorn_oracle_vectors() {
        assert_eq!(short_name_table::ENTRIES.len(), 1246);
        for v in VECTORS {
            let mut st = ShortNameState::new();
            st.set_build_keys(v.tag, v.key);
            let mut out = [0xaa; 64];
            let status = if let Some((tag, hmac, ct)) = v.synth_entry {
                let synth_table = [ShortNameEntry {
                    tag,
                    hmac,
                    ciphertext: ct,
                }];
                st.lookup_with_table(v.pci_dev_id, v.pci_dev_id, &synth_table, &mut out)
            } else {
                st.lookup(v.pci_dev_id, v.pci_dev_id, &mut out)
            };
            assert_eq!(status.0, v.expected_status, "vector {}", v.name);
            assert_eq!(st.stage as u32, v.expected_state_after, "vector {}", v.name);
            assert_eq!(out, v.expected_reply, "vector {}", v.name);

            // Second query on cached Decrypted state must return OK and the same reply,
            // and a mismatched pci_dev_id on Decrypted state must return 0x56.
            if v.expected_status == 0 {
                let mut out2 = [0u8; 64];
                assert_eq!(
                    st.lookup_with_table(v.pci_dev_id, v.pci_dev_id, &[], &mut out2),
                    NvStatus::OK
                );
                assert_eq!(&out2[..12], b"GP106-SYNTH\0");
                assert_eq!(
                    st.lookup_with_table(v.pci_dev_id ^ 1, v.pci_dev_id, &[], &mut out2),
                    NvStatus(0x56)
                );
            }
        }
    }
}
