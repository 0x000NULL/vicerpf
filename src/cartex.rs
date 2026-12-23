//! Gives chosen geometries of a car's model a textured shader of their own, in place: the file keeps its size and every
//! other geometry keeps its shader. The shader is `standard_vehicle`, copied from a stock car (docs/FORMAT.md, Models).

// `gta5 car` is what calls this, and it isn't here yet
#![cfg_attr(not(test), allow(dead_code))]

use crate::model::R;
use anyhow::{bail, ensure, Context, Result};
use std::collections::HashSet;
use vicerpf_core::hash::{joaat, name64};

/// joaat("standard_vehicle").
const STANDARD_VEHICLE: u32 = 0x412D_A645;
/// The bytes a shader record ends with, for a surface with holes (kind 3) and one without (kind 0). Byte 5 is the draw kind.
const HOLES: [u8; 12] = [0, 0, 0, 0, 0, 3, 0x50, 1, 8, 0xFF, 0, 0];
const SOLID: [u8; 12] = [0, 0, 0, 0, 0, 0, 0x50, 1, 1, 0xFF, 0, 0];
/// A flat normal map and a plain specular map of the game's, for a texture that comes without its own.
pub(crate) const FLAT_BUMP: Texture = Texture { hash: 0xAD54_F974_B44D_D962, joaat: 0x89AE_2DD8 };
pub(crate) const PLAIN_SPECULAR: Texture = Texture { hash: 0xC519_947B_DA59_7C29, joaat: 0xF160_81FC };
/// The most bytes of values a shader may have. Stock cars stay under it.
const MOST_VALUES: usize = 0x800;
/// How many geometries the search for other drawables may look at. 34 stock car files take 4 to 72.
const MOST_VISITS: usize = 1 << 16;

/// A texture as a model names it: the hash the texture stores are keyed by, and the joaat of the same name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Texture {
    pub(crate) hash: u64,
    pub(crate) joaat: u32,
}

impl Texture {
    pub(crate) fn named(name: &str) -> Texture {
        Texture { hash: name64(name), joaat: joaat(name) }
    }

    /// The one the name record at `n` names. [`Shader::objects`] checked that the record is in the file.
    fn read(r: &R, n: usize) -> Result<Texture> {
        Ok(Texture { hash: r.u64(n + 8)?, joaat: r.u32(n - 8)? })
    }

    fn write(self, d: &mut [u8], n: usize) {
        d[n + 8..n + 16].copy_from_slice(&self.hash.to_le_bytes());
        d[n - 8..n - 4].copy_from_slice(&self.joaat.to_le_bytes());
    }
}

/// A geometry of a drawable: the level of detail (0 to 3), the model in it, the geometry in that.
pub(crate) type Place = (usize, usize, usize);

/// A texture slot of a shader: the parameter's name hash and the texture.
#[derive(Debug, PartialEq)]
pub(crate) struct Slot {
    pub(crate) param: u32,
    pub(crate) texture: Texture,
    /// its name record
    at: usize,
}

impl Slot {
    /// Puts another texture in the slot, in the entry it was read from.
    pub(crate) fn set(&mut self, d: &mut [u8], texture: Texture) {
        texture.write(d, self.at);
        self.texture = texture;
    }
}

/// A shader record and what it points to.
struct Shader {
    at: usize,
    values: usize,
    textures: usize,
    table: usize,
    /// how many texture pointers, and how many entries the parameter table has with them
    count: usize,
    entries: usize,
}

impl Shader {
    /// The shader at `at`, or None for one without textures or in another shape.
    fn read(r: &R, at: usize) -> Option<Shader> {
        let (values, textures, table) = (r.v(at + 8)?, r.v(at + 0x10)?, r.v(at + 0x20)?);
        let head = r.d.get(table..table + 8)?;
        let s = Shader { at, values, textures, table, count: head[1] as usize, entries: head[4] as usize };
        let fits = at + 0x40 <= r.virt && textures + 8 * s.count <= r.virt && table + s.table_len() <= r.virt;
        // the texture pointers come right after the values in every stock car
        (fits && s.count <= s.entries && (8..=MOST_VALUES).contains(&textures.checked_sub(values)?)).then_some(s)
    }

    fn table_len(&self) -> usize {
        8 + 8 * self.entries
    }

    /// The bytes the values and the texture pointers take together.
    fn room(&self) -> usize {
        self.textures + 8 * self.count - self.values
    }

    /// Per texture entry, the parameter's name hash and its place among the texture pointers.
    fn params(&self, r: &R) -> Result<Vec<(u32, usize)>> {
        (0..self.count)
            .map(|k| {
                let e = self.table + 8 + 8 * k;
                let place = r.u32(e + 4)? as usize / 4;
                ensure!(place < self.count, "shader at 0x{:x}: a texture past its {} places", self.at, self.count);
                Ok((r.u32(e)?, place))
            })
            .collect()
    }

    /// Per place, the texture object and its name record. An empty place has none.
    fn objects(&self, r: &R) -> Result<Vec<Option<(usize, usize)>>> {
        (0..self.count)
            .map(|k| {
                let p = self.textures + 8 * k;
                if r.u64(p)? == 0 {
                    return Ok(None);
                }
                let o = r.v(p).with_context(|| format!("shader at 0x{:x}: a texture outside the file", self.at))?;
                let n = r.v(o + 0x30).filter(|n| *n >= 8 && n + 0x10 <= r.virt).with_context(|| format!("texture at 0x{o:x}: no name"))?;
                Ok(Some((o, n)))
            })
            .collect()
    }

