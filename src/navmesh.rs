//! Navmeshes (type 79, `.znv`): where peds can walk, as polygons over a 128 m cell (docs/FORMAT.md,
//! "Type 79 (znv)").
//!
//! `navmesh[X][Y]` covers x `X * 128 - 32768` and y `Y * 128 - 32768`, 128 m each way; u32 +0xC8 is `Y * 512 + X`.
//! +0x70 (vertices, 6 bytes), +0x80 (indices, u16), +0x88 (adjacency, 12 bytes an index) and +0x98 (polygons, 44
//! bytes) are paged arrays. A vertex is three u16 over the box at +0xA0 (minimum +0x00, maximum +0x10):
//! `min + v / 65535 * (max - min)`. A polygon: u32 +0x00 the navmesh's number (+0xC8), u32 +0x04 its first index
//! times 16 plus its count of vertices, six i16 at +0x0C its box in whole metres (x, x, y, y, z, z, minimum first).

use crate::world::R;
use anyhow::{ensure, Result};

pub struct Navmesh {
    pub positions: Vec<[f32; 3]>,
    /// Each polygon's vertex numbers, in order around it.
    pub polygons: Vec<Vec<u32>>,
}

/// A paged array: u32 +0x08 its elements, +0x10 a table of { u64 pointer, u32 elements } a page, u32 +0x20 its pages.
fn paged<'a>(r: &R<'a>, o: usize, size: usize) -> Result<Vec<&'a [u8]>> {
    let Some(a) = r.ptr(o)? else { return Ok(Vec::new()) };
    let (n, pages) = (r.u32(a + 8)? as usize, r.u32(a + 0x20)? as usize);
    let Some(table) = r.ptr(a + 0x10)? else { return Ok(Vec::new()) };
    let mut out = Vec::with_capacity(n);
    for p in 0..pages {
        let Some(at) = r.ptr(table + 16 * p)? else { continue };
        let k = r.u32(table + 16 * p + 8)? as usize;
        let page: &'a [u8] = r.d.get(at..at + k * size).ok_or_else(|| anyhow::anyhow!("page {p} runs past the data"))?;
        out.extend(page.chunks_exact(size));
    }
    ensure!(out.len() == n, "the pages hold {} elements, the array says {n}", out.len());
    Ok(out)
}

pub fn read(d: &[u8], virt: usize) -> Result<Navmesh> {
    let r = R { d, virt };
    let tree = r.ptr(0xA0)?.ok_or_else(|| anyhow::anyhow!("no box (+0xA0 is null)"))?;
    let (lo, hi) = (r.f3(tree)?, r.f3(tree + 0x10)?);
    let u16_ = |b: &[u8], i: usize| u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
    let positions: Vec<[f32; 3]> = paged(&r, 0x70, 6)?.iter().map(|v| std::array::from_fn(|k| lo[k] + u16_(v, k) as f32 / 65535.0 * (hi[k] - lo[k]))).collect();
    let indices: Vec<u32> = paged(&r, 0x80, 2)?.iter().map(|v| u16_(v, 0) as u32).collect();
    let mut polygons = Vec::new();
    for (i, p) in paged(&r, 0x98, 44)?.iter().enumerate() {
        let w = u32::from_le_bytes(p[4..8].try_into()?) as usize;
        let (first, n) = (w >> 4, w & 15);
        let poly = indices.get(first..first + n).ok_or_else(|| anyhow::anyhow!("polygon {i} runs past the {} indices", indices.len()))?;
        ensure!(poly.iter().all(|&v| (v as usize) < positions.len()), "polygon {i} names a vertex past the {}", positions.len());
        polygons.push(poly.to_vec());
    }
    Ok(Navmesh { positions, polygons })
}

