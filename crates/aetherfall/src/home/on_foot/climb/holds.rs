//! What a handhold needs of the stone, whatever it is. Each hand looks for
//! its own face and its own top, from the top of the arm's reach down, so a
//! rounded lip has no single height or level to answer to. The finish is a
//! standing place found on the real surface beyond, or, where no top holds a
//! body, on the floor past the lip however far down.
use super::{grip::face_at, *};
use gt_collision::Flown;

/// How far past the face plane a palm may rest: the length of a hand, in the
/// order tried. The last is for a bar thinner than the first.
const PALM_DEPTHS_M: [f32; 6] = [FIRST_PALM_M, 0.08, 0.12, 0.16, 0.20, 0.02];
pub(super) const FIRST_PALM_M: f32 = 0.048;
/// The face is looked for this often, from the reach down, with a ball as wide
/// as the step, so that not even a thin bar goes unseen between two looks.
const FACE_STEP_M: f32 = 0.05;
/// And this far down, but never under the shins.
const FACE_DEPTH_M: f32 = 1.6;
const SHIN_M: f32 = 0.3;
/// How far below the lip the top may dip where the walker is to stand.
const DIP_M: f32 = 0.20;
/// Each boot's place beside the middle of the standing place.
const BOOT_ASIDE_M: f32 = 0.14;
/// The larger fitted sole extends 90 mm behind the ankle and 201 mm
/// ahead. Allow a little room at each end for the foot to settle.
const HEEL_M: f32 = 0.10;
const TOE_AHEAD_M: f32 = 0.21;
/// The edge of the next tread up turns a falling round foot aside by less.
const TREAD_EDGE_M: f32 = 0.09;
/// Standing places are tried this far apart, from the clip's own inward.
const PLACE_STEP_M: f32 = 0.05;
/// During the long pull the outside glove reaches 46 cm off centre
/// on the fitted skins. The walking capsule is narrower.
const HAND_ASIDE_M: f32 = 0.41;
const HAND_RADIUS_M: f32 = 0.06;

/// The point of one column's face nearest the body: the stone it must hang in
/// front of. `column` is at the feet; nothing is looked at above `high_y` nor
/// farther than `range` ahead.
pub(super) fn nearest_face(
    stone: &Stone,
    column: Vec3,
    along: Vec3,
    high_y: f32,
    range: f32,
    rules: &WalkRules,
) -> Option<Vec3> {
    let m = |v| rules.scale.metres(v);
    let low_y = (column.y + m(SHIN_M)).max(high_y - m(FACE_DEPTH_M));
    let looks = ((high_y - low_y) / m(FACE_STEP_M)).floor().max(0.) as u16;
    (0..=looks)
        .filter_map(|n| {
            let y = high_y - f32::from(n) * m(FACE_STEP_M);
            face_at(stone, column.with_y(y), along, range, m(FACE_STEP_M / 2.))
        })
        .min_by(|a, b| {
            (*a - column)
                .dot(along)
                .total_cmp(&(*b - column).dot(along))
        })
}

