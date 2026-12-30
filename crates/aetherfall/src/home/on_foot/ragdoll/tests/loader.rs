//! Real asset-server and animation-graph handoff without a display or renderer.
//! Exercise the installed surveyor first, then the same request with a bad primary
//! source. Loading must bind exactly one live player in either case.
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use bevy::{
    animation::AnimationPlugin,
    asset::{
        AssetApp, AssetPlugin,
        io::{
            AssetSourceBuilder,
            file::FileAssetReader,
            memory::{Dir, MemoryAssetReader},
        },
    },
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfPlugin},
    image::{CompressedImageFormatSupport, CompressedImageFormats, ImageLoader},
    mesh::MeshPlugin,
    time::TimeUpdateStrategy,
    world_serialization::WorldSerializationPlugin,
};

use super::*;
use crate::home::on_foot::{city, figure};
use bevy::ecs::system::RunSystemOnce;

mod contact;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Tidewarden,
    CityAdult,
    Missing,
    WrongRig,
}

/// Taking OnFoot out with resource_scope reinserts it at a fresh change
/// tick and can start the loader again. Drive it like the ordinary systems.
fn assert_bound_once(app: &mut App) {
    use bevy::mesh::skinning::SkinnedMesh;
    let world = app.world_mut();
    let actor = world.resource::<OnFoot>().figure;
    let mut skeletons = world.query_filtered::<&SkinnedMesh, With<figure::FigureSkin>>();
    let visible = skeletons
        .single(world)
        .expect("one visible actor throughout");
    let skin = world.get::<Skin>(actor).unwrap();
    assert_eq!(visible.joints.len(), skin.nodes.len());
    assert!(skin.nodes.iter().all(|e| visible.joints.contains(e)));
    assert_eq!(world.query::<&figure::Gait>().iter(world).count(), 1);
}

fn loaded(source: Source) -> (App, Handle<Gltf>) {
    let dir = figure::tidewarden_folder().expect("installed Tidewarden surveyor");
    let cells = std::env::var_os("AETHERFALL_WALK_CELLS")
        .map(PathBuf::from)
        .or_else(|| city::walk_folder().map(|d| d.join("cells")))
        .expect("walk/cells");
    let figures = cells.parent().unwrap().join("figures");
    if std::env::var_os("AETHERFALL_RAGDOLL_DIR").is_none() {
        assert_eq!(dir, figures, "use the surveyor shipped with this city");
    }
    let mut app = App::new();
    let fallback = figures.join("m04-moves.glb");
    app.register_asset_source(
        "figures",
        AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(&figures))),
    );
    if source == Source::Tidewarden {
        figure::register_tidewarden(&mut app);
    } else {
        let empty = Dir::default();
        if source == Source::WrongRig {
            // A well-formed file with a different set of required clips must
            // follow the same fallback path as a missing primary.
            empty.insert_asset(
                std::path::Path::new("Tidewarden-Bevy.glb"),
                std::fs::read(fallback).unwrap(),
            );
        }
        app.register_asset_source(
            "walk-trial",
            AssetSourceBuilder::new(move || {
                Box::new(MemoryAssetReader {
                    root: empty.clone(),
                })
            }),
        );
    }
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin {
            file_path: format!("{}/../../assets", env!("CARGO_MANIFEST_DIR")),
            ..default()
        },
        WorldSerializationPlugin,
        MeshPlugin,
        AnimationPlugin,
        GltfPlugin::default(),
    ))
    .insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC))
    .init_asset::<Image>()
    .init_asset::<StandardMaterial>()
    .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1. / 60.,
    )));
    figure::add(&mut app);
    app.world_mut().remove_resource::<figure::WalkerSkin>();
    if source == Source::CityAdult {
        app.insert_resource(figure::WalkerSkin("f03".into()));
    }
    add(&mut app);
    let figure = app
        .world_mut()
        .spawn((
            Transform::from_scale(Vec3::splat(3.)),
            Visibility::default(),
        ))
        .id();
    let mut walk = OnFoot::at(Vec3::ZERO, Vec2::ZERO);
    walk.figure = figure;
    walk.active = true;
    app.insert_resource(walk).insert_resource(square());
    app.finish();
    app.cleanup();
    // Keep the source primitive and its material alive after Loading is removed.
    // Matching the spawned mesh below proves which of the two sources won.
    let path = if source == Source::Tidewarden {
        "walk-trial://Tidewarden-Bevy.glb"
    } else if source == Source::CityAdult {
        "models/residents/f03.glb"
    } else {
        "figures://m04-moves.glb"
    };
    let file = app.world().resource::<AssetServer>().load::<Gltf>(path);
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        app.update();
        if app.world().resource::<OnFoot>().walker.balance.ready {
            break;
        }
        assert!(Instant::now() < until, "timed out waiting for {source:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
    for _ in 0..5 {
        app.update();
    }
    (app, file)
}

