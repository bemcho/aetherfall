//! Real asset-server and animation-graph handoff without a display or renderer.
//! Exercise the private surveyor first, then the same request with a bad primary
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Tidewarden,
    Missing,
    WrongRig,
}

fn loaded(source: Source) -> (App, Handle<Gltf>) {
    let dir = PathBuf::from(
        std::env::var_os("AETHERFALL_RAGDOLL_DIR").expect("private Tidewarden folder"),
    );
    assert!(dir.join("Tidewarden-Bevy.glb").is_file());
    let cells = std::env::var_os("AETHERFALL_WALK_CELLS")
        .map(PathBuf::from)
        .or_else(|| city::walk_folder().map(|d| d.join("cells")))
        .expect("walk/cells");
    let figures = cells.parent().unwrap().join("figures");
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
        AssetPlugin::default(),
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
#[ignore = "uses the private KTX2 figure and the installed m04 fallback"]
fn real_loader_binds_tidewarden_then_falls_back_to_m04() {
    for source in [Source::Tidewarden, Source::Missing, Source::WrongRig] {
        let primary = source == Source::Tidewarden;
        let (mut app, file) = loaded(source);
        let world = app.world_mut();
        let actor = world.resource::<OnFoot>().figure;
        let skin = world
            .get::<Skin>(actor)
            .expect("physics bound to the displayed actor");
        assert_eq!(skin.roadside, primary);
        assert_eq!(skin.nodes.len(), if primary { 19 } else { 16 });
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
            if primary {
                "Tidewarden"
            } else {
                "m04 fallback"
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
