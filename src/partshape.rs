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
}

impl Donor {
    fn read(r: &R, drawable: usize, of: &Stock) -> Result<Donor> {
        let m = *carwrite::model_list(r, drawable, of.place.level)?.unwrap_or_default().get(of.place.model).context("the model is missing")?;
        let g = r.v(m + 8).and_then(|list| r.v(list + 8 * of.place.geometry)).context("geometry pointer")?;
        let listed = pedwrite::bone_list(r, m)?;
        let own = model::geometry(r, g, of.shader)?;
        let bones = own.joints.iter().zip(&own.weights).map(|(j, w)| j.iter().zip(w).filter(|x| *x.1 > 0).map(|(&j, &w)| Ok((*listed.get(j as usize).context("a bone past the model's list")?, w as f64))).collect()).collect::<Result<Vec<Bones>>>()?;
        ensure!(!own.positions.is_empty() && bones.len() == own.positions.len(), "the game's mesh has vertices without bones");
        Ok(Donor { positions: own.positions.iter().map(|p| p.map(f64::from)).collect(), bones, listed: listed.into_iter().collect() })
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

/// The part `data` with `shape` in the place of geometry `n` of the nearest level, and what to say about it and about the
/// lower levels. `bones` are the shape's, one list a vertex, or none at all.
pub(crate) fn put(data: &[u8], virt: usize, n: usize, shape: &Geometry, bones: &[Bones]) -> Result<(Vec<u8>, Vec<String>)> {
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
    let (full, guessed) = Donor::read(&r, drawable, own)?.dress(whole, bones);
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
            pedwrite::put(&out, virt, &[(to.place, &Donor::read(&r, drawable, to)?.dress(less.shape, &less.bones).0)])
        })();
        match lower {
            Ok(b) => out = b,
            Err(e) => notes.push(left(&format!("{e:#}"))),
        }
    }
    Ok((out, notes))
}
