//! The clock of the house's great gate. It opens by itself when the walker comes near and shuts
//! once they have been away for a moment. The solid copy knows only its frame. An open gate stops
//! nobody; the shut one stops an eye, and a body while the house behind it is not there.

use bevy::prelude::*;

use super::indoors::LOBBY_NORTH;
use crate::home::look_out::RootBox;

/// The gateway's floor between its jambs, from the city's root.
pub(super) const GATEWAY: Segment3d = Segment3d {
    vertices: [Vec3::new(-8.05, 57., -9.2), Vec3::new(12.05, 57., -9.2)],
};
const HEIGHT: f32 = 28.7;
/// How far over the last view past the lobby an eye rises before it counts as high, a real metre.
/// It is low again only in that view, so that an eye at the limit does not flicker.
const HIGH_FROM: f32 = 3.;
/// From the glass to the front of the handles.
const HALF_DEPTH: f32 = 1.6;

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
pub(super) fn closed_solid() -> (Vec3, Vec3) {
    let [west, east] = GATEWAY.vertices;
    (
        GATEWAY.center() + Vec3::Y * (0.5 * HEIGHT),
        Vec3::new(east.x - west.x, HEIGHT, 2. * HALF_DEPTH),
    )
}
/// How far the box of the opening reaches past the leaves' frame. The stone round it is the city's
/// and the rooms' models, not this frame: a sky drawn that need not be costs one picture's time, a
/// sky that is missing beside a jamb is seen.
const OPENING_MARGIN: f32 = 2.;

/// How near the walker comes, in real metres, before the gate opens.
const OPENS_WITHIN_M: f32 = 5.;
/// Farther away than this they have left it. Between the two the gate goes on as it was.
const LEFT_BEYOND_M: f32 = 6.;
const WAITS_S: f32 = 2.;
const SWING_S: f32 = 1.5;
/// From this share of their way on opening leaves stand aside for an eye.
const ASIDE: f32 = 0.5;
/// Inwards, round each leaf's hinge.
const WIDE_OPEN_DEG: f32 = 88.;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Gate {
    /// 0 shut, 1 wide open.
    swung: f32,
    opening: bool,
    away_s: f32,
}

impl Gate {
    pub(super) fn step(&mut self, walker_m: f32, seconds: f32) {
        if walker_m <= OPENS_WITHIN_M {
            self.opening = true;
        }
        if walker_m > LEFT_BEYOND_M {
            self.away_s += seconds;
            self.opening &= self.away_s < WAITS_S;
        } else {
            self.away_s = 0.;
        }
        let way = if self.opening { seconds } else { -seconds };
        self.swung = (self.swung + way / SWING_S).clamp(0., 1.);
    }

    /// How much of an eye's way beyond the leaves they take from it: 0 none, 1 all. Closing leaves
    /// bring the eye out little by little, before they meet.
    pub(super) fn holds_an_eye(self) -> f32 {
        if self.opening {
            f32::from(self.swung < ASIDE)
        } else {
            ((1. - self.swung) / (1. - ASIDE)).min(1.)
        }
    }

    pub(super) fn is_shut(self) -> bool {
        self.swung == 0.
    }

    #[cfg(test)]
    pub(super) fn wide_open_rad() -> f32 {
        WIDE_OPEN_DEG.to_radians()
    }

    /// How far each leaf is turned. It starts and stops softly.
    pub(super) fn turn_rad(self) -> f32 {
        let soft = self.swung * self.swung * (3. - 2. * self.swung);
        soft * WIDE_OPEN_DEG.to_radians()
    }
}

/// The gateway as a box to look out through. The leaves are of clear glass, so it is the same open
/// and shut.
pub(super) fn opening() -> RootBox {
    let [west, east] = GATEWAY.vertices;
    let leaves = RootBox {
        low: west - Vec3::Z * HALF_DEPTH,
        high: east + Vec3::new(0., HEIGHT, HALF_DEPTH),
    };
    leaves.grown(OPENING_MARGIN)
}

/// Whether an eye outdoors stands so high that, through the gateway and the panes beside it, it
/// meets nothing behind the lobby.
/// True as well of a low eye north of the lobby, which has no view through the front.
pub(super) fn is_eye_high(eye: Vec3, was_high: bool) -> bool {
    over_the_last_view_past_the_lobby(eye) > if was_high { 0. } else { HIGH_FROM }
}

