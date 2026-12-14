//! The Table preview and its world-anchored labels.

use std::time::Duration;

use af_home::{
    command::HomeEvent,
    ids::BenchId,
    ledger::{DiscoveryState, Ledger},
};
use af_sim::ids::Faction;
use bevy::{light::NotShadowCaster, prelude::*};

use super::{
    HomeScene, HomeSystems,
    art::{glow::GlowInsert, surface::Surface},
    driver::{HomeEventMsg, HomeGame, HomeLook},
    layout::{Place, TableLayout, segment_pose},
    pick::HomeSelection,
    text::HomeText,
    views::case_at_vault,
};
use crate::{
    ui_feedback::{ReduceMotion, Tween},
    ui_theme::{UiFont, UiTheme},
    widgets::{self, WorldAnchor},
};

const DECK_GREY: Color = Color::srgb(0.35, 0.35, 0.35);
pub(super) const PLACE_GREY: Color = Color::srgb(0.54, 0.54, 0.54);
const WINDOW_GREY: Color = Color::srgb(0.45, 0.45, 0.45);
const STAIR_GREY: Color = Color::srgb(0.42, 0.42, 0.42);
const SILHOUETTE_GREY: Color = Color::srgb(0.19, 0.19, 0.19);
// The battle squads' selection ring colour (sync.rs RING_COLOR, private there) for selected halls.
pub(super) const SELECTED_HALL: Color = Color::srgb(0.54, 0.96, 0.76);
const STAIR_STRIP_HEIGHT_M: f32 = 1.0;
// The central window at (60 m east, 160 m south) in the opening view.
const PREVIEW_AMBER_WINDOW: u8 = 25;

pub(crate) const WATCH_STAIR_STEPS: u8 = 4;

// The sealed case (V2 L1492): a grey-box chest in a muted brass, sized to read beside a hall.
const CASE_BRASS: Color = Color::srgb(0.55, 0.45, 0.26);
const CASE_SIZE_M: Vec3 = Vec3::new(12.0, 8.0, 8.0);
// M12 Task 9: a filed Tender carries the case from Bench 1's hall to the Vault door in 2 s.
const CASE_MOVE: Duration = Duration::from_secs(2);

#[derive(Component)]
pub struct TableDeck;

#[derive(Component)]
pub struct PlaceView(
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "R050 (M11 Task 11) reads the place to show the selected place"
        )
    )]
    pub Place,
);

/// A Bench hall's box, which wears the selection colour while its Bench is selected.
#[derive(Component)]
pub struct HallView(pub BenchId);

#[derive(Component)]
pub struct WindowBox(
    #[cfg_attr(not(test), expect(dead_code, reason = "stable layout index"))] pub u8,
);

#[derive(Component)]
pub struct StairSegment(
    #[cfg_attr(not(test), expect(dead_code, reason = "stable layout index"))] pub u8,
);

#[derive(Component)]
pub struct SilhouetteView(
    #[cfg_attr(not(test), expect(dead_code, reason = "stable layout index"))] pub u8,
);

#[derive(Component)]
pub struct PlaceLabel(
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "place identity for Home labels")
    )]
    pub Place,
);

#[derive(Component)]
pub struct SilhouetteLabel(
    #[cfg_attr(not(test), expect(dead_code, reason = "stable layout index"))] pub u8,
);

/// Semantic label colours supplied by the faction text data.
pub(crate) struct FactionMarks {
    pub ironcrown: Color,
    pub tidewardens: Color,
}

impl FactionMarks {
    fn colour(&self, faction: Faction) -> Color {
        match faction {
            Faction::Ironcrown => self.ironcrown,
            Faction::Tidewardens => self.tidewardens,
        }
    }
}

