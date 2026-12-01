//! `vicerpf verify`: what can be checked of an archive without the game.
//!
//! - the TOC decrypts and parses (opening the archive does that);
//! - the signature (TOC chunk 6) decodes under the executable's RSA key to a PKCS#1 v1.5 SHA-256 block.
//!   What it signs is not reproduced yet (docs/FORMAT.md, "Signature"), so a TOC edited without
//!   touching the signature still passes this check;
//! - every entry lies inside the archive and no two overlap;
//! - named entries agree with their joaat column;
//! - with `--data`, every entry decodes to its size (zlib's Adler-32 checks compressed contents).

use crate::exe::Exe;
use crate::hash;
use crate::names::Names;
use crate::rpf::Archive;
use num_bigint::BigUint;
use rayon::prelude::*;

/// DigestInfo of a SHA-256 hash, ahead of the 32 hash bytes (RFC 8017 9.2).
const SHA256_INFO: [u8; 19] = [0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05, 0x00, 0x04, 0x20];

/// The SHA-256 digest a signature carries, if it decodes under `n`, `e` as PKCS#1 v1.5.
pub fn signed_digest(sig: &[u8], n: &[u8], e: &[u8]) -> Option<[u8; 32]> {
    let (n, s) = (BigUint::from_bytes_be(n), BigUint::from_bytes_be(sig));
    if s >= n {
        return None;
    }
    let m = s.modpow(&BigUint::from_bytes_be(e), &n).to_bytes_be();
    // to_bytes_be drops the leading 00: 01 ff .. ff 00 DigestInfo digest
    let k = (n.bits() as usize).div_ceil(8);
    let pad = k.checked_sub(1 + 1 + SHA256_INFO.len() + 32 + 1)?;
    let ok = m.len() == k - 1 && m[0] == 1 && m[1..pad + 1].iter().all(|&b| b == 0xff) && m[pad + 1] == 0 && m[pad + 2..pad + 2 + 19] == SHA256_INFO;
    ok.then(|| m[m.len() - 32..].try_into().unwrap())
}

/// Problems found in `a`, one line each.
pub fn archive(exe: &Exe, names: &Names, a: &Archive, data: bool) -> Vec<String> {
    let mut bad = Vec::new();
    match a.toc_chunks.iter().find(|c| c.0 == 6) {
        None => bad.push("no signature chunk".into()),
        Some((_, c)) if c.len() < 4 + 256 => bad.push("signature chunk too short".into()),
        Some((_, c)) => {
            let key = u16::from_le_bytes([c[2], c[3]]) as u32;
            match exe.rsa(key) {
                None => bad.push(format!("no RSA key {key} in the executable")),
                Some(k) => {
                    let sig = &c[4..4 + k.n.len().min(c.len() - 4)];
                    if signed_digest(sig, &k.n, &k.e).is_none() {
                        bad.push(format!("signature does not decode under RSA key {key}"));
                    }
                }
            }
        }
    }
    let mut spans: Vec<(u64, u64, u64)> = a.entries.iter().filter(|e| e.stored > 0).map(|e| (e.offset, e.offset + e.stored, e.name)).collect();
    spans.sort_unstable();
    for (i, &(start, end, name)) in spans.iter().enumerate() {
        if end > a.len {
            bad.push(format!("{name:016x}: ends at 0x{end:X}, past the archive (0x{:X})", a.len));
        }
        if let Some(&(_, prev_end, prev)) = i.checked_sub(1).map(|j| &spans[j]) {
            if start < prev_end {
                bad.push(format!("{name:016x} overlaps {prev:016x}"));
            }
        }
    }
    for e in &a.entries {
        if let (Some(n), Some(h)) = (names.get(e.name), e.hash32) {
            if hash::joaat(n) != h {
                bad.push(format!("{n}: joaat column {h:08x} does not match the name"));
            }
        }
    }
    if data {
        bad.extend(a.entries.par_iter().filter(|e| e.ty != Some(0) && !a.is_archive(e)).filter_map(|e| match a.read(exe, e) {
            Ok(d) if d.len() as u64 == e.size => None,
            Ok(d) => Some(format!("{:016x}: decodes to {} bytes, not {}", e.name, d.len(), e.size)),
            Err(err) => Some(format!("{:016x}: {err:#}", e.name)),
        }).collect::<Vec<_>>());
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkcs1_blocks_decode_only_with_the_right_shape() {
        // e = 1 leaves the block as it is, which tests the padding check without a real key
        let n = vec![0xffu8; 256];
        let mut m = vec![0u8, 1];
        m.resize(256 - 19 - 32 - 1, 0xff);
        m.push(0);
        m.extend(SHA256_INFO);
        m.extend([7u8; 32]);
        assert_eq!(signed_digest(&m, &n, &[1]), Some([7; 32]));
        let mut bad = m.clone();
        bad[5] = 0;
        assert_eq!(signed_digest(&bad, &n, &[1]), None);
    }
}
