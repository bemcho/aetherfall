use super::*;
use crate::home::walkers::life::Foot::{Left, Right};

#[test]
fn one_metre_and_a_half_makes_two_steps_left_then_right() {
    let marks = WalkRules::trial().foot_plants.walk;
    // Measure a walk beginning at right support. The starting foot is already down.
    let steps: Vec<_> = plants(marks[1], 1.5 / 1.35, marks).collect();
    assert_eq!(steps, [Left, Right]);
}

#[test]
fn a_long_picture_makes_each_step_once_even_across_the_seam() {
    let marks = [0.125, 0.625];
    assert_eq!(plants(0.55, 0.8, marks).collect::<Vec<_>>(), [Right, Left]);
    assert_eq!(plants(0.625, 0.5, marks).collect::<Vec<_>>(), [Left]);
    assert_eq!(plants(0.125, -0.5, marks).collect::<Vec<_>>(), [Right]);
    assert_eq!(plants(0.125, 0., marks).count(), 0);
    for hz in [20, 60, 144] {
        let slow: Vec<_> = (0..hz)
            .flat_map(|frame| {
                let phase = frame as f32 / hz as f32;
                let end = (frame + 1) as f32 / hz as f32;
                plants(phase, end - phase, marks)
            })
            .collect();
        assert_eq!(slow, [Left, Right], "{hz} Hz");
    }
}

#[test]
fn a_stair_sounds_like_a_stair_up_and_down() {
    let mut tread = Tread::default();
    let here = Vec3::new(0., 36., 84.);
    assert_eq!(tread.surface(here, 3.), Ground::Paving);
    assert_eq!(tread.surface(here + Vec3::Y * 0.51, 3.), Ground::Stairs);
    assert_eq!(tread.surface(here, 3.), Ground::Stairs);
    assert_eq!(tread.surface(here + Vec3::Y * 0.02, 3.), Ground::Paving);
}

#[test]
fn confirmed_uneven_grass_is_not_a_stone_stair() {
    let mut tread = Tread::default();
    // West court, row 0, columns 81 and 89. Both bin centres are on turf.
    let low = Vec3::new(-75.625, 1222. / 128., 160.125);
    let high = Vec3::new(-73.625, 1236. / 128., 160.125);
    assert_eq!(tread.surface(low, 3.), Ground::Grass);
    assert_eq!(tread.surface(high, 3.), Ground::Grass);
    assert_eq!(tread.surface(low, 3.), Ground::Grass);
}

#[test]
fn changing_between_a_walk_and_run_keeps_the_feet_alternating() {
    for hz in [20, 60, 144] {
        let dt = 1. / hz as f32;
        for start in 0..20 {
            for first in [0_f32, 1.] {
                let mut walk = OnFoot::at(Vec3::ZERO, Vec2::NEG_Y);
                let mut steps = Personal::default();
                let mut out = Vec::new();
                let (mut phase, mut run) = (start as f32 / 20., first);
                steps.follow(&walk, Some((phase, run)), Vec3::ZERO, &mut out);
                for frame in 0..3 * hz {
                    let target = if frame < hz * 3 / 5 {
                        first
                    } else {
                        1. - first
                    };
                    let blend = dt / 0.15;
                    run += (target - run).clamp(-blend, blend);
                    let length = 1.35_f32.lerp(4.49, run);
                    let moved = 1.4_f32.lerp(4.5, run) * dt;
                    phase = (phase + moved / length).fract();
                    walk.walker.walked_m += moved;
                    steps.follow(&walk, Some((phase, run)), Vec3::ZERO, &mut out);
                }
                let sides = out.iter().map(|c| c.at.x.signum()).collect::<Vec<_>>();
                assert!((5..=7).contains(&out.len()), "{sides:?}");
                assert!(
                    sides.windows(2).all(|pair| pair[0] != pair[1]),
                    "{hz} Hz, phase {start}/20, run share {first}: {sides:?}"
                );
            }
        }
    }
}

#[test]
fn adjacent_court_materials_need_their_actual_height() {
    for (x, y, z, ground) in [
        (-81.4863, 9.655451, 176.5137, Ground::Grass),
        (-80.4863, 9.706303, 176.5137, Ground::Earth),
        (80.5137, 9.655981, 177.5137, Ground::Grass),
        (80.5137, 9.725369, 178.5137, Ground::Earth),
    ] {
        let at = Vec3::new(x, y, z);
        assert_eq!(surface_at(at), ground);
        assert_eq!(surface_at(at + Vec3::Y), Ground::Paving);
        assert_eq!(surface_at(at - Vec3::Y), Ground::Paving);
    }
    assert_eq!(surface_at(Vec3::new(200.51, 0.90, 149.51)), Ground::Paving);
}