/// Returns the geometry and label roots, in that order. Despawning them also
/// despawns their descendants.
pub(crate) fn spawn_table(
    commands: &mut Commands,
    table: &TableLayout,
    text: &HomeText,
    marks: &FactionMarks,
    theme: &UiTheme,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> [Entity; 2] {
    let geometry = commands
        .spawn((Transform::IDENTITY, Visibility::Inherited))
        .id();
    let labels = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::ZERO,
                top: Val::ZERO,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();

    let [width, depth] = table.deck.size_m.map(|metres| metres as f32);
    let deck_top = table.deck.top_alt_m as f32;
    let thickness = table.deck.thickness_m as f32;
    let deck_size = Vec3::new(width, thickness, depth);
    let deck = meshes.add(Surface::Masonry.mesh(deck_size, deck_size));
    let deck_material = materials.add(DECK_GREY);
    commands.spawn((
        ChildOf(geometry),
        TableDeck,
        Surface::Masonry,
        mesh_box(
            &deck,
            &deck_material,
            Transform::from_xyz(0.0, deck_top - thickness * 0.5, 0.0),
        ),
    ));

    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let place_material = materials.add(PLACE_GREY);
    for place in &table.places {
        let foot = map_point(place.centre_m, deck_top);
        let size = box_size(place.size_m);
        if place.place == Place::WatchStair {
            commands
                .spawn((
                    ChildOf(geometry),
                    PlaceView(place.place),
                    Transform::from_translation(foot),
                    Visibility::Inherited,
                ))
                .with_children(|stair| {
                    let step_width = size.x / f32::from(WATCH_STAIR_STEPS);
                    for step in 0..WATCH_STAIR_STEPS {
                        let x = -size.x * 0.5 + (f32::from(step) + 0.5) * step_width;
                        let height = size.y * f32::from(WATCH_STAIR_STEPS - step)
                            / f32::from(WATCH_STAIR_STEPS);
                        stair.spawn(ashlar_box(
                            meshes,
                            &place_material,
                            grounded_box(Vec3::X * x, Vec3::new(step_width, height, size.z)),
                        ));
                    }
                });
        } else if matches!(place.place, Place::Plot(_)) {
            commands.spawn((
                ChildOf(geometry),
                PlaceView(place.place),
                mesh_box(&cube, &place_material, grounded_box(foot, size)),
            ));
        } else if let Place::BenchHall(bench) = place.place {
            // Each hall owns its material, so a selection recolours that hall alone.
            let hall_material = materials.add(PLACE_GREY);
            commands.spawn((
                ChildOf(geometry),
                PlaceView(place.place),
                HallView(bench),
                ashlar_box(meshes, &hall_material, grounded_box(foot, size)),
            ));
        } else {
            let mut building = commands.spawn((
                ChildOf(geometry),
                PlaceView(place.place),
                ashlar_box(meshes, &place_material, grounded_box(foot, size)),
            ));
            if place.place == Place::CovenantLamp {
                building.with_child(glow_insert(&cube, GlowInsert::Teal, 0.18, 0.40));
            }
        }
        commands.spawn((
            ChildOf(labels),
            PlaceLabel(place.place),
            label_at(
                foot + Vec3::Y * size.y,
                theme,
                text.line(&format!("places.{}", place.place.key())),
                marks.tidewardens,
            ),
        ));
    }

    let window_material = materials.add(WINDOW_GREY);
    let window_size = box_size(table.window_box_size_m);
    let window_mesh = meshes.add(Surface::Bronze.mesh(Vec3::ONE, window_size));
    for (index, &centre) in table.window_boxes.iter().enumerate() {
        let index = u8::try_from(index).expect("window box index fits in u8");
        let mut window = commands.spawn((
            ChildOf(geometry),
            WindowBox(index),
            Surface::Bronze,
            mesh_box(
                &window_mesh,
                &window_material,
                grounded_box(map_point(centre, deck_top), window_size),
            ),
        ));
        if index == PREVIEW_AMBER_WINDOW {
            window.with_child(glow_insert(&window_mesh, GlowInsert::Amber, 0.0, 0.60));
        }
    }

    let stair_material = materials.add(STAIR_GREY);
    for (index, &[a, b]) in table.stair_segments.iter().enumerate() {
        let index = u8::try_from(index).expect("stair segment index fits in u8");
        let ([x, z], length, yaw) = segment_pose(a, b);
        let transform = Transform::from_xyz(x, deck_top + STAIR_STRIP_HEIGHT_M * 0.5, z)
            .with_rotation(Quat::from_rotation_y(yaw))
            .with_scale(Vec3::new(
                length,
                STAIR_STRIP_HEIGHT_M,
                table.stair_width_m as f32,
            ));
        commands.spawn((
            ChildOf(geometry),
            StairSegment(index),
            mesh_box(&cube, &stair_material, transform),
        ));
    }

    let silhouette_material = materials.add(StandardMaterial {
        base_color: SILHOUETTE_GREY,
        unlit: true,
        ..default()
    });
    for (index, silhouette) in table.silhouettes.iter().enumerate() {
        let index = u8::try_from(index).expect("silhouette index fits in u8");
        let [bottom, top] = silhouette.alt_m.map(|metres| metres as f32);
        let [width, depth] = silhouette.size_m.map(|metres| metres as f32);
        let foot = map_point(silhouette.centre_m, bottom);
        commands.spawn((
            ChildOf(geometry),
            SilhouetteView(index),
            mesh_box(
                &cube,
                &silhouette_material,
                grounded_box(foot, Vec3::new(width, top - bottom, depth)),
            ),
        ));
        commands.spawn((
            ChildOf(labels),
            SilhouetteLabel(index),
            label_at(
                map_point(silhouette.centre_m, top),
                theme,
                text.line(&format!("districts.{}", silhouette.district)),
                silhouette
                    .faction
                    .map_or(UiTheme::NEUTRAL, |faction| marks.colour(faction)),
            ),
        ));
    }

    [geometry, labels]
}

/// The sealed case Long Count's proof leaves on the Table; its place follows the ledger.
#[derive(Component)]
pub struct SealedCase;

/// The case's 2 s move after a filing, from where it stood to where the ledger puts it.
#[derive(Component)]
struct CaseMove {
    from: Vec3,
    to: Vec3,
    progress: Tween,
}

/// Where the sealed case stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CaseSpot {
    BenchHall,
    VaultDoor,
}

