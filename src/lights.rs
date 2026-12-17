//! Lights: the map's distant lights, as GTA V had them. They are map files (type 73, PSO) in pairs in an area's
//! metadata archive, `<area>_distlodlights_<size>.zmap` and `<area>_lodlights_<size>.zmap` (2,766 pairs; the
//! lodlights map's parent, `_0xA99C4651`, is the joaat of its partner's name). The XML `pso::to_xml` writes holds
//! them as parallel arrays, a light at the same place in each (docs/FORMAT.md, "Lights"):
//!
//! - distlodlights, under `_0xB0199551`: `position` (x `_0x9303A5E5`, y `_0x80950108`, z `_0xB6606C9E`),
//!   `_0x94720DEC` the colour (u32: red bits 16 to 23, green 8 to 15, blue 0 to 7), `intensity` (f32).
//! - lodlights, under `_0x69C2C0FA`: `direction` and `_0xCC6806E8` the range in metres.
//!
//! The map's extents, `_0x1C75BCF1` (minimum) and `_0x6D074437` (maximum), hold every light of the file.

use crate::psin::Dict;
use anyhow::{ensure, Result};

pub struct Light {
    pub pos: [f32; 3],
    pub colour: [u8; 3],
    #[allow(dead_code)] // read by the tests; the marks are sized by range
    pub intensity: f32,
    /// From the lodlights partner; None without one.
    pub range: Option<f32>,
}

/// The names the XML is read by; every other field stays a hash, so the reading does not hang on the name list.
pub fn dict() -> impl Fn(u32) -> Option<String> {
    let known: Vec<(u32, &str)> = ["position", "intensity", "direction"].iter().map(|n| (vicerpf_core::hash::joaat(n), *n)).collect();
    move |h| known.iter().find(|k| k.0 == h).map(|k| k.1.to_string())
}

/// A map file (decoded resource) as XML read with `dict`.
pub fn xml(d: &[u8], virt: u64) -> Result<String> {
    let f = dict();
    crate::pso::to_xml(d, virt, &Dict(&f))?.ok_or_else(|| anyhow::anyhow!("not a PSO resource"))
}

/// The text between `<tag ...>` and `</tag>`, from `s`'s first.
fn inside<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
    let a = s.find(&format!("<{tag}"))?;
    let b = a + s[a..].find('>')? + 1;
    Some(&s[b..b + s[b..].find(&format!("</{tag}>"))?])
}

/// Every `<tag>value</tag>` in `s`, parsed.
fn values<T: std::str::FromStr>(s: &str, tag: &str) -> Vec<T> {
    let open = format!("<{tag}>");
    s.split(&open).skip(1).filter_map(|v| v.split('<').next()?.trim().parse().ok()).collect()
}

/// The map's extents: minimum and maximum (x, y, z).
pub fn extents(xml: &str) -> Option<([f32; 3], [f32; 3])> {
    let v = |tag| -> Option<[f32; 3]> {
        let n: Vec<f32> = inside(xml, tag)?.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        (n.len() >= 3).then(|| [n[0], n[1], n[2]])
    };
    Some((v("_0x1C75BCF1")?, v("_0x6D074437")?))
}

