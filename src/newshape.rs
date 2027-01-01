//! Another shape in the place of a stock model's, with any number of triangles that a geometry holds. The model keeps its
//! materials, and so its textures: a new shape goes on one of them. It also goes in the lower levels of detail, on the same
//! material, and the bounds follow.
//!
//! What a new vertex can't bring is the closest stock vertex's: its colours, and a texture coordinate set the shape has none
//! for. Collision is not in here, and it stays.

use crate::carwrite::{self, Mesh, Place};
use crate::gta5prop;
use crate::model::{Geometry, R};
use crate::{pedwrite, thin};
use anyhow::{ensure, Context, Result};

/// The slot of the tangents. They go with the second texture coordinate set where a geometry has them, else with the first.
const TANGENTS: usize = 9;

/// A stock geometry of a level.
pub(crate) struct Stock {
    pub(crate) place: Place,
    pub(crate) shader: usize,
    pub(crate) triangles: usize,
    pub(crate) tangents: bool,
}

/// The geometries of a level in the order `model::drawables` has them, which is that of its models.
pub(crate) fn stock(r: &R, drawable: usize, level: usize) -> Result<Vec<Stock>> {
    let mut out = Vec::new();
    for (model, m) in carwrite::model_list(r, drawable, level)?.unwrap_or_default().into_iter().enumerate() {
        let (list, shaders) = (r.v(m + 8).context("model without geometries")?, r.v(m + 0x20));
        for geometry in 0..r.u16(m + 0x36)? as usize {
            let g = r.v(list + 8 * geometry).context("geometry pointer")?;
            let decl = r.v(g + 8).and_then(|vb| r.v(vb + 0x40)).context("no vertex declaration")?;
            out.push(Stock {
                place: Place { level, model, geometry },
                shader: shaders.map_or(Ok(0), |s| r.u16(s + 2 * geometry))? as usize,
                triangles: r.v(g + 0x40).map_or(Ok(0), |m| r.u16(m + 0xA))? as usize,
                tangents: r.d.get(decl + 0xD0 + TANGENTS).is_some_and(|&size| size > 0),
            });
        }
    }
    Ok(out)
}

/// The geometry of a lower level that stands for number `n` of the nearest one: the one on the same material. Where several
/// are on it, the one in the same place among them, when both levels have as many.
pub(crate) fn stands_for<'a>(near: &[Stock], n: usize, level: &'a [Stock]) -> Option<&'a Stock> {
    let shader = near[n].shader;
    let on = |l: &[Stock]| l.iter().filter(|s| s.shader == shader).count();
    (on(near) == on(level)).then(|| level.iter().filter(|s| s.shader == shader).nth(on(&near[..n]))).flatten()
}

/// `shape` as `carwrite` takes it, and how many of its normals pointed into it and were turned. `tangents`: whether the
/// stock geometry has them in a stream of their own.
pub(crate) fn mesh(shape: &Geometry, tangents: bool) -> Result<(Mesh, usize)> {
    let set = |k: usize| if k == 0 { shape.uvs.as_ref() } else { shape.more_uvs.get(k - 1).and_then(Option::as_ref) };
    // the tangents follow this one, and a shape without it gets the first in its place
    let second = set(1).or(set(0)).filter(|_| tangents);
    let along = Geometry { uvs: second.or(set(0)).cloned(), more_uvs: Vec::new(), joints: Vec::new(), weights: Vec::new(), positions: shape.positions.clone(), normals: shape.normals.clone(), indices: shape.indices.clone(), shader: shape.shader };
    let (mut out, _, turned) = gta5prop::join(std::slice::from_ref(&along))?;
    for (i, v) in out.vertices.iter_mut().enumerate() {
        v.uv = [0, 1, 2, 3].map(|k| if k == 1 && tangents { second } else { set(k) }.map(|s| s[i].map(f64::from)));
    }
    ensure!(!out.triangles.is_empty(), "it has no triangle with an area");
    Ok((out, turned))
}

