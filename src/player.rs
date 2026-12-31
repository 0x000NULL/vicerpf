//! The window's player for animation clips: a ped dressed with the parts the game's own list gives it, for a clip (`.zcd`) or a
//! cutscene's animations (`.zad`) to move, or its skeleton alone, as sticks. The page (gui.html) gets both in one glTF binary.

use crate::clip;
use crate::model::{self, Bone, Drawable, Geometry};
use crate::psin::Dict;
use crate::{catalog, convert, Ctx};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use vicerpf_core::hash::{joaat, name64};
use vicerpf_core::rpf::Archive;

/// The most values a clip may hold to be played in the window: 128 MiB of them. `convert --clip` takes longer ones.
pub const MOST: usize = 1 << 25;

/// The peds that people's animations are shown on: what the window calls each, and its kit. Both are passers-by of the game.
pub const PEDS: [(&str, &str); 2] = [("woman", "a_f_x_aa_genpoppoorrural_mixed_mixed_low_02"), ("man", "a_m_x_aa_activewear_casual_mixed_mid_00")];

/// The people the animations of 1.0.2.1 are for, by the names those give them (`rig`): the fragment that is their skeleton, and which
/// of `PEDS` they are shown on. A child's movement would bend a grown one, so it comes on the child's skeleton.
const PEOPLE: [(&str, &str, &str); 7] = [
    ("biped", "ambient_malebody", "man"),
    ("female", "ambient_femalebody", "woman"),
    ("male_bb", "ambient_malebb", "man"),
    ("female_bb", "ambient_femalebb", "woman"),
    ("player", "ambient_malebody", "man"),
    ("kid", "ambient_kidbody", "skeleton"),
    ("infant", "ambient_infantbody", "skeleton"),
];

/// The skeleton of who the animations call `rig`, from the game's `archives`: the fragment of that name in metaped_fragments.rpf, or a
/// person's (`PEOPLE`). None when there is none.
pub fn skeleton(ctx: &Ctx, archives: &[Archive], rig: &str) -> Result<Option<Vec<Bone>>> {
    let a = archives.iter().find(|a| a.label.ends_with("/metaped_fragments.rpf")).context("the game folder has no metaped_fragments.rpf (in packs.rpf), which has the skeletons")?;
    let (name, ft) = (name64(PEOPLE.iter().find(|p| p.0 == rig).map_or(rig, |p| p.1)), ctx.exe.platform.ext("ft"));
    let Some(e) = a.entries.iter().find(|e| e.name == name && ctx.name(e).ends_with(&ft)) else { return Ok(None) };
    let of = model::drawables(&a.read(&ctx.exe, e)?, e.virt as usize)?;
    Ok(of.into_iter().map(|d| d.bones).find(|b| b.iter().any(|b| b.parent.is_some())))
}

/// What a person's part of the category `kind` (`catalog::Outfit::kinds`) is, when it is not their body: the page can leave each out.
fn part(kind: u32) -> Option<&'static str> {
    const BODY: [&str; 8] = ["heads", "eyes", "eyecaps", "teeth", "bodyuppers", "bodylowers", "fingernails", "toenails"];
    // what is worn on the head, the face, the neck and the hands, on the skin and not on the clothes
    const WORN: [&str; 16] = [
        "hats", "helmets", "bandanas", "headphones", "shades", "specs", "goggles", "masks", "wraps", "piercings", "teethaccs", "necklaces", "rings", "bracelets",
        "braceletleft", "watches",
    ];
    let is = |names: &[&str]| names.iter().any(|n| joaat(n) == kind);
    if is(&BODY) {
        None
    } else if is(&["hair"]) {
        Some("hair")
    } else if is(&["beard", "brows", "lashes", "bodyhair", "leghair", "armpithair"]) {
        Some("body hair")
    } else if is(&WORN) {
        Some("accessories")
    } else {
        Some("clothes")
    }
}

/// The person `glb` with what each mesh is in its `extras`, by its name in `of`: its `part`, but for those of the body, and `bare` when it
/// is under the clothes. A primitive of the skin, or of the hair on it, has in `limbs` how many of its indices are the arms and the legs.
/// One whose picture's alpha is no hole, such as an eye's, is `solid`.
fn labelled(glb: &[u8], of: &[convert::Part], kinds: &HashMap<u64, u32>) -> Result<Vec<u8>> {
    let (mut j, bin) = clip::split_glb(glb)?;
    for m in j["meshes"].as_array_mut().into_iter().flatten() {
        let name = m["name"].as_str().unwrap_or_default();
        let name = name.strip_suffix("_skinned").unwrap_or(name);
        let Some(o) = of.iter().find(|o| o.name == name) else { continue };
        if let Some(p) = kinds.get(&o.model).and_then(|&k| part(k)) {
            m["extras"]["part"] = p.into();
        }
        if o.bare {
            m["extras"]["bare"] = true.into();
            continue;
        }
        for p in m["primitives"].as_array_mut().into_iter().flatten() {
            let geometry = p["extras"]["vicerpf"]["geometry"].as_u64().unwrap_or(0) as usize;
            if let Some(&n) = o.limbs.get(geometry) {
                p["extras"]["limbs"] = n.into();
            }
            if o.solid.get(geometry) == Some(&true) {
                p["extras"]["solid"] = true.into();
            }
        }
    }
    clip::whole_glb(j, bin)
}