/// The lights of a distlodlights map's XML, their ranges from its lodlights partner's when given.
pub fn read(dist: &str, lod: Option<&str>) -> Result<Vec<Light>> {
    let Some(s) = inside(dist, "_0xB0199551") else { return Ok(Vec::new()) };
    let p = inside(s, "position").unwrap_or("");
    let (x, y, z): (Vec<f32>, Vec<f32>, Vec<f32>) = (values(p, "_0x9303A5E5"), values(p, "_0x80950108"), values(p, "_0xB6606C9E"));
    let colour: Vec<u32> = values(inside(s, "_0x94720DEC").unwrap_or(""), "Item");
    let intensity: Vec<f32> = values(inside(s, "intensity").unwrap_or(""), "Item");
    let n = x.len();
    ensure!(y.len() == n && z.len() == n && colour.len() == n && intensity.len() == n, "the arrays differ in length: {n} positions, {} colours, {} intensities", colour.len(), intensity.len());
    let range: Vec<f32> = lod.and_then(|l| inside(l, "_0x69C2C0FA")).and_then(|l| inside(l, "_0xCC6806E8")).map(|r| values(r, "Item")).unwrap_or_default();
    Ok((0..n)
        .map(|i| Light { pos: [x[i], y[i], z[i]], colour: [(colour[i] >> 16) as u8, (colour[i] >> 8) as u8, colour[i] as u8], intensity: intensity[i], range: (range.len() == n).then(|| range[i]) })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_of_maps_gives_its_lights() {
        let dist = r#"<_0xD3593FA6><_0x1C75BCF1>-7686.8774, 1115.5526, -0.646252, -7686.8774</_0x1C75BCF1><_0x6D074437>-5522.798, 2846.2139, 107.108574, -5522.798</_0x6D074437>
            <_0xB0199551 type="_0x793441F4"><position n="2"><Item type="_0xE2CBCFD4"><_0x9303A5E5>-6810.421</_0x9303A5E5><_0x80950108>2486.4531</_0x80950108><_0xB6606C9E>41.902607</_0xB6606C9E></Item>
            <Item type="_0xE2CBCFD4"><_0x9303A5E5>-6365</_0x9303A5E5><_0x80950108>2533</_0x80950108><_0xB6606C9E>21</_0xB6606C9E></Item></position>
            <_0x94720DEC n="2"><Item>4294963928</Item><Item>4278257151</Item></_0x94720DEC><intensity n="2"><Item>80</Item><Item>158.05</Item></intensity></_0xB0199551></_0xD3593FA6>"#;
        let lod = r#"<_0x69C2C0FA type="_0x87AC4538"><direction n="0" /><_0xCC6806E8 n="2"><Item>12</Item><Item>0.5</Item></_0xCC6806E8></_0x69C2C0FA>"#;
        let ls = read(dist, Some(lod)).unwrap();
        assert_eq!(ls.len(), 2);
        assert_eq!((ls[0].pos, ls[0].colour, ls[0].intensity, ls[0].range), ([-6810.421, 2486.4531, 41.902607], [0xFF, 0xF2, 0xD8], 80.0, Some(12.0)));
        assert_eq!((ls[1].colour, ls[1].range), ([0x01, 0x05, 0xFF], Some(0.5)));
        assert_eq!(read(dist, None).unwrap()[1].range, None);
        assert_eq!(extents(dist), Some(([-7686.8774, 1115.5526, -0.646252], [-5522.798, 2846.2139, 107.108574])));
        assert!(read(&dist.replace("<Item>80</Item>", ""), None).is_err());
    }

    /// The lights of tile n05_w12 (VICERPF_GAME_DIR): lo_rtrk's three pairs of maps, every light with a range from
    /// its partner and inside its map's extents.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn a_tiles_lights_read() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let a = ctx.open(&format!("{}/levels.rpf/levels/americas/map/environment/island_01/lo_lowlands/lo_rtrk/lo_rtrk_metadata.rpf", dir.display())).unwrap().0;
        let b = crate::world::tile_box("n05_w12").unwrap();
        let (mut all, mut inside_tile) = (0, 0);
        for size in ["small", "medium", "large"] {
            let x = |stem: String| {
                let e = a.entries.iter().find(|e| e.name == vicerpf_core::hash::name64(&stem) && e.ty == Some(73)).unwrap();
                xml(&a.read(&ctx.exe, e).unwrap(), e.virt).unwrap()
            };
            let (dist, lod) = (x(format!("lo_rtrk_metadata_distlodlights_{size}")), x(format!("lo_rtrk_metadata_lodlights_{size}")));
            let (lo, hi) = extents(&dist).unwrap();
            let ls = read(&dist, Some(&lod)).unwrap();
            for l in &ls {
                assert!(l.range.is_some() && (0..3).all(|k| l.pos[k] >= lo[k] && l.pos[k] <= hi[k]));
            }
            all += ls.len();
            inside_tile += ls.iter().filter(|l| (b[0]..b[2]).contains(&l.pos[0]) && (b[1]..b[3]).contains(&l.pos[1])).count();
        }
        println!("lo_rtrk: {all} lights, {inside_tile} on n05_w12");
        assert_eq!(inside_tile, 80);
    }
}