    /// Everything the shader at `at` is made of, as (start, length), also when [`Shader::read`] can't read it. The values
    /// don't say how long they are. In a shader without parameters they count as 0x20 bytes (stock cars leave at least that
    /// much room), in another one that doesn't read as [`MOST_VALUES`], or up to the texture pointers when that is more.
    fn parts(r: &R, at: usize) -> Vec<(usize, usize)> {
        let mut out = vec![(at, 0x40)];
        let table = r.v(at + 0x20);
        let head = table.and_then(|t| r.d.get(t..t + 8)).map(|h| (h[1] as usize, h[4] as usize));
        if let (Some(t), Some((_, entries))) = (table, head) {
            out.push((t, 8 + 8 * entries));
        }
        if let Some(v) = r.v(at + 8) {
            let len = match (Shader::read(r, at), head) {
                (Some(s), _) => s.textures - s.values,
                (None, Some((0, 0))) => 0x20,
                _ => r.v(at + 0x10).map_or(0, |t| t.saturating_sub(v)).max(MOST_VALUES),
            };
            out.push((v, len));
        }
        if let (Some(t), Some((count, _))) = (r.v(at + 0x10), head) {
            out.push((t, 8 * count));
            for o in (0..count).filter_map(|k| r.v(t + 8 * k)) {
                out.push((o, 0x40));
                out.extend(r.v(o + 0x30).filter(|&n| n >= 8).map(|n| (n - 8, 0x18)));
            }
        }
        out
    }
}

/// Every pointer into the virtual block, as (what it points at, where it is), in order.
struct Pointers(Vec<(usize, usize)>);

impl Pointers {
    fn of(r: &R) -> Pointers {
        let mut p: Vec<_> = (0..r.virt.saturating_sub(7)).step_by(8).filter_map(|o| Some((r.v(o)?, o))).collect();
        p.sort_unstable();
        Pointers(p)
    }

    /// Whether nothing but the pointers at `from` points into the `len` bytes at `start`.
    fn only(&self, start: usize, len: usize, from: &[usize]) -> bool {
        let i = self.0.partition_point(|p| p.0 < start);
        self.0[i..].iter().take_while(|p| p.0 < start + len).all(|p| from.contains(&p.1))
    }
}

/// Whose parts of the file run into another part. Other things in the file, such as buffers, aren't looked at here: only
/// the pointers to them count, see [`Pointers::only`].
fn tangled(mut parts: Vec<(usize, usize, Owner)>) -> HashSet<Owner> {
    parts.retain(|p| p.1 > 0);
    parts.sort_unstable();
    let mut out = HashSet::new();
    let mut end = 0;
    for (i, &(start, len, owner)) in parts.iter().enumerate() {
        if start < end || parts.get(i + 1).is_some_and(|p| p.0 < start + len) {
            out.insert(owner);
        }
        end = end.max(start + len);
    }
    out
}

/// What a part of the file belongs to: a shader by its number, a model by where its record is, or the drawable.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Owner {
    Drawable,
    Model(usize),
    Shader(usize),
}

/// A model of a level: its record, where the pointer to it is, its list of shader numbers and how many geometries it has.
struct Model {
    at: usize,
    from: usize,
    list: Option<usize>,
    count: usize,
}

/// A level of detail: where its model list is, the pointers that names, and the models.
#[derive(Default)]
struct Level {
    at: usize,
    pointers: usize,
    models: Vec<Model>,
}

/// The drawable of a `.zdr` (at 0) or a `.zft`, and its shader group.
fn drawable(r: &R) -> Result<(usize, usize)> {
    let at = match r.v(0x50).and_then(|l| r.models(l)) {
        Some(_) => 0,
        None => r.v(0x18).context("the entry has no drawable")?,
    };
    ensure!(at + 0x90 <= r.virt, "drawable past the end");
    Ok((at, r.v(at + 0x10).context("the drawable has no shader group")?))
}

/// The shader records of the group at `sg`.
fn records(r: &R, sg: usize) -> Result<(usize, Vec<usize>)> {
    let (a, n) = (r.v(sg + 0x10).context("the shader group has no shaders")?, r.u16(sg + 0x18)? as usize);
    ensure!(n <= 1024, "a shader group of {n} shaders");
    Ok((a, (0..n).map(|i| r.v(a + 8 * i).with_context(|| format!("shader {i} is not in the file"))).collect::<Result<_>>()?))
}

/// The models of a drawable, per level of detail.
fn levels(r: &R, drawable: usize) -> Result<Vec<Level>> {
    (0..4)
        .map(|level| {
            let l = drawable + 0x50 + 8 * level;
            if r.u64(l)? == 0 {
                return Ok(Level::default());
            }
            let l = r.v(l).with_context(|| format!("level {level}: its models are not in the file"))?;
            let (a, n) = (r.v(l).with_context(|| format!("level {level}: no models"))?, r.u16(l + 8)? as usize);
            ensure!(n <= 64, "level {level}: {n} models");
            let models = (0..n)
                .map(|m| {
                    let from = a + 8 * m;
                    let at = r.v(from).with_context(|| format!("level {level}: model {m} is not in the file"))?;
                    let count = r.u16(at + 0x36)? as usize;
                    ensure!(count <= 1024, "level {level}, model {m}: {count} geometries");
                    Ok(Model { at, from, list: r.v(at + 0x20), count })
                })
                .collect::<Result<_>>()?;
            Ok(Level { at: l, pointers: a, models })
        })
        .collect()
}

