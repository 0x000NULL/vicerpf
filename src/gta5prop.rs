//! A static GTA V model in the place of a stock GTA VI prop (`vicerpf gta5 prop`). GTA VI's own prop file stays, with its
//! shader and textures, and gets the shape of the `.ydr` in each of its levels (`carwrite`).

use crate::carwrite::{self, Mesh, Place, Vertex};
use crate::model::{self, Geometry, R};
use crate::{modpack, ydr, Ctx};
use anyhow::{ensure, Context, Result};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// All geometries as one mesh, with the texture coordinates in the first set, how many triangles without an area it left
/// out and how many normals it turned. The prop's other sets stay as they are: a stock prop can hold one value for all of
/// its vertices there.
pub(crate) fn join(geometries: &[Geometry]) -> Result<(Mesh, usize, usize)> {
    // before anything is made: geometries can share their bytes, so a small file can name very many vertices
    let sum = |of: fn(&Geometry) -> usize| geometries.iter().map(of).sum::<usize>();
    let (vertices, triangles) = (sum(|g| g.positions.len()), sum(|g| g.indices.len() / 3));
    ensure!(vertices <= 65_536 && triangles <= 65_535, "it has {vertices} vertices and {triangles} triangles, and a prop takes 65,536 and 65,535");
    let (mut out, mut flat_ones, mut turned) = (Mesh::default(), 0, 0);
    for g in geometries {
        let first = out.vertices.len() as u32;
        let uv = |i: usize| g.uvs.as_ref().map(|u| u[i].map(f64::from));
        let at = |i: u32| g.positions[i as usize].map(f64::from);
        // the way U runs over each triangle, and the triangle's own normal, added up at its corners
        let mut sums = vec![[[0.0; 3]; 3]; g.positions.len()];
        for t in g.indices.chunks_exact(3) {
            let (e, f) = (sub(at(t[1]), at(t[0])), sub(at(t[2]), at(t[0])));
            let [a, b, c] = [0, 1, 2].map(|k| uv(t[k] as usize).unwrap_or_default());
            let (d, h) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
            let face = cross(e, f);
            if face == [0.0; 3] {
                flat_ones += 1;
                continue;
            }
            out.triangles.push([t[0], t[1], t[2]].map(|i| i + first));
            let turn = if d[0] * h[1] - d[1] * h[0] < 0.0 { -1.0 } else { 1.0 };
            let add = [face, [0, 1, 2].map(|k| (e[k] * h[1] - f[k] * d[1]) * turn), [0, 1, 2].map(|k| (f[k] * d[0] - e[k] * h[0]) * turn)];
            for &i in t {
                for (sum, add) in sums[i as usize].iter_mut().zip(add) {
                    *sum = [0, 1, 2].map(|k| sum[k] + add[k]);
                }
            }
        }
        let backward = backward(g);
        for (i, [face, u, v]) in sums.into_iter().enumerate() {
            let mut own = g.normals.get(i).map(|n| n.map(f64::from)).filter(|n| dot(*n, *n) > 1e-6);
            if let Some(n) = own.as_mut().filter(|n| backward && dot(**n, face) < 0.0) {
                *n = n.map(|c| -c);
                turned += 1;
            }
            let normal = own.or((dot(face, face) > 0.0).then_some(face)).map_or([0.0, 0.0, 1.0], unit);
            // at a right angle to the normal, and any such way where the texture coordinates give none
            let flat = |w: [f64; 3]| [0, 1, 2].map(|k| w[k] - normal[k] * dot(w, normal));
            let axis = if normal[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
            let along = Some(flat(unit(u))).filter(|w| dot(*w, *w) > 1e-6).unwrap_or_else(|| flat(axis));
            let [x, y, z] = unit(along);
            // GTA VI's ordinary side is the one where V runs against normal x tangent
            let side = if dot(cross(normal, along), v) > 0.0 { -1.0 } else { 1.0 };
            out.vertices.push(Vertex { position: at(i as u32), normal, tangent: [x, y, z, side], uv: [uv(i), None, None, None], colours: [None; 2], bone: None });
        }
    }
    Ok((out, flat_ones, turned))
}

/// Whether the normals point against the triangles on more than three quarters of the area. The game draws such a part
/// black from the front. In 38 `.ydr` files of mods it is under 1% (171 geometries) or over 84% (12, all garage doors). A
/// part with two sides on the same vertices has half, and stays as it is.
fn backward(g: &Geometry) -> bool {
    let (mut against, mut all) = (0.0, 0.0);
    for t in g.indices.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|k| g.positions[t[k] as usize].map(f64::from));
        let face = cross(sub(b, a), sub(c, a));
        let area = dot(face, face).sqrt();
        let along = t.iter().filter_map(|&i| g.normals.get(i as usize)).map(|n| dot(n.map(f64::from), face)).sum::<f64>();
        all += area;
        against += if along < 0.0 { area } else { 0.0 };
    }
    against > 0.75 * all
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|k| a[k] - b[k])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt();
    if l > 0.0 { a.map(|c| c / l) } else { a }
}