#[test]
#[ignore = "uses the installed surveyor and the installed fallback"]
fn pausing_during_a_stumble_keeps_the_weight_on_the_same_leg() {
    for source in [Source::Tidewarden, Source::Missing] {
        let (mut app, _file) = loaded(source);
        let walk = app.world().resource::<OnFoot>();
        let spine = app.world().get::<Skin>(walk.figure).unwrap().nodes[1];
        let upright = app.world().get::<Transform>(spine).unwrap().rotation;
        app.world_mut().resource_mut::<OnFoot>().walker.balance.lean = Vec2::X * 0.20;
        app.update();
        let tilted = *app.world().get::<Transform>(spine).unwrap();
        assert!(upright.angle_between(tilted.rotation) > 0.1);
        app.world_mut().resource_mut::<OnFoot>().active = false;
        for _ in 0..5 {
            app.update();
            assert_eq!(
                app.world().get::<Transform>(spine),
                Some(&tilted),
                "{source:?}"
            );
        }
    }
}

#[test]
#[ignore = "uses the installed surveyor"]
fn releasing_the_crawl_hands_the_visible_hips_to_a_fall() {
    let (mut app, _file) = loaded(Source::Tidewarden);
    let walk = app.world().resource::<OnFoot>();
    let hip = app.world().get::<Skin>(walk.figure).unwrap().nodes[0];
    let actor = walk.figure;
    let unit = walk.rules.scale.metres(1.);
    let prone =
        crate::home::on_foot::crawl::room_to_lie(Vec3::ZERO, 0., &square(), &walk.rules).unwrap();
    let base = crate::home::on_foot::figure_place(Vec3::ZERO, 0., default(), unit);
    *app.world_mut().get_mut::<Transform>(actor).unwrap() = base;
    app.world_mut().resource_mut::<OnFoot>().walker.posture = Posture::Lying(prone);
    for _ in 0..26 {
        app.update();
    }
    app.world_mut().resource_mut::<OnFoot>().walker.posture = Posture::Crouched;
    app.update();
    let hip_pose = |app: &App| {
        app.world()
            .get::<GlobalTransform>(hip)
            .unwrap()
            .compute_transform()
    };
    let before = hip_pose(&app);
    let mut walk = app.world_mut().resource_mut::<OnFoot>();
    walk.walker.balance.read(true, true);
    assert!(takes_over(&mut walk, &square(), 1. / 60.));
    app.update();
    let after = hip_pose(&app);
    assert!(
        before.translation.distance(after.translation) < 0.2 * unit,
        "{before:?} -> {after:?}"
    );
    assert!(before.rotation.angle_between(after.rotation) < 0.32);
    // The animation is now upright underneath. Only the private skeleton should steer the visible hip.
    for _ in 0..22 {
        app.update();
        let shown = hip_pose(&app);
        let actor = app.world().get::<Transform>(actor).unwrap();
        let joint = app.world().get::<Transform>(hip).unwrap();
        let expected = actor.rotation * joint.rotation;
        assert!(
            shown.rotation.angle_between(expected) < 0.002,
            "{shown:?} vs {expected:?}"
        );
    }
}