/// The person `glb` without what is under the clothes, for a file to edit: that comes last in it (`convert::joined`).
pub fn dressed(glb: &[u8]) -> Result<Vec<u8>> {
    let (mut j, mut bin) = clip::split_glb(glb)?;
    let list = |j: &Value, of: &str| j[of].as_array().cloned().unwrap_or_default();
    // one past the last that `refs` name
    let past = |refs: Vec<&Value>| refs.into_iter().filter_map(Value::as_u64).max().map_or(0, |i| i as usize + 1);
    let mut meshes = list(&j, "meshes");
    let Some(first) = meshes.iter().position(|m| m["extras"]["bare"] == true) else { return Ok(glb.to_vec()) };
    meshes.truncate(first);
    let mut nodes = list(&j, "nodes");
    nodes.truncate(nodes.iter().position(|n| n["mesh"] == first).context("a mesh on no node")?);
    let scene: Vec<Value> = list(&j["scenes"][0], "nodes").into_iter().filter(|n| n.as_u64().is_some_and(|n| (n as usize) < nodes.len())).collect();
    let prims: Vec<&Value> = meshes.iter().filter_map(|m| m["primitives"].as_array()).flatten().collect();
    let (skins, [mut materials, mut textures, mut images, mut accessors, mut views]) = (list(&j, "skins"), ["materials", "textures", "images", "accessors", "bufferViews"].map(|n| list(&j, n)));
    materials.truncate(past(prims.iter().map(|p| &p["material"]).collect()));
    textures.truncate(past(materials.iter().flat_map(|m| [&m["pbrMetallicRoughness"]["baseColorTexture"]["index"], &m["normalTexture"]["index"]]).collect()));
    images.truncate(past(textures.iter().map(|t| &t["source"]).collect()));
    let attributes = prims.iter().filter_map(|p| p["attributes"].as_object()).flat_map(|a| a.values());
    accessors.truncate(past(attributes.chain(prims.iter().map(|p| &p["indices"])).chain(skins.iter().map(|s| &s["inverseBindMatrices"])).collect()));
    views.truncate(past(accessors.iter().chain(&images).map(|a| &a["bufferView"]).collect()));
    bin.truncate(views.iter().map(|v| (v["byteOffset"].as_u64().unwrap_or(0) + v["byteLength"].as_u64().unwrap_or(0)) as usize).max().unwrap_or(0));
    j["scenes"][0]["nodes"] = scene.into();
    for (name, l) in [("meshes", meshes), ("nodes", nodes), ("materials", materials), ("textures", textures), ("images", images), ("accessors", accessors), ("bufferViews", views)] {
        // glTF allows no empty list
        if l.is_empty() {
            j.as_object_mut().context("no object")?.remove(name);
        } else {
            j[name] = l.into();
        }
    }
    clip::whole_glb(j, bin)
}

/// The ped `kit` in the clothes, or the fur, that its kit gives it, on its skeleton, as glTF binary, from the game folder `game`.
pub fn ped(ctx: &Ctx, game: &Path, kit: &str, dict: &Dict) -> Result<Vec<u8>> {
    let (key, none) = (name64(kit), || format!("the game has no model of {kit}"));
    let outfit = catalog::ped_drawables(ctx, game, key).with_context(none)?;
    let skeleton = catalog::ped_skeleton(ctx, game, key).with_context(none)?;
    let (base, _) = ctx.open(outfit.parts[0].rsplit_once('/').context("a part in no archive")?.0)?;
    let out = vicerpf_core::temp::folder("gui-glb")?;
    let of = convert::joined(ctx, &base, &outfit.parts, &skeleton, &out, dict, &outfit)?;
    let made = crate::modpack::files(&out)?;
    ensure!(made.len() == 1, "{kit} came out as {} files", made.len());
    let glb = std::fs::read(&made[0].1)?;
    catalog::has_a_body(&glb, outfit.person).with_context(none)?;
    if outfit.person { labelled(&glb, &of, &outfit.kinds) } else { Ok(glb) }
}

/// Whose movement an animation of a clip is.
#[derive(Clone, Debug, PartialEq)]
pub enum Who {
    Person,
    /// An animal, by the game's name for it, which its skeleton and its kit have too.
    Animal(String),
    /// One the game has no skeleton of, by the game's name for it.
    Unknown(String),
    /// A face, a camera, a vehicle or a prop.
    Nobody,
}

/// Who moves in a clip.
pub struct Cast {
    /// Of each animation, in the order of `clip::animations`.
    pub who: Vec<Who>,
    /// What the people are shown on unless something else is picked: one of `PEDS`, or `skeleton`. None when it moves no person.
    pub ped: Option<&'static str>,
    /// Whose skeleton theirs is, for `skeleton`.
    pub person: &'static str,
}

/// The animals some animations call by a shorter name than their skeleton and their kit have, whose bones they turn all of.
const SHORT: [(&str, &str); 6] = [
    ("crb_duck_mottled", "crb_duck_mottled_m_00"),
    ("crb_gallinule_purpleamerican_m", "crb_gallinule_purpleamerican_m_00"),
    ("crm_dolphin_shortbeakedcommon_m", "crm_dolphin_shortbeakedcommon_m_00"),
    ("crm_skunk_spottedeastern", "crm_skunk_spottedeastern_m_00"),
    ("horse", "crm_horse_generic_m_00"),
    ("iguana", "crr_iguana_green_m_00"),
];

/// Whose an animation called `name` is, as the name says: `female` for `pack:/biped_q5@female@0@30_1.anim`.
fn rig(name: &str) -> &str {
    let rig = name.split('@').nth(1).unwrap_or_default();
    SHORT.iter().find(|s| s.0 == rig).map_or(rig, |s| s.1)
}

/// Who moves in the clip at `path`, whose animations have the names and move the bones `moves` (`clip::moves`). `skeleton` gives the
/// skeleton of a name (as `skeleton` does).
pub fn cast(path: &str, moves: &[(String, HashSet<u32>)], skeleton: impl Fn(&str) -> Result<Option<Arc<Vec<Bone>>>>) -> Result<Cast> {
    // not the root, which many a prop's animation moves too
    let moved = |of: &[Bone], moves: &HashSet<u32>| of.iter().any(|b| drawn(b) && !b.name.eq_ignore_ascii_case("SKEL_ROOT") && moves.contains(&b.hash));
    let who = moves.iter().map(|(name, moves)| {
        let rig = rig(name);
        Ok(match skeleton(rig)? {
            Some(own) if !moved(&own, moves) => Who::Nobody,
            Some(_) if PEOPLE.iter().any(|p| p.0 == rig) => Who::Person,
            Some(_) => Who::Animal(rig.into()),
            None if skeleton("biped")?.is_some_and(|b| moved(&b, moves)) => Who::Unknown(rig.into()),
            None => Who::Nobody,
        })
    }).collect::<Result<Vec<_>>>()?;
    let people: Vec<_> = moves.iter().zip(&who).filter(|x| *x.1 == Who::Person).filter_map(|x| PEOPLE.iter().find(|p| p.0 == rig(&x.0 .0))).collect();
    // a man and a woman can be in one clip: its name says whose it is
    let named = if path.to_ascii_lowercase().contains("female") { "woman" } else { "man" };
    let of = people.iter().find(|p| p.2 == named).filter(|_| people.iter().any(|p| p.2 != people[0].2)).or(people.first());
    Ok(Cast { ped: of.map(|p| p.2), person: of.map_or("", |p| p.0), who })
}

