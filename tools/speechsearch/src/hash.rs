// MurmurHash3 x64_128 (seed 0), low 64 bits. Written from the algorithm; lowercase input expected.
const C1: u64 = 0x87c3_7b91_1142_53d5;
const C2: u64 = 0x4cf5_ad43_2745_937f;

#[inline]
fn fmix(mut k: u64) -> u64 {
    k ^= k >> 33;
    k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
    k ^= k >> 33;
    k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    k ^ (k >> 33)
}

/// Murmur state after whole 16-byte blocks, so a prefix can be reused.
#[derive(Clone, Copy, Default)]
pub struct State {
    pub h1: u64,
    pub h2: u64,
}

#[inline]
pub fn block(s: &mut State, b: &[u8]) {
    let k1 = u64::from_le_bytes(b[0..8].try_into().unwrap());
    let k2 = u64::from_le_bytes(b[8..16].try_into().unwrap());
    s.h1 ^= k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    s.h1 = s.h1.rotate_left(27).wrapping_add(s.h2).wrapping_mul(5).wrapping_add(0x52dc_e729);
    s.h2 ^= k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    s.h2 = s.h2.rotate_left(31).wrapping_add(s.h1).wrapping_mul(5).wrapping_add(0x3849_5ab5);
}

/// Finish from a state: `tail` is the bytes after the whole blocks, `total` the full length.
#[inline]
pub fn finish(mut s: State, tail: &[u8], total: usize) -> u64 {
    let (mut k1, mut k2) = (0u64, 0u64);
    for (i, &b) in tail.iter().enumerate() {
        if i < 8 {
            k1 |= (b as u64) << (8 * i)
        } else {
            k2 |= (b as u64) << (8 * (i - 8))
        }
    }
    if tail.len() > 8 {
        s.h2 ^= k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    }
    if !tail.is_empty() {
        s.h1 ^= k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    }
    let len = total as u64;
    s.h1 ^= len;
    s.h2 ^= len;
    s.h1 = s.h1.wrapping_add(s.h2);
    s.h2 = s.h2.wrapping_add(s.h1);
    s.h1 = fmix(s.h1);
    s.h2 = fmix(s.h2);
    s.h1.wrapping_add(s.h2)
}

pub fn name64(data: &[u8]) -> u64 {
    let mut s = State::default();
    let n = data.len() / 16;
    for i in 0..n {
        block(&mut s, &data[i * 16..i * 16 + 16]);
    }
    finish(s, &data[n * 16..], data.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known() {
        // values printed by `vicerpf hash name64`
        assert_eq!(name64(b"scripted.ac"), 0x9043B39EF43ED681);
        assert_eq!(name64(b"audio/sfx/story000.speech.scripted.ac"), 0x5D5338BDCBE55FF0);
        assert_eq!(name64(b"scripted/ac"), 0xDDE30901A0F81426);
    }
}
