//! Another shape in the place of a mesh of a stock `.zdd`: clothes, a hat, hair. Like `newshape`, which does it for a prop,
//! but the vertices of a part follow bones, by the hashes its model lists. The other meshes of the
//! part keep their bytes, and so do the lists of bones.
//!
//! A vertex brings its own bones where the file has weights for it. One without any gets the closest stock vertex's, which
//! is a guess: what hung loose in the game's part hangs loose here too.

use crate::carwrite::{self, Nearest};
use crate::model::{self, Geometry, R};
use crate::newshape::{mesh, stands_for, stock, Stock};
use crate::{pedwrite, thin};
use anyhow::{ensure, Context, Result};
use std::collections::BTreeSet;

/// The bones of a vertex: the joaat of each one's name and its weight.
pub(crate) type Bones = Vec<(u32, f64)>;

/// What a stock geometry gives the vertices that come in its place.
struct Donor {
    positions: Vec<[f64; 3]>,
    bones: Vec<Bones>,
    /// The bones its model lists. A vertex can follow no other.
    listed: BTreeSet<u32>,
    /// How many of its vertices say more than bones in stream 20.
    more: usize,
}

/// The first half of a head's row in the `.zfid`, in the last of the four numbers of stream 20.
const FACE: u32 = 0xB600;

/// How many of the `n` vertices of the geometry at `g` have something above the number of a bone in stream 20, where it has
/// 16 bytes a vertex, and whether one has what the vertices of a head do.
fn more(r: &R, g: usize, n: usize) -> Result<(usize, bool)> {
    let vb = r.v(g + 8).context("no vertex buffer")?;
    let (data, decl) = (r.p(vb + 0x18).context("vertex data not in the physical block")?, r.v(vb + 0x40).context("no vertex declaration")?);
    if r.d.get(decl + 0xD0 + 20) != Some(&16) {
        return Ok((0, false));
    }
    let at = data + r.u32(decl + 4 * 20)? as usize;
    let (mut some, mut face) = (0, false);
    for i in 0..n {
        let v = (0..4).map(|k| r.u32(at + 16 * i + 4 * k)).collect::<Result<Vec<_>>>()?;
        some += v.iter().any(|w| w >> 12 != 0) as usize;
        face |= v[3] >> 16 == FACE;
    }
    Ok((some, face))
}

impl Donor {
    fn read(r: &R, drawable: usize, of: &Stock) -> Result<Donor> {
        let m = *carwrite::model_list(r, drawable, of.place.level)?.unwrap_or_default().get(of.place.model).context("the model is missing")?;
        let g = r.v(m + 8).and_then(|list| r.v(list + 8 * of.place.geometry)).context("geometry pointer")?;
        let listed = pedwrite::bone_list(r, m)?;
        let own = model::geometry(r, g, of.shader)?;
        let bones = own.joints.iter().zip(&own.weights).map(|(j, w)| j.iter().zip(w).filter(|x| *x.1 > 0).map(|(&j, &w)| Ok((*listed.get(j as usize).context("a bone past the model's list")?, w as f64))).collect()).collect::<Result<Vec<Bones>>>()?;
        ensure!(!own.positions.is_empty() && bones.len() == own.positions.len(), "the game's mesh has vertices without bones");
        let (more, face) = more(r, g, own.positions.len())?;
        ensure!(!face, "it's a head, and its vertices say how the face moves (vertex stream 20). New ones don't have that, so the face couldn't move");
        Ok(Donor { positions: own.positions.iter().map(|p| p.map(f64::from)).collect(), bones, listed: listed.into_iter().collect(), more })
    }