/// Each of `names` once.
fn once<'a>(names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    names.filter(|n| seen.insert(*n)).collect()
}

impl Cast {
    /// The animals that move.
    pub fn animals(&self) -> Vec<&str> {
        once(self.who.iter().filter_map(|w| match w { Who::Animal(n) => Some(n.as_str()), _ => None }))
    }

    /// Those who move and that the game has no skeleton of.
    pub fn unknown(&self) -> Vec<&str> {
        once(self.who.iter().filter_map(|w| match w { Who::Unknown(n) => Some(n.as_str()), _ => None }))
    }
}

/// Whether a bone is one of the body's own: the others are for muscles, clothes, a face, or what is held.
fn drawn(b: &Bone) -> bool {
    b.name.get(..5).is_some_and(|n| n.eq_ignore_ascii_case("SKEL_"))
}

type V = [f32; 3];
type Q = [f32; 4];

fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `v` turned by the quaternion `q` (x, y, z, w).
fn turned(q: Q, v: V) -> V {
    let u = [q[0], q[1], q[2]];
    let t = cross(u, v).map(|c| 2.0 * c);
    let more = cross(u, t);
    [0, 1, 2].map(|k| v[k] + q[3] * t[k] + more[k])
}

/// The turn `b` and then `a`.
fn both(a: Q, b: Q) -> Q {
    let (u, v) = ([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
    let (c, d) = (cross(u, v), u[0] * v[0] + u[1] * v[1] + u[2] * v[2]);
    [a[3] * v[0] + b[3] * u[0] + c[0], a[3] * v[1] + b[3] * u[1] + c[1], a[3] * v[2] + b[3] * u[2] + c[2], a[3] * b[3] - d]
}

/// A skeleton as glTF binary, all of its bones in it: a stick from each joint of the body to the next and a knot at each. The left side
/// is blue and the right one orange. Nothing is drawn past the last joints.
pub fn draw(bones: &[Bone]) -> Result<Vec<u8>> {
    let mut at: Vec<(V, Q)> = Vec::new();
    // the joint of the body that each one hangs from
    let mut on: Vec<Option<usize>> = Vec::new();
    for b in bones {
        let (t, q) = b.parent.map_or(([0.0; 3], [0.0, 0.0, 0.0, 1.0]), |p| at[p]);
        let off = turned(q, b.translation);
        at.push(([0, 1, 2].map(|k| t[k] + off[k]), both(q, b.rotation)));
        on.push(b.parent.and_then(|p| if drawn(&bones[p]) { Some(p) } else { on[p] }));
    }
    let body: Vec<usize> = (0..bones.len()).filter(|&i| drawn(&bones[i])).collect();
    // a hundredth of the longest way across it, but for the root, which can be far off
    let size = (0..3).map(|k| body.iter().skip(1).map(|&i| at[i].0[k]).fold([f32::MAX, f32::MIN], |m, c| [m[0].min(c), m[1].max(c)])).map(|m| m[1] - m[0]).fold(0.0, f32::max);
    let stick = size.max(0.01) / 100.0;
    // what only the pelvis hangs from says where an animal is, below its belly, and is no part of its body
    let mut above = HashSet::new();
    let mut up = body.iter().find(|&&i| bones[i].name.eq_ignore_ascii_case("SKEL_Pelvis")).and_then(|&p| on[p]);
    while let Some(i) = up.filter(|i| body.iter().filter(|&&j| on[j] == Some(*i)).count() == 1) {
        above.insert(i);
        up = on[i];
    }
    let geometry = |shader| Geometry { positions: Vec::new(), uvs: None, more_uvs: Vec::new(), normals: Vec::new(), indices: Vec::new(), shader, joints: Vec::new(), weights: Vec::new() };
    let mut sides = [0, 1, 2].map(geometry);
    for i in body {
        let (name, to) = (&bones[i].name, at[i].0);
        let thick = if name.contains("Finger") { 0.375 * stick } else { stick };
        let g = &mut sides[if name.contains("_L_") { 1 } else if name.contains("_R_") { 2 } else { 0 }];
        // a ring of six points about `c`, in the plane of `u` and `v`, that follows `bone`
        let ring = |g: &mut Geometry, c: V, u: V, v: V, r: f32, bone: usize| {
            for k in 0..6 {
                let (s, o) = (std::f32::consts::FRAC_PI_3 * k as f32).sin_cos();
                g.positions.push([0, 1, 2].map(|a| c[a] + r * (o * u[a] + s * v[a])));
                g.joints.push([bone as u16, 0, 0, 0, 0, 0, 0, 0]);
                g.weights.push([255, 0, 0, 0, 0, 0, 0, 0]);
            }
        };
        let tube = |g: &mut Geometry, rings: &[(V, f32)], u: V, v: V, bone: usize| {
            let start = g.positions.len() as u32;
            rings.iter().for_each(|&(c, r)| ring(g, c, u, v, r, bone));
            for a in 0..6 * (rings.len() as u32 - 1) {
                let b = if a % 6 == 5 { a - 5 } else { a + 1 };
                g.indices.extend([a, b, b + 6, a, b + 6, a + 6].map(|n| start + n));
            }
        };
        let (x, y) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        if !above.contains(&i) {
            tube(g, &[(-1.0, 0.0), (-0.6, 0.8), (0.0, 1.0), (0.6, 0.8), (1.0, 0.0)].map(|(h, r)| ([to[0], to[1], to[2] + 1.5 * thick * h], 1.5 * thick * r)), x, y, i);
        }
        let from = on[i].map_or(to, |p| at[p].0);
        let way = [0, 1, 2].map(|k| to[k] - from[k]);
        let long = way.iter().map(|c| c * c).sum::<f32>().sqrt();
        if let Some(p) = on[i].filter(|p| long > 0.25 * stick && !above.contains(p)) {
            let w = way.map(|c| c / long);
            let u = cross(w, if w[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { y });
            let l = u.iter().map(|c| c * c).sum::<f32>().sqrt();
            let u = u.map(|c| c / l);
            tube(g, &[(from, thick), (to, thick)], u, cross(w, u), p);
        }
    }
    // from the model to each bone, by the places drawn: the axes and the origin, each turned back
    let bones = bones.iter().zip(&at).map(|(b, (to, turn))| {
        let mut inverse_bind = [0.0; 16];
        for (k, v) in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], to.map(|c| -c)].into_iter().enumerate() {
            inverse_bind[4 * k..4 * k + 3].copy_from_slice(&turned([-turn[0], -turn[1], -turn[2], turn[3]], v));
        }
        Bone { inverse_bind, ..b.clone() }
    }).collect();
    let sides: Vec<Geometry> = sides.into_iter().filter(|g| !g.positions.is_empty()).collect();
    // a snake has no left and right
    let used: Vec<usize> = sides.iter().map(|g| g.shader).collect();
    let glb = model::glb("skeleton", &[Drawable { diffuse: vec![None; 3], geometries: sides, bump: Vec::new(), bones, name: String::new() }], &mut |_| None)?;
    let (mut j, bin) = clip::split_glb(&glb)?;
    let colours = [[0.8, 0.82, 0.88, 1.0], [0.16, 0.55, 0.95, 1.0], [0.96, 0.45, 0.2, 1.0]];
    for (m, side) in j["materials"].as_array_mut().context("no materials")?.iter_mut().zip(used) {
        m["pbrMetallicRoughness"]["baseColorFactor"] = json!(colours[side]);
    }
    clip::whole_glb(j, bin)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::clip::{Animation, ROTATION, TRANSLATION};
    use std::sync::Mutex;

    /// The bones of `mannequin`: the name, the parent, where it is from its parent (the game's axes, z up), and the far end and
    /// the thickness of the box that follows it.
    type Limb = (&'static str, Option<usize>, [f32; 3], [f32; 3], f32);
    const LIMBS: [Limb; 16] = [
        ("SKEL_ROOT", None, [0.0, 0.0, 1.0], [0.0, 0.0, 0.0], 0.0),
        ("SKEL_Pelvis", Some(0), [0.0, 0.0, 0.0], [0.0, 0.0, 0.16], 0.13),
        ("SKEL_Spine", Some(1), [0.0, 0.0, 0.16], [0.0, 0.0, 0.36], 0.15),
        ("SKEL_Head", Some(2), [0.0, 0.0, 0.42], [0.0, 0.0, 0.24], 0.09),
        ("SKEL_L_UpperArm", Some(2), [-0.2, 0.0, 0.32], [-0.28, 0.0, 0.0], 0.05),
        ("SKEL_L_Forearm", Some(4), [-0.28, 0.0, 0.0], [-0.24, 0.0, 0.0], 0.04),
        ("SKEL_L_Hand", Some(5), [-0.24, 0.0, 0.0], [-0.14, 0.0, 0.0], 0.035),
        ("SKEL_R_UpperArm", Some(2), [0.2, 0.0, 0.32], [0.28, 0.0, 0.0], 0.05),
        ("SKEL_R_Forearm", Some(7), [0.28, 0.0, 0.0], [0.24, 0.0, 0.0], 0.04),
        ("SKEL_R_Hand", Some(8), [0.24, 0.0, 0.0], [0.14, 0.0, 0.0], 0.035),
        ("SKEL_L_Thigh", Some(1), [-0.09, 0.0, 0.0], [0.0, 0.0, -0.45], 0.075),
        ("SKEL_L_Calf", Some(10), [0.0, 0.0, -0.45], [0.0, 0.0, -0.45], 0.055),
        ("SKEL_L_Foot", Some(11), [0.0, 0.0, -0.45], [0.0, 0.18, -0.05], 0.045),
        ("SKEL_R_Thigh", Some(1), [0.09, 0.0, 0.0], [0.0, 0.0, -0.45], 0.075),
        ("SKEL_R_Calf", Some(13), [0.0, 0.0, -0.45], [0.0, 0.0, -0.45], 0.055),
        ("SKEL_R_Foot", Some(14), [0.0, 0.0, -0.45], [0.0, 0.18, -0.05], 0.045),
    ];

    /// The skeleton of `mannequin`.
    pub(crate) fn limbs() -> Vec<Bone> {
        LIMBS.iter().map(|l| bone(l.0, l.1, l.2)).collect()
    }

    fn bone(name: &str, parent: Option<usize>, translation: V) -> Bone {
        Bone { name: name.into(), hash: joaat(&name.to_ascii_lowercase()), parent, on: 0, translation, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], inverse_bind: [0.0; 16] }
    }

    /// A made-up skeleton of the bones `names`, each hanging from the one before it.
    pub(crate) fn chain(names: &[&str]) -> Vec<Bone> {
        names.iter().enumerate().map(|(i, n)| bone(n, i.checked_sub(1), [0.0, 0.1, 0.0])).collect()
    }

    /// Each mesh of a person says what it is, by the category of its model, and one of the body says nothing.
    #[test]
    fn a_ped_says_which_parts_are_clothes_accessories_and_hair() {
        let g = || Geometry { positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], uvs: None, more_uvs: Vec::new(), normals: Vec::new(), indices: vec![0, 1, 2], shader: 0, joints: Vec::new(), weights: Vec::new() };
        let ds = ["head_0", "shirt_0", "cap_0", "bun.zsm", "stubble.zsm", "nameless"].map(|n| Drawable { geometries: vec![g()], diffuse: Vec::new(), bump: Vec::new(), bones: Vec::new(), name: n.into() });
        let glb = crate::model::glb("ped", &ds, &mut |_| None).unwrap();
        let of = [("head_0", 1), ("shirt_0", 2), ("bun.zsm", 3), ("stubble.zsm", 4), ("cap_0", 5)].map(|(n, model)| convert::Part { name: n.into(), model, ..Default::default() });
        let kinds = [(1, "heads"), (2, "tshirts"), (3, "hair"), (4, "beard"), (5, "hats")].map(|(m, k)| (m, joaat(k))).into();
        let glb = labelled(&glb, &of, &kinds).unwrap();
        let (j, _) = clip::split_glb(&glb).unwrap();
        let got: Vec<_> = j["meshes"].as_array().unwrap().iter().map(|m| m["extras"]["part"].as_str()).collect();
        assert_eq!(got, [None, Some("clothes"), Some("accessories"), Some("hair"), Some("body hair"), None]);
        // nothing is under the clothes
        assert_eq!(dressed(&glb).unwrap(), glb);
    }

    /// Of a head with an eye and its lashes, only the eye is drawn whole, whatever the alpha of its picture.
    #[test]
    fn a_ped_says_which_parts_have_no_holes() {
        let g = |shader| Geometry { positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], uvs: None, more_uvs: Vec::new(), normals: Vec::new(), indices: vec![0, 1, 2], shader, joints: Vec::new(), weights: Vec::new() };
        let ds = [Drawable { geometries: vec![g(0), g(1)], diffuse: vec![None; 2], bump: Vec::new(), bones: Vec::new(), name: "head_0".into() }];
        let of = [convert::Part { name: "head_0".into(), solid: vec![true, false], ..Default::default() }];
        let glb = labelled(&crate::model::glb("ped", &ds, &mut |_| None).unwrap(), &of, &HashMap::new()).unwrap();
        let (j, _) = clip::split_glb(&glb).unwrap();
        let got: Vec<_> = j["meshes"][0]["primitives"].as_array().unwrap().iter().map(|p| p["extras"]["solid"].as_bool()).collect();
        assert_eq!(got, [Some(true), None]);
    }

    /// A file to edit is, to the byte, what it is without the legs under the trousers: their picture and their bones' weights go too.
    #[test]
    fn a_ped_to_edit_has_nothing_under_the_clothes() {
        let g = || Geometry { positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], uvs: Some(vec![[0.0; 2]; 3]), more_uvs: Vec::new(), normals: Vec::new(), indices: vec![0, 1, 2, 0, 2, 1], shader: 0, joints: vec![[0; 8]; 3], weights: vec![[255, 0, 0, 0, 0, 0, 0, 0]; 3] };
        let part = |name: &str, picture| Drawable { geometries: vec![g()], diffuse: vec![Some(picture)], bump: Vec::new(), bones: Vec::new(), name: name.into() };
        let of = [("arms_0", false), ("trousers_0", false), ("arms_0_bare", true), ("legs_0_bare", true)].map(|(n, bare)| convert::Part { name: n.into(), model: 1, skin: true, limbs: vec![3], bare, ..Default::default() });
        let made = |n: usize| {
            let mut ds = vec![Drawable { geometries: Vec::new(), diffuse: Vec::new(), bump: Vec::new(), bones: limbs(), name: String::new() }];
            ds.extend([("arms_0", 1), ("trousers_0", 2), ("arms_0_bare", 1), ("legs_0_bare", 3)].into_iter().take(n).map(|(n, p)| part(n, p)));
            let mut picture = |h: u64| crate::tint::png(1, 1, &[h as u8, 0, 0, 255]).ok();
            labelled(&crate::model::glb("ped", &ds, &mut picture).unwrap(), &of, &[(1, joaat("bodyuppers"))].into()).unwrap()
        };
        let (whole, want) = (made(4), made(2));
        assert!(whole.len() > want.len());
        assert_eq!(clip::split_glb(&dressed(&whole).unwrap()).unwrap(), clip::split_glb(&want).unwrap());
        let (j, _) = clip::split_glb(&whole).unwrap();
        let got: Vec<_> = j["meshes"].as_array().unwrap().iter().map(|m| (m["extras"]["bare"] == true, m["primitives"][0]["extras"]["limbs"].as_u64())).collect();
        assert_eq!(got, [(false, Some(3)), (false, Some(3)), (true, None), (true, None)]);
    }

    /// A ped of boxes on a small skeleton, standing with its arms out, as glTF binary: for a clip without the game.
    pub(crate) fn mannequin() -> Vec<u8> {
        let mut at: Vec<[f32; 3]> = Vec::new();
        let (mut bones, mut g) = (Vec::new(), Geometry { positions: Vec::new(), uvs: None, more_uvs: Vec::new(), normals: Vec::new(), indices: Vec::new(), shader: 0, joints: Vec::new(), weights: Vec::new() });
        for (i, &(name, parent, from, end, thick)) in LIMBS.iter().enumerate() {
            let up = parent.map_or([0.0; 3], |p| at[p]);
            let here = [0, 1, 2].map(|k| up[k] + from[k]);
            at.push(here);
            let mut inverse_bind = [0.0; 16];
            for k in 0..3 {
                (inverse_bind[5 * k], inverse_bind[12 + k]) = (1.0, -here[k]);
            }
            bones.push(Bone { inverse_bind, ..bone(name, parent, from) });
            if thick == 0.0 {
                continue;
            }
            // a box along the limb. Its near end is shared with the limb before it, so that a joint bends
            let long = (0..3).max_by(|&a, &b| end[a].abs().total_cmp(&end[b].abs())).unwrap();
            let (u, v) = ((long + 1) % 3, (long + 2) % 3);
            let first = g.positions.len() as u32;
            for far in [false, true] {
                for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let mut p = [0, 1, 2].map(|k| here[k] + if far { end[k] } else { 0.0 });
                    (p[u], p[v]) = (p[u] + a * thick, p[v] + b * thick);
                    g.positions.push(p);
                    let shared = !far && i > 3;
                    g.joints.push([i as u16, parent.unwrap_or(0) as u16, 0, 0, 0, 0, 0, 0]);
                    g.weights.push(if shared { [128, 127, 0, 0, 0, 0, 0, 0] } else { [255, 0, 0, 0, 0, 0, 0, 0] });
                }
            }
            g.indices.extend([0, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6].iter().chain([0, 4, 5, 0, 5, 1, 1, 5, 6, 1, 6, 2, 2, 6, 7, 2, 7, 3, 3, 7, 4, 3, 4, 0].iter()).map(|n| first + n));
        }
        crate::model::glb("mannequin", &[Drawable { geometries: vec![g], diffuse: Vec::new(), bump: Vec::new(), bones, name: String::new() }], &mut |_| None).unwrap()
    }

    /// A made-up clip that walks the mannequin: 31 frames in a second, its last the same as its first.
    pub(crate) fn walk() -> Vec<u8> {
        // the angle about x (forward and back) and the angle about y (an arm down), in turn
        let turn = |x: f32, y: f32| {
            let ((sx, cx), (sy, cy)) = ((x / 2.0).sin_cos(), (y / 2.0).sin_cos());
            [sx * cy, cx * sy, sx * sy, cx * cy]
        };
        type Angles = fn(f32) -> (f32, f32);
        let moves: [(&str, Angles); 9] = [
            ("skel_spine", |s| (-0.06, 0.05 * s.cos())),
            ("skel_l_upperarm", |s| (-0.5 * s.sin(), -1.35)),
            ("skel_r_upperarm", |s| (0.5 * s.sin(), 1.35)),
            ("skel_l_thigh", |s| (0.55 * s.sin(), 0.0)),
            ("skel_r_thigh", |s| (-0.55 * s.sin(), 0.0)),
            ("skel_l_calf", |s| (-0.45 * (1.0 + s.cos()), 0.0)),
            ("skel_r_calf", |s| (-0.45 * (1.0 - s.cos()), 0.0)),
            ("skel_head", |s| (0.05 * (2.0 * s).sin(), 0.0)),
            // the hips
            ("skel_root", |_| (0.0, 3.0)),
        ];
        let tracks: Vec<(u32, u32, u32)> = moves.iter().map(|m| (joaat(m.0), crate::clip::ROTATION, 0)).collect();
        let rows: Vec<Vec<f32>> = (0..31).map(|f| moves.iter().flat_map(|m| {
            let (x, y) = m.1(f as f32 / 30.0 * std::f32::consts::TAU);
            turn(x, y)
        }).collect()).collect();
        crate::animdict::tests::of_body("biped", &tracks, &rows, 1.0)
    }

    /// What a clip holds is known from its heads, as decoding it gives it.
    #[test]
    fn a_clip_is_measured_without_decoding() {
        let d = walk();
        let anims = crate::clip::animations(&d).unwrap();
        assert_eq!((anims.len(), anims[0].frames, anims[0].tracks.len()), (1, 31, 9));
        assert_eq!(crate::clip::measure(&d).unwrap(), (1, 31 * 9 * 4, 1.0));
        assert_eq!(crate::clip::measure(&[0; 0x400]).unwrap(), (0, 0, 0.0));
    }

    /// A made-up animation of one frame that turns `bones` by `q`.
    fn still(bones: &[&str], q: Q) -> Animation {
        Animation { frames: 1, duration: 0.0, tracks: bones.iter().map(|b| (joaat(&b.to_ascii_lowercase()), ROTATION, 0)).collect(), slots: vec![bones.iter().flat_map(|_| q).collect()] }
    }

    /// A skeleton is drawn with each bone where it is, and every point of it stays there while no bone moves. A bone that is not the
    /// body's own is in it, for a clip to turn, but has no stick.
    #[test]
    fn a_skeleton_is_drawn() {
        let mut bones = chain(&["SKEL_ROOT", "SKEL_Pelvis", "RB_L_Hip", "SKEL_L_Thigh", "SKEL_L_Calf", "SKEL_R_Thigh"]);
        bones[5].parent = Some(1);
        for (i, b) in bones.iter_mut().enumerate() {
            // each a sixth of a turn about x
            (b.rotation, b.translation) = ([0.5, 0.0, 0.0, 0.75f32.sqrt()], [0.1 * i as f32, 0.02, 0.0]);
        }
        let (j, bin) = clip::split_glb(&draw(&bones).unwrap()).unwrap();
        let nodes = j["nodes"].as_array().unwrap();
        let list = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect::<Vec<_>>();
        let joints = j["skins"][0]["joints"].as_array().unwrap();
        assert_eq!((joints.len(), j["materials"].as_array().unwrap().len()), (6, 3));
        let view = |accessor: &serde_json::Value| {
            let a = &j["accessors"][accessor.as_u64().unwrap() as usize];
            let v = &j["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
            let floats = bin[v["byteOffset"].as_u64().unwrap() as usize..].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()));
            (floats.take(v["byteLength"].as_u64().unwrap() as usize / 4).collect::<Vec<f32>>(), a["count"].as_u64().unwrap())
        };
        let inverse = view(&j["skins"][0]["inverseBindMatrices"]).0;
        let mut at: Vec<(V, Q)> = Vec::new();
        for (i, b) in bones.iter().enumerate() {
            let n = &nodes[joints[i].as_u64().unwrap() as usize];
            assert_eq!(n["name"], json!(b.name));
            let (t, r): (V, Q) = (list(&n["translation"]).try_into().unwrap(), list(&n["rotation"]).try_into().unwrap());
            let (up, turn) = b.parent.map_or(([0.0; 3], [0.0, 0.0, 0.0, 1.0]), |p| at[p]);
            let (off, turn) = (turned(turn, t), both(turn, r));
            let here = [0, 1, 2].map(|k| up[k] + off[k]);
            at.push((here, turn));
            // its inverse bind matrix takes the joint to the bone's origin, and a point beside it to beside that
            let m = &inverse[16 * i..];
            for (add, want) in [([0.0; 3], [0.0; 3]), (turned(turn, [0.0, 0.3, 0.1]), [0.0, 0.3, 0.1])] {
                let p = [0, 1, 2].map(|k| here[k] + add[k]);
                let got = [0, 1, 2].map(|k| m[k] * p[0] + m[4 + k] * p[1] + m[8 + k] * p[2] + m[12 + k]);
                assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-5), "{}: {got:?} is not {want:?}", b.name);
            }
        }
        // a knot has 30 points and a stick 12: the pelvis, and the left thigh, which hangs from it past the hip, and the calf. The root
        // has nothing but the pelvis on it, and is not drawn
        let points: Vec<u64> = j["meshes"].as_array().unwrap().iter().flat_map(|m| m["primitives"].as_array().unwrap()).map(|p| view(&p["attributes"]["POSITION"]).1).collect();
        assert_eq!(points, [30, 84, 42]);
    }

    /// The animations of a clip say whose they are, and a face's or a prop's is nobody's.
    #[test]
    fn a_clip_says_who_moves() {
        let kept: HashMap<&str, Vec<Bone>> = ["biped", "female", "kid"].map(|n| (n, limbs())).into_iter()
            .chain([("crm_cat_house_m_00", chain(&["SKEL_ROOT", "SKEL_Pelvis", "SKEL_Tail0"])), ("crm_rat_brown_m_00", chain(&["SKEL_ROOT", "SKEL_Pelvis", "MH_Ear"]))]).collect();
        let kept = |rig: &str| Ok(kept.get(rig).cloned().map(Arc::new));
        let of = |path: &str, anims: &[(&str, &[&str])]| {
            let turns: Vec<_> = anims.iter().map(|(body, bones)| (format!("pack:/set_q5@{body}@0@30_1.anim"), bones.iter().map(|b| joaat(&b.to_ascii_lowercase())).collect())).collect();
            let c = cast(path, &turns, kept).unwrap();
            (c.who.clone(), c.ped.map(|p| (p, c.person)), c.animals().join(" "), c.unknown().join(" "))
        };
        let hips: &[&str] = &["SKEL_ROOT", "SKEL_Pelvis"];
        let person = |path: &str, body: &str| of(path, &[(body, hips)]).1;
        assert_eq!(of("/a/walk.zcd", &[("biped", hips)]), (vec![Who::Person], Some(("man", "biped")), String::new(), String::new()));
        // the animations say whose they are, and only when they are a man's and a woman's the clip's name does
        assert_eq!((person("/a/walk.zcd", "female"), person("/a/look_at_female.zcd", "biped"), person("/a/walk.zcd", "kid")), (Some(("woman", "female")), Some(("man", "biped")), Some(("skeleton", "kid"))));
        let two: &[(&str, &[&str])] = &[("biped", hips), ("female", hips)];
        assert_eq!((of("/a/hug.zcd", two).1, of("/a/hug@female.zcd", two).1), (Some(("man", "biped")), Some(("woman", "female"))));
        assert_eq!(of("/a/hug.zcd", &[("female", hips), ("kid", hips)]).1, Some(("woman", "female")));
        // a cat with a rat in its mouth, next to somebody with a book. A tail alone is the cat's too
        let (cat, rat, fox) = ("crm_cat_house_m_00", "crm_rat_brown_m_00", "crm_fox_red_m_00");
        let (who, ped, animals, unknown) = of("/a/scene.zad", &[(rat, hips), (cat, hips), ("ib_book", &["BOOK_Page"]), ("biped", &["SKEL_R_Hand"]), (cat, &["SKEL_Tail0"]), (fox, hips)]);
        assert_eq!(who, [Who::Animal(rat.into()), Who::Animal(cat.into()), Who::Nobody, Who::Person, Who::Animal(cat.into()), Who::Unknown(fox.into())]);
        assert_eq!((ped, animals, unknown.as_str()), (Some(("man", "biped")), format!("{rat} {cat}"), fox));
        // one that is called by a shorter name than its skeleton
        assert_eq!(of("/a/trot.zcd", &[("horse", hips)]).3, "crm_horse_generic_m_00");
        // a face, whoever's it is, an ear, and a clip where only the root turns
        assert_eq!(of("/a/smile.zcd", &[("biped", &["FACIAL_jaw"]), (rat, &["MH_Ear"]), (cat, &[]), (fox, &["SKEL_ROOT"]), ("biped", &["SKEL_ROOT"])]), (vec![Who::Nobody; 5], None, String::new(), String::new()));
        // the same from a clip's own bytes
        let turns = clip::moves(&walk()).unwrap();
        assert_eq!((turns[0].0.as_str(), turns[0].1.len(), cast("walk", &turns, kept).unwrap().who), ("pack:/cinematic@biped@60_0.anim", 9, vec![Who::Person]));
        assert!(cast("walk", &turns, |_| anyhow::bail!("no skeletons")).is_err());
        // a part of the body that only shifts moves too, but not the root
        let shift = |bone: &str| crate::animdict::tests::of_body("biped", &[(joaat(bone), TRANSLATION, 2)], &[vec![0.0; 4], vec![0.0, 0.0, 0.1, 0.0]], 1.0);
        let who = |d: &[u8]| cast("shift", &clip::moves(d).unwrap(), kept).unwrap().who;
        assert_eq!((who(&shift("skel_pelvis")), who(&shift("skel_root"))), (vec![Who::Person], vec![Who::Nobody]));
    }

    /// An animal without a left and a right side is drawn too, and a clip of its bones moves it.
    #[test]
    fn an_animal_is_drawn() {
        let glb = draw(&chain(&["SKEL_ROOT", "SKEL_Spine0", "SKEL_Spine1", "SKEL_Head"])).unwrap();
        let (j, _) = clip::split_glb(&glb).unwrap();
        assert_eq!((j["skins"][0]["joints"].as_array().unwrap().len(), j["materials"].as_array().unwrap().len()), (4, 1));
        let (_, channels) = clip::add_to_ped(&glb, &[still(&["SKEL_ROOT", "SKEL_Spine1", "SKEL_L_Hand"], [0.0, 0.0, 0.0, 1.0])], "move", None, true).unwrap();
        assert_eq!(channels, 2);
        // only the right side keeps its colour without a left one
        let (j, _) = clip::split_glb(&draw(&chain(&["SKEL_ROOT", "SKEL_R_Leg", "SKEL_R_Foot"])).unwrap()).unwrap();
        assert!(j["materials"][1]["pbrMetallicRoughness"]["baseColorFactor"][0].as_f64().unwrap() > 0.9);
    }

    /// The game of VICERPF_GAME_DIR with its names, and its `archives` with those in them.
    fn game(archives: &[&str]) -> Option<(std::path::PathBuf, Ctx, Vec<Archive>)> {
        let (dir, ctx) = crate::tests::game()?;
        let ctx = Ctx { names: vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap(), ..ctx };
        let all = ctx.with_nested(archives.iter().map(|a| {
            let mut top = Archive::open(&ctx.exe, &dir.join(a)).unwrap();
            top.label = a.to_string();
            top
        }).collect());
        Some((dir, ctx, all))
    }

    /// `skeleton`, each read once.
    fn kept<'a>(ctx: &'a Ctx, archives: &'a [Archive]) -> impl Fn(&str) -> Result<Option<Arc<Vec<Bone>>>> + Sync + 'a {
        let all: Mutex<HashMap<String, Option<Arc<Vec<Bone>>>>> = Default::default();
        move |rig: &str| Ok(all.lock().unwrap().entry(rig.to_string()).or_insert_with(|| skeleton(ctx, archives, rig).unwrap().map(Arc::new)).clone())
    }

    /// The part of its bones that `tracks` moves, of those that are the body's own.
    fn part(of: &[Bone], anims: &[Animation]) -> f32 {
        let turned: HashSet<u32> = anims.iter().flat_map(|a| &a.tracks).filter(|t| t.1 == ROTATION || t.1 == TRANSLATION).map(|t| t.0).collect();
        let own: Vec<&Bone> = of.iter().filter(|b| drawn(b)).collect();
        own.iter().filter(|b| turned.contains(&b.hash)).count() as f32 / own.len() as f32
    }

    /// With VICERPF_GAME_DIR: every clip of anim.rpf, or of the archive VICERPF_CLIPS_OF, plays on the skeletons of those who move in it
    /// or says why not.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_clip_plays_or_says_why() {
        use rayon::prelude::*;
        let from = std::env::var("VICERPF_CLIPS_OF").unwrap_or("anim.rpf".into());
        let Some((_, ctx, archives)) = game(&["packs.rpf", &from]) else { return };
        let skeletons = kept(&ctx, &archives);
        let exts = ["cd", "ad"].map(|x| ctx.exe.platform.ext(x));
        let clips: Vec<_> = archives.iter().filter(|a| a.label.starts_with(&from)).flat_map(|a| a.entries.iter().map(move |e| (a, e)))
            .filter(|(_, e)| e.virt > 0 && exts.iter().any(|x| ctx.name(e).ends_with(x))).collect();
        // what each clip says, and how much of each one in it turns
        let got: Vec<(String, String, Vec<(String, f32)>)> = clips.par_iter().map(|(a, e)| {
            let (d, name) = (a.read(&ctx.exe, e).unwrap(), ctx.name(e));
            let (n, values, _) = clip::measure(&d).unwrap();
            if n == 0 || values > MOST {
                return (if n == 0 { "nothing in it" } else { "too long" }.into(), name, Vec::new());
            }
            let cast = cast(&name, &clip::moves(&d).unwrap(), &skeletons).unwrap();
            let anims = clip::animations(&d).unwrap();
            let on = |rig: &str, who: Who| {
                let bones = skeletons(rig).unwrap().unwrap();
                let theirs: Vec<Animation> = anims.iter().zip(&cast.who).filter(|x| *x.1 == who).map(|x| x.0.clone()).collect();
                let (_, channels) = clip::add_to_ped(&draw(&bones).unwrap(), &theirs, "clip", None, true).unwrap_or_else(|err| panic!("{name}: {err:#}"));
                assert!(channels > 0, "{name}");
                (rig.to_string(), part(&bones, &theirs))
            };
            let mut parts: Vec<_> = cast.animals().into_iter().map(|a| on(a, Who::Animal(a.into()))).collect();
            let says = match (cast.ped, parts.len(), cast.unknown().join(" ")) {
                (None, 0, u) if u.is_empty() => "no part of a body".to_string(),
                (p, a, u) => format!("{}{}{}", if p.is_some() { "people " } else { "" }, if a > 0 { format!("{a} animals ") } else { String::new() }, if u.is_empty() { u } else { format!("without a skeleton: {u}") }),
            };
            if cast.ped.is_some() {
                parts.push(on(cast.person, Who::Person));
            }
            (says, name, parts)
        }).collect();
        let mut of: std::collections::BTreeMap<&str, Vec<(f32, &str)>> = Default::default();
        got.iter().for_each(|g| g.2.iter().for_each(|p| of.entry(&p.0).or_default().push((p.1, &g.1))));
        for (rig, mut clips) in of {
            clips.sort_by(|a, b| a.0.total_cmp(&b.0));
            println!("{rig}: {} clips. One turns {:.0}% of its bones, half of them at least {:.0}%, and the least {:.0}% ({})", clips.len(), 100.0 * clips[clips.len() - 1].0, 100.0 * clips[clips.len() / 2].0, 100.0 * clips[0].0, clips[0].1);
        }
        let mut count = std::collections::BTreeMap::new();
        got.iter().for_each(|g| *count.entry(g.0.trim()).or_insert(0) += 1);
        println!("{} clips: {count:#?}", got.len());
        assert!(from != "anim.rpf" || count["people"] > 40_000 && count["1 animals"] > 4_000);
    }

    /// With VICERPF_GAME_DIR: each ped is dressed by its kit, and a walk of its own moves every bone of the body, on it and on its skeleton.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn each_ped_walks() {
        let Some((dir, ctx, archives)) = game(&["packs.rpf"]) else { return };
        // where the textures are
        let _ = convert::GAME.set(dir.clone());
        let names = convert::joaat_names(&dir.join(ctx.exe.platform.exe)).unwrap();
        let lookup = |h: u32| names.get(&h).cloned();
        for ((id, kit), (rig, walk)) in PEDS.iter().zip([("female", "female_generic@normal@standing@high_heel@var_01@walk@stance_neutral"), ("biped", "male_generic@normal@standing@sprint@stance_neutral")]) {
            let start = std::time::Instant::now();
            let glb = ped(&ctx, &dir, kit, &Dict(&lookup)).unwrap();
            let took = start.elapsed();
            let bones = skeleton(&ctx, &archives, rig).unwrap().unwrap();
            let kind = walk.split('@').next().unwrap();
            let (a, e) = ctx.open(&format!("{}/anim.rpf/anim/ingame/gameplay/locomotion/clip_{kind}.rpf/gameplay@locomotion@{walk}{}", dir.display(), ctx.exe.platform.ext("cd"))).unwrap();
            let anims = clip::animations(&a.read(&ctx.exe, &e.unwrap()).unwrap()).unwrap();
            let [dressed, alone] = [&glb, &draw(&bones).unwrap()].map(|g| clip::add_to_ped(g, &anims, "walk", None, true).unwrap().1);
            let textures = clip::split_glb(&glb).unwrap().0["images"].as_array().map_or(0, Vec::len);
            println!("{id} ({kit}): {} KB with {textures} textures in {took:?}, {dressed} channels, and {alone} on the skeleton, {:.0}% of its bones", glb.len() >> 10, 100.0 * part(&bones, &anims));
            assert!(dressed >= alone && alone >= 69 && textures > 4, "{id}");
        }
    }

    /// With VICERPF_GAME_DIR: every animal that has a kit is dressed by it on its own skeleton, or says why not.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn each_animal_is_dressed() {
        use rayon::prelude::*;
        let Some((dir, ctx, archives)) = game(&["packs.rpf"]) else { return };
        let ft = ctx.exe.platform.ext("ft");
        let fragments = archives.iter().find(|a| a.label.ends_with("/metaped_fragments.rpf")).unwrap();
        let all: Vec<String> = fragments.entries.iter().filter_map(|e| Some(ctx.name(e).strip_suffix(&ft)?.to_string())).filter(|n| n.starts_with("cr") && n.as_bytes()[3] == b'_').collect();
        let few = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
        let got: Vec<(&String, Result<usize>)> = few.install(|| all.par_iter().map(|n| (n, ped(&ctx, &dir, n, &Dict(&|_| None)).map(|g| g.len()))).collect());
        let (dressed, not): (Vec<_>, Vec<_>) = got.iter().partition(|g| g.1.is_ok());
        not.iter().for_each(|(n, e)| println!("{n}: {:#}", e.as_ref().unwrap_err()));
        println!("{} of {} animals, {} MB in all", dressed.len(), all.len(), dressed.iter().map(|g| g.1.as_ref().unwrap()).sum::<usize>() >> 20);
        assert!(dressed.len() > 200);
    }
}