/// Measure the displayed ankles, not a phase or a target passed to IK.
#[test]
#[ignore = "uses the installed surveyor and the installed m04 moves"]
fn both_walkers_take_narrow_steps_and_have_a_hand_climb() {
    for source in [Source::Missing, Source::Tidewarden] {
        let (mut app, _file) = loaded(source);
        let walk = app.world().resource::<OnFoot>();
        let unit = walk.rules.scale.metres(1.);
        let skin = app.world().get::<Skin>(walk.figure).unwrap();
        let indices = if skin.roadside { [15, 18] } else { [11, 14] };
        let [left, right] = indices.map(|i| skin.nodes[i]);
        let speeds = [walk.rules.walk_m_s, walk.rules.run_m_s];
        for speed in speeds {
            let mut smallest = f32::INFINITY;
            let mut widest = 0_f32;
            let mut stride = 0_f32;
            let mut lowest = f32::INFINITY;
            for frame in 0..96 {
                {
                    let mut walk = app.world_mut().resource_mut::<OnFoot>();
                    walk.moving = true;
                    walk.walker.walked_m += speed / 60.;
                    walk.walker.velocity_m_s = Vec2::NEG_Y * speed;
                }
                app.update();
                if frame < 24 {
                    continue;
                }
                let point = |e| app.world().get::<GlobalTransform>(e).unwrap().translation() / unit;
                let [a, b] = [point(left), point(right)];
                let span = (a.x - b.x).abs();
                smallest = smallest.min(span);
                widest = widest.max(span);
                stride = stride.max((a.z - b.z).abs());
                lowest = lowest.min(a.y.min(b.y));
            }
            println!(
                "gait {source:?} at {speed} m/s, ankles {smallest:.3} to {widest:.3} m, stride {stride:.3}, low {lowest:.3}"
            );
            assert!(
                smallest > 0.075 && widest < 0.24,
                "{source:?}: {smallest} to {widest}"
            );
            assert!(stride > 0.35, "short or missing step {stride} m");
        }
        assert!(
            app.world().resource::<OnFoot>().walker.has_climb,
            "{source:?} must use the installed ClimbUp track"
        );
    }
}

/// Use the actual graph on both figures. Start each fall from the blended
/// city walking clip, keep the body down through impact and release on steps.
#[test]
#[ignore = "uses the installed surveyor and the installed m04 moves"]
fn both_live_figures_recover_on_uneven_stone_after_the_player_releases() {
    let mut failures = Vec::new();
    for source in [Source::Tidewarden, Source::Missing] {
        let (mut app, _file) = loaded(source);
        for (height, count) in [(0.06, 1), (0.18, 5), (-0.18, 5)] {
            let at = Vec3::new(0., 0., -0.18);
            let mut walk = app.world_mut().resource_mut::<OnFoot>();
            let figure = walk.figure;
            walk.walker = Walker {
                feet: at,
                facing: std::f32::consts::PI,
                ..default()
            };
            walk.walker.balance.ready = true;
            walk.rules = WalkRules::in_metres();
            walk.moving = true;
            *app.world_mut().get_mut::<Transform>(figure).unwrap() =
                Transform::from_translation(at);
            let stone = treads(height, 0.46, count);
            app.insert_resource(stone);
            for _ in 0..22 {
                let mut walk = app.world_mut().resource_mut::<OnFoot>();
                walk.walker.walked_m += 1.4 / 60.;
                walk.walker.velocity_m_s = Vec2::Y * 1.4;
                app.update();
            }
            app.world_mut()
                .run_system_once(|mut walk: ResMut<OnFoot>, stone: Res<Stone>| {
                    walk.walker.balance.read(true, true);
                    assert!(takes_over(&mut walk, &*stone, 1. / 60.));
                })
                .unwrap();
            for _ in 0..120 {
                app.update();
            }
            let mut walk = app.world_mut().resource_mut::<OnFoot>();
            assert!(walk.walker.balance.down() && !walk.leave);
            walk.walker.balance.read(false, false);
            let mut elapsed = 0.;
            for frame in 1..=240 {
                app.update();
                elapsed = frame as f32 / 60.;
                if !app.world().resource::<OnFoot>().walker.balance.down() {
                    break;
                }
            }
            assert_bound_once(&mut app);
            let walk = app.world().resource::<OnFoot>();
            let stone = app.world().resource::<Stone>();
            let feet = walk.walker.feet;
            println!("release {source:?}, {height} m, control {elapsed:.3}s, feet {feet:?}");
            if walk.leave || walk.walker.balance.down() {
                if let Some(fall) = app
                    .world()
                    .get_non_send::<scene::Stage>()
                    .unwrap()
                    .active_fall()
                {
                    println!(
                        "release blocked {source:?} {height}, {:?}, first {:?}, load {}, hips {:?}",
                        fall.trace,
                        fall.terrain.first_obstruction.get(),
                        fall.body.support(fall.app.world()),
                        fall.body.rig.hips(fall.app.world())
                    );
                }
                failures.push((source, height));
                continue;
            }
            assert_eq!(walk.walker.posture, Posture::Crouched);
            assert!(street(stone).supported(feet, Posture::Crouched).is_some());
        }
    }
    assert!(failures.is_empty(), "lost control on {failures:?}");
}