/// The navmeshes over a box (x0, y0, x1, y1): their names, `navmesh[X][Y]`.
pub fn names(b: [f32; 4]) -> Vec<String> {
    let cell = |v: f32| ((v + 32768.0) / 128.0).floor() as i32;
    let mut out = Vec::new();
    for x in cell(b[0])..cell(b[2] - 0.01) + 1 {
        for y in cell(b[1])..cell(b[3] - 0.01) + 1 {
            out.push(format!("navmesh[{x}][{y}]"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_has_sixteen_navmeshes() {
        let n = names(crate::world::tile_box("n05_w12").unwrap());
        assert_eq!(n.len(), 16);
        assert_eq!((n[0].as_str(), n[15].as_str()), ("navmesh[208][272]", "navmesh[211][275]"));
    }

    /// A navmesh of one page each: three vertices, one triangle.
    #[test]
    fn a_navmesh_gives_its_polygons() {
        let mut d = vec![0u8; 0x400];
        let put = |d: &mut Vec<u8>, o: usize, b: &[u8]| d[o..o + b.len()].copy_from_slice(b);
        let p = |o: usize| (0x5000_0000u64 + o as u64).to_le_bytes();
        // arrays at 0x100 (vertices), 0x140 (indices), 0x180 (polygons); their page tables 0x30 after; data from 0x200
        for (field, arr, n, data) in [(0x70, 0x100, 3u32, 0x200), (0x80, 0x140, 3, 0x220), (0x98, 0x180, 1, 0x240)] {
            put(&mut d, field, &p(arr));
            put(&mut d, arr + 8, &n.to_le_bytes());
            put(&mut d, arr + 0x10, &p(arr + 0x30));
            put(&mut d, arr + 0x20, &1u32.to_le_bytes());
            put(&mut d, arr + 0x30, &p(data));
            put(&mut d, arr + 0x38, &n.to_le_bytes());
        }
        put(&mut d, 0xA0, &p(0x300));
        put(&mut d, 0x300, &[-5248f32, 9984.0, 0.0, 0.0, -5120.0, 10112.0, 10.0].iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>());
        put(&mut d, 0x200, &[0u16, 0, 0, 65535, 0, 65535, 0, 65535, 0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        put(&mut d, 0x220, &[2u16, 1, 0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        put(&mut d, 0x244, &3u32.to_le_bytes());
        let n = read(&d, 0x400).unwrap();
        assert_eq!(n.positions, [[-5248.0, 9984.0, 0.0], [-5120.0, 9984.0, 10.0], [-5248.0, 10112.0, 0.0]]);
        assert_eq!(n.polygons, [vec![2, 1, 0]]);
    }

    /// Every navmesh of navmeshes4.rpf (VICERPF_GAME_DIR): its box is the one its name gives, and every vertex of
    /// every polygon lies in the polygon's own box (whole metres, so within 1 m).
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_navmesh_of_an_archive_reads() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let a = ctx.open(&format!("{}/navmeshes.rpf/levels/americas/navmeshes/navmeshes4.rpf", dir.display())).unwrap().0;
        let (mut files, mut polys, mut verts) = (0, 0, 0);
        for e in a.entries.iter().filter(|e| e.ty == Some(79)) {
            let d = a.read(&ctx.exe, e).unwrap();
            let r = R { d: &d, virt: e.virt as usize };
            let n = read(&d, e.virt as usize).unwrap();
            let key = r.u32(0xC8).unwrap();
            let lo = r.f3(r.ptr(0xA0).unwrap().unwrap()).unwrap();
            assert_eq!([lo[0], lo[1]], [(key % 512) as f32 * 128.0 - 32768.0, (key / 512) as f32 * 128.0 - 32768.0]);
            let pb = paged(&r, 0x98, 44).unwrap();
            for (p, raw) in n.polygons.iter().zip(pb) {
                let b: Vec<f32> = raw[12..24].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32).collect();
                for &v in p {
                    let q = n.positions[v as usize];
                    assert!((0..3).all(|k| q[k] >= b[2 * k] - 1.0 && q[k] <= b[2 * k + 1] + 1.0), "{q:?} outside {b:?}");
                }
                verts += p.len();
            }
            polys += n.polygons.len();
            files += 1;
        }
        println!("navmeshes4.rpf: {files} navmeshes, {polys} polygons, {verts} polygon vertices, each in its polygon's box");
        assert_eq!(files, 2448);
    }
}