/// The texture slots of every shader of a `.zdr` or `.zft` entry (virtual block `virt` bytes), with the shader's name
/// hash. [`Slot::set`] changes one. A slot that can't hold a texture is left out.
pub(crate) fn slots(d: &[u8], virt: usize) -> Result<Vec<(u32, Vec<Slot>)>> {
    ensure!(virt <= d.len(), "virtual block past the end");
    let r = R { d, virt };
    let (_, list) = records(&r, drawable(&r)?.1)?;
    list.into_iter()
        .map(|at| {
            let Some(s) = Shader::read(&r, at) else { return Ok((r.u32(at)?, Vec::new())) };
            let objects = s.objects(&r)?;
            let slots = s.params(&r)?.into_iter().filter_map(|(param, place)| Some((param, objects[place]?.1)));
            Ok((r.u32(at)?, slots.map(|(param, at)| Ok(Slot { param, texture: Texture::read(&r, at)?, at })).collect::<Result<_>>()?))
        })
        .collect()
}

/// A stock car's `standard_vehicle` shader, to write over another one.
pub(crate) struct Template {
    record: [u8; 0x40],
    table: Vec<u8>,
    values: Vec<u8>,
    /// per texture entry, the parameter's name hash and its place
    params: Vec<(u32, usize)>,
    /// per place, the texture, None for an empty place
    textures: Vec<Option<Texture>>,
}

impl Template {
    /// From the first `standard_vehicle` shader of an entry. A car's far file has none, and nor do a few `_hi`
    /// files: take it from another file then. `holes` is for a texture whose alpha cuts holes.
    pub(crate) fn of(d: &[u8], virt: usize, holes: bool) -> Result<Template> {
        ensure!(virt <= d.len(), "virtual block past the end");
        let r = R { d, virt };
        let (_, list) = records(&r, drawable(&r)?.1)?;
        let at = list.into_iter().find(|&s| r.u32(s).ok() == Some(STANDARD_VEHICLE)).context("no standard_vehicle shader in it")?;
        let s = Shader::read(&r, at).context("its standard_vehicle shader has another shape")?;
        let values = d[s.values..s.textures].to_vec();
        // the values start with a pointer to what follows it, and that is the only one
        ensure!(r.v(s.values) == Some(s.values + 8), "the shader's values do not start with their own pointer");
        ensure!((s.values + 8..s.textures).step_by(8).all(|o| r.v(o).is_none()), "the shader's values have a pointer in them");
        let mut record: [u8; 0x40] = d[at..at + 0x40].try_into()?;
        record[0x34..].copy_from_slice(if holes { &HOLES } else { &SOLID });
        let textures = s.objects(&r)?.into_iter().map(|o| o.map(|o| Texture::read(&r, o.1)).transpose()).collect::<Result<_>>()?;
        Ok(Template { record, table: d[s.table..s.table + s.table_len()].to_vec(), values, params: s.params(&r)?, textures })
    }

    /// The bytes the values and the texture pointers take together.
    fn room(&self) -> usize {
        self.values.len() + 8 * self.textures.len()
    }
}

