//! Water: the sea, from the water system's height map. `levels.rpf/levels/americas/watersystemheightmap/
//! watersystemheightmap.rpf` holds 737 texture dictionaries `watersystemheightmap-N.ztd`, each one R16 texture of
//! 512 x 512, a metre a texel, over a 32 x 66 grid of 512 m tiles (common.rpf's `watersystemheightmap.meta`: origin
//! -5,120, 7,680, 16,384 by 33,792 m, tiles of 512). The grid's north-west corner is x -13,312, y 24,576; tile
//! `N = row * 32 + column`, rows counted south and texel rows too. A texel is the ground or sea bed:
//! `(v - 32768) / 40.96` m. The sea is where that is below 0, its surface at 0 (docs/FORMAT.md, "Water").
//!
//! shortcut: rivers and canals are drawables placed by map files (`map/environment/water`), not drawn here.

use crate::world::Part;

pub const WEST: f32 = -13312.0;
pub const NORTH: f32 = 24576.0;

/// The tile of the water height map that holds (x, y): `watersystemheightmap-N`.
pub fn name(x: f32, y: f32) -> String {
    let (col, row) = (((x - WEST) / 512.0).floor() as i32, ((NORTH - y) / 512.0).floor() as i32);
    format!("watersystemheightmap-{}", row * 32 + col)
}

/// A texel's value in metres.
pub fn metres(v: u16) -> f32 {
    (v as f32 - 32768.0) / 40.96
}

/// The sea over a tile whose west edge is `x0` and north edge `y1`, from its 512 x 512 texels (row 0 the north
/// edge): a square of 4 m at height 0 wherever the ground under it is on average below 0, in two parts, shallow
/// (above -5 m) and deep.
pub fn sea(texels: &[u16], x0: f32, y1: f32) -> Vec<Part> {
    const CELL: usize = 4;
    let mut parts = [("shallow water", [120, 200, 230, 255]), ("deep water", [40, 90, 190, 255])].map(|(n, c)| Part { name: n.into(), positions: Vec::new(), indices: Vec::new(), colour: c });
    if texels.len() < 512 * 512 {
        return Vec::new();
    }
    for r in (0..512).step_by(CELL) {
        for c in (0..512).step_by(CELL) {
            let ground = (0..CELL * CELL).map(|k| metres(texels[(r + k / CELL) * 512 + c + k % CELL])).sum::<f32>() / (CELL * CELL) as f32;
            if ground >= 0.0 {
                continue;
            }
            let p = &mut parts[(ground < -5.0) as usize];
            let b = p.positions.len() as u32;
            let (x, y) = (x0 + c as f32, y1 - r as f32);
            let s = CELL as f32;
            p.positions.extend([[x, y, 0.0], [x + s, y, 0.0], [x + s, y - s, 0.0], [x, y - s, 0.0]]);
            p.indices.extend([b, b + 2, b + 1, b, b + 3, b + 2]);
        }
    }
    parts.into_iter().filter(|p| !p.indices.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sea_is_where_the_ground_is_below_zero() {
        // n05_w12: column 14, row 43 (the tile's centre)
        assert_eq!(name(-5888.0, 2304.0), "watersystemheightmap-1390");
        assert_eq!((metres(32768), metres(20480)), (0.0, -300.0));
        // the north-west 4 m square deep, the next one shallow, the rest land
        let mut t = vec![40000u16; 512 * 512];
        for r in 0..4 {
            for c in 0..8 {
                t[r * 512 + c] = if c < 4 { 20480 } else { 32700 };
            }
        }
        let parts = sea(&t, -6144.0, 2560.0);
        let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["shallow water", "deep water"]);
        assert_eq!(parts[1].positions, [[-6144.0, 2560.0, 0.0], [-6140.0, 2560.0, 0.0], [-6140.0, 2556.0, 0.0], [-6144.0, 2556.0, 0.0]]);
        assert_eq!(parts[0].positions[0], [-6140.0, 2560.0, 0.0]);
        assert!(sea(&t[..10], 0.0, 0.0).is_empty());
    }

    /// Every tile of the water height map (VICERPF_GAME_DIR): one 512 x 512 R16 texture, its name in the grid, and
    /// the open sea bed at -300 m (the most common value).
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_water_tile_reads() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let a = ctx.open(&format!("{}/levels.rpf/levels/americas/watersystemheightmap/watersystemheightmap.rpf", dir.display())).unwrap().0;
        let (mut tiles, mut sea_cells, mut deeper) = (0, 0usize, 0usize);
        let mut count = vec![0usize; 65536];
        for e in a.entries.iter().filter(|e| e.ty == Some(5)) {
            let d = a.read(&ctx.exe, e).unwrap();
            let t = crate::texture::dictionary(ctx.exe.platform, &d, e.virt as usize).unwrap().remove(0);
            if (t.width, t.height) != (512, 512) {
                continue; // the two fallbacks over the whole grid
            }
            assert_eq!(t.format.dxgi, 56);
            let px = crate::texture::level0(&t).unwrap();
            let v: Vec<u16> = px.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            if !(0..32 * 66).any(|n| e.name == vicerpf_core::hash::name64(&format!("watersystemheightmap-{n}"))) {
                continue; // watersystemheightmap-fallback
            }
            sea_cells += v.iter().filter(|&&x| metres(x) < 0.0).count();
            deeper += v.iter().filter(|&&x| metres(x) < -300.0).count();
            v.iter().for_each(|&x| count[x as usize] += 1);
            tiles += 1;
        }
        let most = (0..65536).max_by_key(|&v| count[v]).unwrap() as u16;
        println!("{tiles} water tiles, {sea_cells} texels below 0 m, {deeper} below -300 m, the most common value {most} ({} m, {} texels)", metres(most), count[most as usize]);
        assert_eq!(tiles, 737);
        assert!((metres(most) + 300.0).abs() < 0.1);
    }
}
