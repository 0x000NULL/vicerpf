//! The game's AES-256 block functions (0x145642C50 decrypt, 0x1456437C0 encrypt), CBC decryption
//! (alg 0x10, TOC) and striped CTR (alg 0x11, file data). Table layout: see exe.rs.

use crate::exe::{Key, Tables};

fn rounds(input: &[u8; 16], key: &Key, inb: &[[u8; 256]; 16], t: &[[u32; 256]], dec: bool) -> [u8; 16] {
    let rk = &key.rk;
    let mut s: [u32; 4] = std::array::from_fn(|w| {
        (inb[4 * w][input[4 * w] as usize] as u32) << 24
            | (inb[4 * w + 1][input[4 * w + 1] as usize] as u32) << 16
            | (inb[4 * w + 2][input[4 * w + 2] as usize] as u32) << 8
            | inb[4 * w + 3][input[4 * w + 3] as usize] as u32
    });
    for w in 0..4 {
        s[w] ^= rk[w];
    }
    // Output column c, row r: table (4c + 13r) % 16 over column (c - r) when decrypting,
    // (4c + 5r) % 16 over column (c + r) when encrypting (inverse / forward ShiftRows).
    let (mul, sign) = if dec { (13, 3) } else { (5, 1) };
    let mut k = 4;
    for _ in 0..13 {
        s = std::array::from_fn(|c| {
            (0..4).fold(rk[k + c], |acc, r| {
                let col = (c + sign * r) % 4;
                acc ^ t[(4 * c + mul * r) % 16][((s[col] >> (24 - 8 * r)) & 0xFF) as usize]
            })
        });
        k += 4;
    }
    std::array::from_fn(|i| {
        let (c, r) = (i / 4, i % 4);
        key.fin[i][((s[(c + sign * r) % 4] >> (24 - 8 * r)) & 0xFF) as usize]
    })
}

pub fn cbc_decrypt(t: &Tables, key: &Key, iv: &[u8; 16], data: &mut [u8]) {
    let mut prev = *iv;
    for block in data.chunks_exact_mut(16) {
        let c: [u8; 16] = (&*block).try_into().unwrap();
        let p = rounds(&c, key, &t.dec_in, &t.dec_t, true);
        for i in 0..16 {
            block[i] = p[i] ^ prev[i];
        }
        prev = c;
    }
}

/// The spans of a file that are encrypted (0x1428CEBC0, 0x141616150): the first `head` bytes, then
/// `enc` of every `enc + skip`, then all of the last `tail`.
pub fn stripes(len: u64, head: u64, enc: u64, skip: u64, tail: u64) -> Vec<(u64, u64)> {
    let head = head.min(len);
    let striped_end = len.saturating_sub(tail).max(head);
    let mut out = Vec::new();
    if head > 0 {
        out.push((0, head));
    }
    let mut pos = head;
    while enc > 0 && pos < striped_end {
        out.push((pos, (pos + enc).min(striped_end)));
        pos += enc + skip;
    }
    if striped_end < len {
        out.push((striped_end, len));
    }
    out
}

/// CTR over the stripes, the counter (big-endian, 128-bit) following the byte position in the file.
pub fn ctr_stripes(t: &Tables, key: &Key, iv: &[u8; 16], data: &mut [u8], [head, enc, skip, tail]: [u64; 4]) {
    let iv = u128::from_be_bytes(*iv);
    for (a, b) in stripes(data.len() as u64, head, enc, skip, tail) {
        let mut pos = a;
        while pos < b {
            let ks = rounds(&iv.wrapping_add((pos / 16) as u128).to_be_bytes(), key, &t.enc_in, &t.enc_t, false);
            let end = b.min((pos / 16 + 1) * 16);
            for p in pos..end {
                data[p as usize] ^= ks[(p % 16) as usize];
            }
            pos = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stripes;

    #[test]
    fn stripes_cover_head_then_every_period() {
        // the common descriptor: 0x400 head, then 0x400 of every 0x2000
        assert_eq!(stripes(0x5000, 0x400, 0x400, 0x1C00, 0), [(0, 0x400), (0x400, 0x800), (0x2400, 0x2800), (0x4400, 0x4800)]);
        // appdata0's: everything, in 0x1000 steps
        assert_eq!(stripes(0x1270, 0, 0x1000, 0, 0), [(0, 0x1000), (0x1000, 0x1270)]);
        assert_eq!(stripes(0x100, 0x400, 0x400, 0x1C00, 0), [(0, 0x100)]);
        // a tail: the stripes stop where it starts
        assert_eq!(stripes(0x40000, 0x1000, 0x1000, 0x31000, 0x1000), [(0, 0x1000), (0x1000, 0x2000), (0x33000, 0x34000), (0x3F000, 0x40000)]);
        assert_eq!(stripes(0x800, 0x400, 0x400, 0x1C00, 0x1000), [(0, 0x400), (0x400, 0x800)]);
    }
}
