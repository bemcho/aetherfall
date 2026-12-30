//! What a handhold needs of the stone, whatever it is. Each hand looks for
//! its own face and its own top, from the top of the arm's reach down, so a
//! rounded lip has no single height or level to answer to. The finish is a
//! standing place found on the real surface beyond, or, where no top holds a
//! body, on the floor past the lip however far down.
use super::{grip::face_at, *};

/// The steepest a top may slope across the lip for a hand, for now 23 degrees: a
/// walkable one, up to 45, would let wild rock be climbed, which waits for the
/// owner's word (30/12/2026).
const HOLD_TOP_NORMAL_Y: f32 = 0.92;
/// A top that ends within this of the face, as a bar's or a coping's does, is
/// judged at its crest, looked for this often.
const HAND_LENGTH_M: f32 = 0.30;
const CREST_STEP_M: f32 = 0.01;
/// How far past the face plane a palm may rest: the length of a hand, in the
/// order tried. The last is for a bar thinner than the first.
const PALM_DEPTHS_M: [f32; 6] = [FIRST_PALM_M, 0.08, 0.12, 0.16, 0.20, 0.02];
pub(super) const FIRST_PALM_M: f32 = 0.048;
/// One hand may rest this much lower than the other: the elbows take it up.
pub(super) const HANDS_APART_M: f32 = 0.20;
/// The face is looked for this often, from the reach down, with a ball as wide
/// as the step, so that not even a thin bar goes unseen between two looks.
const FACE_STEP_M: f32 = 0.05;
/// And this far down, but never under the shins.
const FACE_DEPTH_M: f32 = 1.6;
const SHIN_M: f32 = 0.3;
/// How far below the lip the top may dip where the walker is to stand.
const DIP_M: f32 = 0.20;
/// A top is looked for from this far over the lip.
const LOOK_OVER_M: f32 = 0.40;
/// A top may rise this much behind the lip and still be climbed onto.
const BEHIND_RISE_M: f32 = 0.35;
/// Each boot's place beside the middle of the standing place.
const BOOT_ASIDE_M: f32 = 0.14;
/// The larger fitted sole extends 90 mm behind the ankle and 201 mm
/// ahead. Allow a little room at each end for the foot to settle.
const HEEL_M: f32 = 0.10;
const TOE_AHEAD_M: f32 = 0.21;
/// Standing places are tried this far apart, from the clip's own inward.
const PLACE_STEP_M: f32 = 0.05;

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

/// Where one palm rests: the first spot past the face, between the two
/// heights, that a walker could stand on and that nothing covers. A spot
/// that stands higher than any walkable slope would is another thing, such as
/// a rail over a wall, and is held instead. Also how far past the face it
/// lies, in real metres. `face` is at the column's feet, moved forward to the
/// face plane.
pub(super) fn palm(
    stone: &Stone,
    face: Vec3,
    forward: Vec3,
    (low_y, high_y): (f32, f32),
    side: f32,
    rules: &WalkRules,
) -> Option<(Vec3, f32)> {
    let m = |v| rules.scale.metres(v);
    let steepest = rules.limits().steepest_rad.cos();
    let mut sloped = None;
    let holds = PALM_DEPTHS_M.into_iter().filter_map(|depth| {
        let at = face + forward * m(depth);
        let (y, normal) = stone.floor(at.with_y(high_y), 0., high_y - low_y)?;
        if normal.y < steepest {
            sloped = Some(normal.y);
            return None;
        }
        // A floor found from inside the stone, or under a lid, holds no hand.
        let above = at.with_y(high_y + m(0.03));
        let open = stone.ball_way(above, at.with_y(y + m(0.015)), m(0.01)) >= 1.;
        open.then_some((at.with_y(y), depth, normal))
    });
    let slope = rules.limits().steepest_rad.tan();
    holds
        .reduce(|held, next| {
            let another = next.0.y - held.0.y > m((next.1 - held.1).abs()) * slope;
            if another { next } else { held }
        })
        .or_else(|| {
            refuse(|| match sloped {
                Some(normal_y) => Refusal::SlopedTop { normal_y },
                None => Refusal::NoPalmTop { side },
            })
        })
        .and_then(|(palm, depth, normal)| {
            let crest = crest_of_a_narrow_top(stone, face, forward, (low_y, high_y), rules);
            let upright = upright_across_the_lip(crest.unwrap_or(normal), forward);
            if upright < HOLD_TOP_NORMAL_Y {
                return refuse(|| Refusal::SlopedTop { normal_y: upright });
            }
            Some((palm, depth))
        })
}

/// How level a top is across the lip, one for level. A slope along the lip, as
/// a stair rail's, does not count.
fn upright_across_the_lip(normal: Vec3, forward: Vec3) -> f32 {
    normal.y / normal.y.hypot(normal.dot(forward))
}

/// The normal at the highest spot of a top no longer than a hand: its crest is
/// what the hand closes over. None where the stone goes on.
fn crest_of_a_narrow_top(
    stone: &Stone,
    face: Vec3,
    forward: Vec3,
    (low_y, high_y): (f32, f32),
    rules: &WalkRules,
) -> Option<Vec3> {
    let m = |v| rules.scale.metres(v);
    let floor =
        |past: f32, down: f32| stone.floor((face + forward * m(past)).with_y(high_y), 0., down);
    let looks = (HAND_LENGTH_M / CREST_STEP_M).round() as u16;
    let (crest, normal) = (1..looks)
        .filter_map(|n| floor(f32::from(n) * CREST_STEP_M, high_y - low_y))
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    floor(HAND_LENGTH_M, high_y - crest + m(DIP_M))
        .is_none()
        .then_some(normal)
}