#[test]
fn no_take_twice_in_a_row_and_all_clips_are_used() {
    let mut sources = Assets::<AudioSource>::default();
    let mut bank = Bank::new(&mut sources);
    for kind in [Ground::Paving, Ground::Stairs, Ground::Grass, Ground::Earth] {
        let mut last = None;
        let mut used = std::collections::BTreeSet::new();
        for _ in 0..120 {
            let (clip, speed) = bank.step(kind);
            assert_ne!(last, Some(clip.id()));
            assert!((0.98..=1.02).contains(&speed));
            let bytes = &sources.get(&clip).unwrap().bytes;
            assert!(bytes.starts_with(b"OggS"));
            used.insert(clip.id());
            last = Some(clip.id());
        }
        assert_eq!(
            used.len(),
            if matches!(kind, Ground::Grass | Ground::Paving) {
                6
            } else {
                8
            }
        );
    }
}

#[test]
fn no_sound_spawns_nothing() {
    let mut app = App::new();
    app.init_resource::<Assets<AudioSource>>();
    add(&mut app, true);
    assert!(!app.world().contains_resource::<Bank>());
    assert!(app.world().resource::<Assets<AudioSource>>().is_empty());
    let mut headless = App::new();
    add(&mut headless, false);
    assert!(!headless.world().contains_resource::<Bank>());
}

#[test]
fn against_a_wall_it_is_quiet_and_a_new_figure_does_not_inherit_steps() {
    let mut walk = OnFoot::at(Vec3::ZERO, Vec2::NEG_Y);
    let mut player = Personal::default();
    let mut out = Vec::new();
    for (before, distance) in [(0., 0.), (0.25, 0.), (0.75, 0.)] {
        walk.walker.walked_m = distance;
        player.follow(&walk, Some((before, 0.)), Vec3::ZERO, &mut out);
    }
    assert!(out.is_empty());
    walk.walker.walked_m = 0.5;
    player.follow(&walk, Some((0.1, 0.)), Vec3::ZERO, &mut out);
    assert_eq!(out.len(), 1);
    assert!(out[0].at.x < 0.);
    walk.figure = World::new().spawn_empty().id();
    walk.walker.walked_m = 2.;
    player.follow(&walk, Some((0.65, 0.)), Vec3::ZERO, &mut out);
    assert_eq!(out.len(), 1);
}

#[test]
fn jump_and_walk_off_have_one_impact_and_no_airborne_steps() {
    use super::super::{jump::Jump, walker::Posture};
    for jumped in [true, false] {
        let mut walk = OnFoot::at(Vec3::ZERO, Vec2::NEG_Y);
        let mut player = Personal::default();
        let mut out = Vec::new();
        player.follow(&walk, Some((0., 0.)), Vec3::ZERO, &mut out);
        let jump = if jumped {
            Jump::new(Vec3::ZERO, Vec2::NEG_Y, Vec2::NEG_Y, &walk.rules)
        } else {
            Jump::fall(Vec3::ZERO, Vec2::NEG_Y, &walk.rules)
        };
        walk.walker.posture = Posture::InTheAir(jump);
        walk.walker.flown_up_m = if jumped { 0.1 } else { 0. };
        for i in 1..10 {
            walk.walker.walked_m += 0.2;
            player.follow(&walk, Some((i as f32 * 0.1, 0.)), Vec3::ZERO, &mut out);
        }
        assert_eq!(out.len(), usize::from(jumped));
        walk.walker.feet.y -= walk.rules.scale.metres(5.);
        walk.walker.posture = Posture::Standing;
        player.follow(&walk, Some((0.2, 0.)), Vec3::ZERO, &mut out);
        assert_eq!(out.len(), usize::from(jumped) + 1);
        assert!(out.last().unwrap().gain >= 1.);
    }
}

#[test]
fn the_player_has_room_in_a_crowd_and_distance_fades_residents() {
    let mut budget = Budget::default();
    for _ in 0..2 {
        assert!(budget.reserve(Source::Neighbour));
    }
    assert!(!budget.reserve(Source::Neighbour));
    for _ in 0..2 {
        assert!(budget.reserve(Source::Player));
    }
    assert!(!budget.reserve(Source::Player));
    let ear = Listener {
        focus: Vec3::ZERO,
        unit: 3.,
        zoom_m: 0.,
    };
    assert_eq!(ear.gain(Vec3::Z, Source::Player), 1.);
    assert_eq!(ear.gain(Vec3::Z * 48., Source::Neighbour), 0.);
    assert!(ear.gain(Vec3::Z * 16., Source::Neighbour) < ear.gain(Vec3::Z, Source::Neighbour));
    let high = Listener { zoom_m: 50., ..ear };
    assert_eq!(high.gain(Vec3::Z, Source::Conversation), 0.);
    assert!((high.gain(Vec3::Z, Source::Player) - 0.708).abs() < 0.001);
}
