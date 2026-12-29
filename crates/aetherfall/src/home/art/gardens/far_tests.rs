//! The far shapes loaded through the real glTF loader, from files written by the tests.

use bevy::{
    asset::LoadState,
    light::TransmittedShadowReceiver,
    mesh::{MeshVertexBufferLayouts, VertexAttributeValues},
};
use serde_json::json;

use super::{
    far::FarGroup,
    layout::{Refusal, fixtures},
    swap_tests::{
        HeldReader, INFILL_MAP, Source, choose, city_with_gardens, container, fit, fitted_bed,
        garden_root_shown, refusal, refused_error, release_with_close_models, run_until,
        set_portion,
    },
    tests::count,
    warming::PipelineSample,
    *,
};
use crate::{home::art::city::GARDENS_SOURCE, tests::Scratch};

// R13 authors the far colours as normalized unsigned shorts.
const LEAF: [u16; 4] = [10241, 23153, 7804, 65535];

/// A GLB of `meshes` far shapes: one coloured triangle each.
fn far_model(meshes: usize) -> Vec<u8> {
    let corners = [[-1.0_f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let binary: Vec<u8> = corners
        .iter()
        .chain(&[[0.0, 0.0, 1.0]; 3])
        .flatten()
        .flat_map(|value| value.to_le_bytes())
        .chain(LEAF.repeat(3).into_iter().flat_map(u16::to_le_bytes))
        .collect();
    let mesh = json!({"primitives": [
        {"attributes": {"POSITION": 0, "NORMAL": 1, "COLOR_0": 2}}
    ]});
    let document = json!({
        "asset": {"version": "2.0"},
        "meshes": vec![mesh; meshes],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
             "min": [-1, 0, 0], "max": [1, 1, 0]},
            {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5123, "normalized": true, "count": 3,
             "type": "VEC4"},
        ],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 36},
            {"buffer": 0, "byteOffset": 72, "byteLength": 24},
        ],
        "buffers": [{"byteLength": binary.len()}],
    });
    container(document.to_string().into_bytes(), binary)
}

/// The close release with the two far shapes of `fixtures::far_layout`, whose one file holds
/// `model`.
fn release_with_far_shapes(scratch: &Scratch, model: &[u8]) -> PathBuf {
    let folder = release_with_close_models(scratch);
    let layout = fixtures::far_layout().to_string();
    fixtures::write(&folder, "garden-layout.json", layout.as_bytes());
    fixtures::write(&folder, fixtures::FAR_FILE, model);
    fixtures::seal(&folder);
    folder
}

fn city_with_far_shapes(scratch: &Scratch, source: Source<'_>) -> (App, HeldReader) {
    let folder = release_with_far_shapes(scratch, &far_model(2));
    city_with_gardens(&folder, source)
}

fn fit_at(app: &mut App, choice: GardenChoice) {
    choose(app, choice);
    run_until(app, "the fit of the choice", |app| {
        let world = app.world_mut();
        world
            .query_filtered::<&GardenRoot, With<Fitted>>()
            .iter(world)
            .any(|root| root.choice == choice)
    });
}

#[test]
fn full_far_groups_on_small_cards_keep_their_colours_and_warm_from_three_corners() {
    use StartupGraphics::{Balanced, Compact, Full, High, Minimum};
    for (graphics, profile, stride) in [
        (Minimum, Full, 20),
        (Compact, Full, 20),
        (Compact, Compact, 40),
        (Balanced, Full, 40),
        (High, Full, 40),
        (Full, Full, 40),
    ] {
        let scratch = Scratch::new("gardens-far-packed");
        let (mut app, source) = city_with_far_shapes(&scratch, Source::default());
        app.insert_resource(graphics);
        app.world_mut().resource_mut::<GardenState>().profile = profile;
        fit_at(&mut app, GardenChoice::Ultra);
        assert_eq!(source.times_read(fixtures::FAR_FILE), 1);
        assert_eq!(count::<FarGroup>(&mut app), 2);
        let meshes = app.world().resource::<Assets<Mesh>>();
        let mut layouts = MeshVertexBufferLayouts::default();
        for handle in app.world().resource::<FarGreen>().meshes() {
            let mesh = meshes.get(handle).expect("the far group");
            assert_eq!(
                mesh.get_vertex_buffer_size(),
                3 * stride,
                "{graphics:?} {profile:?}"
            );
            let sample = three_corners(mesh).expect("the warmup needs only one triangle");
            assert_eq!(
                sample.get_mesh_vertex_buffer_layout(&mut layouts),
                mesh.get_mesh_vertex_buffer_layout(&mut layouts)
            );
            if stride == 20 {
                let Some(VertexAttributeValues::Unorm16x4(colours)) =
                    mesh.attribute(Mesh::ATTRIBUTE_COLOR)
                else {
                    panic!("expected 16-bit colours")
                };
                assert_eq!(colours.as_slice(), &[LEAF; 3]);
                let Some(VertexAttributeValues::Snorm16x4(points)) =
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    panic!("expected packed local positions")
                };
                assert_eq!(points[0], [-32767, -32767, 0, 0]);
                assert_eq!(points[2], [0, 32767, 0, 0]);
                let bounds = mesh.final_aabb.expect("position decode bounds");
                assert_eq!(bounds.min.to_array(), [-1.0, 0.0, 0.0]);
                assert_eq!(bounds.max.to_array(), [1.0, 1.0, 0.0]);
                assert_eq!(sample.final_aabb, Some(bounds));
            }
        }
    }
}