/// The case stands at Bench 1's hall once Long Count is proved and at the Vault door once a
/// Tender is filed (Decision M12-10). Before the proof there is no case.
pub(super) fn case_spot(ledger: &Ledger, long_count: &str) -> Option<CaseSpot> {
    let state = ledger.discoveries.get(long_count)?;
    if case_at_vault(state) {
        Some(CaseSpot::VaultDoor)
    } else if *state == DiscoveryState::Proved {
        Some(CaseSpot::BenchHall)
    } else {
        None
    }
}

/// The deck point the case stands on at `spot`.
pub(super) fn case_point(table: &TableLayout, spot: CaseSpot) -> Vec3 {
    let deck_top = table.deck.top_alt_m as f32;
    match spot {
        CaseSpot::BenchHall => map_point(table.case_centre_m(), deck_top),
        CaseSpot::VaultDoor => {
            let vault = table.place_box(Place::Vault);
            let depth = box_size(vault.size_m).z;
            // Just south of the Vault's south face, where the opening view looks at it.
            map_point(vault.centre_m, deck_top) + Vec3::Z * (depth + CASE_SIZE_M.z) * 0.5
        }
    }
}

/// Whether a Table point (east, south) is on the case standing at Bench 1's hall.
pub(super) fn on_the_case_at_the_hall(table: &TableLayout, (east, south): (f32, f32)) -> bool {
    let centre = case_point(table, CaseSpot::BenchHall);
    (east - centre.x).abs() <= CASE_SIZE_M.x * 0.5
        && (south - centre.z).abs() <= CASE_SIZE_M.z * 0.5
}

/// Places the sealed case from the ledger in `HomeSystems::Sync`, and moves it after a filing.
pub(super) fn add_sealed_case(app: &mut App) {
    app.add_systems(
        Update,
        (spawn_missing_case, place_sealed_case, move_sealed_case)
            .chain()
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<HomeGame>),
    );
}

