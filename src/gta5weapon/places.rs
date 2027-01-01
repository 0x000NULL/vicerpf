//! The places of a stock gun's parts that go to the muzzle and the top of the new one: where the flash of a shot is, and
//! where the game puts its silencers and its sights.

use super::*;

/// What an empty of your own gun is called that says where its muzzle is, and where a sight goes on it.
pub(super) const MUZZLE: &str = "muzzle";
pub(super) const SIGHT: &str = "sight";

/// Where a place of the stock gun goes on the new one.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Goal {
    Muzzle,
    /// The place for an optic.
    Optic,
    /// This far under the top of the gun, and as far forward as it is.
    Top(f32),
}

/// Where the bone `name` goes. None for one that stays.
fn goal(name: &str) -> Option<Goal> {
    let name = name.to_ascii_lowercase();
    if ["wap_muzzle", "wap_supp", "wpn_vfx_barrel", "wpn_vfx_muzzle"].iter().any(|n| name.starts_with(n)) {
        return Some(Goal::Muzzle);
    }
    // two places for the same thing have a number
    let kind = name.strip_prefix("wap_")?.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('_');
    match kind {
        "rail_optics" | "optics" | "scope" => Some(Goal::Optic),
        // these hold the gun from its sides: on most stock guns they are about 5 mm under the top
        "railmount" | "scopemount" | "reflexmount" => Some(Goal::Top(0.005)),
        _ => kind.contains("sight").then_some(Goal::Top(0.0)),
    }
}

/// The muzzle and the top of the new gun.
pub(super) struct Ends<'a> {
    solid: &'a Solid,
    /// From where to where it is along X.
    long: [f32; 2],
    muzzle: [f32; 3],
    sight: Option<[f32; 3]>,
    /// How far forward its own place for a scope is.
    scope: Option<f32>,
}

impl<'a> Ends<'a> {
    /// Those of the gun with the near model `body`. `solid` has its parts that move too.
    pub(super) fn of(body: &Model, solid: &'a Solid) -> Option<Ends<'a>> {
        let corners = || solid.0.iter().flatten().copied();
        let long = corners().map(|c| [c[0]; 2]).reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])?;
        let bone = |name: &str| body.has(name).then(|| body.at(name)).map(|m| [m[12], m[13], m[14]]);
        let muzzle = bone(MUZZLE).or_else(|| {
            // GTA V has it up to 4 cm in front of the barrel. The stock guns have it at the barrel's end.
            let [x, y, z] = bone("Gun_Muzzle")?;
            let end = corners().filter(|c| (c[1] - y).hypot(c[2] - z) < 0.03).map(|c| c[0]).reduce(f32::max);
            Some([end.unwrap_or(x), y, z])
        });
        let muzzle = muzzle.or_else(|| {
            // the middle of what is farthest in front
            let front = corners().filter(|c| c[0] > long[1] - 0.003).map(|c| [c, c]);
            let [low, high] = front.reduce(|a, b| [std::array::from_fn(|k| a[0][k].min(b[0][k])), std::array::from_fn(|k| a[1][k].max(b[1][k]))])?;
            Some([long[1], (low[1] + high[1]) / 2.0, (low[2] + high[2]) / 2.0])
        })?;
        Some(Ends { solid, long, muzzle, sight: bone(SIGHT), scope: bone("WAPScop").map(|s| s[0]) })
    }

    /// The top of the gun at `x`, or at the nearest place to it where there is a gun. It is the middle one of the heights
    /// around it, so a post or a gap there doesn't count.
    fn top(&self, x: f32) -> Option<[f32; 3]> {
        let height = |x: f32| {
            let around = (-2..=2).flat_map(|i| [-0.004, 0.0, 0.004].map(|y| [x + i as f32 * 0.008, y, 0.0]));
            let mut all: Vec<f32> = around.filter_map(|p| self.solid.span(p, 2)).map(|s| s[1]).collect();
            all.sort_by(f32::total_cmp);
            (all.len() >= 8).then(|| all[all.len() / 2])
        };
        let x = x.min(self.long[1] - 0.016).max(self.long[0] + 0.016);
        (0..=40).flat_map(|i| [x - 0.005 * i as f32, x + 0.005 * i as f32]).find_map(|x| Some([x, 0.0, height(x)?]))
    }

    /// Where what the stock gun has at `at` goes.
    fn place(&self, goal: Goal, at: [f32; 3]) -> Option<[f32; 3]> {
        match goal {
            Goal::Muzzle => Some(self.muzzle),
            Goal::Optic => self.sight.or_else(|| self.top(self.scope.unwrap_or(at[0]))),
            Goal::Top(under) => self.top(at[0]).map(|[x, y, z]| [x, y, z - under]),
        }
    }

    /// Moves the places of the stock gun's `parts` to this gun's muzzle and top, and gives the part and the bone of each that
    /// can't go there, with why. `root` is the bones of the stock gun's root.
    pub(super) fn move_places(&self, root: &[Bone], parts: &mut [(Blocks, Role)]) -> Vec<(usize, String, String)> {
        let bones = |parts: &[(Blocks, Role)]| parts.iter().map(|(b, role)| (b.bones().unwrap_or_default(), *role)).collect::<Vec<_>>();
        let now = bones(parts);
        let (mut goals, mut left) = (Vec::new(), Vec::new());
        for (i, ((bones, _), seat)) in now.iter().zip(seats(root, &now)).enumerate() {
            for (k, b) in bones.iter().enumerate() {
                let Some((goal, at)) = goal(&b.name).zip(seat.as_ref().and_then(|s| in_gun(b, s))) else { continue };
                // a mount on the side of the gun stays there
                if goal != Goal::Muzzle && at[1].abs() > 0.005 {
                    continue;
                }
                match self.place(goal, at) {
                    Some(to) => goals.push((i, k, to)),
                    None => left.push((i, b.name.clone(), "no top was found on the new gun near it".into())),
                }
            }
        }
        // a place takes along what hangs on it, and the next round puts that right
        for _ in 0..8 {
            let now = bones(parts);
            let seats = seats(root, &now);
            let before = goals.len();
            let mut moved = false;
            goals.retain(|&(i, k, to)| {
                let (bones, Some(seat)) = (&now[i].0, &seats[i]) else { return false };
                let Some(at) = in_gun(&bones[k], seat) else { return false };
                let by: [f32; 3] = std::array::from_fn(|k| to[k] - at[k]);
                if by.iter().all(|c| c.abs() < 1e-5) {
                    return true;
                }
                let done = parts[i].0.move_bone(bones, k, turned(&seat.0[0], by));
                moved |= done.is_ok();
                done.map_err(|why| left.push((i, bones[k].name.clone(), format!("{why:#}")))).is_ok()
            });
            if !moved && goals.len() == before {
                break;
            }
        }
        left
    }
}

