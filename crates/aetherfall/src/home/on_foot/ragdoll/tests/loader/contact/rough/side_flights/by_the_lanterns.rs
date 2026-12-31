//! Where the two railings outward from the great stair's lowest lanterns stood until R26, at south
//! 272.65. The surveyor walks through. 4.4 real metres north the paving ends over a planted bed.
use super::*;

/// Places along both railings, in city units to the east.
const PLACES: [f32; 8] = [-16.5, -15.2, -13.6, -12.2, 16.2, 18.6, 20.7, 22.5];

/// On either side of where the railings stood, in city units to the south.
const NORTH_OF_THEM: f32 = 262.;
const SOUTH_OF_THEM: f32 = 276.;

/// How far a straight walk may be pushed east or west, in city units.
const ASIDE: f32 = 0.3;

/// In the bed, before the edge of the paving: where a walk and where a run up to it begin.
const WALK_FROM: f32 = 257.8;
const RUN_FROM: f32 = 256.6;

/// Where the hands catch the edge and do not pull up from a walk. A run gets over.
const HANGS_AT_THE_BED: [f32; 2] = [-16.5, 22.5];

/// A little over the ground.
fn place(east: f32, south: f32) -> Vec3 {
    Vec3::new(east, ROOT + 2., south)
}

#[test]
#[ignore = "opens the private R26 cells and the surveyor"]
fn the_surveyor_walks_through_where_the_lantern_railings_stood() {
    let mut stairs = OnTheStairs::open();
    for east in PLACES {
        for rate in [20_u16, 60, 144] {
            for (from, to) in [
                (SOUTH_OF_THEM, NORTH_OF_THEM),
                (NORTH_OF_THEM, SOUTH_OF_THEM),
            ] {
                let heading = Vec2::Y * (to - from).signum();
                let start = stairs.standing_at(place(east, from), heading);
                let end = start.feet.with_z(to);
                let off = stairs.walk_past(start, end, rate) - end;
                assert!(off.z * heading.y >= 0., "{east} at {rate} Hz: {off}");
                assert!(off.y.abs() < 0.3, "{east} at {rate} Hz: {off}");
                assert!(off.x.abs() < ASIDE, "{east} at {rate} Hz: {off}");
            }
        }
    }
}

#[test]
#[ignore = "opens the private R26 cells and the surveyor"]
fn space_takes_the_surveyor_back_up_from_the_bed_by_the_lanterns() {
    let mut stairs = OnTheStairs::open();
    for east in PLACES {
        let walked =
            after_four_seconds(&mut stairs, place(east, WALK_FROM), Keys::SpaceWhileWalking);
        if HANGS_AT_THE_BED.contains(&east) {
            assert!(matches!(walked.posture, Posture::Climbing(_)), "{east}");
        } else {
            assert_up_on_the_paving(&walked, east);
        }
        let ran = after_four_seconds(&mut stairs, place(east, RUN_FROM), Keys::SpaceAtARun);
        assert_up_on_the_paving(&ran, east);
    }
}

/// The surveyor after four seconds of these keys, facing down the map to the paving.
fn after_four_seconds(stairs: &mut OnTheStairs, from: Vec3, keys: Keys) -> Walker {
    let mut walker = stairs.standing_at(from, Vec2::Y);
    let yaw = walker.facing;
    for frame in 0..240 {
        stairs.step(&mut walker, keys.at(frame), yaw, FRAME_S);
    }
    walker
}

fn assert_up_on_the_paving(walker: &Walker, east: f32) {
    assert_eq!(walker.posture, Posture::Standing, "{east}: {}", walker.feet);
    assert!(walker.feet.z > NORTH_OF_THEM, "{east}: {}", walker.feet);
}
