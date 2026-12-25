//! `.zfid` (resource type 103): the shape of a face, as an offset for each vertex of the head model all faces share.
//! docs/FORMAT.md, "Face shapes (type 103)".

use anyhow::{Context, Result, ensure};
use serde_json::json;

use crate::clip::{f32_at, u32_at};

/// The offsets in the file's order, in metres. Which vertex of the head each one moves is not known.
pub fn read(d: &[u8], virt: usize) -> Result<Vec<[f64; 3]>> {
    let u64_ = |o: usize| anyhow::Ok(u32_at(d, o)? as u64 | (u32_at(d, o + 4)? as u64) << 32);
    let buffer = u64_(0x10)?.checked_sub(0x5000_0000).filter(|&b| b + 0x20 <= virt as u64).context("no buffer")? as usize;
    let (n, each) = (u32_at(d, buffer + 8)? as usize, u32_at(d, buffer + 0xC)? & 0xFFF);
    ensure!(each == 4 && n >= 8 && n % 2 == 0, "{n} elements of {each} bytes");
    let data = u64_(buffer + 0x18)?.checked_sub(0x6000_0000).context("the buffer is not in the physical block")? as usize + virt;
    let end = n.checked_mul(4).and_then(|len| len.checked_add(data)).filter(|&e| e <= d.len()).context("the buffer runs past the end")?;
    let f3 = |o: usize| anyhow::Ok([f32_at(d, o)? as f64, f32_at(d, o + 4)? as f64, f32_at(d, o + 8)? as f64]);
    let (offset, scale) = (f3(data + 4)?, f3(data + 0x10)?);
    ensure!(offset.iter().chain(&scale).all(|x| x.is_finite()), "an offset or a scale that is no number");
    Ok(d[data + 0x20..end].chunks_exact(8).map(|c| {
        // 24, 24 and 16 bits; the second one's low byte is the lowest of the eight
        let v = u64::from_le_bytes(c.try_into().expect("8 bytes"));
        let q = [v >> 8 & 0xFF_FFFF, (v >> 32 & 0xFFFF) << 8 | v & 0xFF, v >> 48];
        std::array::from_fn(|i| offset[i] + q[i] as f64 * scale[i])
    }).collect())
}

pub fn to_json(offsets: &[[f64; 3]]) -> String {
    // seven places: a tenth of a micrometre
    let row = |o: &[f64; 3]| format!("[{:.7}, {:.7}, {:.7}]", o[0], o[1], o[2]);
    let rows: Vec<String> = offsets.iter().map(row).collect();
    format!("{{\n  \"vertices\": {},\n  \"order\": {},\n  \"offsets\": [\n    {}\n  ]\n}}\n", offsets.len(), json!("not known"), rows.join(",\n    "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made_up(offsets: &[[u64; 3]]) -> Vec<u8> {
        let mut d = vec![0; 0xF0];
        let mut put = |o: usize, b: &[u8]| d[o..o + b.len()].copy_from_slice(b);
        put(0x10, &0x5000_0070u64.to_le_bytes());
        put(0x78, &[8 + 2 * offsets.len() as u32, 0x0009_0004].map(u32::to_le_bytes).concat());
        put(0x88, &0x6000_0000u64.to_le_bytes());
        d.extend(1u32.to_le_bytes());
        d.extend([-1.0f32, 0.0, 0.5, 0.5, 0.25, 2.0].map(f32::to_le_bytes).concat());
        d.extend([0; 4]);
        d.extend(offsets.iter().flat_map(|[a, b, c]| (a << 8 | (b >> 8) << 32 | b & 0xFF | c << 48).to_le_bytes()));
        d
    }

    #[test]
    fn packed_offsets_come_back() {
        let d = made_up(&[[0, 0, 0], [2, 0x01_0204, 3], [0xFF_FFFF, 0xFF_FFFF, 0xFFFF]]);
        let o = read(&d, 0xF0).unwrap();
        assert_eq!(o, [[-1.0, 0.0, 0.5], [0.0, 16_513.0, 6.5], [8_388_606.5, 4_194_303.75, 131_070.5]]);
        let v: serde_json::Value = serde_json::from_str(&to_json(&o)).unwrap();
        assert_eq!((&v["vertices"], &v["offsets"][1]), (&json!(3), &json!([0.0, 16_513.0, 6.5])));
    }

    #[test]
    fn a_broken_shape_is_an_error() {
        let good = made_up(&[[1, 2, 3], [4, 5, 6]]);
        for n in 0..good.len() {
            assert!(read(&good[..n], n.min(0xF0)).is_err(), "cut at {n}");
        }
        for (o, v) in [(0x10, 0), (0x10, u32::MAX), (0x78, 7), (0x78, u32::MAX - 1), (0x7C, 8), (0x88, 0), (0x88, u32::MAX), (0xF4, f32::NAN.to_bits())] {
            let mut d = good.clone();
            d[o..o + 4].copy_from_slice(&u32::to_le_bytes(v));
            assert!(read(&d, 0xF0).is_err(), "{v:#x} at {o:#x}");
        }
    }

    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_face_shape() {
        let most = std::sync::Mutex::new((0.0f64, std::collections::BTreeMap::<usize, usize>::new()));
        crate::tests::every(&["fid"], |_, d, virt| {
            let o = read(d, virt)?;
            ensure!(d[virt + 0x20 + 8 * o.len()..].iter().all(|&b| b == 0), "bytes after the last offset");
            serde_json::from_str::<serde_json::Value>(&to_json(&o))?;
            let mut m = most.lock().unwrap();
            m.0 = o.iter().flatten().fold(m.0, |a, b| a.max(b.abs()));
            *m.1.entry(o.len()).or_default() += 1;
            Ok(())
        });
        println!("PASS largest offset, files by vertices: {:?}", most.into_inner().unwrap());
    }
}