/// Probe for finger clearance independently of the walking slope. A palm
/// can hook over a ridge where the surface falls away behind the face.
pub(super) fn palm(
    stone: &Stone,
    face: Vec3,
    forward: Vec3,
    (low_y, high_y): (f32, f32),
    side: f32,
    rules: &WalkRules,
    fits: impl Fn(Vec3, f32) -> bool,
) -> Option<(Vec3, f32)> {
    let m = |v| rules.scale.metres(v);
    let mut sloped = None;
    let holds = PALM_DEPTHS_M.map(|depth| {
        let at = face + forward * m(depth);
        let (y, normal) = stone.floor(at.with_y(high_y), 0., high_y - low_y)?;
        // A fingertip approaching from above needs room for its pad.
        // On a steep back bevel, curl over the exposed crest instead of
        // asking the pad to rest flat against the slope.
        let pad = m(0.01);
        let mut centre = y + m(0.015);
        if normal.y * (centre - y) < pad {
            sloped = Some(normal.y);
            if normal.dot(forward) <= 0. {
                return None;
            }
            let rim = face + forward * m(0.005);
            let (crest, _) = stone.floor(rim.with_y(high_y), 0., high_y - low_y)?;
            if crest <= y || crest - y > m(FIRST_PALM_M) {
                return None;
            }
            centre = crest + pad;
        }
        let above = at.with_y(high_y + m(0.03));
        let clear = stone.ball_way(above, at.with_y(centre), pad) >= 1.;
        clear.then_some((at.with_y(y), depth))
    });
    let first = holds
        .iter()
        .flatten()
        .copied()
        .reduce(|held, next| {
            // Prefer a distinct higher ledge, retaining the first patch
            // of a continuous slope within the palm.
            let another = next.0.y - held.0.y > m((next.1 - held.1).abs());
            if another { next } else { held }
        })
        .or_else(|| {
            refuse(|| match sloped {
                Some(normal_y) => Refusal::SlopedTop { normal_y },
                None => Refusal::NoPalmTop { side },
            })
        })?;
    // At an outside corner the far side of the glove may be over air.
    // Try farther in on this same shelf before moving the hand sideways.
    if fits(first.0, first.1) {
        return Some(first);
    }
    let deeper = holds.into_iter().flatten().find(|&(at, depth)| {
        depth > first.1 && (at.y - first.0.y).abs() <= m(FIT_M) && fits(at, depth)
    });
    // A partial contact still tells the lateral search which way to move.
    Some(deeper.unwrap_or(first))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pull {
    Stride,
    /// Plant directly on a supported sill, without the last stride.
    Sill,
    /// Full crossing, with the obstructed arms tucked in. Same order as
    /// the palms, positive lateral first.
    Tucked([bool; 2]),
}

/// Where the walker goes once the arms have it: `exit` is over the standing
/// place at the height the body crosses at, `landing` where it stands.
pub(super) struct Finish {
    pub(super) exit: Vec3,
    pub(super) landing: Vec3,
    pub(super) pull: Pull,
}

/// The standing place past the lip at `edge`, found on the real surface: the
/// clip's own spot where the top reaches it, else as near to that as the top
/// holds a whole body, and else the floor there, however far down.
pub(super) fn finish(
    stone: &Stone,
    edge: Vec3,
    forward: Vec3,
    rules: &WalkRules,
) -> Option<Finish> {
    let clip_spot = TRAVEL_M - FRONT_M;
    let (past, down) = if has_floor(stone, edge, forward, clip_spot, rules)
        && has_floor(stone, edge, forward, clip_spot + TOE_AHEAD_M, rules)
    {
        (clip_spot, DIP_M)
    } else if let Some(past) = room_on_top(stone, edge, forward, rules) {
        (past, DIP_M)
    } else {
        (clip_spot, deepest_drop_m(rules))
    };
    let Some(mut long) = standing_place(stone, edge, forward, (past, down), rules) else {
        return close_finish(stone, edge, forward, clip_spot, rules);
    };
    // A jamb can snag the last swing even though the body fits. Start
    // before the lip, in case the facing projects beyond the stone.
    let m = |v| rules.scale.metres(v);
    let side = Vec3::Y.cross(forward);
    let back = rules.body().radius_m;
    let clearance = [HAND_ASIDE_M, -HAND_ASIDE_M].map(|aside| {
        let hand = edge + side * m(aside) + Vec3::Y * m(0.9);
        let from = hand - forward * back;
        let to = hand + forward * m(past);
        let way = stone.ball_way(from, to, m(HAND_RADIUS_M));
        if way >= 1. {
            return past;
        }
        rules.scale.real((m(past) + back) * way - back) - HAND_RADIUS_M
    });
    let room = clearance[0].min(clearance[1]);
    if room < past {
        // The hand sweep only chooses how to pull. Even a flush side wall
        // can leave room to plant both boots. A rail may have no such top.
        if let Some(short) = close_finish(stone, edge, forward, room.max(PLACE_STEP_M), rules) {
            return Some(short);
        }
        long.pull = Pull::Tucked(clearance.map(|space| space < past));
    }
    Some(long)
}

/// When the last stride runs into a wall, try a short pull. The heels
/// can project over the near lip, but both ankles and toes must be on rock.
fn close_finish(
    stone: &Stone,
    edge: Vec3,
    forward: Vec3,
    room_m: f32,
    rules: &WalkRules,
) -> Option<Finish> {
    let m = |v| rules.scale.metres(v);
    let body = rules.body();
    let stand = rules.limits();
    let fits = |past: f32| {
        let centre = edge + forward * m(past);
        let (y, _) = stone.floor(centre, m(DIP_M), m(DIP_M))?;
        // Check the standing pose on the floor. The raised sweep below
        // starts above the capsule's actual rest height on a slope.
        if !stone.is_clear(centre.with_y(y), body)
            || !supports_boots(stone, centre, forward, 0., rules)
        {
            return None;
        }
        let mut finish = standing_place(stone, edge, forward, (past, DIP_M), rules)?;
        let at = finish.landing;
        finish.pull = Pull::Sill;
        (stone.is_clear(at, body)
            && !stone.step(at, Vec2::ZERO, body, stand).blocked
            && !stone.is_in_deep_water(at, stand))
        .then_some(finish)
    };
    // Refine to centimetres near the lip where the chest just clears.
    (1..=16_u8)
        .rev()
        .map(|n| f32::from(n) * PLACE_STEP_M)
        .chain([0.04, 0.03, 0.02])
        .filter(|&past| past <= room_m)
        .find_map(fits)
}

/// Check each sole on its own surface. The two boots may take different
/// treads, and the top may slope away from either handhold.
fn supports_boots(stone: &Stone, at: Vec3, forward: Vec3, heel: f32, rules: &WalkRules) -> bool {
    let m = |v| rules.scale.metres(v);
    let side = Vec3::Y.cross(forward);
    let stand = rules.limits();
    let floor = |p: Vec3| {
        stone
            .floor(p, m(DIP_M), m(DIP_M))
            .filter(|(_, normal)| normal.y >= stand.steepest_rad.cos())
            .map(|(y, _)| y)
    };
    [-BOOT_ASIDE_M, BOOT_ASIDE_M].into_iter().all(|aside| {
        let ankle = at + side * m(aside);
        let Some(y) = floor(ankle) else { return false };
        [heel, 0.11, TOE_AHEAD_M].into_iter().all(|along| {
            let there = ankle.with_y(y) + forward * m(along);
            floor(there).is_some_and(|ground| {
                (ground - y).abs() <= m(FIT_M + along.abs() * stand.steepest_rad.tan())
            })
        })
    })
}

/// Highest stone across the width of the transfer, up to `past` metres
/// beyond the lip. The palms can be lower than the far end of a pitched top.
fn crest_height(stone: &Stone, edge: Vec3, forward: Vec3, past: f32, rules: &WalkRules) -> f32 {
    let m = |v| rules.scale.metres(v);
    let high = edge + Vec3::Y * m(rules.climb.auto_step_m);
    let side = Vec3::Y.cross(forward);
    let looks = (past / PROBE_M).ceil() as u16;
    (0..=looks)
        .flat_map(|n| [-0.2, 0., 0.2].map(|aside| (n, aside)))
        .filter_map(|(n, aside)| {
            let along = m(past * f32::from(n) / f32::from(looks));
            let at = high + forward * along + side * m(aside);
            stone
                .floor(at, 0., m(rules.climb.auto_step_m))
                .map(|(y, _)| y)
        })
        .fold(edge.y, f32::max)
}

/// The standing place `past` real metres beyond the lip, on a floor at most
/// `down` under it.
fn standing_place(
    stone: &Stone,
    edge: Vec3,
    forward: Vec3,
    (past, down): (f32, f32),
    rules: &WalkRules,
) -> Option<Finish> {
    let m = |v| rules.scale.metres(v);
    let steepest = rules.limits().steepest_rad.cos();
    let far = edge + forward * m(past);
    let (floor, normal) = stone
        .floor(
            far + Vec3::Y * m(rules.climb.auto_step_m),
            0.,
            m(rules.climb.auto_step_m) + m(down),
        )
        .or_else(|| refuse(|| Refusal::NoFloorPastTheLip))?;
    if normal.y < steepest {
        return refuse(|| Refusal::SteepExit { normal_y: normal.y });
    }
    let side = Vec3::Y.cross(forward);
    let crest = crest_height(stone, edge, forward, past, rules);
    if crest - edge.y > rules.limits().up_m {
        // An uninterrupted ramp can rise farther than one step. Require
        // the walking capsule to follow it from the lip to the landing.
        // A second wall, a gap or an overhang cannot supply that support.
        let route = stone.step(edge, (far - edge).xz(), rules.body(), rules.limits());
        if route.blocked
            || route.feet.xz().distance(far.xz()) > m(FIT_M)
            || (route.feet.y - floor).abs() > rules.limits().down_m
            || !supports_boots(stone, far.with_y(floor), forward, -HEEL_M, rules)
        {
            return refuse(|| Refusal::TallerPastTheLip {
                by_m: rules.scale.real(crest - edge.y),
            });
        }
    }
    // On an uphill top the round foot touches ahead of its centre.
    // As in gt_collision's slope rest, the centre must be one radius
    // from the plane along its normal before adding the sweep gap.
    let crossing = if normal.dot(forward) < 0. {
        crest.max(floor + rules.body().radius_m * (normal.y.recip() - 1.))
    } else {
        crest
    };
    let over = far.with_y(crossing);
    // A floor found behind a wall is no place: it cannot be reached.
    let lift = Vec3::Y * m(CLEAR_M);
    let way = unobstructed(
        stone,
        edge.with_y(crossing) + lift,
        over + lift,
        rules.body(),
        rules,
    );
    if !require(way, || Refusal::NoPull {
        part: "stone across the top",
    }) {
        return None;
    }
    let (exit, landing) = comes_down(stone, over, floor, rules)
        .map(|landing| (over, landing))
        .or_else(|| beside_the_next_tread(stone, over, floor, rules))?;
    for aside in [-BOOT_ASIDE_M, BOOT_ASIDE_M] {
        let boot = landing + side * m(aside);
        let held = stone
            .floor(boot, m(DIP_M), m(DIP_M))
            .is_some_and(|(_, normal)| normal.y >= steepest);
        if !require(held, || Refusal::NoBootSpot { side: aside }) {
            return None;
        }
    }
    Some(Finish {
        exit,
        landing,
        pull: Pull::Stride,
    })
}

/// Whether there is a floor `past` the lip, no lower than a dip under it.
fn has_floor(stone: &Stone, edge: Vec3, forward: Vec3, past: f32, rules: &WalkRules) -> bool {
    let m = |v| rules.scale.metres(v);
    let high = (edge + forward * m(past)).with_y(edge.y + m(rules.climb.auto_step_m));
    stone
        .floor(high, 0., m(rules.climb.auto_step_m + DIP_M))
        .is_some()
}

/// A short coping can carry both soles even if the shoulders overhang.
/// Keep room to swing the legs: a wall behind it is not an open drop.
fn room_on_top(stone: &Stone, edge: Vec3, forward: Vec3, rules: &WalkRules) -> Option<f32> {
    let m = |v| rules.scale.metres(v);
    // Keep a margin beyond the toe where possible, then allow a close fit.
    let past = [0.09, 0.].into_iter().find_map(|margin| {
        (1_u8..)
            .map(|n| TRAVEL_M - FRONT_M - f32::from(n) * PLACE_STEP_M)
            .take_while(|&past| past > HEEL_M + margin)
            .chain([HEEL_M + margin])
            .find(|&past| {
                has_floor(stone, edge, forward, past + TOE_AHEAD_M + margin, rules)
                    && supports_boots(stone, edge + forward * m(past), forward, -HEEL_M, rules)
            })
    })?;
    // Swing clearance extends beyond the ankles, all the way to the end
    // of the stride. Sweep above that crest, even when the boots stop early.
    let crest = crest_height(stone, edge, forward, TRAVEL_M - FRONT_M, rules);
    let over = |past: f32| edge.with_y(crest + m(CLEAR_M)) + forward * m(past);
    let air = unobstructed(
        stone,
        over(past),
        over(TRAVEL_M - FRONT_M),
        rules.body(),
        rules,
    );
    air.then_some(past)
}

/// Where a body let down from over `exit` comes to stand. On level stone this
/// is `exit` itself; on a slope or a step it rests a little over the floor.
fn comes_down(stone: &Stone, exit: Vec3, floor: f32, rules: &WalkRules) -> Option<Vec3> {
    let m = |v| rules.scale.metres(v);
    if (exit.y - floor).abs() <= m(FIT_M) {
        return Some(exit);
    }
    let_down(stone, exit, floor, rules)
        .filter(|fall| !fall.met_wall)
        .map(|fall| fall.feet)
        .or_else(|| refuse(|| Refusal::NoFallToTheFloor))
}

/// The round foot meets the edge of the next tread up. A little to the side of
/// it the body comes down freely: where from, and where to.
fn beside_the_next_tread(
    stone: &Stone,
    exit: Vec3,
    floor: f32,
    rules: &WalkRules,
) -> Option<(Vec3, Vec3)> {
    let m = |v| rules.scale.metres(v);
    let aside = (let_down(stone, exit, floor, rules)?.feet - exit).with_y(0.);
    if aside.length() > m(TREAD_EDGE_M) {
        return None;
    }
    let beside = exit + aside + aside.normalize_or_zero() * m(FIT_M);
    comes_down(stone, beside, floor, rules).map(|landing| (beside, landing))
}

/// A fall from over `exit` that ends on a floor, whatever it brushes.
fn let_down(stone: &Stone, exit: Vec3, floor: f32, rules: &WalkRules) -> Option<Flown> {
    let across = exit + Vec3::Y * rules.scale.metres(CLEAR_M);
    let down = Vec3::Y * (floor - across.y - rules.scale.metres(0.10));
    stone
        .step_in_air(
            across,
            down * 60.,
            0.,
            1. / 60.,
            rules.body(),
            rules.limits(),
        )
        .filter(|fall| matches!(fall.support, Support::Floor { .. }) && !fall.met_roof)
}