/// The prop's decoded entry with `mesh` in each of its levels, and how many levels that is.
pub(crate) fn put(prop: &[u8], virt: usize, mesh: &Mesh) -> Result<(Vec<u8>, usize)> {
    let r = R { d: prop, virt };
    let mut levels = Vec::new();
    for level in 0..4 {
        let Some(list) = r.v(0x50 + 8 * level) else { continue };
        let models = r.models(list).with_context(|| format!("level {level} of the prop does not read"))?;
        let parts = models.iter().map(|m| Ok(r.u16(m + 0x36)? as usize)).sum::<Result<usize>>()?;
        ensure!(parts == 1, "level {level} of the prop has {parts} parts, each with its own textures: give a prop with one");
        let decl = models.first().and_then(|&m| declaration(&r, m)).with_context(|| format!("level {level} of the prop has no vertex declaration"))?;
        let has = |slot: usize| prop.get(decl + 0xD0 + slot).is_some_and(|&size| size > 0);
        ensure!(has(28), "level {level} of the prop has no texture coordinates in its first set: give another prop");
        levels.push((level, has(9)));
    }
    ensure!(!levels.is_empty(), "the prop has no model");
    let mut out = prop.to_vec();
    // a tangent stream (slot 9) follows the second set, so there both sets get the coordinates the tangents come from
    let mut both = mesh.clone();
    both.vertices.iter_mut().for_each(|v| v.uv[1] = v.uv[0]);
    for &(level, stream) in &levels {
        let mesh = if stream { &both } else { mesh };
        out = carwrite::write(&out, virt, Place { level, model: 0, geometry: 0 }, mesh, false).with_context(|| format!("level {level} of the prop"))?;
    }
    for &(level, _) in &levels {
        ensure!(read_level(&out, virt, level)?.indices.len() == 3 * mesh.triangles.len(), "level {level} of the prop does not read back");
    }
    Ok((out, levels.len()))
}

/// The vertex declaration of a model's first geometry.
fn declaration(r: &R, model: usize) -> Option<usize> {
    let geometry = r.v(r.v(model + 8)?)?;
    r.v(r.v(geometry + 8)? + 0x40)
}

/// The one part of a level. `drawables` reads the first level, so this one takes its place in a copy.
fn read_level(blocks: &[u8], virt: usize, level: usize) -> Result<Geometry> {
    let mut d = blocks.to_vec();
    d.copy_within(0x50 + 8 * level..0x58 + 8 * level, 0x50);
    model::drawables(&d, virt)?.into_iter().next().and_then(|d| d.geometries.into_iter().next()).with_context(|| format!("level {level} of the prop does not read back"))
}

/// Where the prop `into` of the game folder goes in the mod folder `out`, and its path with `/`.
fn target(out: &Path, into: &str) -> Result<(PathBuf, String)> {
    let into = into.replace('\\', "/");
    ensure!(into.ends_with(".zdr") && into.split('/').all(|p| !p.is_empty() && !p.contains(':') && !matches!(p, "." | "..")), "--into {into}: give the path of a .zdr in the game folder, such as levels.rpf/levels/<...>.rpf/<prop>.zdr");
    let to = out.join(&into);
    ensure!(!to.exists(), "{} is there already: give another folder", to.display());
    Ok((to, into))
}