    /// `shape` with the rest of each vertex from the closest one of these, and how many of them got their bones that way too.
    fn dress(&self, mut shape: carwrite::Mesh, bones: &[Bones]) -> (pedwrite::Mesh, usize) {
        let near = Nearest::new(&self.positions);
        let (mut out, mut guessed) = (Vec::with_capacity(shape.vertices.len()), 0);
        for (i, v) in shape.vertices.iter_mut().enumerate() {
            let like = near.find(v.position);
            v.like = Some(like);
            let own: Bones = bones.get(i).into_iter().flatten().filter(|b| b.1 > 0.0 && self.listed.contains(&b.0)).copied().collect();
            guessed += own.is_empty() as usize;
            out.push(if own.is_empty() { self.bones[like].clone() } else { own });
        }
        (pedwrite::Mesh { shape, bones: out }, guessed)
    }
}

/// The part `data` with `shape` in the place of geometry `n` of the nearest level, what to say about it and about the
/// lower levels, and how many of the game's vertices that are gone said more than bones, of how many. `bones` are the
/// shape's, one list a vertex, or none at all.
pub(crate) fn put(data: &[u8], virt: usize, n: usize, shape: &Geometry, bones: &[Bones]) -> Result<(Vec<u8>, Vec<String>, [usize; 2])> {
    let triangles = shape.indices.len() / 3;
    ensure!(shape.positions.len() <= 65_536 && triangles <= 65_535, "it has {} vertices and {triangles} triangles, and a mesh of a ped part takes 65,536 and 65,535", shape.positions.len());
    ensure!(bones.is_empty() || bones.len() == shape.positions.len(), "it has bones for {} of its {} vertices", bones.len(), shape.positions.len());
    let (r, mut notes) = (R { d: data, virt }, Vec::new());
    let drawable = pedwrite::drawable(&r)?;
    let near = stock(&r, drawable, 0)?;
    let own = near.get(n).with_context(|| format!("the model has {} meshes, no mesh {n}", near.len()))?;
    let (whole, turned) = mesh(shape, own.tangents)?;
    if turned > 0 {
        notes.push(format!("{turned} normals pointed into the shape, so they were turned"));
    }
    let total = whole.vertices.len();
    let donor = Donor::read(&r, drawable, own)?;
    let mut gone = [donor.more, donor.positions.len()];
    let (full, guessed) = donor.dress(whole, bones);
    if guessed > 0 {
        let which = if guessed == total { "its vertices have no weights for bones this part follows, so each one".to_string() } else { format!("{guessed} of its {total} vertices have no weights for bones this part follows, so each of those") };
        notes.push(format!("{which} has the weights of the game's closest vertex. That is a guess: look at how it bends in the game, and paint weights where it's wrong"));
    }
    let mut out = pedwrite::put(data, virt, &[(own.place, &full)])?;
    for level in 1..4 {
        let stock = stock(&r, drawable, level)?;
        if stock.is_empty() {
            continue;
        }
        let left = |why: &str| format!("level of detail {} of the model stays as the game has it, so it doesn't show this shape from farther away: {why}", level + 1);
        let Some(to) = stands_for(&near, n, &stock) else {
            notes.push(left("it has no mesh of its own for this material"));
            continue;
        };
        let lower = (|| {
            // no more triangles than the game draws there, and a shape that has fewer stays whole
            let whole = if to.tangents == own.tangents { full.shape.clone() } else { mesh(shape, to.tangents)?.0 };
            let less = thin::thin(&pedwrite::Mesh { shape: whole, bones: full.bones.clone() }, to.triangles, usize::MAX);
            // each loose piece keeps a triangle
            ensure!(less.shape.triangles.len() <= to.triangles, "the shape has many loose pieces and doesn't get below {} triangles, and the game has {} there", less.shape.triangles.len(), to.triangles);
            // this level has a shorter list of bones, and vertices of its own
            let donor = Donor::read(&r, drawable, to)?;
            Ok((pedwrite::put(&out, virt, &[(to.place, &donor.dress(less.shape, &less.bones).0)])?, [donor.more, donor.positions.len()]))
        })();
        match lower {
            Ok((b, more)) => {
                out = b;
                (0..2).for_each(|k| gone[k] += more[k]);
            }
            Err(e) => notes.push(left(&format!("{e:#}"))),
        }
    }
    Ok((out, notes, gone))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every mesh of the game's ped parts, by what its stream 20 holds: where it has the number of a head's vertices, all of
    /// them have it.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn the_games_heads_say_so_in_vertex_stream_20() {
        use rayon::prelude::*;
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        ctx.names = vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap();
        let step: usize = std::env::var("VICERPF_STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(40);
        let seen = std::sync::atomic::AtomicUsize::new(0);
        let (tally, wrong) = (std::sync::Mutex::new(std::collections::BTreeMap::<(String, String), (usize, String)>::new()), std::sync::Mutex::new(Vec::new()));
        for a in ctx.archives(&dir).unwrap() {
            a.entries.par_iter().filter(|e| e.ty == Some(4) && e.virt > 0 && e.cipher.is_none()).for_each(|e| {
                let name = ctx.name(e);
                if !name.ends_with(".zdd") || (seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1) % step != 0 {
                    return;
                }
                let (d, virt) = (a.read(&ctx.exe, e).unwrap(), e.virt as usize);
                let r = R { d: &d, virt };
                let Some(at) = pedwrite::ped_part(&r) else { return };
                let base = name.rsplit('/').next().unwrap();
                let kind = if base.contains("head") { format!("head{}", ["+hi", "+lo"].iter().find(|s| base.contains(**s)).unwrap_or(&"")) } else { base.chars().take_while(|c| c.is_ascii_alphabetic()).collect() };
                let count = |what: &str, n: usize| tally.lock().unwrap().entry((kind.clone(), what.to_string())).or_insert((0, name.clone())).0 += n;
                let (mut heads, mut meshes, mut all) = (0, 0, 0);
                for level in 0..4 {
                    for m in carwrite::model_list(&r, at, level).unwrap().unwrap_or_default() {
                        for k in 0..r.u16(m + 0x36).unwrap() as usize {
                            let g = r.v(r.v(m + 8).unwrap() + 8 * k).unwrap();
                            let vb = r.v(g + 8).unwrap();
                            let (data, decl) = (r.p(vb + 0x18).unwrap(), r.v(vb + 0x40).unwrap());
                            let n = (r.u32(decl + 0x138).unwrap() >> 10) as usize;
                            let (some, face) = more(&r, g, n).unwrap();
                            meshes += 1;
                            all += (some > 0) as usize;
                            if d[decl + 0xD0 + 21] == 16 {
                                let o = data + r.u32(decl + 84).unwrap() as usize;
                                if (0..4 * n).any(|i| r.u32(o + 4 * i).unwrap() >> 12 != 0) {
                                    count("meshes with more in stream 21", 1);
                                }
                            }
                            if face {
                                heads += 1;
                                let o = data + r.u32(decl + 80).unwrap() as usize;
                                let (with, rows) = (0..n).map(|i| (r.u16(o + 16 * i + 14).unwrap() == 0xB600, r.u16(o + 16 * i + 10).unwrap() != 0)).fold((0, 0), |(a, b), x| (a + x.0 as usize, b + x.1 as usize));
                                if (with, rows) != (n, n) {
                                    wrong.lock().unwrap().push(format!("{name} level {level} mesh {k}: 0xB600 in {with}, a row in {rows} of {n}"));
                                }
                            }
                        }
                    }
                }
                count("parts", 1);
                if heads > 0 {
                    count("parts of a head", 1);
                    if heads != meshes {
                        count("parts with a head and other meshes", 1);
                    }
                } else if all > 0 {
                    count("parts with more than bones", 1);
                }
            });
        }
        let (tally, wrong) = (tally.into_inner().unwrap(), wrong.into_inner().unwrap());
        tally.iter().for_each(|((kind, what), (n, at))| println!("{kind:16} {n:6} {what} ({at})"));
        println!("every {step}; not as they should be: {} {:#?}", wrong.len(), &wrong[..wrong.len().min(30)]);
        assert!(wrong.is_empty() && tally.keys().any(|k| k.1 == "parts of a head"));
    }
}