#[test]
fn a_file_of_two_shapes_is_read_once_for_both_and_for_every_quality() {
    let scratch = Scratch::new("gardens-far-read-once");
    let (mut app, source) = city_with_far_shapes(&scratch, Source::default());
    fit(&mut app);
    assert_eq!(count::<FarGroup>(&mut app), 2);
    assert_eq!(source.times_read(fixtures::FAR_FILE), 1);

    fit_at(&mut app, GardenChoice::Ultra);
    assert_eq!(count::<FarGroup>(&mut app), 2);
    assert_eq!(source.times_read(fixtures::FAR_FILE), 1);
}

#[test]
fn unused_far_meshes_in_a_shared_file_are_released_without_rereading_it() {
    use bevy::{asset::AssetPath, gltf::GltfAssetLabel};

    // Two groups survive the selection. The same file also contains a third.
    let scratch = Scratch::new("gardens-far-shared-file");
    let folder = release_with_far_shapes(&scratch, &far_model(3));
    let (mut app, source) = city_with_gardens(&folder, Source::default());
    fit(&mut app);
    for choice in [GardenChoice::High, GardenChoice::Ultra] {
        fit_at(&mut app, choice);
        // Allow the file, glTF mesh and primitive asset drops to propagate.
        for _ in 0..5 {
            app.update();
        }
        let server = app.world().resource::<AssetServer>();
        for mesh in 0..3 {
            let path = AssetPath::from(fixtures::FAR_FILE).with_source(GARDENS_SOURCE);
            let label = GltfAssetLabel::Primitive { mesh, primitive: 0 };
            assert_eq!(
                server.get_handle::<Mesh>(label.from_asset(path)).is_some(),
                mesh < 2,
                "{choice:?} far primitive {mesh}"
            );
        }
        assert_eq!(source.times_read(fixtures::FAR_FILE), 1);
        assert_eq!(count::<FarGroup>(&mut app), 2);
    }
}

#[test]
fn an_auto_layout_sends_only_the_selected_far_meshes_to_the_renderer() {
    use bevy::{
        asset::{AssetPath, RenderAssetUsages},
        gltf::GltfAssetLabel,
    };

    let scratch = Scratch::new("gardens-far-upload");
    let folder = release_with_far_shapes(&scratch, &far_model(3));
    let (mut app, source) = city_with_gardens(&folder, Source::default());
    app.world_mut().resource_mut::<GardenState>().profile = StartupGraphics::Compact;
    let path = AssetPath::from(fixtures::FAR_FILE).with_source(GARDENS_SOURCE);
    let unused = GltfAssetLabel::Primitive {
        mesh: 2,
        primitive: 0,
    }
    .from_asset(path);
    let mut observed = false;
    run_until(&mut app, "the Auto fit", |app| {
        let server = app.world().resource::<AssetServer>();
        let meshes = app.world().resource::<Assets<Mesh>>();
        if let Some(handle) = server.get_handle::<Mesh>(unused.clone())
            && let Some(mesh) = meshes.get(&handle)
        {
            observed = true;
            assert_eq!(mesh.asset_usage, RenderAssetUsages::MAIN_WORLD);
        }
        count::<Fitted>(app) > 0
    });
    assert!(observed, "the file included an unused primitive");
    let meshes = app.world().resource::<Assets<Mesh>>();
    let far = app.world().resource::<FarGreen>();
    assert_eq!(far.meshes().count(), 2);
    for handle in far.meshes() {
        let usage = meshes.get(handle).expect("a retained far mesh").asset_usage;
        assert!(usage.contains(RenderAssetUsages::RENDER_WORLD));
    }
    assert_eq!(source.times_read(fixtures::FAR_FILE), 1);
}