/// How far `eye` stands over the plane from the gateway's top to the foot of the lobby's far wall.
/// Whoever looks from over it through the front meets the lobby's floor.
fn over_the_last_view_past_the_lobby(eye: Vec3) -> f32 {
    let top = GATEWAY.center().with_y(opening().high.y);
    let foot = GATEWAY.center().with_z(LOBBY_NORTH);
    let down = foot - top;
    (eye - top).dot(Vec3::new(0., -down.z, down.y).normalize())
}

/// How far a ball gets from `from` toward `to` before the shut leaves stop it, as a share of the
/// way. Both places count from the city's root.
pub(super) fn way_before_the_leaves(from: Vec3, to: Vec3, radius: f32) -> f32 {
    let [west, east] = GATEWAY.vertices;
    let side = (from.z - west.z).signum();
    let gap = |at: Vec3| (at.z - west.z) * side - HALF_DEPTH - radius;
    let (before, after) = (gap(from), gap(to));
    if after >= before.min(0.) {
        return 1.;
    }
    let share = before.max(0.) / (before - after);
    let at = from.lerp(to, share);
    if (west.x..=east.x).contains(&at.x) && at.y < west.y + HEIGHT {
        share
    } else {
        1.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_opening_holds_the_whole_gateway_with_room_to_spare() {
        let RootBox { low, high } = opening();
        let [west, east] = GATEWAY.vertices;
        assert!(low.x < west.x && high.x > east.x, "{low} {high}");
        assert!(low.y < west.y && high.y > west.y + HEIGHT, "{low} {high}");
        assert!(low.z < west.z - HALF_DEPTH && high.z > west.z + HALF_DEPTH);
    }

    /// Fails if the limit lies so low that an eye over it still sees past the lobby.
    #[test]
    fn a_high_eye_meets_the_lobbys_floor_through_every_part_of_the_front() {
        let top = GATEWAY.center().with_y(opening().high.y);
        for away in [0.5, 3., 30., 300., 900.] {
            let eye_at = |height: f32| top + Vec3::new(0., height, away);
            let height = (0..20_000)
                .map(|step| step as f32 * 0.1)
                .find(|&height| is_eye_high(eye_at(height), true))
                .expect("some eye is high");
            for east in [-34., 0., 34.] {
                for through_y in [57.5, 70., top.y] {
                    let through = Vec3::new(top.x + east, through_y, top.z);
                    let way = through - eye_at(height);
                    let floor = through + way * ((through_y - GATEWAY.center().y) / -way.y);
                    assert!(floor.z > LOBBY_NORTH, "{away} {east} {through_y}: {floor}");
                }
            }
        }
    }

    #[test]
    fn an_eye_that_can_see_past_the_lobby_is_not_high() {
        for eye in [
            Vec3::new(2., 62., 13.),
            Vec3::new(2., 95., 30.),
            Vec3::new(40., 200., 130.),
        ] {
            assert!(!is_eye_high(eye, false) && !is_eye_high(eye, true), "{eye}");
        }
    }

    /// Fails without the gap: the eye trembles by less than it at every height on the way.
    #[test]
    fn an_eye_that_trembles_while_it_rises_and_falls_crosses_the_limit_once_each_way() {
        let rising = (0..400).map(|step| step as f32 * 0.25);
        let falling = rising.clone().rev();
        let mut high = false;
        let mut turns = Vec::new();
        for (step, height) in rising.chain(falling).enumerate() {
            let trembles = if step % 2 == 0 { 0.6 } else { -0.6 };
            let now = is_eye_high(Vec3::new(2., 60. + height + trembles, 5.), high);
            if now != high {
                turns.push(now);
            }
            high = now;
        }
        assert_eq!(turns, [true, false]);
    }

    #[test]
    fn the_shut_leaves_stop_a_ball_from_either_side() {
        let at = |z| Vec3::new(2., 60., z);
        for (from, to, stands_at) in [(0., -20., -7.3), (-20., 0., -11.1)] {
            let share = way_before_the_leaves(at(from), at(to), 0.3);
            assert!((at(from).lerp(at(to), share).z - stands_at).abs() < 1e-4);
        }
    }

    #[test]
    fn the_leaves_hold_nobody_who_goes_away_or_past_them() {
        let p = Vec3::new;
        for (from, to) in [
            (p(2., 60., -7.4), p(2., 60., 5.)),
            (p(2., 60., -11.), p(2., 60., -20.)),
            (p(2., 60., 5.), p(2., 60., 0.)),
            (p(-20., 60., 0.), p(-20., 60., -20.)),
            (p(2., 95., 0.), p(2., 95., -20.)),
        ] {
            assert_eq!(way_before_the_leaves(from, to, 0.3), 1., "{from} to {to}");
        }
        let touching = way_before_the_leaves(p(2., 60., -7.4), p(2., 60., -9.), 0.3);
        assert_eq!(touching, 0.);
    }

    /// Twenty pictures a second, for `seconds`.
    fn stand(gate: &mut Gate, walker_m: f32, seconds: f32) {
        for _ in 0..(seconds * 20.).round() as u32 {
            gate.step(walker_m, 0.05);
        }
    }

    fn open() -> Gate {
        let mut gate = Gate::default();
        stand(&mut gate, 4., 2.);
        gate
    }

    #[test]
    fn it_stays_shut_for_somebody_who_only_passes() {
        let mut gate = Gate::default();
        stand(&mut gate, 5.5, 60.);
        assert!(gate.is_shut());
        assert_eq!(gate.turn_rad(), 0.);
    }

    #[test]
    fn it_is_wide_open_before_a_walker_from_five_metres_arrives() {
        let mut gate = Gate::default();
        let (mut away_m, walk_m_s) = (5., 1.4);
        while away_m > 1.5 {
            away_m -= walk_m_s * 0.05;
            gate.step(away_m, 0.05);
        }
        assert_eq!(gate.turn_rad(), WIDE_OPEN_DEG.to_radians());
    }

    #[test]
    fn it_waits_two_seconds_before_it_shuts() {
        let mut gate = open();
        stand(&mut gate, 6.5, 1.9);
        assert_eq!(gate.turn_rad(), WIDE_OPEN_DEG.to_radians());
        stand(&mut gate, 6.5, 0.2 + SWING_S);
        assert!(gate.is_shut());
    }

    #[test]
    fn an_eye_waits_for_the_leaves_and_is_out_again_before_they_meet() {
        let mut gate = Gate::default();
        assert_eq!(gate.holds_an_eye(), 1.);
        stand(&mut gate, 4., 0.4);
        assert_eq!(gate.holds_an_eye(), 1.);
        stand(&mut gate, 4., 0.6);
        assert_eq!(gate.holds_an_eye(), 0.);

        let mut gate = open();
        stand(&mut gate, 6.5, WAITS_S - 0.1);
        let mut held = gate.holds_an_eye();
        assert_eq!(held, 0.);
        while held < 1. {
            gate.step(6.5, 0.05);
            let now = gate.holds_an_eye();
            assert!(now >= held && now - held < 0.1, "from {held} to {now}");
            held = now;
        }
        assert!(gate.turn_rad() > 0.4 * WIDE_OPEN_DEG.to_radians());
    }

    #[test]
    fn it_stays_open_between_the_two_distances() {
        let mut gate = open();
        stand(&mut gate, 5.5, 60.);
        assert_eq!(gate.turn_rad(), WIDE_OPEN_DEG.to_radians());
    }

    #[test]
    fn it_opens_again_while_it_shuts() {
        let mut gate = open();
        stand(&mut gate, 7., 2.5);
        let half = gate.turn_rad();
        assert!(half > 0. && half < WIDE_OPEN_DEG.to_radians());
        stand(&mut gate, 4., 0.1);
        assert!(gate.turn_rad() > half);
    }

    #[test]
    fn a_step_back_and_forth_does_not_add_up_to_an_absence() {
        let mut gate = open();
        for _ in 0..10 {
            stand(&mut gate, 6.5, 1.);
            stand(&mut gate, 5.5, 0.1);
        }
        assert_eq!(gate.turn_rad(), WIDE_OPEN_DEG.to_radians());
    }
}