type Cases<'w, 's> =
    Query<'w, 's, (Entity, &'static mut Transform, Has<CaseMove>), With<SealedCase>>;

fn sealed_case_spot(game: &HomeGame) -> Option<CaseSpot> {
    case_spot(
        game.sim.ledger(),
        &game.sim.data().jobs.long_count.discovery,
    )
}

/// A proved Long Count puts the case on the Table, standing where the ledger puts it: on
/// entering Home as on the proof.
fn spawn_missing_case(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    cases: Query<(), With<SealedCase>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(spot) = sealed_case_spot(&game) else {
        return;
    };
    if cases.is_empty() {
        let at = case_point(&look.table, spot);
        spawn_sealed_case(&mut commands, at, &mut meshes, &mut materials);
    }
}

/// The case stands where the ledger puts it; a `TenderFiled` only starts its move there.
fn place_sealed_case(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    time: Res<Time<Real>>,
    mut events: MessageReader<HomeEventMsg>,
    mut cases: Cases,
) {
    let filed = events
        .read()
        .filter(|message| matches!(message.event, HomeEvent::TenderFiled { .. }))
        .count()
        > 0;
    let Some(spot) = sealed_case_spot(&game) else {
        for (case, ..) in &cases {
            commands.entity(case).despawn();
        }
        return;
    };
    let rest = case_point(&look.table, spot);
    let Ok((case, mut transform, moving)) = cases.single_mut() else {
        return;
    };
    if filed && transform.translation != rest {
        let mut progress = Tween::default();
        progress.to(1.0, time.elapsed_secs_f64(), CASE_MOVE);
        commands.entity(case).insert(CaseMove {
            from: transform.translation,
            to: rest,
            progress,
        });
    } else if !moving && transform.translation != rest {
        transform.translation = rest;
    }
}

fn spawn_sealed_case(
    commands: &mut Commands,
    at: Vec3,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mesh = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let material = materials.add(CASE_BRASS);
    commands.spawn((
        SealedCase,
        HomeScene,
        Transform::from_translation(at),
        Visibility::Inherited,
        children![mesh_box(
            &mesh,
            &material,
            grounded_box(Vec3::ZERO, CASE_SIZE_M)
        )],
    ));
}

fn move_sealed_case(
    mut commands: Commands,
    time: Res<Time<Real>>,
    reduced: Option<Res<ReduceMotion>>,
    mut cases: Query<(Entity, &CaseMove, &mut Transform)>,
) {
    let snap = reduced.is_some_and(|preference| preference.on());
    for (case, step, mut transform) in &mut cases {
        let progress = step.progress.sample(time.elapsed_secs_f64());
        if snap || progress >= 1.0 {
            transform.translation = step.to;
            commands.entity(case).remove::<CaseMove>();
        } else {
            transform.translation = step.from.lerp(step.to, progress);
        }
    }
}

/// Tint selected halls and restore the original atlas or grey fallback on deselection.
pub(super) fn show_selected_halls(
    selection: Res<HomeSelection>,
    halls: Query<(&HallView, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (hall, material) in &halls {
        let Some(mut current) = materials.get_mut(&material.0) else {
            continue;
        };
        let colour = if selection.benches.contains(&hall.0) {
            SELECTED_HALL
        } else if current.base_color_texture.is_some() {
            Color::WHITE
        } else {
            PLACE_GREY
        };
        // AssetMut marks a change only when written, so an unchanged hall stays quiet.
        if current.base_color != colour {
            current.base_color = colour;
        }
    }
}

pub(super) fn bench_roof_anchor(table: &TableLayout, bench: BenchId) -> Vec3 {
    let hall = table.place_box(Place::BenchHall(bench));
    let size = box_size(hall.size_m);
    let foot = map_point(hall.centre_m, table.deck.top_alt_m as f32);
    // Keep the steam source inside the roof and away from the centred label.
    foot + Vec3::new(size.x * 0.35, size.y, -size.z * 0.35)
}

pub(super) fn map_point([x, south]: [i32; 2], altitude: f32) -> Vec3 {
    Vec3::new(x as f32, altitude, south as f32)
}

pub(super) fn box_size([width, depth, height]: [i32; 3]) -> Vec3 {
    Vec3::new(width as f32, height as f32, depth as f32)
}

fn grounded_box(foot: Vec3, size: Vec3) -> Transform {
    Transform::from_translation(foot + Vec3::Y * size.y * 0.5).with_scale(size)
}

fn ashlar_box(
    meshes: &mut Assets<Mesh>,
    material: &Handle<StandardMaterial>,
    transform: Transform,
) -> impl Bundle {
    let mesh = meshes.add(Surface::Ashlar.mesh(Vec3::ONE, transform.scale));
    (Surface::Ashlar, mesh_box(&mesh, material, transform))
}

fn glow_insert(
    mesh: &Handle<Mesh>,
    colour: GlowInsert,
    height: f32,
    face_height: f32,
) -> impl Bundle {
    // Parent cubes supply scale. Keep the insert inset on the south face below the label.
    (
        colour,
        Mesh3d(mesh.clone()),
        Transform::from_xyz(0.0, height, 0.51).with_scale(Vec3::new(0.8, face_height, 0.04)),
        Visibility::Hidden,
        Pickable::IGNORE,
        NotShadowCaster,
    )
}

pub(super) fn mesh_box(
    mesh: &Handle<Mesh>,
    material: &Handle<StandardMaterial>,
    transform: Transform,
) -> impl Bundle + use<> {
    (
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        transform,
    )
}

pub(super) fn label_at(point: Vec3, theme: &UiTheme, text: &str, colour: Color) -> impl Bundle {
    (
        WorldAnchor(point),
        UiTransform::from_translation(Val2::percent(-50.0, -100.0)),
        widgets::chip_at(
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            widgets::label(
                theme,
                text,
                widgets::SMALL_TEXT_PX,
                UiFont::BodyMedium,
                colour,
            ),
        ),
    )
}

#[cfg(test)]
mod tests {
    use bevy::{camera::primitives::MeshAabb, text::FontSize};

    use super::super::layout::builtin_table;
    use super::*;
    use crate::{
        tests::{Scratch, base_app},
        ui_theme::add_ui_theme,
    };

    const MARKS: FactionMarks = FactionMarks {
        ironcrown: Color::srgb(0.8, 0.2, 0.1),
        tidewardens: Color::srgb(0.1, 0.6, 0.7),
    };

    fn table_app(scratch: &Scratch) -> App {
        let mut app = base_app(scratch, &[]);
        add_ui_theme(&mut app);
        app.add_systems(
            Startup,
            |mut commands: Commands,
             theme: Res<UiTheme>,
             mut meshes: ResMut<Assets<Mesh>>,
             mut materials: ResMut<Assets<StandardMaterial>>| {
                spawn_table(
                    &mut commands,
                    &builtin_table(),
                    &HomeText::builtin().unwrap(),
                    &MARKS,
                    &theme,
                    &mut meshes,
                    &mut materials,
                );
            },
        );
        app.update();
        app
    }

    fn assert_indices(indices: impl Iterator<Item = u8>, count: u8) {
        let mut indices: Vec<_> = indices.collect();
        indices.sort_unstable();
        assert!(indices.into_iter().eq(0..count));
    }

    #[test]
    fn the_table_has_its_deck_eleven_places_forty_window_boxes_twelve_strips_and_six_silhouettes() {
        let scratch = Scratch::new("table-scene");
        let mut app = table_app(&scratch);
        let world = app.world_mut();

        assert_eq!(world.query::<&TableDeck>().iter(world).count(), 1);
        let mut expected_places: Vec<_> = builtin_table()
            .places
            .into_iter()
            .map(|place| place.place)
            .collect();
        let mut places: Vec<_> = world
            .query::<&PlaceView>()
            .iter(world)
            .map(|view| view.0)
            .collect();
        let mut labels: Vec<_> = world
            .query::<&PlaceLabel>()
            .iter(world)
            .map(|label| label.0)
            .collect();
        expected_places.sort_unstable();
        places.sort_unstable();
        labels.sort_unstable();
        assert_eq!(places.len(), 11);
        assert_eq!(places, expected_places);
        assert_eq!(labels, places);
        assert_indices(
            world.query::<&WindowBox>().iter(world).map(|view| view.0),
            40,
        );
        assert_indices(
            world
                .query::<&StairSegment>()
                .iter(world)
                .map(|view| view.0),
            12,
        );
        assert_indices(
            world
                .query::<&SilhouetteView>()
                .iter(world)
                .map(|view| view.0),
            6,
        );
        assert_indices(
            world
                .query::<&SilhouetteLabel>()
                .iter(world)
                .map(|label| label.0),
            6,
        );
    }

    #[test]
    fn the_table_uses_x_east_z_south_and_y_up() {
        let scratch = Scratch::new("table-axes");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        let weigh_house = world
            .query::<(&PlaceView, &Transform)>()
            .iter(world)
            .find_map(|(view, pose)| (view.0 == Place::WeighHouse).then_some(*pose))
            .unwrap();
        assert_eq!(weigh_house.translation, Vec3::new(40.0, 1_620.0, -60.0));
        assert_eq!(weigh_house.scale, Vec3::new(120.0, 40.0, 80.0));

        let strip = world
            .query::<(&StairSegment, &Transform)>()
            .iter(world)
            .find_map(|(segment, pose)| (segment.0 == 2).then_some(pose))
            .unwrap();
        assert_eq!(strip.scale, Vec3::new(300.0, 1.0, 6.0));
        for (x, z) in [(-0.5, -280.0), (0.5, 20.0)] {
            let end = strip.transform_point(Vec3::X * x);
            assert!(end.abs_diff_eq(Vec3::new(480.0, 1_600.5, z), 0.001));
        }
    }

    #[test]
    fn the_deck_top_is_at_1600_m_and_spans_1200_by_800() {
        let scratch = Scratch::new("table-deck");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        let (transform, mesh) = world
            .query_filtered::<(&Transform, &Mesh3d), With<TableDeck>>()
            .single(world)
            .unwrap();
        let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
        let bounds = mesh.get_aabb().unwrap();
        let centre = transform.transform_point(Vec3::from(bounds.center));
        let half_extents = Vec3::from(bounds.half_extents) * transform.scale;
        assert_eq!(centre - half_extents, Vec3::new(-600.0, 1_560.0, -400.0));
        assert_eq!(centre + half_extents, Vec3::new(600.0, 1_600.0, 400.0));
    }

    #[test]
    fn building_proxies_keep_their_footprints_and_grey_fallback() {
        let scratch = Scratch::new("table-stonefronts");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        let table = builtin_table();
        let mut labels = world.query::<(&PlaceLabel, &WorldAnchor)>();
        for (entity, view, transform) in world
            .query::<(Entity, &PlaceView, &Transform)>()
            .iter(world)
        {
            if view.0 == Place::WatchStair {
                assert!(world.get::<Mesh3d>(entity).is_none());
                assert!(world.get::<Surface>(entity).is_none());
                continue;
            }
            let place = table.place_box(view.0);
            let [x, south] = place.centre_m;
            let [width, depth, height] = place.size_m;
            let size = Vec3::new(width as f32, height as f32, depth as f32);
            assert_eq!(transform.scale, size);
            assert_eq!(transform.rotation, Quat::IDENTITY);
            assert_eq!(
                transform.translation,
                Vec3::new(
                    x as f32,
                    table.deck.top_alt_m as f32 + size.y * 0.5,
                    south as f32
                )
            );
            if matches!(view.0, Place::Plot(_)) {
                assert!(world.get::<Surface>(entity).is_none());
            } else {
                assert_ashlar_proxy(world, entity);
                let anchor = labels
                    .iter(world)
                    .find_map(|(label, anchor)| (label.0 == view.0).then_some(anchor.0))
                    .unwrap();
                assert_eq!(anchor, transform.translation + Vec3::Y * size.y * 0.5);
            }
        }
    }

    #[test]
    fn the_watch_stair_fills_its_footprint_with_four_eastward_steps() {
        let scratch = Scratch::new("table-watch-stair");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        let (foot, children) = world
            .query::<(&PlaceView, &Transform, &Children)>()
            .iter(world)
            .find_map(|(view, foot, children)| {
                (view.0 == Place::WatchStair).then_some((foot, children))
            })
            .unwrap();
        assert_eq!(foot.translation, Vec3::new(520.0, 1_600.0, -250.0));
        assert_eq!(foot.rotation, Quat::IDENTITY);
        assert_eq!(foot.scale, Vec3::ONE);
        assert_eq!(children.len(), 4);
        let mut steps = Vec::new();
        for &entity in children {
            assert_ashlar_proxy(world, entity);
            steps.push(world.get::<Transform>(entity).unwrap());
        }
        steps.sort_by(|a, b| a.translation.x.total_cmp(&b.translation.x));
        for (step, (x, height)) in
            steps
                .into_iter()
                .zip([(-30.0, 30.0), (-10.0, 22.5), (10.0, 15.0), (30.0, 7.5)])
        {
            assert_eq!(step.translation, Vec3::new(x, height * 0.5, 0.0));
            assert_eq!(step.rotation, Quat::IDENTITY);
            assert_eq!(step.scale, Vec3::new(20.0, height, 60.0));
        }
        let label = world
            .query::<(&PlaceLabel, &WorldAnchor)>()
            .iter(world)
            .find_map(|(label, anchor)| (label.0 == Place::WatchStair).then_some(anchor.0))
            .unwrap();
        assert_eq!(label, Vec3::new(520.0, 1_630.0, -250.0));
    }

    fn assert_ashlar_proxy(world: &World, entity: Entity) {
        assert!(matches!(
            world.get::<Surface>(entity),
            Some(Surface::Ashlar)
        ));
        let mesh = world.get::<Mesh3d>(entity).unwrap();
        let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
        let bounds = mesh.get_aabb().unwrap();
        assert_eq!(Vec3::from(bounds.center), Vec3::ZERO);
        assert_eq!(Vec3::from(bounds.half_extents), Vec3::splat(0.5));

        let material = world
            .get::<MeshMaterial3d<StandardMaterial>>(entity)
            .unwrap();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let material = materials.get(&material.0).unwrap();
        assert_eq!(material.base_color, PLACE_GREY);
        assert!(material.base_color_texture.is_none());
    }

    #[test]
    fn raised_labels_use_home_text_and_mark_colours_at_the_top_centres() {
        let scratch = Scratch::new("table-labels");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        let table = builtin_table();
        let text = HomeText::builtin().unwrap();

        for (entity, label) in world.query::<(Entity, &PlaceLabel)>().iter(world) {
            let place = table.place_box(label.0);
            let [x, south] = place.centre_m;
            let top = table.deck.top_alt_m + place.size_m[2];
            assert_label(
                world,
                entity,
                text.line(&format!("places.{}", label.0.key())),
                MARKS.tidewardens,
                Vec3::new(x as f32, top as f32, south as f32),
            );
        }
        for (entity, label) in world.query::<(Entity, &SilhouetteLabel)>().iter(world) {
            let silhouette = &table.silhouettes[usize::from(label.0)];
            let [x, south] = silhouette.centre_m;
            let colour = match silhouette.faction {
                Some(Faction::Ironcrown) => MARKS.ironcrown,
                Some(Faction::Tidewardens) => MARKS.tidewardens,
                None => UiTheme::NEUTRAL,
            };
            assert_label(
                world,
                entity,
                text.line(&format!("districts.{}", silhouette.district)),
                colour,
                Vec3::new(x as f32, silhouette.alt_m[1] as f32, south as f32),
            );
        }
    }

    fn assert_label(world: &World, entity: Entity, text: &str, colour: Color, point: Vec3) {
        let label = world.entity(entity);
        assert_eq!(label.get::<WorldAnchor>().unwrap().0, point);
        assert_eq!(label.get::<Children>().unwrap().len(), 1);
        let contents = world.entity(label.get::<Children>().unwrap()[0]);
        assert_eq!(contents.get::<Text>().unwrap().0.as_str(), text);
        assert_eq!(contents.get::<TextColor>().unwrap().0, colour);
        assert!(!contents.contains::<BackgroundGradient>());
        assert!(label.contains::<BackgroundGradient>() && label.contains::<BorderGradient>());
        assert_eq!(label.get::<Pickable>(), Some(&Pickable::IGNORE));
        assert_eq!(contents.get::<Pickable>(), Some(&Pickable::IGNORE));
        let font = contents.get::<TextFont>().unwrap();
        let theme = world.resource::<UiTheme>();
        assert_eq!(
            font.font,
            theme.font(UiFont::BodyMedium, widgets::SMALL_TEXT_PX).font
        );
        assert_eq!(font.font_size, FontSize::Px(widgets::SMALL_TEXT_PX));
        let node = label.get::<Node>().unwrap();
        assert_eq!(node.position_type, PositionType::Absolute);
        assert_eq!(node.padding, widgets::CHIP_PADDING);
        assert_eq!(
            label.get::<UiTransform>().unwrap().translation,
            Val2::percent(-50.0, -100.0)
        );
        assert_eq!(label.get::<Visibility>(), Some(&Visibility::Hidden));
    }
}