/// Where the bone `b` of a part with the seat `seat` is on the gun.
fn in_gun(b: &Bone, seat: &Seat) -> Option<[f32; 3]> {
    let m = then(&yft::inverse(&b.inverse_bind)?, &yft::inverse(&seat.0[0])?);
    Some([m[12], m[13], m[14]])
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::gta5weapon::tests::{block, close, moved, with_bones};

    /// How many places for a flash, a silencer or a sight are in the files `made` for the gun `to`, and those that aren't
    /// where they are meant: at `muzzle`, at `sight` when that is given, and else at the height `top`.
    pub(crate) fn wrong(stock: &Stock, to: &str, made: &BTreeMap<String, Vec<u8>>, muzzle: [f32; 3], sight: Option<[f32; 3]>, top: f32) -> (usize, Vec<String>) {
        let mut new = Stock { files: stock.files.clone() };
        for (name, (ext, b)) in &mut new.files {
            if let Some((virt, d)) = made.get(&format!("{MODELS}/{name}.{ext}")).and_then(|d| crate::modpack::sized(d)) {
                *b = Blocks { d: d.to_vec(), virt: virt as usize };
            }
        }
        let (mut n, mut out) = (0, Vec::new());
        for suffix in FILES {
            let was: BTreeMap<&str, _> = stock.placed(to, suffix).unwrap().into_iter().map(|p| (p.0, p)).collect();
            for (part, _, bones, seat) in new.placed(to, suffix).unwrap() {
                let Some(seat) = seat else { continue };
                for b in &bones {
                    let Some(goal) = goal(&b.name) else { continue };
                    let (_, _, old, old_seat) = &was[part];
                    let before = in_gun(old.iter().find(|o| o.name == b.name).unwrap(), old_seat.as_ref().unwrap()).unwrap();
                    let at = in_gun(b, &seat).unwrap();
                    let good = match goal {
                        Goal::Muzzle => (0..3).all(|k| (at[k] - muzzle[k]).abs() < 1e-4),
                        // one on the side goes along with what it is on
                        _ if before[1].abs() > 0.005 => continue,
                        Goal::Optic if sight.is_some() => sight.is_some_and(|s| (0..3).all(|k| (at[k] - s[k]).abs() < 1e-4)),
                        Goal::Optic => at[1].abs() < 1e-4 && (at[2] - top).abs() < 1e-4,
                        Goal::Top(under) => at[1].abs() < 1e-4 && (at[2] - top + under).abs() < 1e-4,
                    };
                    n += 1;
                    if !good {
                        out.push(format!("{} of {part}{suffix} went from {before:.4?} to {at:.4?}", b.name));
                    }
                }
            }
        }
        (n, out)
    }

    #[test]
    fn a_place_goes_where_its_name_says() {
        for (name, to) in [("WAP_Muzzle", Some(Goal::Muzzle)), ("WAP_Muzzle_02", Some(Goal::Muzzle)), ("WAP_Supp", Some(Goal::Muzzle)), ("Wpn_VFX_Barrel_02", Some(Goal::Muzzle)), ("Wpn_VFX_Muzzle", Some(Goal::Muzzle)),
            ("WAP_Rail_Optics_2", Some(Goal::Optic)), ("WAP_Scope", Some(Goal::Optic)), ("WAP_Scopemount", Some(Goal::Top(0.005))), ("WAP_Sight_R", Some(Goal::Top(0.0))), ("WAP_IronSight_R", Some(Goal::Top(0.0))),
            ("WAP_Rail_Front_Bot", None), ("WAP_Barrel", None), ("AAP_Muzzle", None), ("Wpn_VFX_Eject", None), ("Wpn_LOC_Sight_R", None)] {
            assert_eq!(goal(name), to, "{name}");
        }
    }

    #[test]
    fn the_muzzle_is_at_the_end_of_the_barrel() {
        let mut body = block([-0.1, -0.01, 0.0], [0.1, 0.01, 0.02]);
        let solid = Solid::of(&body, &IDENTITY);
        let muzzle = |m: &Model| Ends::of(m, &solid).unwrap().muzzle;
        assert!(close(muzzle(&body), [0.1, 0.0, 0.01]), "{:?}", muzzle(&body));
        // GTA V's is in front of it, and the one of your own is meant as it is
        body.world.push(("gun_muzzle".into(), moved(0.14, 0.0, 0.015)));
        assert!(close(muzzle(&body), [0.1, 0.0, 0.015]));
        body.world.push((MUZZLE.into(), moved(0.14, 0.0, 0.015)));
        assert!(close(muzzle(&body), [0.14, 0.0, 0.015]));
    }

    #[test]
    fn the_top_is_the_gun_and_not_a_post_on_it() {
        let body = block([-0.1, -0.01, 0.0], [0.1, 0.01, 0.02]);
        let mut solid = Solid::of(&body, &IDENTITY);
        solid.0.extend(Solid::of(&block([0.048, -0.002, 0.02], [0.052, 0.002, 0.05]), &IDENTITY).0);
        let ends = Ends::of(&body, &solid).unwrap();
        assert!(close(ends.top(0.05).unwrap(), [0.05, 0.0, 0.02]), "{:?}", ends.top(0.05));
        // past its end it goes back to where the gun is
        assert!(close(ends.top(0.5).unwrap(), [0.084, 0.0, 0.02]), "{:?}", ends.top(0.5));
        let beside = Solid::of(&block([-0.1, 0.02, 0.0], [0.1, 0.03, 0.02]), &IDENTITY);
        assert_eq!(Ends::of(&body, &beside).unwrap().top(0.0), None);
    }

    /// The muzzle part hangs on the barrel's place, and the flash on it goes to the same point. A mount on the side stays.
    #[test]
    fn places_on_places_all_end_where_the_new_gun_has_them() {
        let root = with_bones(&[("root", -1, [0.0; 3]), ("WAP_Frame", 0, [0.0; 3])]).bones().unwrap();
        let mut parts = [
            (with_bones(&[("AAP_Frame", -1, [0.0; 3]), ("WAP_Barrel", 0, [0.1, 0.0, 0.05]), ("WAP_Rail_Optics", 0, [0.0, 0.0, 0.07]), ("WAP_ScopeMount", 0, [0.0, 0.018, 0.06])]), Role::Gun),
            (with_bones(&[("AAP_Barrel", -1, [1.0, 0.0, 0.0]), ("WAP_Muzzle", 0, [1.1, 0.0, 0.0]), ("Wpn_VFX_Barrel", 1, [1.1, 0.0, 0.0]), ("WAP_Sight_F", 0, [1.08, 0.0, 0.01])]), Role::Empty),
            (with_bones(&[("AAP_Muzzle", -1, [0.0; 3]), ("Wpn_VFX_Muzzle", 0, [0.03, 0.0, 0.0])]), Role::Empty),
        ];
        let body = block([-0.1, -0.01, 0.0], [0.3, 0.01, 0.02]);
        let solid = Solid::of(&body, &IDENTITY);
        assert!(Ends::of(&body, &solid).unwrap().move_places(&root, &mut parts).is_empty());
        let now: Vec<(Vec<Bone>, Role)> = parts.iter().map(|(b, r)| (b.bones().unwrap(), *r)).collect();
        let seats = seats(&root, &now);
        for (i, name, at) in [(1, "WAP_Muzzle", [0.3, 0.0, 0.01]), (1, "Wpn_VFX_Barrel", [0.3, 0.0, 0.01]), (2, "Wpn_VFX_Muzzle", [0.3, 0.0, 0.01]), (1, "WAP_Sight_F", [0.18, 0.0, 0.02]),
            (0, "WAP_Rail_Optics", [0.0, 0.0, 0.02]), (0, "WAP_ScopeMount", [0.0, 0.018, 0.06]), (0, "WAP_Barrel", [0.1, 0.0, 0.05])] {
            let is = in_gun(now[i].0.iter().find(|b| b.name == name).unwrap(), seats[i].as_ref().unwrap()).unwrap();
            assert!(close(is, at), "{name} is at {is:?}");
        }
    }
}