#[test]
fn low_lets_go_of_the_far_shapes_and_high_brings_them_back() {
    let scratch = Scratch::new("gardens-far-low-and-back");
    let (mut app, source) = city_with_far_shapes(&scratch, Source::default());
    fit(&mut app);

    fit_at(&mut app, GardenChoice::Low);
    assert_eq!(count::<FarGroup>(&mut app), 0);
    assert!(app.world().resource::<FarGreen>().is_empty());

    fit_at(&mut app, GardenChoice::High);
    assert_eq!(count::<FarGroup>(&mut app), 2);
    assert_eq!(source.times_read(fixtures::FAR_FILE), 2);
}

#[test]
fn a_bed_planted_in_portions_stands_with_every_far_shape() {
    let scratch = Scratch::new("gardens-far-portions");
    let (mut app, _source) = city_with_far_shapes(&scratch, Source::default());
    fit(&mut app);
    set_portion(&mut app, 1);

    fit_at(&mut app, GardenChoice::Ultra);

    let bed = fitted_bed(&mut app);
    let world = app.world_mut();
    let beds: Vec<Entity> = world
        .query_filtered::<&ChildOf, With<FarGroup>>()
        .iter(world)
        .map(ChildOf::parent)
        .filter(|&parent| parent == bed)
        .collect();
    assert_eq!(beds.len(), 2, "the far shapes of the bed that stands");
}

#[test]
fn the_gardens_wait_for_a_late_far_file() {
    let scratch = Scratch::new("gardens-far-late");
    let held = Source {
        held: &[fixtures::FAR_FILE],
        ..default()
    };
    let (mut app, source) = city_with_far_shapes(&scratch, held);
    run_until(&mut app, "the reading", |app| {
        !app.world().resource::<FarGreen>().is_empty()
    });
    for _ in 0..10 {
        app.update();
        assert_eq!(count::<GardenRoot>(&mut app), 0);
    }

    source.let_go(fixtures::FAR_FILE);
    fit(&mut app);
    app.update();
    assert!(garden_root_shown(&mut app));
}

#[test]
fn a_far_file_that_is_broken_or_lacks_a_mesh_refuses_the_gardens() {
    for (what, model) in [
        ("broken", b"no model".to_vec()),
        ("one mesh short", far_model(1)),
    ] {
        let scratch = Scratch::new(&format!("gardens-far-bad-{}", model.len()));
        let folder = release_with_far_shapes(&scratch, &model);
        let (mut app, _source) = city_with_gardens(&folder, Source::default());

        assert_eq!(refusal(&mut app), Refusal::Invalid, "{what}");
        let GardenError::DoesNotLoad { first, .. } = refused_error(&app) else {
            panic!("{what}: refused for another reason");
        };
        let file = format!("{GARDENS_SOURCE}://{}", fixtures::FAR_FILE);
        assert!(first.starts_with(&file), "{what}: {first}");
    }
}

#[test]
fn a_broken_far_file_refuses_gardens_that_were_planted_anew_meanwhile() {
    let scratch = Scratch::new("gardens-far-bad-anew");
    let folder = release_with_far_shapes(&scratch, b"no model");
    let held = Source {
        held: &[INFILL_MAP],
        ..default()
    };
    let (mut app, source) = city_with_gardens(&folder, held);
    run_until(&mut app, "the failure of the far meshes", |app| {
        let server = app.world().resource::<AssetServer>();
        let far = app.world().resource::<FarGreen>();
        far.meshes().count() > 0
            && far
                .meshes()
                .all(|mesh| matches!(server.load_state(mesh), LoadState::Failed(_)))
    });

    choose(&mut app, GardenChoice::Ultra);
    app.update();
    source.let_go(INFILL_MAP);
    assert_eq!(refusal(&mut app), Refusal::Invalid);
}

#[test]
fn each_kind_of_far_shape_has_its_sample() {
    let plain = Scratch::new("gardens-far-samples-none");
    let folder = release_with_close_models(&plain);
    let (mut without, _source) = city_with_gardens(&folder, Source::default());
    fit(&mut without);
    let scratch = Scratch::new("gardens-far-samples");
    let (mut with, _source) = city_with_far_shapes(&scratch, Source::default());
    fit(&mut with);

    assert_eq!(
        count::<PipelineSample>(&mut with),
        count::<PipelineSample>(&mut without) + 2
    );
}

#[test]
fn ultra_shades_the_backs_of_far_shapes_and_high_does_not() {
    let scratch = Scratch::new("gardens-far-backs");
    let (mut app, _source) = city_with_far_shapes(&scratch, Source::default());
    fit(&mut app);
    let shaded = |app: &mut App| {
        let world = app.world_mut();
        world
            .query_filtered::<(), (With<FarGroup>, With<TransmittedShadowReceiver>)>()
            .iter(world)
            .count()
    };
    assert_eq!(shaded(&mut app), 0);
    fit_at(&mut app, GardenChoice::Ultra);
    assert_eq!(shaded(&mut app), 2);
}