/// Gives the geometries `at` a shader of their own, `template` with `textures` (by parameter's name hash) in it, and
/// returns its number. The other textures stay the template's, see [`FLAT_BUMP`] and [`PLAIN_SPECULAR`].
///
/// It is written over a shader no other geometry uses. A geometry in `free` doesn't count as a user: name there the ones
/// that draw nothing any more. Nothing is written when this fails.
pub(crate) fn give(d: &mut [u8], virt: usize, at: &[Place], free: &[Place], template: &Template, textures: &[(u32, Texture)]) -> Result<usize> {
    ensure!(virt <= d.len(), "virtual block past the end");
    let r = R { d, virt };
    let (dr, sg) = drawable(&r)?;
    let (array, shaders) = records(&r, sg)?;
    let levels = levels(&r, dr)?;
    let pointers = Pointers::of(&r);

    let mut names = template.textures.clone();
    for &(param, texture) in textures {
        let place = template.params.iter().find(|p| p.0 == param).with_context(|| format!("standard_vehicle has no texture {param:08X}"))?.1;
        ensure!(names[place].is_some(), "standard_vehicle leaves its texture {param:08X} empty");
        names[place] = Some(texture);
    }

    let mut parts = vec![(dr, 0x90, Owner::Drawable), (sg, 0x20, Owner::Drawable), (array, 8 * shaders.len(), Owner::Drawable)];
    for (i, l) in levels.iter().enumerate() {
        // a level can have a list with no models in it
        if r.u64(dr + 0x50 + 8 * i)? != 0 {
            parts.extend([(l.at, 0x10, Owner::Drawable), (l.pointers, 8 * l.models.len(), Owner::Drawable)]);
        }
    }
    for m in levels.iter().flat_map(|l| &l.models) {
        parts.extend([(m.at, 0x40, Owner::Model(m.at)), (m.list.unwrap_or(0), m.list.map_or(0, |_| 2 * m.count), Owner::Model(m.at))]);
    }
    for (i, &at) in shaders.iter().enumerate() {
        parts.extend(Shader::parts(&r, at).into_iter().map(|(o, len)| (o, len, Owner::Shader(i))));
    }
    let tangled = tangled(parts);
    ensure!(!tangled.contains(&Owner::Drawable), "something runs into the drawable");

    // where each geometry has its shader's number
    let number = |&(l, m, g): &Place| -> Result<usize> {
        let level = levels.get(l).with_context(|| format!("no geometry in level {l}"))?;
        let model = level.models.get(m).filter(|m| g < m.count).with_context(|| format!("no geometry {g} in model {m} of level {l}"))?;
        let list = model.list.filter(|l| l + 2 * model.count <= virt).with_context(|| format!("model {m} of level {l} has no shader numbers"))?;
        let alone = pointers.only(level.at, 0x10, &[dr + 0x50 + 8 * l])
            && pointers.only(level.pointers, 8 * level.models.len(), &[level.at])
            && pointers.only(model.at, 0x40, &[model.from])
            && pointers.only(list, 2 * model.count, &[model.at + 0x20]);
        ensure!(alone && !tangled.contains(&Owner::Model(model.at)), "model {m} of level {l} shares its shader numbers");
        Ok(list + 2 * g)
    };
    let numbers = at.iter().map(number).collect::<Result<Vec<_>>>()?;
    let first = r.u16(*numbers.first().context("no geometry to give a shader")?)? as usize;
    let mut own: HashSet<usize> = numbers.iter().copied().collect();
    for f in free {
        own.insert(number(f)?);
    }

    // the shaders the other geometries use, those of the drawables that share this group with them
    let mut used = HashSet::new();
    let mut count = |list: Option<usize>, geometries: usize| -> Result<()> {
        for g in 0..geometries {
            match list {
                Some(l) if own.contains(&(l + 2 * g)) => {}
                Some(l) => drop(used.insert(r.u16(l + 2 * g)? as usize)),
                None => drop(used.insert(0)),
            }
        }
        Ok(())
    };
    levels.iter().flat_map(|l| &l.models).try_for_each(|m| count(m.list, m.count))?;
    let mut left = MOST_VISITS;
    for o in (0..(virt + 1).saturating_sub(0x70)).step_by(16).filter(|&o| o != dr) {
        // A part of a fragment without a group uses the main drawable's. Without one there is no telling a drawable from
        // other data, so a list that doesn't read is only an error with the group.
        let named = r.v(o + 0x10) == Some(sg);
        if !named && r.u64(o + 0x10)? != 0 {
            continue;
        }
        for l in (0..4).map(|l| o + 0x50 + 8 * l) {
            let models = r.v(l).and_then(|l| r.models_within(l, &mut left));
            ensure!(left > 0, "too many drawables to look through");
            ensure!(models.is_some() || !named || r.u64(l)? == 0, "the drawable at 0x{o:x} has these shaders too, and its models don't read");
            for m in models.unwrap_or_default() {
                count(r.v(m + 0x20), r.u16(m + 0x36)? as usize)?;
            }
        }
    }

    ensure!(pointers.only(array, 8 * shaders.len(), &[sg + 0x10]), "two shader groups share their shaders");
    let need = names.iter().flatten().count();
    // the texture objects and name records of a shader the new one fits over, when nothing else uses any of it
    let fits = |i: usize| -> Option<(Shader, Vec<(usize, usize)>)> {
        let s = Shader::read(&r, shaders[i])?;
        let places = s.objects(&r).ok()?;
        let alone = !tangled.contains(&Owner::Shader(i))
            && r.u32(s.at + 4).ok()?.to_le_bytes() == template.record[4..8]
            && pointers.only(s.at, 0x40, &[array + 8 * i])
            && pointers.only(s.values, s.room(), &[s.at + 8, s.at + 0x10, s.values])
            && pointers.only(s.table, s.table_len(), &[s.at + 0x20])
            && places.iter().enumerate().all(|(k, o)| o.map_or(true, |(o, n)| pointers.only(o, 0x40, &[s.textures + 8 * k]) && pointers.only(n - 8, 0x18, &[o + 0x30])));
        let objects: Vec<_> = places.into_iter().flatten().collect();
        (alone && objects.len() >= need && s.room() >= template.room() && s.table_len() >= template.table.len()).then_some((s, objects))
    };
    let unused = (0..shaders.len()).filter(|i| !used.contains(i));
    // the geometry's own shader when it can be, else the smallest
    let Some((i, (s, objects))) = unused.filter_map(|i| Some((i, fits(i)?))).min_by_key(|(i, (s, _))| (*i != first, s.room(), *i)) else {
        bail!("no shader to write over: something else uses every one that is large enough");
    };

    let pointer = |o: usize| (0x5000_0000 + o as u64).to_le_bytes();
    let mut masks = Vec::new();
    for l in at.iter().map(|p| p.0) {
        // the level names the draw kinds its shaders have
        let o = dr + 0x80 + 4 * l;
        masks.push((o, r.u16(o)? | 1 << template.record[0x39]));
    }
    let mut put = |o: usize, b: &[u8]| d[o..o + b.len()].copy_from_slice(b);
    put(s.at, &template.record);
    for (o, to) in [(8, s.values), (0x10, s.values + template.values.len()), (0x20, s.table)] {
        put(s.at + o, &pointer(to));
    }
    put(s.table, &vec![0; s.table_len()]);
    put(s.table, &template.table);
    // the old texture pointers go too, so nothing points at an object twice
    put(s.values, &vec![0; s.room()]);
    put(s.values, &template.values);
    put(s.values, &pointer(s.values + 8));
    let mut objects = objects.into_iter();
    for (k, name) in names.iter().enumerate() {
        if let (Some(name), Some((o, n))) = (name, name.and_then(|_| objects.next())) {
            put(s.values + template.values.len() + 8 * k, &pointer(o));
            put(n + 8, &name.hash.to_le_bytes());
            put(n - 8, &name.joaat.to_le_bytes());
        }
    }
    for o in numbers {
        put(o, &(i as u16).to_le_bytes());
    }
    for (o, mask) in masks {
        put(o, &mask.to_le_bytes());
    }
    Ok(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFFUSE: u32 = 0xC8E8_C282;
    const LAYERED: u32 = 0x4AA3_8282;
    const VIRT: usize = 0x3000;

    fn put(d: &mut [u8], o: usize, b: &[u8]) {
        d[o..o + b.len()].copy_from_slice(b);
    }
    fn point(d: &mut [u8], o: usize, to: usize) {
        put(d, o, &(0x5000_0000 + to as u64).to_le_bytes());
    }

    fn texture(hash: u64) -> Texture {
        Texture { hash, joaat: !hash as u32 }
    }

    /// A shader at `at`: `values` bytes of values, `textures` pointers of which the second is empty, `entries` entries.
    /// Texture k is `texture(hash + k)`.
    fn shader(d: &mut [u8], at: usize, key: u32, values: usize, textures: usize, entries: usize, hash: u64) {
        let (v, t) = (at + 0x40, at + 0x40 + values);
        let table = t + 8 * textures;
        let objects = table + 8 + 8 * entries;
        put(d, at, &key.to_le_bytes());
        put(d, at + 4, b"atem");
        point(d, at + 8, v);
        point(d, at + 0x10, t);
        point(d, at + 0x20, table);
        put(d, at + 0x34, &SOLID);
        point(d, v, v + 8);
        d[v + 8..t].fill(key as u8);
        put(d, table, &[1, textures as u8, 0, 0, entries as u8, 0, 0, 8]);
        for k in 0..entries {
            let name = if k == 0 { DIFFUSE } else { k as u32 };
            put(d, table + 8 + 8 * k, &name.to_le_bytes());
            put(d, table + 12 + 8 * k, &(4 * k as u32).to_le_bytes());
        }
        for k in (0..textures).filter(|&k| k != 1) {
            let o = objects + 0x60 * k;
            point(d, t + 8 * k, o);
            point(d, o + 0x30, o + 0x50);
            texture(hash + k as u64).write(d, o + 0x50);
        }
    }

    /// A `.zdr` whose one level has two models, of three geometries and one, with the shader numbers `numbers`. The shaders:
    /// 0 and 1 layered, 2 `standard_vehicle`, 3 too small.
    fn file(numbers: [u16; 4]) -> Vec<u8> {
        let mut d = vec![0u8; VIRT + 0x100];
        point(&mut d, 0x10, 0x100);
        point(&mut d, 0x50, 0x140);
        put(&mut d, 0x80, &0xFF01u16.to_le_bytes());
        point(&mut d, 0x110, 0x120);
        d[0x118] = 4;
        for (i, at) in [0x800, 0x1000, 0x1800, 0x2000].into_iter().enumerate() {
            point(&mut d, 0x120 + 8 * i, at);
        }
        shader(&mut d, 0x800, LAYERED, 0x60, 6, 12, 0x100);
        shader(&mut d, 0x1000, LAYERED, 0x60, 6, 12, 0x200);
        shader(&mut d, 0x1800, STANDARD_VEHICLE, 0x40, 4, 9, 0x300);
        shader(&mut d, 0x2000, 7, 0x18, 3, 3, 0x400);
        // the model list, two models, their geometries and shader numbers
        point(&mut d, 0x140, 0x150);
        d[0x148] = 2;
        for (m, (at, geometries, list, n)) in [(0x180, 0x200, 0x240, 3), (0x1C0, 0x220, 0x250, 1)].into_iter().enumerate() {
            point(&mut d, 0x150 + 8 * m, at);
            point(&mut d, at + 8, geometries);
            point(&mut d, at + 0x20, list);
            d[at + 0x36] = n as u8;
            for g in 0..n {
                let o = 0x300 + 0x60 * (3 * m + g);
                point(&mut d, geometries + 8 * g, o);
                put(&mut d, list + 2 * g, &numbers[3 * m + g].to_le_bytes());
                point(&mut d, o + 8, 0x600);
                point(&mut d, o + 0x40, 0x660);
            }
        }
        // what makes a geometry one: a vertex buffer with data and a layout, and meshlets
        put(&mut d, 0x618, &0x6000_0000u64.to_le_bytes());
        point(&mut d, 0x640, 0x700);
        point(&mut d, 0x660, 0x680);
        put(&mut d, 0x698, &0x6000_0010u64.to_le_bytes());
        d
    }

    fn numbers(d: &[u8]) -> [u16; 4] {
        [0x240, 0x242, 0x244, 0x250].map(|o| u16::from_le_bytes([d[o], d[o + 1]]))
    }

    /// The first geometry gets a `standard_vehicle` of its own over the shader it had. The rest of the file stays.
    #[test]
    fn a_geometry_gets_a_shader_of_its_own() {
        let was = file([0, 1, 2, 1]);
        let mut d = was.clone();
        let template = Template::of(&d, VIRT, true).unwrap();
        assert_eq!(give(&mut d, VIRT, &[(0, 0, 0)], &[], &template, &[(DIFFUSE, Texture::named("My_Sign")), (3, FLAT_BUMP)]).unwrap(), 0);
        assert_eq!(numbers(&d), [0, 1, 2, 1]);
        let s = slots(&d, VIRT).unwrap();
        assert_eq!(s[0].0, STANDARD_VEHICLE);
        let mine = Texture { hash: name64("my_sign"), joaat: joaat("my_sign") };
        assert_eq!(s[0].1.iter().map(|s| (s.param, s.texture)).collect::<Vec<_>>(), [(DIFFUSE, mine), (2, texture(0x302)), (3, FLAT_BUMP)]);
        assert_eq!(s[1..], slots(&was, VIRT).unwrap()[1..]);
        // the record is the template's with its own pointers, the values point at themselves, the holes are drawn
        assert_eq!(d[0x834..0x840], HOLES);
        let r = R { d: &d, virt: VIRT };
        assert_eq!([r.v(0x808), r.v(0x810), r.v(0x820), r.v(0x840)], [Some(0x840), Some(0x880), Some(0x8D0), Some(0x848)]);
        assert_eq!(d[0x848..0x880], was[0x1848..0x1880]);
        assert_eq!(d[0x8D0..0x8D0 + 80], was[0x1880 + 32..0x1880 + 32 + 80]);
        assert_eq!(d[0x80..0x82], 0xFF09u16.to_le_bytes());
        // nothing outside the shader and the draw kinds changed
        assert!((0..d.len()).all(|o| d[o] == was[o] || (0x800..0x1000).contains(&o) || o == 0x80));
        // the one it made can be given again, and it can be the template
        let again = Template::of(&d, VIRT, false).unwrap();
        assert_eq!(give(&mut d, VIRT, &[(0, 0, 0)], &[], &again, &[]).unwrap(), 0);
        let mut s = slots(&d, VIRT).unwrap();
        assert_eq!(s[0].1[0].texture, mine);
        assert_eq!(d[0x834..0x840], SOLID);
        // a slot takes another texture
        s[1].1[0].set(&mut d, PLAIN_SPECULAR);
        assert_eq!(slots(&d, VIRT).unwrap(), s);
        assert_eq!(s[1].1[0].texture, PLAIN_SPECULAR);
    }

    /// A shader another geometry uses is left alone: one that nothing uses is taken, or one only free geometries use.
    #[test]
    fn a_shared_shader_is_left_alone() {
        let mut d = file([1, 1, 2, 1]);
        let template = Template::of(&d, VIRT, false).unwrap();
        let was = slots(&d, VIRT).unwrap();
        assert_eq!(give(&mut d, VIRT, &[(0, 0, 1), (0, 1, 0)], &[], &template, &[(DIFFUSE, texture(5)), (3, PLAIN_SPECULAR)]).unwrap(), 0);
        assert_eq!(numbers(&d), [1, 0, 2, 0]);
        assert_eq!(slots(&d, VIRT).unwrap()[1..], was[1..]);

        let mut d = file([0, 1, 2, 1]);
        let before = d.clone();
        let e = give(&mut d, VIRT, &[(0, 1, 0)], &[], &template, &[]).unwrap_err().to_string();
        assert!(e.starts_with("no shader to write over"), "{e}");
        assert_eq!(d, before);
        // shader 2 is the smallest, but 1 is the geometry's own
        assert_eq!(give(&mut d.clone(), VIRT, &[(0, 1, 0)], &[(0, 0, 1), (0, 0, 2)], &template, &[]).unwrap(), 1);
        assert_eq!(give(&mut d, VIRT, &[(0, 1, 0)], &[(0, 0, 0), (0, 0, 2)], &template, &[]).unwrap(), 2);
        assert_eq!(numbers(&d), [0, 1, 2, 2]);
    }

    /// A geometry of another level is found there, and that level gets the draw kind.
    #[test]
    fn a_far_level_gets_its_own() {
        let mut d = file([0, 0, 2, 1]);
        // the second model moves to level 1
        d[0x148] = 1;
        point(&mut d, 0x58, 0x2A00);
        point(&mut d, 0x2A00, 0x158);
        d[0x2A08] = 1;
        put(&mut d, 0x84, &0xFF01u16.to_le_bytes());
        let template = Template::of(&d, VIRT, true).unwrap();
        assert!(give(&mut d, VIRT, &[(0, 1, 0)], &[], &template, &[]).is_err());
        assert_eq!(give(&mut d, VIRT, &[(1, 0, 0)], &[], &template, &[]).unwrap(), 1);
        assert_eq!((numbers(&d), &d[0x80..0x86]), ([0, 0, 2, 1], &[1, 0xFF, 0, 0, 9, 0xFF][..]));
    }

    /// A shader with too few values, entries or textures is not written over, and one with just enough is.
    #[test]
    fn a_small_shader_is_not_enough() {
        for (values, textures, entries, enough) in [(0x40, 4, 9, true), (0x38, 4, 9, false), (0x48, 4, 8, false), (0x60, 3, 9, false)] {
            let mut d = file([3, 1, 2, 1]);
            // shader 0 is too small in every way, 3 is the one to look at
            put(&mut d, 0x2000, &[0; 0x800]);
            put(&mut d, 0x800, &[0; 0x800]);
            shader(&mut d, 0x800, 7, 0x18, 3, 3, 0x100);
            shader(&mut d, 0x2000, LAYERED, values, textures, entries, 0x400);
            let template = Template::of(&d, VIRT, false).unwrap();
            assert_eq!(give(&mut d, VIRT, &[(0, 0, 0)], &[], &template, &[]).ok(), enough.then_some(3), "{values:x} {textures} {entries}");
        }
    }

    /// A second drawable with the group, or with none, uses the shaders its models name.
    #[test]
    fn a_fragments_parts_count_as_users() {
        // the second place is the last one a drawable fits in
        for (at, group) in [(0x2A00, Some(0x100)), (0x2A00, None), (VIRT - 0x70, Some(0x100)), (VIRT - 0x70, None)] {
            let mut d = file([0, 1, 2, 1]);
            // it has the second model alone, with its own numbers
            let (model, list) = (0x2C00, 0x2C80);
            let copy = d[0x1C0..0x200].to_vec();
            put(&mut d, model, &copy);
            point(&mut d, model + 0x20, list);
            put(&mut d, list, &0u16.to_le_bytes());
            if let Some(g) = group {
                point(&mut d, at + 0x10, g);
            }
            point(&mut d, at + 0x50, 0x2B00);
            point(&mut d, 0x2B00, 0x2B10);
            d[0x2B08] = 1;
            point(&mut d, 0x2B10, model);
            let template = Template::of(&d, VIRT, false).unwrap();
            let e = give(&mut d, VIRT, &[(0, 0, 0)], &[], &template, &[]).unwrap_err().to_string();
            assert!(e.starts_with("no shader to write over"), "0x{at:x} {group:x?}: {e}");
        }
    }

    /// A second drawable that names the group and whose models don't all read is an error: it may use any shader.
    #[test]
    fn a_drawable_that_does_not_read_is_refused() {
        let mut d = file([0, 1, 2, 1]);
        let template = Template::of(&d, VIRT, false).unwrap();
        // its first model is a good one, its second has no geometries
        d.copy_within(0x1C0..0x200, 0x2C00);
        point(&mut d, 0x2A50, 0x2B00);
        point(&mut d, 0x2B00, 0x2B10);
        d[0x2B08] = 2;
        point(&mut d, 0x2B10, 0x2C00);
        point(&mut d, 0x2B18, 0x2D00);
        // with another group it is no matter of ours
        point(&mut d, 0x2A10, 0x2E00);
        assert_eq!(give(&mut d.clone(), VIRT, &[(0, 0, 0)], &[], &template, &[]).unwrap(), 0);
        point(&mut d, 0x2A10, 0x100);
        let e = give(&mut d, VIRT, &[(0, 0, 0)], &[], &template, &[]).unwrap_err().to_string();
        assert!(e.contains("0x2a00 has these shaders too"), "{e}");
    }

    /// A file made to keep the search busy is an error soon.
    #[test]
    fn the_search_for_drawables_ends() {
        let mut d = file([0, 1, 2, 1]);
        let template = Template::of(&d, VIRT, false).unwrap();
        // a list of 64 times one model, which has 64 times one geometry, that every place from 0x2E80 on names twice
        point(&mut d, 0x2A00, 0x2A10);
        d[0x2A08] = 64;
        point(&mut d, 0x2C48, 0x2C80);
        d[0x2C76] = 64;
        for i in 0..64 {
            point(&mut d, 0x2A10 + 8 * i, 0x2C40);
            point(&mut d, 0x2C80 + 8 * i, 0x300);
        }
        for o in (0x2E88..VIRT).step_by(16) {
            point(&mut d, o, 0x2A00);
        }
        let e = give(&mut d, VIRT, &[(0, 0, 0)], &[], &template, &[]).unwrap_err().to_string();
        assert!(e.starts_with("too many drawables"), "{e}");
    }

    /// Parts that overlap, hold another or are the same are found on both sides. Parts that only touch are fine.
    #[test]
    fn parts_that_run_into_each_other() {
        let run = |parts: &[(usize, usize)]| {
            let found = tangled(parts.iter().enumerate().map(|(i, p)| (p.0, p.1, Owner::Shader(i))).collect());
            (0..parts.len()).filter(|&i| found.contains(&Owner::Shader(i))).collect::<Vec<_>>()
        };
        assert!(run(&[(0, 8), (8, 8), (16, 0), (16, 8)]).is_empty());
        assert_eq!(run(&[(0, 8), (7, 8), (15, 8)]), [0, 1]);
        assert_eq!(run(&[(0, 8), (8, 8), (8, 8)]), [1, 2]);
        assert_eq!(run(&[(0, 64), (8, 8), (32, 8), (64, 8)]), [0, 1, 2]);
    }

    /// Whatever something else points at is not written over, and wrong places and textures are errors.
    #[test]
    fn what_is_shared_or_wrong_is_refused() {
        let good = file([0, 1, 2, 1]);
        let template = Template::of(&good, VIRT, false).unwrap();
        let run = |d: &[u8], at: &[Place], textures: &[(u32, Texture)]| {
            let mut out = d.to_vec();
            let r = give(&mut out, VIRT, at, &[], &template, textures).map_err(|e| e.to_string());
            assert!(r.is_ok() || out == d, "a refused file changed");
            r
        };
        assert_eq!(run(&good, &[(0, 0, 0)], &[]), Ok(0));
        // the record, the values, the pointers, the table, an object, a name record
        let table = 0x8A0 + 0x30;
        for to in [0x800, 0x850, 0x8A8, table + 8, table + 8 + 96, table + 8 + 96 + 0x48, table + 8 + 96 + 0x50] {
            let mut d = good.clone();
            point(&mut d, 0x2F00, to);
            assert!(run(&d, &[(0, 0, 0)], &[]).unwrap_err().starts_with("no shader"), "0x{to:x}");
        }
        // the shader numbers, the model
        for to in [0x240, 0x180] {
            let mut d = good.clone();
            point(&mut d, 0x2F00, to);
            assert!(run(&d, &[(0, 0, 0)], &[]).unwrap_err().contains("shares its shader numbers"), "0x{to:x}");
        }
        // the model list of level 0 and its pointers, from another drawable or anywhere else
        for (o, to) in [(0x2A50, 0x140), (0x2F00, 0x140), (0x2F00, 0x150)] {
            let mut d = good.clone();
            point(&mut d, 0x2A10, 0x100);
            point(&mut d, o, to);
            assert!(run(&d, &[(0, 0, 0)], &[]).unwrap_err().contains("shares its shader numbers"), "0x{o:x} 0x{to:x}");
        }
        // shader 3's table runs into the first model, its shader numbers, the drawable, the moved model list, its pointers
        for (table, e) in [(0x168, "shares its shader"), (0x228, "shares its shader"), (0x88, "into the drawable"), (0x2BF8, "into the drawable"), (0x2C28, "into the drawable")] {
            let mut d = good.clone();
            d.copy_within(0x140..0x150, 0x2C10);
            d.copy_within(0x150..0x160, 0x2C40);
            d[0x140..0x160].fill(0);
            point(&mut d, 0x50, 0x2C10);
            point(&mut d, 0x2C10, 0x2C40);
            assert_eq!(run(&d, &[(0, 0, 0)], &[]), Ok(0));
            point(&mut d, 0x2020, table);
            put(&mut d, table, &[1, 3, 0, 0, 3, 0, 0, 8]);
            assert!(run(&d, &[(0, 0, 0)], &[]).unwrap_err().contains(e), "0x{table:x}");
        }
        // shader 1 has no texture pointers, so it doesn't read, and its values or its table run into shader 0's record
        for o in [0x1008, 0x1020] {
            let mut d = good.clone();
            put(&mut d, 0x1010, &[0; 8]);
            assert_eq!(run(&d, &[(0, 0, 0)], &[]), Ok(0));
            put(&mut d, 0x7F0, &[1, 6, 0, 0, 12, 0, 0, 8]);
            point(&mut d, o, 0x7F0);
            assert!(run(&d, &[(0, 0, 0)], &[]).unwrap_err().starts_with("no shader"), "0x{o:x}");
        }
        // shader 1's first texture object, that one's name record and, without parameters, the values: they may end where
        // shader 0's record starts, but not in it
        for (o, touches, into) in [(0x10A0, 0x7C0, 0x7C8), (0x1168, 0x7F0, 0x7F8), (0x1008, 0x7E0, 0x7E8)] {
            let mut d = good.clone();
            if o == 0x1008 {
                put(&mut d, 0x1010, &[0; 8]);
                put(&mut d, 0x10D0, &[1, 0, 0, 0, 0, 0, 0, 8]);
            }
            point(&mut d, o, touches);
            assert_eq!(run(&d, &[(0, 0, 0)], &[]), Ok(0), "0x{o:x}");
            point(&mut d, o, into);
            assert!(run(&d, &[(0, 0, 0)], &[]).unwrap_err().starts_with("no shader"), "0x{o:x}");
        }
        // values longer than a shader may have, up to the texture pointers, with shader 0 in them
        let mut d = good.clone();
        put(&mut d, 0x800, &[0; 0x800]);
        shader(&mut d, 0x2A00, LAYERED, 0x60, 6, 12, 0x100);
        point(&mut d, 0x120, 0x2A00);
        assert_eq!(run(&d, &[(0, 0, 0)], &[]), Ok(0));
        point(&mut d, 0x1008, 0x2100);
        point(&mut d, 0x1010, 0x2F00);
        assert!(run(&d, &[(0, 0, 0)], &[]).unwrap_err().starts_with("no shader"));
        // the list of a level without models, with its count in shader 0's record
        let mut d = good.clone();
        put(&mut d, 0x800, &0x4AA3_0000u32.to_le_bytes());
        assert_eq!(run(&d, &[(0, 0, 0)], &[]), Ok(0));
        point(&mut d, 0x58, 0x7F8);
        point(&mut d, 0x7F8, 0x2F00);
        assert!(run(&d, &[(0, 0, 0)], &[]).unwrap_err().contains("into the drawable"));
        // a name record so near the start that its joaat would be outside the file
        for to in [0, 4] {
            let mut d = good.clone();
            point(&mut d, 0x938 + 0x30, to);
            assert!(run(&d, &[(0, 0, 0)], &[]).unwrap_err().starts_with("no shader"), "{to}");
            assert!(slots(&d, VIRT).unwrap_err().to_string().contains("no name"), "{to}");
        }
        // shader 1's texture pointers run on into shader 0's record, without a pointer into it
        let mut d = good.clone();
        point(&mut d, 0x1008, 0x7F0);
        point(&mut d, 0x1010, 0x7F8);
        assert!(run(&d, &[(0, 0, 0)], &[]).unwrap_err().starts_with("no shader"));
        assert!(run(&good, &[(0, 1, 1)], &[]).unwrap_err().starts_with("no geometry 1"));
        assert!(run(&good, &[(4, 0, 0)], &[]).unwrap_err().starts_with("no geometry"));
        assert!(run(&good, &[], &[]).is_err());
        assert!(run(&good, &[(0, 0, 0)], &[(0x99, texture(1))]).unwrap_err().contains("no texture 00000099"));
        assert!(run(&good, &[(0, 0, 0)], &[(1, texture(1))]).unwrap_err().contains("empty"));
    }

    /// A cut or broken file is an error or a no, never a panic.
    #[test]
    fn a_broken_file_does_not_panic() {
        let good = file([0, 1, 2, 1]);
        let template = Template::of(&good, VIRT, true).unwrap();
        let all = |d: &mut Vec<u8>, virt: usize| {
            let _ = (slots(d, virt), Template::of(d, virt, false));
            let was = d.clone();
            let done = give(d, virt, &[(0, 0, 0)], &[(0, 0, 1)], &template, &[(DIFFUSE, texture(1))]);
            assert!(done.is_ok() || *d == was, "a refused file changed");
        };
        for virt in (0..VIRT).step_by(0x38) {
            all(&mut good[..virt].to_vec(), virt);
        }
        for o in (0..0x2400).step_by(2) {
            for v in [0xFFFFu16, 0x7F] {
                let mut d = good.clone();
                put(&mut d, o, &v.to_le_bytes());
                all(&mut d, VIRT);
            }
        }
    }
}