/// What of the `.ydr` the prop does not get, with why.
fn left_out(m: &ydr::Model, flat_ones: usize) -> Vec<(String, String)> {
    let mut left = m.left.clone();
    let textures: BTreeSet<String> = m.maps.iter().flat_map(|(a, b)| [a, b]).flatten().map(|n| n.to_lowercase()).collect();
    let shapes = m.collision.left.values().sum::<usize>();
    let keeps = "the prop keeps its own".to_string();
    if !textures.is_empty() {
        left.push((format!("diffuse textures and normal maps ({})", textures.len()), keeps.clone()));
    }
    if !m.collision.triangles.is_empty() || shapes > 0 {
        left.push((format!("collision ({} triangles, {shapes} other shapes)", m.collision.triangles.len()), keeps));
    }
    if flat_ones > 0 {
        left.push((format!("triangles ({flat_ones})"), "they have no area".to_string()));
    }
    left
}

/// `vicerpf gta5 prop`: writes the prop `into` of the game folder, with the shape of `ydr`, into the mod folder `out`.
pub fn print(ctx: &Ctx, ydr: &Path, game: &Path, into: &str, out: &Path) -> Result<()> {
    let name = ydr.file_stem().context("no file name")?.to_string_lossy();
    let m = std::fs::read(ydr).map_err(Into::into).and_then(|b| ydr::read(&b, &name)).with_context(|| ydr.display().to_string())?;
    crate::mcp::out_allowed(game, out)?;
    let (to, into) = target(out, into)?;
    let (archive, entry) = ctx.open(&format!("{}/{into}", game.display()))?;
    let entry = entry.with_context(|| format!("{into} is an archive"))?;
    let (prop, virt) = (archive.read(&ctx.exe, &entry)?, entry.virt as usize);
    let (mesh, flat_ones, turned) = join(&m.drawable.geometries).with_context(|| ydr.display().to_string())?;
    let (blocks, levels) = put(&prop, virt, &mesh).with_context(|| into.clone())?;
    let file = carwrite::to_sized(&blocks, virt);
    debug_assert!(modpack::sized(&file).is_some());
    ydr::write_new(&[(&to, file)])?;
    let (triangles, left) = (mesh.triangles.len(), left_out(&m, flat_ones));
    if ctx.json {
        println!("{}", serde_json::json!({ "out": out, "into": into, "triangles": triangles, "vertices": mesh.vertices.len(), "levels": levels, "parts": m.drawable.geometries.len(), "turned_normals": turned,
            "left_out": left.iter().map(|(n, why)| serde_json::json!({ "name": n, "why": why })).collect::<Vec<_>>() }));
        return Ok(());
    }
    println!("{into}: {triangles} triangles, {} vertices, in {levels} levels, written in {}", mesh.vertices.len(), out.display());
    if turned > 0 {
        println!("  turned {turned} normals that pointed against their triangles");
    }
    for (n, why) in left {
        println!("  left out: {n}: {why}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(z: f32, mirrored: bool) -> Geometry {
        let u = |c: f32| if mirrored { 1.0 - c } else { c };
        Geometry {
            positions: vec![[0.0, 0.0, z], [2.0, 0.0, z], [2.0, 2.0, z], [0.0, 2.0, z]],
            uvs: Some(vec![[u(0.0), 0.0], [u(1.0), 0.0], [u(1.0), 1.0], [u(0.0), 1.0]]),
            more_uvs: Vec::new(),
            normals: Vec::new(),
            indices: vec![0, 1, 2, 0, 2, 3],
            shader: 0,
            joints: Vec::new(),
            weights: Vec::new(),
        }
    }

    /// The parts become one mesh, and the tangents follow U, also where the picture is mirrored.
    #[test]
    fn parts_join_with_tangents_along_u() {
        let mut bare = square(5.0, false);
        (bare.uvs, bare.normals) = (None, vec![[0.0, 0.0, -2.0]; 4]);
        // one triangle that names a vertex twice, and one with two corners at one place
        bare.indices.extend([1, 1, 2, 0, 1, 4]);
        bare.positions.push(bare.positions[1]);
        bare.normals.push([0.0, 0.0, -2.0]);
        let (mesh, flat_ones, turned) = join(&[square(0.0, false), square(1.0, true), bare]).unwrap();
        assert_eq!((mesh.vertices.len(), mesh.triangles.len(), flat_ones, turned), (13, 6, 2, 4));
        assert_eq!(mesh.triangles[2], [4, 5, 6]);
        assert_eq!((mesh.vertices[0].normal, mesh.vertices[0].tangent), ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0, -1.0]));
        assert_eq!((mesh.vertices[4].tangent, mesh.vertices[5].uv), ([-1.0, 0.0, 0.0, 1.0], [Some([0.0, 0.0]), None, None, None]));
        assert_eq!((mesh.vertices[8].normal, mesh.vertices[8].tangent), ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0]));
        assert_eq!(mesh.vertices[8].uv, [None; 4]);
    }

    /// A part with its normals against its triangles comes out like one with the right normals, tangents too. One with both
    /// sides on the same vertices, and one with only a few such normals, stay as they are.
    #[test]
    fn normals_against_the_triangles_are_turned() {
        let ways = |g: Geometry| {
            let (mesh, _, turned) = join(&[g]).unwrap();
            (mesh.vertices.iter().map(|v| (v.normal, v.tangent)).collect::<Vec<_>>(), turned)
        };
        let down = |mirrored| Geometry { normals: vec![[0.0, 0.0, -1.0]; 4], ..square(0.0, mirrored) };
        for mirrored in [false, true] {
            assert_eq!(ways(down(mirrored)), (ways(square(0.0, mirrored)).0, 4));
        }
        let mut both = down(false);
        both.indices.extend([0, 2, 1, 0, 3, 2]);
        let (kept, turned) = ways(both);
        assert_eq!((kept[0].0, turned), ([0.0, 0.0, -1.0], 0));
        let mut few = down(false);
        few.normals[1..].fill([0.0, 0.0, 1.0]);
        let (kept, turned) = ways(few);
        assert_eq!((kept[0].0, kept[1].0, turned), ([0.0, 0.0, -1.0], [0.0, 0.0, 1.0], 0));
    }

    /// Many parts that share the bytes of one, as a small file can have them.
    #[test]
    fn too_much_for_one_prop_stops_before_it_is_joined() {
        let part = |vertices: usize, triangles: usize| {
            let mut g = square(0.0, false);
            (g.positions, g.uvs, g.indices) = (vec![[0.0; 3]; vertices], None, [0, 1, 2].repeat(triangles));
            g
        };
        let error = |g: [Geometry; 2]| join(&g).unwrap_err().to_string();
        assert!(error([part(40_000, 2), part(40_000, 2)]).contains("80000 vertices and 4 triangles"));
        assert!(error([part(4, 40_000), part(4, 40_000)]).contains("8 vertices and 80000 triangles"));
    }

    #[test]
    fn the_shape_goes_into_each_level_of_a_prop() {
        let (two, virt) = (carwrite::tests::prop(), carwrite::tests::VIRT);
        let mut d = two.clone();
        // the second part becomes the one part of a second level, with a model and a box of its own
        let v = |o: usize| (0x5000_0000 + o as u64).to_le_bytes();
        d[0x156] = 1;
        d.copy_within(0x120..0x160, 0xC20);
        d.copy_within(0x180..0x1B0, 0xC80);
        for (at, to) in [(0x58, 0xC00), (0xC00, 0xC10), (0xC10, 0xC20), (0xC28, 0xC60), (0xC38, 0xC80), (0xC60, 0x800)] {
            d[at..at + 8].copy_from_slice(&v(to));
        }
        d[0xC08] = 1;
        // which models each level has, and which parts each model
        for at in [0x250, 0x258] {
            d[at..at + 8].copy_from_slice(&[0, 0, 1, 0, 1, 0, 2, 0]);
        }
        let mesh = join(&[square(0.0, false), square(1.0, false)]).unwrap().0;
        let (out, levels) = put(&d, virt, &mesh).unwrap();
        assert_eq!(levels, 2);
        let turn = |t: &[u32]| { let k = (0..3).min_by_key(|&k| t[k]).unwrap(); [t[k], t[(k + 1) % 3], t[(k + 2) % 3]] };
        for level in 0..2 {
            let g = read_level(&out, virt, level).unwrap();
            assert_eq!(g.positions.len(), 8);
            for (got, want) in g.positions.iter().zip(&mesh.vertices) {
                assert!((0..3).all(|k| (got[k] as f64 - want.position[k]).abs() < 1e-4), "level {level}: {got:?}");
            }
            let mut corners: Vec<_> = g.indices.chunks(3).map(turn).collect();
            corners.sort_unstable();
            assert_eq!(corners, [[0, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]], "level {level}");
        }
        assert!(format!("{:#}", put(&two, virt, &mesh).unwrap_err()).contains("has 2 parts"));

        // with a tangent stream the second set gets the coordinates too, without one it keeps the prop's own
        let decl = declaration(&R { d: &d, virt }, 0xC20).unwrap();
        let sets = |d: &[u8]| {
            let (out, _) = put(d, virt, &mesh).unwrap();
            let r = R { d: &out, virt };
            let model = r.models(r.v(0x58).unwrap()).unwrap()[0];
            let decl = declaration(&r, model).unwrap();
            let data = r.p(r.v(r.v(r.v(model + 8).unwrap()).unwrap() + 8).unwrap() + 0x18).unwrap();
            [28, 29].map(|s| {
                let (at, size) = (data + r.u32(decl + 4 * s).unwrap() as usize, out[decl + 0xD0 + s] as usize);
                out[at..at + 8 * size].to_vec()
            })
        };
        d = carwrite::tests::with_second_set(&d, decl);
        assert!(d[decl + 0xD0 + 9] > 0 && d[decl + 0xD0 + 28] == d[decl + 0xD0 + 29]);
        let [first, second] = sets(&d);
        assert_eq!(first, second);
        let slot = carwrite::tests::without_tangents(&d, decl);
        let [first, second] = sets(&slot);
        assert_ne!(first, second);
        assert!(second.iter().all(|&b| b == 0), "the prop's own second set is all zero");
        d[decl + 0xD0 + 28] = 0;
        assert!(format!("{:#}", put(&d, virt, &mesh).unwrap_err()).contains("no texture coordinates in its first set"));
    }

    #[test]
    fn the_prop_goes_to_its_path_in_a_new_mod_folder() {
        let dir = std::env::temp_dir().join(format!("vicerpf-gta5prop-{}", std::process::id()));
        let (to, into) = target(&dir, r"levels.rpf\a.rpf\crate.zdr").unwrap();
        assert_eq!((to, into.as_str()), (dir.join("levels.rpf/a.rpf/crate.zdr"), "levels.rpf/a.rpf/crate.zdr"));
        for bad in ["levels.rpf/a.rpf", "../crate.zdr", "a/../crate.zdr", "/crate.zdr", "C:/crate.zdr", "a//crate.zdr", ""] {
            assert!(target(&dir, bad).unwrap_err().to_string().contains("give the path of a .zdr"), "{bad}");
        }
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("crate.zdr"), b"").unwrap();
        let there = target(&dir, "crate.zdr").map(|_| ());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(there.unwrap_err().to_string().contains("is there already"));
    }

    #[test]
    fn what_the_prop_does_not_get_is_listed() {
        let name = |n: &str| Some(n.to_string());
        let mut m = ydr::Model {
            drawable: model::Drawable { geometries: Vec::new(), diffuse: Vec::new(), bump: Vec::new(), bones: Vec::new(), name: String::new() },
            maps: vec![(name("wood"), name("wood_n")), (name("Wood"), None), (None, None)],
            collision: ydr::Collision::default(),
            lights: Vec::new(),
            left: vec![(name("tangents").unwrap(), name("not converted yet").unwrap())],
        };
        m.collision.triangles.push(([0, 1, 2], 0));
        let names = |m: &ydr::Model, flat| left_out(m, flat).into_iter().map(|l| l.0).collect::<Vec<_>>();
        assert_eq!(names(&m, 3), ["tangents", "diffuse textures and normal maps (2)", "collision (1 triangles, 0 other shapes)", "triangles (3)"]);
        (m.maps, m.collision, m.left) = (Vec::new(), ydr::Collision::default(), Vec::new());
        assert!(names(&m, 0).is_empty());
    }
}
