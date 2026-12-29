//! A raised edge in the installed western city. Run the same controller,
//! skin and grip as the metre fixtures at the actual city scale and root.
use super::*;
use crate::home::on_foot::{
    ground::{CityPins, Ground},
    walker::yaw_of,
};
use bevy::tasks::block_on;
use std::time::Instant;

#[test]
#[ignore = "opens R19 cells and the local trials of the surveyor, m04 and f03"]
fn catch_and_pull_onto_the_installed_western_wall() {
    let rules = WalkRules::trial();
    let cells = PathBuf::from(std::env::var_os("AETHERFALL_WALK_CELLS").unwrap());
    // Heights and corners are on the city's 1/128 unit mesh grid.
    let root = 1600.;
    let lip = Vec3::new(-258.47656, root + 9.53125, -51.47656);
    let at = lip.with_y(root + 2.8125) - Vec3::X * rules.scale.metres(0.35);
    let behind = lip + Vec3::X * rules.scale.metres(1.40);
    for source in [Source::Tidewarden, Source::Missing, Source::CityAdult] {
        let (mut app, _file) = loaded(source);
        let mesh = Soles::sample(app.world_mut(), f32::INFINITY);
        let mut ground =
            block_on(Ground::open(cells.clone(), CityPins::installed(), root)).unwrap();
        let start = Instant::now();
        while !ground.is_held_at(&[at, behind, at + Vec3::Z * 4., at - Vec3::Z * 4.]) {
            assert!(start.elapsed().as_secs() < 30, "waiting for western wall");
            ground.hold_around(at, Vec2::X);
            std::thread::yield_now();
        }
        let stone = Stone::City(ground);
        assert!(stone.is_clear(at, rules.body()) && !stone.is_in_deep_water(at, rules.limits()));
        let floor = stone.floor(at, 0.07, 0.07).unwrap();
        assert!((at.y - floor.0).abs() < 0.01);
        app.insert_resource(stone);
        {
            let mut walk = app.world_mut().resource_mut::<OnFoot>();
            walk.rules = rules;
            walk.walker.feet = at;
            walk.walker.facing = yaw_of(Vec2::X);
            assert!(walk.walker.balance.ready && walk.walker.has_climb);
        }
        let mut depth = 0_f32;
        let mut held = 0;
        for i in 0..225 {
            frame(
                &mut app,
                Steering {
                    jumps: i == 16,
                    forward: f32::from(i == 90),
                    ..default()
                },
            );
            let world = app.world();
            let walk = world.resource::<OnFoot>();
            held += usize::from(crate::home::on_foot::hanging(walk));
            if i >= 16 {
                for p in mesh.displayed(world).step_by(7) {
                    let inside = (p.x - lip.x).min(lip.y - p.y);
                    depth = depth.max(rules.scale.real(inside.max(at.y - p.y)));
                }
            }
        }
        let w = app.world().resource::<OnFoot>().walker;
        println!(
            "city grip {source:?} held {held} frames, depth {depth:.4} m, feet {:?}",
            w.feet
        );
        assert!(held > 25 && w.posture == Posture::Standing);
        assert!((w.feet.y - lip.y).abs() < 0.02 && w.feet.x > lip.x);
        assert!(depth < 0.035);
    }
}