/// Where the walker goes once the arms have it: `exit` is over the standing
/// place at the height the body crosses at, `landing` where it stands.
pub(super) struct Finish {
    pub(super) exit: Vec3,
    pub(super) landing: Vec3,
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
    standing_place(stone, edge, forward, (past, down), rules)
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
    let real = |v| rules.scale.real(v);
    let steepest = rules.limits().steepest_rad.cos();
    let top = |at: Vec3, down: f32| {
        stone.floor(
            at.with_y(edge.y + m(LOOK_OVER_M)),
            0.,
            m(LOOK_OVER_M) + down,
        )
    };
    let far = edge + forward * m(past);
    let (floor, normal) = top(far, m(down)).or_else(|| refuse(|| Refusal::NoFloorPastTheLip))?;
    if normal.y < steepest {
        return refuse(|| Refusal::SteepExit { normal_y: normal.y });
    }
    // The body crosses over the highest stone between the lip and there.
    let side = Vec3::Y.cross(forward);
    let looks = (past / PROBE_M).ceil() as u16;
    let crest = (0..=looks)
        .flat_map(|n| [-0.2, 0., 0.2].map(|aside| (n, aside)))
        .filter_map(|(n, aside)| {
            let along = m(past * f32::from(n) / f32::from(looks));
            top(edge + forward * along + side * m(aside), 0.).map(|(y, _)| y)
        })
        .fold(edge.y, f32::max);
    if crest - edge.y > m(BEHIND_RISE_M) {
        return refuse(|| Refusal::TallerPastTheLip {
            by_m: real(crest - edge.y),
        });
    }
    let exit = far.with_y(crest);
    // A floor found behind a wall is no place: it cannot be reached.
    let lift = Vec3::Y * m(CLEAR_M);
    let way = unobstructed(
        stone,
        edge.with_y(crest) + lift,
        exit + lift,
        rules.body(),
        rules,
    );
    if !require(way, || Refusal::NoPull {
        part: "stone across the top",
    }) {
        return None;
    }
    let landing = comes_down(stone, exit, floor, rules)?;
    for aside in [-BOOT_ASIDE_M, BOOT_ASIDE_M] {
        let boot = landing + side * m(aside);
        let held = stone
            .floor(boot, m(DIP_M), m(DIP_M))
            .is_some_and(|(_, normal)| normal.y >= steepest);
        if !require(held, || Refusal::NoBootSpot { side: aside }) {
            return None;
        }
    }
    Some(Finish { exit, landing })
}

/// Whether there is a floor `past` the lip, no lower than a dip under it.
fn has_floor(stone: &Stone, edge: Vec3, forward: Vec3, past: f32, rules: &WalkRules) -> bool {
    let m = |v| rules.scale.metres(v);
    let high = (edge + forward * m(past)).with_y(edge.y + m(LOOK_OVER_M));
    stone.floor(high, 0., m(LOOK_OVER_M + DIP_M)).is_some()
}

/// A short coping can carry both soles even if the shoulders overhang.
/// Keep room to swing the legs: a wall behind it is not an open drop.
fn room_on_top(stone: &Stone, edge: Vec3, forward: Vec3, rules: &WalkRules) -> Option<f32> {
    let m = |v| rules.scale.metres(v);
    let side = Vec3::Y.cross(forward);
    let held = |past: f32| {
        let at = edge + forward * m(past);
        [-BOOT_ASIDE_M, BOOT_ASIDE_M].into_iter().all(|aside| {
            let boot = at + side * m(aside);
            [-HEEL_M, 0., 0.11, TOE_AHEAD_M].into_iter().all(|along| {
                stone
                    .floor(boot + forward * m(along), m(FIT_M), m(FIT_M))
                    .is_some_and(|(_, normal)| normal.y >= rules.limits().steepest_rad.cos())
            })
        })
    };
    // Keep a margin beyond the toe where possible, then allow a close fit.
    let past = [0.09, 0.].into_iter().find_map(|margin| {
        (1_u8..)
            .map(|n| TRAVEL_M - FRONT_M - f32::from(n) * PLACE_STEP_M)
            .take_while(|&past| past > HEEL_M + margin)
            .chain([HEEL_M + margin])
            .find(|&past| {
                has_floor(stone, edge, forward, past + TOE_AHEAD_M + margin, rules) && held(past)
            })
    })?;
    let over = |past: f32| edge + forward * m(past) + Vec3::Y * m(CLEAR_M);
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
    let across = exit + Vec3::Y * m(CLEAR_M);
    let down = Vec3::Y * (floor - across.y - m(0.10));
    let fall = stone.step_in_air(
        across,
        down * 60.,
        0.,
        1. / 60.,
        rules.body(),
        rules.limits(),
    );
    fall.filter(|fall| {
        matches!(fall.support, Support::Floor { .. }) && !fall.met_wall && !fall.met_roof
    })
    .map(|fall| fall.feet)
    .or_else(|| refuse(|| Refusal::NoFallToTheFloor))
}