/// The model `data` with `shape` in the place of geometry `n` of the nearest level, and what to say about the lower ones.
/// The drawable at `drawable` has to be the root (0) or the one the root names.
pub(crate) fn put(data: &[u8], virt: usize, drawable: usize, n: usize, shape: &Geometry) -> Result<(Vec<u8>, Vec<String>)> {
    let (r, mut notes) = (R { d: data, virt }, Vec::new());
    let near = stock(&r, drawable, 0)?;
    let own = near.get(n).with_context(|| format!("the model has {} meshes, no mesh {n}", near.len()))?;
    let (whole, turned) = mesh(shape, own.tangents)?;
    if turned > 0 {
        notes.push(format!("{turned} normals pointed into the shape, so they were turned"));
    }
    let mut out = carwrite::write(data, virt, own.place, &whole, false)?;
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
        // no more triangles than the game draws there, and a shape that has fewer stays whole
        let full = if to.tangents == own.tangents { whole.clone() } else { mesh(shape, to.tangents)?.0 };
        let full = pedwrite::Mesh { bones: vec![vec![(0, 1.0)]; full.vertices.len()], shape: full };
        let less = thin::thin(&full, to.triangles, usize::MAX).shape;
        // each loose piece keeps a triangle
        if less.triangles.len() > to.triangles {
            notes.push(left(&format!("the shape has many loose pieces and doesn't get below {} triangles, and the game has {} there", less.triangles.len(), to.triangles)));
            continue;
        }
        match carwrite::write(&out, virt, to.place, &less, false) {
            Ok(b) => out = b,
            Err(e) => notes.push(left(&format!("{e:#}"))),
        }
    }
    Ok((out, notes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(shader: usize, geometry: usize) -> Stock {
        Stock { place: Place { level: 0, model: 0, geometry }, shader, triangles: 1, tangents: false }
    }

    /// The same material finds the counterpart, and several on one material only where both levels have as many.
    #[test]
    fn a_lower_level_is_matched_by_material() {
        let near = [at(3, 0), at(1, 1), at(3, 2)];
        let found = |level: &[Stock], n| stands_for(&near, n, level).map(|s| s.place.geometry);
        let same = [at(1, 0), at(3, 1), at(3, 2)];
        assert_eq!([0, 1, 2].map(|n| found(&same, n)), [Some(1), Some(0), Some(2)]);
        let fewer = [at(3, 0), at(1, 1)];
        assert_eq!([0, 1, 2].map(|n| found(&fewer, n)), [None, Some(1), None]);
        assert_eq!(found(&[at(7, 0)], 1), None);
    }

    /// Set 1 is what a geometry with a tangent stream has its tangents along; a shape without it gets the first there.
    #[test]
    fn the_second_set_is_the_first_where_the_shape_has_none() {
        let mut g = Geometry {
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            uvs: Some(vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]),
            more_uvs: Vec::new(),
            normals: vec![[0.0, 0.0, 1.0]; 3],
            indices: vec![0, 1, 2],
            shader: 0,
            joints: Vec::new(),
            weights: Vec::new(),
        };
        let uv = |g: &Geometry, tangents| mesh(g, tangents).unwrap().0.vertices[1].uv;
        assert_eq!(uv(&g, true), [Some([1.0, 0.0]), Some([1.0, 0.0]), None, None]);
        assert_eq!(uv(&g, false), [Some([1.0, 0.0]), None, None, None]);
        g.more_uvs = vec![Some(vec![[0.0, 0.0], [0.0, 2.0], [2.0, 0.0]])];
        assert_eq!(uv(&g, true), [Some([1.0, 0.0]), Some([0.0, 2.0]), None, None]);
        // and the tangents turn with it
        let along = |g: &Geometry, tangents| mesh(g, tangents).unwrap().0.vertices[0].tangent.map(|c| c.round());
        assert_eq!((along(&g, false)[..3].to_vec(), along(&g, true)[..3].to_vec()), (vec![1.0, 0.0, 0.0], vec![0.0, 1.0, 0.0]));
        g.indices = vec![0, 0, 1];
        assert!(mesh(&g, true).err().unwrap().to_string().contains("no triangle"));
    }
}