#[test]
#[ignore = "uses the installed KTX2 surveyor and the installed m04 fallback"]
fn real_loader_binds_tidewarden_then_falls_back_to_m04() {
    for source in [
        Source::Tidewarden,
        Source::Missing,
        Source::WrongRig,
        Source::CityAdult,
    ] {
        let primary = source == Source::Tidewarden;
        let (mut app, file) = loaded(source);
        let world = app.world_mut();
        let actor = world.resource::<OnFoot>().figure;
        let skin = world
            .get::<Skin>(actor)
            .expect("physics bound to the displayed actor");
        assert_eq!(skin.roadside, primary);
        assert_eq!(skin.nodes.len(), if primary { 19 } else { 16 });
        assert!(
            world.resource::<OnFoot>().walker.has_climb,
            "{source:?} has no hand climb"
        );
        assert_eq!(
            world.get::<super::super::motion::Motion>(actor).is_some(),
            matches!(source, Source::Tidewarden | Source::CityAdult)
        );
        assert_eq!(world.query::<&figure::Gait>().iter(world).count(), 1);
        let live = world
            .query_filtered::<&Mesh3d, With<figure::FigureSkin>>()
            .single(world)
            .expect("one mesh on the loaded skin")
            .0
            .id();
        let file = world
            .resource::<Assets<Gltf>>()
            .get(&file)
            .expect("chosen file");
        let meshes = world.resource::<Assets<GltfMesh>>();
        let primitive = file
            .meshes
            .iter()
            .filter_map(|m| meshes.get(m))
            .flat_map(|m| &m.primitives)
            .find(|p| p.mesh.id() == live)
            .expect("the visible skin must be from the requested file");
        if primary {
            let mesh = world.resource::<Assets<Mesh>>().get(live).unwrap();
            let indices = mesh.indices().unwrap();
            assert!(
                indices.len() / 3 < 500_000,
                "surveyor still draws {} triangles",
                indices.len() / 3
            );
            let vertex_count = mesh.count_vertices();
            assert!(indices.iter().all(|i| i < vertex_count));
            for attribute in [
                Mesh::ATTRIBUTE_POSITION,
                Mesh::ATTRIBUTE_NORMAL,
                Mesh::ATTRIBUTE_TANGENT,
                Mesh::ATTRIBUTE_UV_0,
                Mesh::ATTRIBUTE_JOINT_INDEX,
                Mesh::ATTRIBUTE_JOINT_WEIGHT,
            ] {
                assert_eq!(
                    mesh.attribute(attribute).unwrap().len(),
                    mesh.count_vertices()
                );
            }
        }
        // PbrPlugin attaches MeshMaterial3d in a rendered app. In this headless
        // test use the very same conversion on the actual primitive's material.
        let gltf_material = world
            .resource::<Assets<GltfMaterial>>()
            .get(
                primitive
                    .material
                    .as_ref()
                    .expect("material on the loaded skin"),
            )
            .expect("material resolved");
        let material = bevy::pbr::gltf::standard_material_from_gltf_material(gltf_material);
        let images = world.resource::<Assets<Image>>();
        for texture in [
            &material.base_color_texture,
            &material.normal_map_texture,
            &material.metallic_roughness_texture,
        ] {
            assert!(
                images
                    .get(texture.as_ref().expect("all three maps"))
                    .is_some()
            );
        }
        let mut walk = world.resource_mut::<OnFoot>();
        walk.walker.balance.read(true, true);
        assert!(takes_over(&mut walk, &square(), 1. / 60.));
        for _ in 0..20 {
            app.update();
        }
        assert!(app.world().resource::<OnFoot>().walker.balance.down());
        app.world_mut()
            .resource_mut::<OnFoot>()
            .walker
            .balance
            .read(false, false);
        for _ in 0..180 {
            app.update();
            if !app.world().resource::<OnFoot>().walker.balance.down() {
                break;
            }
        }
        let walk = app.world().resource::<OnFoot>();
        assert!(
            !walk.leave && !walk.walker.balance.down(),
            "{source:?} failed to recover"
        );
        assert_eq!(walk.walker.posture, Posture::Crouched);
        let world = app.world_mut();
        assert_eq!(world.query::<&Skin>().iter(world).count(), 1);
        println!(
            "{source:?} -> {} loaded, physical pose and recovery, three textures",
            match source {
                Source::Tidewarden => "Tidewarden",
                Source::CityAdult => "f03",
                Source::Missing | Source::WrongRig => "m04 fallback",
            }
        );
        world.remove_resource::<OnFoot>();
        app.update();
        assert!(
            !app.world()
                .get_non_send::<scene::Stage>()
                .unwrap()
                .has_player()
        );
    }
}
