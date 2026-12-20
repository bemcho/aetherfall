//! The Table preview and its world-anchored labels, the sealed case, the covenant use props with
//! their ribbons and the notice board (M13 Task 12), the Tally Wall's line (M13 Task 13), and the
//! places of M11 Task 11: the Tally Wall names, the lit Vault, the Covenant lamp, the Watch Stair
//! steps and the Fallow islands. B outlines both Plots (M10 Task 12). M12 Task 10 adds the
//! Fallow's amber ring, the two sliding flagship impostors and the Vault's Tender cards. M12 Task
//! 11 stands the Cradle's 26 box rigs on its roof (V2 L1521, Decision M12-5).

use std::{f32::consts::FRAC_PI_2, time::Duration};

use af_cards::use_row::Area;
use af_home::{
    command::HomeEvent,
    ids::{BenchId, PlotId},
    ledger::{DiscoveryState, Ledger},
    sim::HomeSim,
};
use af_sim::ids::Faction;
use bevy::{
    color::Srgba,
    ecs::system::SystemParam,
    light::NotShadowCaster,
    prelude::*,
    shape::Aabb3d,
    ui_widgets::{Activate, Button},
};

use super::{
    HomeMode, HomeScene, HomeSystems, OldCity,
    art::{
        city::{self, NewCity},
        glow::GlowInsert,
        surface::Surface,
    },
    covenant_scene::{PropKind, PropView, TallyText, notice_board, props, tally_text},
    driver::{HomeEventMsg, HomeGame, HomeLook},
    hud::{HudState, area_ink, update_hud_state},
    input::ShelfTool,
    layout::{
        FallowLayout, Place, PlaceBox, TableLayout, VaultLightLayout, cradle_rigs, segment_pose,
        slide_pm, slide_point,
    },
    library::{LibraryMarker, OpenLibrary},
    pick::HomeSelection,
    text::{HomeText, vault_line},
    views::case_at_vault,
};
use crate::{
    AppState,
    ui_feedback::{Interactive, ReduceMotion, Skin, Tween},
    ui_theme::{ButtonLook, UiFont, UiTheme},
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
// An armed Plot is outlined in the brass of the drag box and the focus ring (V2 L1340).
const PLOT_OUTLINE: Color = UiTheme::ACCENT;
// The bars of a flat outline: wide and tall enough to read from the opening view.
const OUTLINE_BAR_M: f32 = 3.0;
const OUTLINE_HEIGHT_M: f32 = 1.0;
// The central window at (60 m east, 160 m south) in the opening view.
const PREVIEW_AMBER_WINDOW: u8 = 25;

// The Vault's light (R20) hangs over the roof.
const VAULT_LIGHT_ABOVE_M: f32 = 10.0;
// The Covenant lamp (R23): its segments stack on the post's roof, one every 0.8 m.
const LAMP_SEGMENT_M: Vec3 = Vec3::new(4.0, 0.6, 4.0);
const LAMP_SEGMENT_PITCH_M: f32 = 0.8;
const LAMP_SEGMENT_DARK: Color = Color::srgb(0.24, 0.24, 0.24);
// The Fallow islands (R24) glow a pale sea-green so the Watch Stair view finds them at dusk.
const FALLOW_ISLAND_GREY: Color = Color::srgb(0.40, 0.46, 0.46);
const FALLOW_GLOW: Color = Color::srgb(0.20, 0.45, 0.42);

// The Fallow's amber ring (V2 L1312): a thin emissive hoop just above the islands' sea.
const FALLOW_RING_AMBER: Color = Color::srgb(1.0, 0.62, 0.16);
const FALLOW_RING_HALF_WIDTH_M: f32 = 2.0;
const FALLOW_RING_LIFT_M: f32 = 1.0;
// The flagship box impostors (V2 L1312): a slate hull, longer than an island is wide.
const FLAGSHIP_M: Vec3 = Vec3::new(36.0, 12.0, 14.0);
const FLAGSHIP_SLATE: Color = Color::srgb(0.28, 0.30, 0.34);

// The Cradle's box rigs (V2 L1521): grey-box frames a little darker than the Cradle they stand on,
// narrower than a grid cell so the rows read apart.
const CRADLE_RIG_M: Vec3 = Vec3::new(6.0, 12.0, 8.0);
const CRADLE_RIG_GREY: Color = Color::srgb(0.47, 0.47, 0.47);

// The sealed case (V2 L1492, MOCK Tender): a dark chest in brass bands with a round seal and a lit
// amber strip on its south face. The size is the chest over its bands. Half its depth stands in
// Bench 1's hall, so it is deep enough to show 15 m, yet stops short of the stair-street south.
const CASE_SIZE_M: Vec3 = Vec3::new(40.0, 18.0, 30.0);
const CASE_BODY_BRONZE: Color = Color::srgb(0.28, 0.21, 0.13);
const CASE_BRASS: Color = UiTheme::ACCENT;
const CASE_AMBER: Color = FALLOW_RING_AMBER;
// How far the bands, the seal and the strip stand out from the body.
const CASE_RELIEF_M: f32 = 1.0;
const CASE_BODY_M: Vec3 = Vec3::new(
    CASE_SIZE_M.x - 2.0 * CASE_RELIEF_M,
    CASE_SIZE_M.y - CASE_RELIEF_M,
    CASE_SIZE_M.z - 2.0 * CASE_RELIEF_M,
);
// Each band wraps the chest from front to back: one at either end and two between them.
const CASE_BAND_M: Vec3 = Vec3::new(3.0, CASE_SIZE_M.y, CASE_SIZE_M.z);
const CASE_END_BAND_EAST_M: f32 = (CASE_SIZE_M.x - CASE_BAND_M.x) * 0.5;
const CASE_INNER_BAND_EAST_M: f32 = 8.0;
const CASE_BANDS_EAST_M: [f32; 4] = [
    -CASE_END_BAND_EAST_M,
    -CASE_INNER_BAND_EAST_M,
    CASE_INNER_BAND_EAST_M,
    CASE_END_BAND_EAST_M,
];
// The middle of the relief on the south face, which looks at the opening view.
const CASE_FRONT_RELIEF_SOUTH_M: f32 = (CASE_SIZE_M.z - CASE_RELIEF_M) * 0.5;
// The seal sits between the inner bands, the strip between the two eastern ones.
const CASE_SEAL_RADIUS_M: f32 = 6.0;
const CASE_STRIP_M: Vec3 = Vec3::new(6.0, 5.0, CASE_RELIEF_M);
const CASE_STRIP_EAST_M: f32 = (CASE_INNER_BAND_EAST_M + CASE_END_BAND_EAST_M) * 0.5;
const CASE_STRIP_ABOVE_DECK_M: f32 = 9.0;
// M12 Task 9: a filed Tender carries the case from Bench 1's hall to the Vault door in 2 s.
const CASE_MOVE: Duration = Duration::from_secs(2);

// Grey-box look values for the covenant use props (M13 Task 12; MOCK Main). The Season Board is
// sized to its day-tiles: six to a row, each 3 m square on a 4 m pitch, inside a 2 m margin.
const SEASON_TILE_COLUMNS: u8 = 6;
const SEASON_TILE_M: Vec3 = Vec3::new(3.0, 3.0, 0.4);
const SEASON_TILE_PITCH_M: f32 = 4.0;
const SEASON_BOARD_MARGIN_M: f32 = 2.0;
const SEASON_BOARD_DEPTH_M: f32 = 3.0;
const SEASON_BOARD_SLATE: Color = Color::srgb(0.30, 0.30, 0.32);
const SEASON_TILE_GREY: Color = Color::srgb(0.46, 0.46, 0.46);
// Tree B's "tiles that flip" (V2 L3424): a flipped tile is drawn in a lighter shade.
const SEASON_TILE_FLIPPED: Color = Color::srgb(0.84, 0.84, 0.80);
const NOTICE_BOARD_M: Vec3 = Vec3::new(12.0, 10.0, 2.0);
const NOTICE_BOARD_WOOD: Color = Color::srgb(0.50, 0.38, 0.24);
// The ribbon flies from a pole over its prop, clear of the hall and Watch Stair roofs.
const RIBBON_POLE_M: Vec3 = Vec3::new(0.8, 40.0, 0.8);
const RIBBON_FLAG_M: Vec3 = Vec3::new(10.0, 4.0, 0.6);
// The losing Tender is cut in shallower letters (V2 L2073, R86): drawn at half alpha.
const SHALLOW_LETTERS_ALPHA: f32 = 0.5;
// The Table's labels belong to the world, so every HUD panel (layer 0 and up) covers them.
const TABLE_LABEL_LAYER: GlobalZIndex = GlobalZIndex(-1);

#[derive(Component)]
pub struct TableDeck;

#[derive(Component)]
pub struct PlaceView(pub Place);

/// A Plot's flat outline, shown while the shelf tool is armed.
#[derive(Component)]
pub struct PlotOutline;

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
pub struct PlaceLabel(pub Place);

#[derive(Component)]
pub struct SilhouetteLabel(
    #[cfg_attr(not(test), expect(dead_code, reason = "stable layout index"))] pub u8,
);

/// One of the Nine Falls cut on the Tally Wall, by its `nine_falls` index, top first (R19).
#[derive(Component)]
pub struct TallyName(
    #[cfg_attr(not(test), expect(dead_code, reason = "stable layout index"))] pub u8,
);

/// The Vault's warm light (R20, `vault.light`).
#[derive(Component)]
pub struct VaultLight;

/// The door box on the Vault's south face (R20).
#[derive(Component)]
pub struct VaultDoor;

/// The Covenant lamp's post: the lamp's place box (R23).
#[derive(Component)]
pub struct LampPost;

/// One of the lamp's segments, counted up from the post; lit while below `HudState.lamp.lit`.
#[derive(Component)]
pub struct LampSegment(pub u16);

/// The world-anchored plate under the lamp, showing `HudState.lamp.plate`. It is the lamp's only
/// label in live Home play (V2 L1526, R23).
#[derive(Component)]
pub struct LampPlate;

/// One of the Watch Stair's steps, west first (R24).
#[derive(Component)]
pub struct WatchStep(
    #[cfg_attr(not(test), expect(dead_code, reason = "stable layout index"))] pub u8,
);

/// One of the Cradle's box rigs, numbered in `cradle_rigs` order (V2 L1521).
#[derive(Component)]
pub struct CradleRig(
    #[cfg_attr(not(test), expect(dead_code, reason = "stable layout index"))] pub u8,
);

/// One of the seven Fallow islands the Watch Stair looks out on (R24, V2 L1527).
#[derive(Component)]
pub struct FallowIsland(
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
    let thickness = table.deck.thickness_m as f32;
    let deck_size = Vec3::new(width, thickness, depth);
    let deck = meshes.add(Surface::Masonry.mesh(deck_size, deck_size));
    let deck_material = materials.add(DECK_GREY);
    commands.spawn((
        ChildOf(geometry),
        TableDeck,
        OldCity,
        Surface::Masonry,
        mesh_box(
            &deck,
            &deck_material,
            Transform::from_xyz(0.0, table.root_height_m() - thickness * 0.5, 0.0),
        ),
    ));

    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let place_material = materials.add(PLACE_GREY);
    for place in &table.places {
        let foot = place_foot(table, place);
        let size = box_size(place.size_m);
        if place.place == Place::WatchStair {
            let steps = table.watch_stair.steps;
            commands
                .spawn((
                    ChildOf(geometry),
                    PlaceView(place.place),
                    OldCity,
                    Transform::from_translation(foot),
                    Visibility::Inherited,
                ))
                .with_children(|stair| {
                    let step_width = size.x / f32::from(steps);
                    for step in 0..steps {
                        let x = -size.x * 0.5 + (f32::from(step) + 0.5) * step_width;
                        let height = size.y * f32::from(steps - step) / f32::from(steps);
                        stair.spawn((
                            WatchStep(step),
                            ashlar_box(
                                meshes,
                                &place_material,
                                grounded_box(Vec3::X * x, Vec3::new(step_width, height, size.z)),
                            ),
                        ));
                    }
                });
        } else if matches!(place.place, Place::Plot(_)) {
            commands.spawn((
                ChildOf(geometry),
                PlaceView(place.place),
                OldCity,
                mesh_box(&cube, &place_material, grounded_box(foot, size)),
            ));
        } else if let Place::BenchHall(bench) = place.place {
            // Each hall owns its material, so a selection recolours that hall alone.
            let hall_material = materials.add(PLACE_GREY);
            commands.spawn((
                ChildOf(geometry),
                PlaceView(place.place),
                OldCity,
                HallView(bench),
                ashlar_box(meshes, &hall_material, grounded_box(foot, size)),
            ));
        } else {
            // The Vault owns its lit material (R20); the other places share the grey.
            let material = if place.place == Place::Vault {
                materials.add(vault_material(&table.vault.light))
            } else {
                place_material.clone()
            };
            let mut building = commands.spawn((
                ChildOf(geometry),
                PlaceView(place.place),
                OldCity,
                ashlar_box(meshes, &material, grounded_box(foot, size)),
            ));
            if place.place == Place::CovenantLamp {
                building.insert(LampPost).with_child(glow_insert(
                    &cube,
                    GlowInsert::Teal,
                    0.18,
                    0.40,
                ));
            }
        }
        commands.spawn((
            ChildOf(labels),
            PlaceLabel(place.place),
            OldCity,
            label_at(
                map_point(place.centre_m, table.label_alt_m(place)),
                theme,
                text.line(&format!("places.{}", place.place.key())),
                marks.tidewardens,
            ),
        ));
    }

    spawn_plot_outlines(commands, geometry, table, &cube, materials);

    let window_material = materials.add(WINDOW_GREY);
    let window_size = box_size(table.window_box_size_m);
    let window_mesh = meshes.add(Surface::Bronze.mesh(Vec3::ONE, window_size));
    for (index, &centre) in table.window_boxes.iter().enumerate() {
        let index = u8::try_from(index).expect("window box index fits in u8");
        let mut window = commands.spawn((
            ChildOf(geometry),
            WindowBox(index),
            OldCity,
            Surface::Bronze,
            mesh_box(
                &window_mesh,
                &window_material,
                grounded_box(ground_point(table, metres(centre)), window_size),
            ),
        ));
        if index == PREVIEW_AMBER_WINDOW {
            window.with_child(glow_insert(&window_mesh, GlowInsert::Amber, 0.0, 0.60));
        }
    }

    let stair_material = materials.add(STAIR_GREY);
    for (index, &[a, b]) in table.stair_segments.iter().enumerate() {
        let index = u8::try_from(index).expect("stair segment index fits in u8");
        let (centre, length, yaw) = segment_pose(a, b);
        let size = Vec3::new(length, STAIR_STRIP_HEIGHT_M, table.stair_width_m as f32);
        let transform = grounded_box(ground_point(table, centre), size)
            .with_rotation(Quat::from_rotation_y(yaw));
        commands.spawn((
            ChildOf(geometry),
            StairSegment(index),
            OldCity,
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
        // All six districts belong to both cities. F2 controls each block and its label together.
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

    spawn_tally_names(commands, labels, table, text, theme);
    spawn_library_marker(commands, labels, table, text, theme);
    let mut fittings = Fittings {
        commands,
        materials,
        geometry,
        cube: &cube,
        table,
    };
    fittings.spawn_vault_fittings();
    fittings.spawn_lamp_segments();
    fittings.spawn_fallow_islands();
    fittings.spawn_cradle_rigs();

    [geometry, labels]
}

/// The nine names on the Tally Wall's south face, in `nine_falls` order, top first (R19).
fn spawn_tally_names(
    commands: &mut Commands,
    labels: Entity,
    table: &TableLayout,
    text: &HomeText,
    theme: &UiTheme,
) {
    let names = text.list("nine_falls");
    for (index, (name, &[x, south, altitude])) in names
        .into_iter()
        .zip(&table.tally_wall.name_points)
        .enumerate()
    {
        let index = u8::try_from(index).expect("the Nine Falls fit in u8");
        commands.spawn((
            ChildOf(labels),
            TallyName(index),
            OldCity,
            label_at(
                map_point([x, south], altitude as f32),
                theme,
                name,
                UiTheme::PRIMARY_TEXT,
            ),
        ));
    }
}

/// The "Library" label over the Tally Wall slab. A click on it opens the Library (H34).
fn spawn_library_marker(
    commands: &mut Commands,
    labels: Entity,
    table: &TableLayout,
    text: &HomeText,
    theme: &UiTheme,
) {
    let [x, south, altitude] = table.tally_wall.library_marker;
    commands
        .spawn((
            ChildOf(labels),
            LibraryMarker,
            OldCity,
            Button,
            Interactive,
            Skin::Button(ButtonLook::Slate),
            label_at(
                map_point([x, south], altitude as f32),
                theme,
                text.line("library.title"),
                UiTheme::ACCENT,
            ),
        ))
        // A label lets the pointer through to the Table; this one takes the click.
        .insert(Pickable::default())
        .observe(|_: On<Activate>, mut commands: Commands| {
            commands.trigger(OpenLibrary { card: None });
        });
}

/// What the Table's fixed fittings share while `spawn_table` builds them.
struct Fittings<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    materials: &'a mut Assets<StandardMaterial>,
    geometry: Entity,
    cube: &'a Handle<Mesh>,
    table: &'a TableLayout,
}

impl Fittings<'_, '_, '_> {
    /// The Vault's light over its roof and the door in its south face (R20).
    fn spawn_vault_fittings(&mut self) {
        let vault = self.table.place_box(Place::Vault);
        let light = &self.table.vault.light;
        self.commands.spawn((
            ChildOf(self.geometry),
            VaultLight,
            OldCity,
            PointLight {
                color: vault_colour(light),
                range: light.range_m as f32,
                ..default()
            },
            Transform::from_translation(
                place_roof(self.table, vault) + Vec3::Y * VAULT_LIGHT_ABOVE_M,
            ),
        ));
        let door = self.materials.add(SILHOUETTE_GREY);
        let size = box_size(self.table.vault.door_size_m);
        self.commands.spawn((
            ChildOf(self.geometry),
            VaultDoor,
            OldCity,
            mesh_box(
                self.cube,
                &door,
                grounded_box(south_face_foot(self.table, vault), size),
            ),
        ));
    }

    /// The lamp's segments stacked on its post, each with its own material so each can light
    /// alone (R23, `lamp.segments`).
    fn spawn_lamp_segments(&mut self) {
        let post = self.table.place_box(Place::CovenantLamp);
        let roof = place_roof(self.table, post);
        for index in 0..self.table.lamp.segments {
            let material = self.materials.add(LAMP_SEGMENT_DARK);
            let foot = roof + Vec3::Y * f32::from(index) * LAMP_SEGMENT_PITCH_M;
            self.commands.spawn((
                ChildOf(self.geometry),
                LampSegment(index),
                OldCity,
                mesh_box(self.cube, &material, grounded_box(foot, LAMP_SEGMENT_M)),
            ));
        }
    }

    /// The seven lit Fallow islands at `fallow.spot_m` plus their offsets (R24, V2 L1527).
    fn spawn_fallow_islands(&mut self) {
        let fallow = &self.table.fallow;
        let size = box_size(fallow.island_size_m);
        let material = self.materials.add(StandardMaterial {
            base_color: FALLOW_ISLAND_GREY,
            emissive: FALLOW_GLOW.to_linear(),
            ..default()
        });
        for (index, &offset_m) in fallow.island_offsets_m.iter().enumerate() {
            let index = u8::try_from(index).expect("Fallow island index fits in u8");
            let foot = fallow_island_point(self.table, offset_m);
            self.commands.spawn((
                ChildOf(self.geometry),
                FallowIsland(index),
                mesh_box(self.cube, &material, grounded_box(foot, size)),
            ));
        }
    }

    /// The Cradle's box rigs on its roof, one per `cradle_rigs` point (V2 L1521).
    fn spawn_cradle_rigs(&mut self) {
        let cradle = self.table.place_box(Place::Cradle);
        let roof = self.table.roof_alt_m(cradle);
        let material = self.materials.add(CRADLE_RIG_GREY);
        for (index, point) in cradle_rigs(self.table).into_iter().enumerate() {
            let index = u8::try_from(index).expect("cradle.rigs is a u8");
            self.commands.spawn((
                ChildOf(self.geometry),
                CradleRig(index),
                OldCity,
                mesh_box(
                    self.cube,
                    &material,
                    grounded_box(map_point_f32(point, roof), CRADLE_RIG_M),
                ),
            ));
        }
    }
}

/// The Vault's light colour; `table.ron` validates it as `#RRGGBB`.
fn vault_colour(light: &VaultLightLayout) -> Color {
    Srgba::hex(&light.colour)
        .expect("table.ron validates vault.light.colour as #RRGGBB")
        .into()
}

/// The Vault's box glows in its light's colour (R20).
fn vault_material(light: &VaultLightLayout) -> StandardMaterial {
    StandardMaterial {
        base_color: PLACE_GREY,
        emissive: vault_colour(light).to_linear(),
        ..default()
    }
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

/// The ground point the case stands on at `spot`.
pub(super) fn case_point(table: &TableLayout, spot: CaseSpot) -> Vec3 {
    let at_m = match spot {
        CaseSpot::BenchHall => metres(table.case_centre_m()),
        CaseSpot::VaultDoor => {
            let vault = table.place_box(Place::Vault);
            let [east, south] = metres(vault.centre_m);
            let depth = box_size(vault.size_m).z;
            // Just south of the Vault's south face, where the opening view looks at it.
            [east, south + (depth + CASE_SIZE_M.z) * 0.5]
        }
    };
    ground_point(table, at_m)
}

/// The box of the case standing on the ground point `foot`, from that ground to its lid.
pub(super) fn case_bounds(foot: Vec3) -> Aabb3d {
    let half = CASE_SIZE_M * 0.5;
    Aabb3d::new(foot + Vec3::Y * half.y, half)
}

/// The sealed case as it is drawn, for the clicks it stops.
#[derive(SystemParam)]
pub(super) struct DrawnCase<'w, 's> {
    cases: Query<'w, 's, (Entity, &'static Transform), With<SealedCase>>,
    visibility: Query<'w, 's, (&'static Visibility, Option<&'static ChildOf>)>,
    city: Option<Res<'w, NewCity>>,
    mode: Option<Res<'w, HomeMode>>,
}

impl DrawnCase<'_, '_> {
    /// The drawn case's box, where it stands or moves; `None` while no case is drawn.
    pub(super) fn bounds(&self) -> Option<Aabb3d> {
        let (mut entity, transform) = self.cases.single().ok()?;
        // PreUpdate restores the old city even while the new one still covers it.
        // On F3 return, InheritedVisibility still describes the previous frame until PostUpdate.
        if city::shows(
            self.city.as_ref().map(Res::clone),
            self.mode.as_ref().map(Res::clone),
        ) {
            return None;
        }
        while let Ok((visibility, parent)) = self.visibility.get(entity) {
            match (visibility, parent) {
                (Visibility::Hidden, _) => return None,
                (Visibility::Inherited, Some(parent)) => entity = parent.parent(),
                _ => break,
            }
        }
        Some(case_bounds(transform.translation))
    }
}

/// Places the sealed case from the ledger in `HomeSystems::Sync`, and moves it after a filing.
/// The Tender's views and the covenant use props are mounted here too, beside the other
/// ledger-placed Table props.
pub(super) fn add_sealed_case(app: &mut App) {
    app.add_systems(
        Update,
        (spawn_missing_case, place_sealed_case, move_sealed_case)
            .chain()
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<HomeGame>),
    );
    add_tender_views(app);
    add_covenant_props(app);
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
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let seal = meshes.add(Cylinder::new(CASE_SEAL_RADIUS_M, CASE_RELIEF_M));
    let bronze = materials.add(CASE_BODY_BRONZE);
    let brass = materials.add(CASE_BRASS);
    let amber = materials.add(lit_material(CASE_AMBER));
    commands
        .spawn((
            SealedCase,
            OldCity,
            HomeScene,
            Transform::from_translation(at),
            Visibility::Inherited,
        ))
        .with_children(|case| {
            let body = grounded_box(Vec3::ZERO, CASE_BODY_M);
            case.spawn(mesh_box(&cube, &bronze, body));
            for east in CASE_BANDS_EAST_M {
                let band = grounded_box(Vec3::X * east, CASE_BAND_M);
                case.spawn(mesh_box(&cube, &brass, band));
            }
            case.spawn(mesh_box(&seal, &brass, case_seal_pose()));
            case.spawn(mesh_box(&cube, &amber, case_strip_pose()));
        });
}

/// The round seal, flat against the middle of the case's south face.
fn case_seal_pose() -> Transform {
    Transform::from_xyz(0.0, CASE_BODY_M.y * 0.5, CASE_FRONT_RELIEF_SOUTH_M)
        .with_rotation(Quat::from_rotation_x(FRAC_PI_2))
}

fn case_strip_pose() -> Transform {
    let foot = Vec3::new(
        CASE_STRIP_EAST_M,
        CASE_STRIP_ABOVE_DECK_M,
        CASE_FRONT_RELIEF_SOUTH_M,
    );
    grounded_box(foot, CASE_STRIP_M)
}

/// A material that glows in its own colour.
fn lit_material(colour: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: colour,
        emissive: colour.to_linear(),
        ..default()
    }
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

/// The amber ring round the Fallow islands, lit while any Tender is filed (V2 L1312, R24).
#[derive(Component)]
pub struct FallowRing;

/// One of the two flagship box impostors, its index in `fallow.flagships` (V2 L1312, R24).
#[derive(Component)]
pub struct FlagshipImpostor(pub u8);

/// A Tender card on the Vault, its index in `ledger.tenders` (V2 L1523, R20).
#[derive(Component)]
pub struct VaultCard(pub u8);

/// The line a Vault card shows, so that a changed ledger hangs the cards again.
#[derive(Component)]
struct VaultCardLine(String);

/// The Fallow ring, the flagship impostors and the Vault's Tender cards follow the ledger and the
/// tick in `HomeSystems::Sync`: on entering Home as after every step (Decision M12-10).
fn add_tender_views(app: &mut App) {
    app.add_systems(
        Update,
        (
            (spawn_missing_fallow_views, show_fallow_views).chain(),
            hang_vault_cards,
        )
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<HomeGame>),
    );
}

/// Where the two flagship impostors stand, or `None` while they are off the Fallow. They show
/// from the rival's filing until the Weighing's report is in, each sliding in one straight line
/// from its rim to its ring point between the dawn of the later of `impostors_from_day` and the
/// rival's day and the dawn of `weighing_day` (V2 L1312, L1566).
fn flagship_points(sim: &HomeSim, fallow: &FallowLayout) -> Option<[[f32; 2]; 2]> {
    let weighing = sim
        .ledger()
        .weighing
        .as_ref()
        .filter(|weighing| weighing.report.is_none())?;
    let rules = &sim.data().tender;
    let [_, rival] = &weighing.tenders;
    let from = rules.impostors_from_day.max(rival.day_filed);
    let pm = slide_pm(sim.tick(), from, rules.weighing_day);
    Some(
        fallow
            .flagships
            .each_ref()
            .map(|flagship| slide_point(metres(flagship.rim), metres(flagship.ring), pm)),
    )
}

fn shown(on: bool) -> Visibility {
    if on {
        Visibility::Visible
    } else {
        Visibility::Hidden
    }
}

/// The ring and both flagships, hidden until the ledger shows them: on entering Home.
fn spawn_missing_fallow_views(
    mut commands: Commands,
    look: Res<HomeLook>,
    rings: Query<(), With<FallowRing>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !rings.is_empty() {
        return;
    }
    let fallow = &look.table.fallow;
    let radius = fallow.ring_radius_m();
    let hoop = meshes.add(Torus::new(
        radius - FALLOW_RING_HALF_WIDTH_M,
        radius + FALLOW_RING_HALF_WIDTH_M,
    ));
    let amber = materials.add(lit_material(FALLOW_RING_AMBER));
    commands.spawn((
        FallowRing,
        HomeScene,
        Mesh3d(hoop),
        MeshMaterial3d(amber),
        Transform::from_translation(
            root_point(&look.table, metres(fallow.spot_m)) + Vec3::Y * FALLOW_RING_LIFT_M,
        ),
        Visibility::Hidden,
    ));
    let hull = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let slate = materials.add(FLAGSHIP_SLATE);
    for (index, flagship) in fallow.flagships.iter().enumerate() {
        let index = u8::try_from(index).expect("two flagships fit in u8");
        commands.spawn((
            FlagshipImpostor(index),
            HomeScene,
            Transform::from_translation(root_point(&look.table, metres(flagship.rim))),
            Visibility::Hidden,
            children![mesh_box(
                &hull,
                &slate,
                grounded_box(Vec3::ZERO, FLAGSHIP_M)
            )],
        ));
    }
}

fn show_fallow_views(
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    mut rings: Query<&mut Visibility, With<FallowRing>>,
    mut flagships: Query<(&FlagshipImpostor, &mut Transform, &mut Visibility), Without<FallowRing>>,
) {
    let lit = !game.sim.ledger().tenders.is_empty();
    for mut visibility in &mut rings {
        visibility.set_if_neq(shown(lit));
    }
    let points = flagship_points(&game.sim, &look.table.fallow);
    for (flagship, mut transform, mut visibility) in &mut flagships {
        let point = points.map(|points| points[usize::from(flagship.0)]);
        visibility.set_if_neq(shown(point.is_some()));
        if let Some(point) = point {
            let at = root_point(&look.table, point);
            if transform.translation != at {
                transform.translation = at;
            }
        }
    }
}

/// Hangs one card per filed Tender on the Vault, in ledger order, again whenever the lines change.
fn hang_vault_cards(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    cards: Query<(Entity, &VaultCard, &VaultCardLine)>,
) {
    let wanted: Vec<String> = game
        .sim
        .ledger()
        .tenders
        .iter()
        .map(|tender| vault_line(tender, game.sim.data(), &look.text))
        .collect();
    let mut hung: Vec<(u8, &str)> = cards
        .iter()
        .map(|(_, card, line)| (card.0, line.0.as_str()))
        .collect();
    hung.sort_unstable();
    if hung
        .iter()
        .map(|(_, line)| *line)
        .eq(wanted.iter().map(String::as_str))
    {
        return;
    }
    for (card, ..) in &cards {
        commands.entity(card).despawn();
    }
    let foot = place_foot(&look.table, look.table.place_box(Place::Vault));
    // The rules file at most two Tenders, the finder's and the rival's (`Weighing::tenders`).
    for (index, (line, &[east, south, up])) in wanted
        .into_iter()
        .zip(&look.table.vault.card_offsets)
        .enumerate()
    {
        let index = u8::try_from(index).expect("two Vault cards fit in u8");
        let point = foot + Vec3::new(east as f32, up as f32, south as f32);
        commands.spawn((
            HomeScene,
            OldCity,
            VaultCard(index),
            label_at(point, &theme, &line, UiTheme::PRIMARY_TEXT),
            VaultCardLine(line.clone()),
        ));
    }
}

/// A built use's prop on the Table (V2 L1546, R28): one per `ledger.built` entry, whether the
/// Say or a free-use button built it (M14 Task 9).
#[derive(Component)]
pub struct UseProp;

/// The Season Board's prop, the board of day-tiles beside the Weigh House (V2 L3424).
#[derive(Component)]
pub struct SeasonBoardProp;

/// The covenant use's ribbon, in its area's colour, while the lamp burns (V2 L1928, R28).
#[derive(Component)]
pub struct Ribbon;

/// The Open Almanac notice board (V2 L1547).
#[derive(Component)]
pub struct NoticeBoard;

/// A prop's world label: the Season Tables line or the Fallow Trim's number.
#[derive(Component)]
pub struct PropLabel;

/// The root of the covenant props, holding what they show; rebuilt when the ledger changes it.
#[derive(Component, Default, PartialEq)]
struct PropsOnTable {
    props: Vec<PropView>,
    notice_board: bool,
}

impl PropsOnTable {
    fn of(game: &HomeGame, look: &HomeLook) -> Self {
        let ledger = game.sim.ledger();
        Self {
            props: props(ledger, &look.table, &look.text),
            notice_board: notice_board(ledger, game.sim.data()),
        }
    }

    fn is_empty(&self) -> bool {
        self.props.is_empty() && !self.notice_board
    }
}

/// Shows the built uses' props, their ribbons, the notice board and the Tally Wall's line from
/// the ledger in `HomeSystems::Sync`: on entering Home, and again whenever a build, a Mark, a new
/// day, the lamp or the Say changes what they show. In live Home play the Covenant lamp's
/// segments and plate follow the HUD's read model too.
fn add_covenant_props(app: &mut App) {
    app.add_systems(
        Update,
        (
            (clear_stale_props, spawn_missing_props).chain(),
            show_tally_line,
        )
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<HomeGame>),
    )
    .add_systems(
        OnEnter(AppState::Home),
        spawn_lamp_plate.run_if(resource_exists::<HudState>),
    )
    .add_systems(
        Update,
        (light_lamp_segments, show_lamp_plate, hide_lamp_place_label)
            .after(update_hud_state)
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<HudState>),
    );
}

/// Lights each lamp segment below `HudState.lamp.lit` in the covenant area's colour (R23).
fn light_lamp_segments(
    hud: Res<HudState>,
    segments: Query<(&LampSegment, &MeshMaterial3d<StandardMaterial>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(model) = &hud.0 else {
        return;
    };
    let lit_ink = model
        .stack
        .as_ref()
        .map_or(UiTheme::NEUTRAL, |row| area_ink(row.area))
        .to_linear();
    for (segment, material) in &segments {
        let emissive = if segment.0 < model.lamp.lit {
            lit_ink
        } else {
            LinearRgba::BLACK
        };
        // AssetMut marks a change only when written, so an unchanged segment stays quiet.
        if let Some(mut current) = materials.get_mut(&material.0)
            && current.emissive != emissive
        {
            current.emissive = emissive;
        }
    }
}

/// The plate hangs under the lamp post's south face; its words come from `HudState` each frame.
fn spawn_lamp_plate(mut commands: Commands, look: Res<HomeLook>, theme: Res<UiTheme>) {
    let post = look.table.place_box(Place::CovenantLamp);
    commands.spawn((
        LampPlate,
        OldCity,
        HomeScene,
        table_label(
            south_face_foot(&look.table, post),
            Val2::percent(-50.0, 0.0),
            widgets::label(
                &theme,
                "",
                widgets::SMALL_TEXT_PX,
                UiFont::BodyMedium,
                UiTheme::PRIMARY_TEXT,
            ),
        ),
    ));
}

/// The plate names the lamp, so the lamp's place label leaves the layout. `project_anchors` owns
/// the label's `Visibility` and would show it again.
fn hide_lamp_place_label(mut labels: Query<(&PlaceLabel, &mut Node), Added<PlaceLabel>>) {
    for (label, mut node) in &mut labels {
        if label.0 == Place::CovenantLamp {
            node.display = Display::None;
        }
    }
}

fn show_lamp_plate(
    hud: Res<HudState>,
    plates: Query<&Children, With<LampPlate>>,
    mut texts: Query<&mut Text>,
) {
    let Some(model) = &hud.0 else {
        return;
    };
    for children in &plates {
        if let Ok(mut text) = texts.get_mut(children[0])
            && text.0 != model.lamp.plate
        {
            text.0.clone_from(&model.lamp.plate);
        }
    }
}

/// The Tally Wall's line for the Weighing (V2 L2073, R86), hung under the nine names: the head,
/// the Say holder's Tender, then the other's. It holds the words it shows.
#[derive(Component)]
pub struct TallyWallLine(TallyText);

/// Cuts the ledger's Tally line on the Tally Wall, and recuts it when the line changes.
fn show_tally_line(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    shown: Query<(Entity, &TallyWallLine)>,
) {
    let wanted = game
        .sim
        .ledger()
        .tally_line
        .as_ref()
        .map(|line| tally_text(line, game.sim.data(), &look.text));
    if shown
        .iter()
        .any(|(_, line)| Some(&line.0) == wanted.as_ref())
    {
        return;
    }
    for (stale, _) in &shown {
        commands.entity(stale).despawn();
    }
    if let Some(tally) = wanted {
        commands.spawn(tally_line_at(under_the_names(&look.table), &theme, tally));
    }
}

/// The foot of the last of the nine names: the line hangs from it, top edge first.
fn under_the_names(table: &TableLayout) -> Vec3 {
    let [x, south, altitude] = *table
        .tally_wall
        .name_points
        .last()
        .expect("table.ron holds the nine Tally Wall names");
    map_point([x, south], altitude as f32)
}

/// Three Mono lines on one chip, as MOCK SayCard cuts them; the losing Tender is shallower.
fn tally_line_at(point: Vec3, theme: &UiTheme, tally: TallyText) -> impl Bundle {
    let lost_ink = if tally.lost_shallow {
        UiTheme::PRIMARY_TEXT.with_alpha(SHALLOW_LETTERS_ALPHA)
    } else {
        UiTheme::PRIMARY_TEXT
    };
    let next_line = |words: &str, ink: Color| {
        (
            TextSpan::new(format!("\n{words}")),
            theme.font(UiFont::Mono, widgets::SMALL_TEXT_PX),
            TextColor(ink),
            Pickable::IGNORE,
        )
    };
    let cut = (
        widgets::label(
            theme,
            tally.head.clone(),
            widgets::SMALL_TEXT_PX,
            UiFont::Mono,
            UiTheme::PRIMARY_TEXT,
        ),
        children![
            next_line(&tally.held, UiTheme::PRIMARY_TEXT),
            next_line(&tally.lost, lost_ink),
        ],
    );
    (
        HomeScene,
        OldCity,
        table_label(point, Val2::percent(-50.0, 0.0), cut),
        TallyWallLine(tally),
    )
}

fn clear_stale_props(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    shown: Query<(Entity, &PropsOnTable)>,
    labels: Query<Entity, With<PropLabel>>,
) {
    let wanted = PropsOnTable::of(&game, &look);
    let stale: Vec<Entity> = shown
        .iter()
        .filter(|(_, props)| **props != wanted)
        .map(|(root, _)| root)
        .collect();
    if stale.is_empty() {
        return;
    }
    for entity in stale.into_iter().chain(&labels) {
        commands.entity(entity).despawn();
    }
}

fn spawn_missing_props(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    shown: Query<(), With<PropsOnTable>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let wanted = PropsOnTable::of(&game, &look);
    if !shown.is_empty() || wanted.is_empty() {
        return;
    }
    let mut kit = PropKit {
        commands: &mut commands,
        materials: &mut materials,
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        look: &look,
        theme: &theme,
    };
    kit.spawn_props(wanted);
}

/// What the covenant prop spawners share.
struct PropKit<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    materials: &'a mut Assets<StandardMaterial>,
    cube: Handle<Mesh>,
    look: &'a HomeLook,
    theme: &'a UiTheme,
}

impl PropKit<'_, '_, '_> {
    fn spawn_props(&mut self, shown: PropsOnTable) {
        let root = self
            .commands
            .spawn((HomeScene, Transform::IDENTITY, Visibility::Inherited))
            .id();
        for prop in &shown.props {
            self.spawn_use_prop(root, prop);
        }
        if shown.notice_board {
            self.spawn_notice_board(root);
        }
        self.commands.entity(root).insert(shown);
    }

    fn spawn_use_prop(&mut self, root: Entity, prop: &PropView) {
        let foot = map_point(prop.at_m, prop.foot_alt_m);
        let entity = self
            .commands
            .spawn((
                UseProp,
                ChildOf(root),
                Transform::from_translation(foot),
                Visibility::Inherited,
            ))
            .id();
        match &prop.kind {
            PropKind::SeasonBoard { tiles, flipped } => {
                self.commands
                    .entity(entity)
                    .insert((SeasonBoardProp, OldCity));
                self.spawn_season_board(entity, *tiles, *flipped);
            }
            PropKind::FallowTrim { raised, step_m } => {
                self.spawn_raised_islands(entity, foot, *raised, *step_m);
                let number = self
                    .look
                    .text
                    .line("trim_number")
                    .replace("{n}", &raised.to_string());
                self.spawn_label(foot, &number);
            }
            PropKind::SeasonTables { line } => self.spawn_label(foot, line),
        }
        if let Some(area) = prop.ribbon {
            self.spawn_ribbon(entity, area);
        }
    }

    /// The board, its first `flipped` day-tiles lighter, on its south face (V2 L3424).
    fn spawn_season_board(&mut self, prop: Entity, tiles: u8, flipped: u8) {
        let columns = tiles.min(SEASON_TILE_COLUMNS);
        let rows = tiles.div_ceil(SEASON_TILE_COLUMNS);
        let board = Vec3::new(
            f32::from(columns) * SEASON_TILE_PITCH_M + SEASON_BOARD_MARGIN_M,
            f32::from(rows) * SEASON_TILE_PITCH_M + SEASON_BOARD_MARGIN_M,
            SEASON_BOARD_DEPTH_M,
        );
        let slate = self.materials.add(SEASON_BOARD_SLATE);
        self.commands.spawn((
            ChildOf(prop),
            mesh_box(&self.cube, &slate, grounded_box(Vec3::ZERO, board)),
        ));
        let unflipped = self.materials.add(SEASON_TILE_GREY);
        let lighter = self.materials.add(SEASON_TILE_FLIPPED);
        for tile in 0..tiles {
            let material = if tile < flipped { &lighter } else { &unflipped };
            let column = f32::from(tile % SEASON_TILE_COLUMNS);
            let row = f32::from(tile / SEASON_TILE_COLUMNS);
            let centre = Vec3::new(
                (column - f32::from(columns.saturating_sub(1)) * 0.5) * SEASON_TILE_PITCH_M,
                board.y - SEASON_BOARD_MARGIN_M * 0.5 - (row + 0.5) * SEASON_TILE_PITCH_M,
                (board.z + SEASON_TILE_M.z) * 0.5,
            );
            self.commands.spawn((
                ChildOf(prop),
                mesh_box(
                    &self.cube,
                    material,
                    Transform::from_translation(centre).with_scale(SEASON_TILE_M),
                ),
            ));
        }
    }

    /// The first `raised` Fallow island impostors, standing `step_m` above the others (V2 L1546).
    /// They hang from the city's root, so the prop's own `foot` is taken off again.
    fn spawn_raised_islands(&mut self, prop: Entity, foot: Vec3, raised: u8, step_m: u32) {
        let fallow = &self.look.table.fallow;
        let size = box_size(fallow.island_size_m);
        let lift = Vec3::Y * step_m as f32;
        let islands: Vec<Vec3> = fallow
            .island_offsets_m
            .iter()
            .take(usize::from(raised))
            .map(|&offset_m| fallow_island_point(&self.look.table, offset_m) + lift - foot)
            .collect();
        let grey = self.materials.add(PLACE_GREY);
        for centre in islands {
            self.commands.spawn((
                ChildOf(prop),
                mesh_box(&self.cube, &grey, grounded_box(centre, size)),
            ));
        }
    }

    /// A pole with a flag in the area's UiTheme colour (owner call V2 16.1 #5).
    fn spawn_ribbon(&mut self, prop: Entity, area: Area) {
        let pole = self.materials.add(STAIR_GREY);
        let flag = self.materials.add(StandardMaterial {
            base_color: area_ink(area),
            unlit: true,
            ..default()
        });
        let flag_centre = Vec3::new(
            RIBBON_FLAG_M.x * 0.5,
            RIBBON_POLE_M.y - RIBBON_FLAG_M.y * 0.5,
            0.0,
        );
        self.commands.spawn((
            Ribbon,
            OldCity,
            ChildOf(prop),
            Transform::IDENTITY,
            Visibility::Inherited,
            children![
                mesh_box(&self.cube, &pole, grounded_box(Vec3::ZERO, RIBBON_POLE_M)),
                mesh_box(
                    &self.cube,
                    &flag,
                    Transform::from_translation(flag_centre).with_scale(RIBBON_FLAG_M),
                ),
            ],
        ));
    }

    fn spawn_notice_board(&mut self, root: Entity) {
        let foot = ground_point(&self.look.table, metres(self.look.table.notice_board.at));
        let wood = self.materials.add(NOTICE_BOARD_WOOD);
        self.commands.spawn((
            NoticeBoard,
            OldCity,
            ChildOf(root),
            Transform::from_translation(foot),
            Visibility::Inherited,
            children![mesh_box(
                &self.cube,
                &wood,
                grounded_box(Vec3::ZERO, NOTICE_BOARD_M)
            )],
        ));
    }

    fn spawn_label(&mut self, foot: Vec3, line: &str) {
        self.commands.spawn((
            PropLabel,
            OldCity,
            HomeScene,
            label_at(
                foot + Vec3::Y * self.look.table.prop_label_height_m as f32,
                self.theme,
                line,
                UiTheme::PRIMARY_TEXT,
            ),
        ));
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

/// A brass outline over each Plot, hidden until B arms the shelf tool.
fn spawn_plot_outlines(
    commands: &mut Commands,
    geometry: Entity,
    table: &TableLayout,
    cube: &Handle<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let brass = materials.add(PLOT_OUTLINE);
    for place in &table.places {
        let Place::Plot(plot) = place.place else {
            continue;
        };
        let size = box_size(place.size_m);
        commands
            .spawn((
                ChildOf(geometry),
                PlotOutline,
                OldCity,
                Transform::IDENTITY,
                Visibility::Hidden,
            ))
            .with_children(|outline| {
                for bar in outline_bars(plot_top(table, plot), [size.x, size.z]) {
                    outline.spawn((mesh_box(cube, &brass, bar), NotShadowCaster));
                }
            });
    }
}

/// Shows both Plots' outlines while the shelf tool is armed, and hides them once it is not.
pub(super) fn show_armed_plots(
    tool: Res<ShelfTool>,
    mut outlines: Query<&mut Visibility, With<PlotOutline>>,
) {
    let wanted = if tool.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut outlines {
        visibility.set_if_neq(wanted);
    }
}

/// The middle of a Plot's top face, where its outline and its Garden shelf stand.
pub(super) fn plot_top(table: &TableLayout, plot: PlotId) -> Vec3 {
    place_roof(table, table.place_box(Place::Plot(plot)))
}

/// The four bars of a flat outline standing on `foot`, around a `width` by `depth` footprint.
pub(super) fn outline_bars(foot: Vec3, [width, depth]: [f32; 2]) -> [Transform; 4] {
    let inset = OUTLINE_BAR_M * 0.5;
    let (half_width, half_depth) = (width * 0.5 - inset, depth * 0.5 - inset);
    let along_east = Vec3::new(width, OUTLINE_HEIGHT_M, OUTLINE_BAR_M);
    let along_south = Vec3::new(OUTLINE_BAR_M, OUTLINE_HEIGHT_M, depth);
    [
        grounded_box(foot - Vec3::Z * half_depth, along_east),
        grounded_box(foot + Vec3::Z * half_depth, along_east),
        grounded_box(foot - Vec3::X * half_width, along_south),
        grounded_box(foot + Vec3::X * half_width, along_south),
    ]
}

pub(super) fn bench_roof_anchor(table: &TableLayout, bench: BenchId) -> Vec3 {
    let hall = table.place_box(Place::BenchHall(bench));
    let size = box_size(hall.size_m);
    // Keep the steam source inside the roof and away from the centred label.
    place_roof(table, hall) + Vec3::new(size.x * 0.35, 0.0, -size.z * 0.35)
}

/// The middle of the foot of `place`.
fn place_foot(table: &TableLayout, place: &PlaceBox) -> Vec3 {
    map_point(place.centre_m, table.foot_alt_m(place))
}

/// The middle of the roof of `place`.
pub(super) fn place_roof(table: &TableLayout, place: &PlaceBox) -> Vec3 {
    map_point(place.centre_m, table.roof_alt_m(place))
}

/// The middle of the bottom edge of the south face of `place`.
fn south_face_foot(table: &TableLayout, place: &PlaceBox) -> Vec3 {
    place_foot(table, place) + Vec3::Z * box_size(place.size_m).z * 0.5
}

/// The ground at a map point, for what stands in the city outside the Places.
fn ground_point(table: &TableLayout, at_m: [f32; 2]) -> Vec3 {
    map_point_f32(at_m, table.ground_height_m(at_m))
}

/// A map point at the height of the city's root, for what hangs from it.
fn root_point(table: &TableLayout, at_m: [f32; 2]) -> Vec3 {
    map_point_f32(at_m, table.root_height_m())
}

/// Where the Fallow island `offset_m` from the Fallow's spot hangs.
fn fallow_island_point(table: &TableLayout, offset_m: [i32; 2]) -> Vec3 {
    let spot_m = table.fallow.spot_m;
    root_point(
        table,
        metres([0, 1].map(|axis| spot_m[axis] + offset_m[axis])),
    )
}

fn metres(point: [i32; 2]) -> [f32; 2] {
    point.map(|value| value as f32)
}

pub(super) fn map_point([x, south]: [i32; 2], altitude: f32) -> Vec3 {
    Vec3::new(x as f32, altitude, south as f32)
}

fn map_point_f32([x, south]: [f32; 2], altitude: f32) -> Vec3 {
    Vec3::new(x, altitude, south)
}

pub(super) fn box_size([width, depth, height]: [i32; 3]) -> Vec3 {
    Vec3::new(width as f32, height as f32, depth as f32)
}

pub(super) fn grounded_box(foot: Vec3, size: Vec3) -> Transform {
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

/// A one-line label standing on `point`.
pub(super) fn label_at(point: Vec3, theme: &UiTheme, text: &str, colour: Color) -> impl Bundle {
    table_label(
        point,
        Val2::percent(-50.0, -100.0),
        widgets::label(
            theme,
            text,
            widgets::SMALL_TEXT_PX,
            UiFont::BodyMedium,
            colour,
        ),
    )
}

/// A chip anchored to `point` on the Table, offset by `translation` and drawn below the HUD.
fn table_label(point: Vec3, translation: Val2, contents: impl Bundle) -> impl Bundle {
    (
        WorldAnchor(point),
        TABLE_LABEL_LAYER,
        UiTransform::from_translation(translation),
        widgets::chip_at(
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            contents,
        ),
    )
}

#[cfg(test)]
mod tests {
    use af_home::{
        command::{HomeAction, Prompt},
        sim::HomeSim,
        testkit::{
            Staged, act, from_state, home, refusal, run_to_tick, staged, start_day1, state_of,
        },
        time::{TICKS_PER_DAY, dawn_of, dusk_of},
        trace::run_to_block,
    };
    use bevy::{camera::primitives::MeshAabb, ecs::system::SystemState, text::FontSize};

    use super::super::{
        covenant_scene::say_homes::{after_the_say, staged_save},
        ground::StreetGrid,
        home_app_mounting,
        hud::{HomeHud, StackRowButton, add_hud},
        hud_model::hud_model,
        layout::builtin_table,
    };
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
        app.add_systems(Startup, spawn_marked_table);
        app.update();
        app
    }

    fn spawn_marked_table(
        mut commands: Commands,
        theme: Res<UiTheme>,
        mut meshes: ResMut<Assets<Mesh>>,
        mut materials: ResMut<Assets<StandardMaterial>>,
    ) {
        spawn_table(
            &mut commands,
            &builtin_table(),
            &HomeText::builtin().unwrap(),
            &MARKS,
            &theme,
            &mut meshes,
            &mut materials,
        );
    }

    /// Live Home standing at `sim`: the Table, its ledger-placed props and the HUD.
    fn live_table_app(sim: HomeSim) -> App {
        city_app(builtin_table(), sim)
    }

    /// Live Home standing at `sim` in the city that `table` lays out.
    fn city_app(table: TableLayout, sim: HomeSim) -> App {
        let mut app = home_app_mounting(sim, |app| {
            app.world_mut().resource_mut::<HomeLook>().table = table;
            add_hud(app);
            add_sealed_case(app);
            app.add_systems(OnEnter(AppState::Home), spawn_marked_city);
        });
        app.update();
        app
    }

    fn spawn_marked_city(
        mut commands: Commands,
        look: Res<HomeLook>,
        theme: Res<UiTheme>,
        mut meshes: ResMut<Assets<Mesh>>,
        mut materials: ResMut<Assets<StandardMaterial>>,
    ) {
        spawn_table(
            &mut commands,
            &look.table,
            &look.text,
            &MARKS,
            &theme,
            &mut meshes,
            &mut materials,
        );
    }

    const RISE_M: f32 = 10.0;

    /// Today's city with every Place `RISE_M` over the root.
    fn city_with_raised_places() -> TableLayout {
        let mut table = builtin_table();
        for place in &mut table.places {
            place.foot_cm = 1_000;
        }
        table
    }

    /// Today's city with streets `RISE_M` over the root on a rectangle of the map.
    fn city_with_high_streets(north_west_m: [i32; 2], [width, depth]: [usize; 2]) -> TableLayout {
        let mut table = builtin_table();
        let streets = vec![Some(RISE_M); width * depth];
        table.street_grid = Some(StreetGrid::new(north_west_m, width, &streets).unwrap());
        table
    }

    /// Where every `C` stands, or where its label is anchored, west to east and north to south.
    fn points<C: Component>(app: &mut App) -> Vec<Vec3> {
        let world = app.world_mut();
        let mut points: Vec<Vec3> = world
            .query_filtered::<(Option<&WorldAnchor>, Option<&Transform>), With<C>>()
            .iter(world)
            .map(|(anchor, pose)| {
                anchor
                    .map(|anchor| anchor.0)
                    .or(pose.map(|pose| pose.translation))
                    .expect("it stands somewhere")
            })
            .collect();
        points.sort_by(|a, b| {
            let key = |point: &Vec3| [point.x, point.z, point.y];
            key(a).partial_cmp(&key(b)).unwrap()
        });
        assert!(!points.is_empty());
        points
    }

    /// Every `C` of `risen` stands as in `flat`, but `RISE_M` higher.
    fn assert_all_rise<C: Component>(flat: &mut App, risen: &mut App) {
        let expected: Vec<Vec3> = points::<C>(flat)
            .into_iter()
            .map(|point| point + Vec3::Y * RISE_M)
            .collect();
        assert_same_points::<C>(&points::<C>(risen), &expected);
    }

    /// Every `C` of `risen` stands as in `flat`, but higher by the street under it.
    fn assert_rise_with_the_ground<C: Component>(flat: &mut App, risen: &mut App) {
        let on_the_flat = points::<C>(flat);
        let table = &risen.world().resource::<HomeLook>().table;
        let expected: Vec<Vec3> = on_the_flat
            .iter()
            .map(|point| {
                let street_m = table.ground_height_m([point.x, point.z]) - table.root_height_m();
                *point + Vec3::Y * street_m
            })
            .collect();
        assert_ne!(
            expected,
            on_the_flat,
            "no {} on the high streets",
            name::<C>()
        );
        assert_same_points::<C>(&points::<C>(risen), &expected);
    }

    fn assert_same_points<C: Component>(found: &[Vec3], expected: &[Vec3]) {
        assert_eq!(found.len(), expected.len(), "{}", name::<C>());
        for (found, expected) in found.iter().zip(expected) {
            assert!(
                found.abs_diff_eq(*expected, 0.001),
                "{}: {found} instead of {expected}",
                name::<C>()
            );
        }
    }

    fn name<C>() -> &'static str {
        std::any::type_name::<C>()
    }

    #[test]
    fn a_raised_place_takes_its_label_and_its_fittings_along() {
        let flat = &mut live_table_app(staged_save("say_people_win"));
        let raised = &mut city_app(city_with_raised_places(), staged_save("say_people_win"));
        assert_all_rise::<PlaceView>(flat, raised);
        assert_all_rise::<PlaceLabel>(flat, raised);
        assert_all_rise::<LampSegment>(flat, raised);
        assert_all_rise::<LampPlate>(flat, raised);
        assert_all_rise::<CradleRig>(flat, raised);
        assert_all_rise::<VaultLight>(flat, raised);
        assert_all_rise::<VaultDoor>(flat, raised);
        assert_all_rise::<VaultCard>(flat, raised);
    }

    #[test]
    fn a_raised_hall_takes_its_season_tables_along() {
        let sim = || after_the_say("say_science_tidewardens");
        let flat = &mut live_table_app(sim());
        let raised = &mut city_app(city_with_raised_places(), sim());
        assert_all_rise::<UseProp>(flat, raised);
        assert_all_rise::<PropLabel>(flat, raised);
    }

    #[test]
    fn a_raised_plot_and_a_raised_hall_take_their_tops_along() {
        let (flat, raised) = (builtin_table(), city_with_raised_places());
        let rise = Vec3::Y * RISE_M;
        for plot in [PlotId(0), PlotId(1)] {
            assert_eq!(plot_top(&raised, plot), plot_top(&flat, plot) + rise);
        }
        for bench in [BenchId(0), BenchId(1)] {
            let steam = bench_roof_anchor(&flat, bench);
            assert_eq!(bench_roof_anchor(&raised, bench), steam + rise);
        }
    }

    #[test]
    fn whatever_stands_in_the_streets_rises_with_them() {
        // The high streets reach from the case at the Vault's door to the Season Board.
        let high_streets = city_with_high_streets([-340, -70], [480, 380]);
        let flat = &mut live_table_app(staged_save("say_people_win"));
        let risen = &mut city_app(high_streets, staged_save("say_people_win"));
        assert_rise_with_the_ground::<WindowBox>(flat, risen);
        assert_rise_with_the_ground::<StairSegment>(flat, risen);
        assert_rise_with_the_ground::<SealedCase>(flat, risen);
        assert_rise_with_the_ground::<SeasonBoardProp>(flat, risen);
        assert_rise_with_the_ground::<NoticeBoard>(flat, risen);
    }

    /// Today's city with high streets that reach out under the whole Fallow.
    fn city_with_streets_under_the_fallow() -> TableLayout {
        let table = city_with_high_streets([1_270, -300], [460, 100]);
        let fallow = &table.fallow;
        let rims = fallow.flagships.each_ref().map(|flagship| flagship.rim);
        for at_m in rims.into_iter().chain([fallow.spot_m]) {
            assert_ne!(table.ground_height_m(metres(at_m)), table.root_height_m());
        }
        table
    }

    #[test]
    fn the_fallow_its_ring_and_the_flagships_stay_when_the_streets_rise() {
        let flat = &mut live_table_app(day_twelve());
        let risen = &mut city_app(city_with_streets_under_the_fallow(), day_twelve());
        assert_eq!(points::<FallowIsland>(risen), points::<FallowIsland>(flat));
        assert_eq!(points::<FallowRing>(risen), points::<FallowRing>(flat));
        assert_eq!(
            points::<FlagshipImpostor>(risen),
            points::<FlagshipImpostor>(flat)
        );
    }

    /// Where the Fallow Trim's raised islands hang in the world.
    fn trimmed_islands(app: &mut App) -> Vec<Vec3> {
        let world = app.world_mut();
        let (prop, parts) = world
            .query_filtered::<(&Transform, &Children), With<UseProp>>()
            .single(world)
            .unwrap();
        let foot = prop.translation;
        let parts = parts.to_vec();
        let mut islands = world.query_filtered::<&Transform, With<Mesh3d>>();
        parts
            .into_iter()
            .filter_map(|part| {
                let island = islands.get(world, part).ok()?;
                Some(foot + island.translation)
            })
            .collect()
    }

    #[test]
    fn the_raised_fallow_islands_stay_when_the_streets_and_the_watch_stair_rise() {
        let sim = || after_the_say("say_planet_tidewardens");
        let mut table = city_with_streets_under_the_fallow();
        table.places = city_with_raised_places().places;
        let flat = &mut live_table_app(sim());
        let risen = &mut city_app(table, sim());
        assert_all_rise::<UseProp>(flat, risen);
        let islands = trimmed_islands(risen);
        assert_eq!(islands.len(), 3);
        assert_same_points::<UseProp>(&islands, &trimmed_islands(flat));
    }

    /// The Table labels in the layout that read `words`.
    fn laid_out_labels(app: &mut App, words: &str) -> Vec<Entity> {
        let world = app.world_mut();
        let mut labels = world.query_filtered::<(Entity, &Node, &Children), With<WorldAnchor>>();
        let world: &World = world;
        labels
            .iter(world)
            .filter(|(_, node, _)| node.display != Display::None)
            .filter(|(_, _, children)| {
                world
                    .get::<Text>(children[0])
                    .is_some_and(|text| text.0 == words)
            })
            .map(|(label, ..)| label)
            .collect()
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
    fn all_six_districts_spawn_at_their_authored_positions_outside_the_old_base() {
        let scratch = Scratch::new("table-districts");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        let table = builtin_table();
        let mut districts: Vec<_> = table
            .silhouettes
            .iter()
            .map(|row| row.district.as_str())
            .collect();
        districts.sort_unstable();
        assert_eq!(
            districts,
            ["bower", "ledges", "masts", "roots", "skirts", "stillworks"]
        );
        let mut blocks = world.query::<(Entity, &SilhouetteView)>();
        for (entity, block) in blocks.iter(world) {
            let row = &table.silhouettes[usize::from(block.0)];
            assert!(
                world.get::<OldCity>(entity).is_none(),
                "{} block",
                row.district
            );
            let transform = world.get::<Transform>(entity).unwrap();
            let [x, z] = row.centre_m.map(|m| m as f32);
            let [bottom, top] = row.alt_m.map(|m| m as f32);
            let [width, depth] = row.size_m.map(|m| m as f32);
            assert_eq!(transform.translation, Vec3::new(x, (bottom + top) * 0.5, z));
            assert_eq!(transform.scale, Vec3::new(width, top - bottom, depth));
        }
        let mut labels = world.query::<(&SilhouetteLabel, Has<OldCity>)>();
        for (label, old) in labels.iter(world) {
            assert!(
                !old,
                "{} label",
                table.silhouettes[usize::from(label.0)].district
            );
        }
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
    fn the_tally_wall_carries_the_nine_falls_in_order() {
        // R19, V2 L5558 to L5570: top first, at table.ron's name points.
        let scratch = Scratch::new("table-tally-names");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        let table = builtin_table();
        let mut names: Vec<(u8, Vec3, String)> = world
            .query::<(&TallyName, &WorldAnchor, &Children)>()
            .iter(world)
            .map(|(name, anchor, children)| {
                let text = world.get::<Text>(children[0]).unwrap().0.clone();
                (name.0, anchor.0, text)
            })
            .collect();
        names.sort_by_key(|(index, ..)| *index);
        let text = HomeText::builtin().unwrap();
        let expected: Vec<(u8, Vec3, String)> = text
            .list("nine_falls")
            .into_iter()
            .zip(&table.tally_wall.name_points)
            .enumerate()
            .map(|(index, (name, &[x, south, altitude]))| {
                let point = Vec3::new(x as f32, altitude as f32, south as f32);
                (u8::try_from(index).unwrap(), point, name.to_owned())
            })
            .collect();
        assert_eq!(expected.len(), 9);
        assert_eq!(expected[0].2, "Highforge");
        assert_eq!(names, expected);
    }

    #[test]
    fn the_vault_is_lit_and_has_a_door() {
        // R20: an emissive box, a PointLight in vault.light's colour and range, a south door.
        let scratch = Scratch::new("table-vault");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        let table = builtin_table();
        let lights: Vec<PointLight> = world
            .query_filtered::<&PointLight, With<VaultLight>>()
            .iter(world)
            .cloned()
            .collect();
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].color, vault_colour(&table.vault.light));
        assert_eq!(lights[0].range, table.vault.light.range_m as f32);
        let door = world
            .query_filtered::<&Transform, With<VaultDoor>>()
            .single(world)
            .unwrap();
        let vault = table.place_box(Place::Vault);
        let [x, south] = vault.centre_m;
        let south_face = south as f32 + vault.size_m[1] as f32 * 0.5;
        assert_eq!(door.translation.x, x as f32);
        assert_eq!(door.translation.z, south_face);
        let material = world
            .query::<(&PlaceView, &MeshMaterial3d<StandardMaterial>)>()
            .iter(world)
            .find_map(|(view, material)| (view.0 == Place::Vault).then(|| material.0.clone()))
            .unwrap();
        let materials = world.resource::<Assets<StandardMaterial>>();
        assert_ne!(
            materials.get(&material).unwrap().emissive,
            LinearRgba::BLACK
        );
    }

    #[test]
    fn the_lamp_has_30_segments_lit_from_the_hud_state() {
        // R23, V2 L1526: segments below HudState.lamp.lit glow; the rest stay dark.
        let scratch = Scratch::new("table-lamp");
        let mut app = table_app(&scratch);
        let mut model = hud_model(
            &staged(Staged::ShelfDayEight),
            &HomeText::builtin().unwrap(),
            &builtin_table(),
            &HomeSelection::default(),
        );
        model.lamp.lit = 15;
        app.insert_resource(HudState(Some(model)))
            .add_systems(Update, light_lamp_segments);
        app.update();
        assert_eq!(count::<LampPost>(&mut app), 1);
        assert_eq!(lit_segments(&mut app), (0..15).collect::<Vec<u16>>());

        {
            let mut hud = app.world_mut().resource_mut::<HudState>();
            hud.0.as_mut().unwrap().lamp.lit = 0;
        }
        app.update();
        assert_eq!(lit_segments(&mut app), Vec::<u16>::new());
    }

    /// Every lamp segment's index, checked to be 30, and the lit ones returned in order.
    fn lit_segments(app: &mut App) -> Vec<u16> {
        let world = app.world_mut();
        let segments: Vec<(u16, Handle<StandardMaterial>)> = world
            .query::<(&LampSegment, &MeshMaterial3d<StandardMaterial>)>()
            .iter(world)
            .map(|(segment, material)| (segment.0, material.0.clone()))
            .collect();
        assert_eq!(segments.len(), usize::from(builtin_table().lamp.segments));
        assert_eq!(segments.len(), 30);
        let materials = world.resource::<Assets<StandardMaterial>>();
        let mut lit: Vec<u16> = segments
            .into_iter()
            .filter(|(_, material)| materials.get(material).unwrap().emissive != LinearRgba::BLACK)
            .map(|(index, _)| index)
            .collect();
        lit.sort_unstable();
        lit
    }

    #[test]
    fn the_watch_stair_has_its_table_ron_steps_and_seven_lit_islands() {
        // R24, V2 L1527: the steps come from table.ron; the islands sit at the Fallow spot.
        let scratch = Scratch::new("table-watch-fallow");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        let table = builtin_table();
        assert_indices(
            world.query::<&WatchStep>().iter(world).map(|step| step.0),
            table.watch_stair.steps,
        );
        assert_eq!(table.watch_stair.steps, 4);
        let mut islands: Vec<(u8, Vec3, Handle<StandardMaterial>)> = world
            .query::<(&FallowIsland, &Transform, &MeshMaterial3d<StandardMaterial>)>()
            .iter(world)
            .map(|(island, pose, material)| (island.0, pose.translation, material.0.clone()))
            .collect();
        islands.sort_by_key(|(index, ..)| *index);
        assert_eq!(islands.len(), 7);
        let [spot_x, spot_south] = table.fallow.spot_m;
        let size = box_size(table.fallow.island_size_m);
        let materials = world.resource::<Assets<StandardMaterial>>();
        for ((_, centre, material), &[east, south]) in
            islands.iter().zip(&table.fallow.island_offsets_m)
        {
            let foot = Vec3::new(
                (spot_x + east) as f32,
                table.deck.top_alt_m as f32,
                (spot_south + south) as f32,
            );
            assert_eq!(*centre, foot + Vec3::Y * size.y * 0.5);
            assert_ne!(materials.get(material).unwrap().emissive, LinearRgba::BLACK);
        }
    }

    #[test]
    fn the_cradle_stands_its_twenty_six_rigs_numbered_in_cradle_rigs_order() {
        // V2 L1521, Addition A23: one rig per `cradle_rigs` point, spawned with the scene.
        let scratch = Scratch::new("table-cradle-rigs");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        let table = builtin_table();
        assert_eq!(table.cradle.rigs, 26);
        assert_indices(
            world.query::<&CradleRig>().iter(world).map(|rig| rig.0),
            table.cradle.rigs,
        );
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

    /// Home standing at `sim`, the clock paused, with the Table's ledger-placed props mounted.
    fn props_app(sim: HomeSim) -> App {
        let mut app = home_app_mounting(sim, add_sealed_case);
        app.update();
        app
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<C>>().iter(world).count()
    }

    /// The ribbons hanging directly from a use prop.
    fn prop_ribbons(app: &mut App) -> usize {
        let mut props = app.world_mut().query_filtered::<&Children, With<UseProp>>();
        let world = app.world();
        props
            .iter(world)
            .flat_map(|children| children.iter())
            .filter(|&child| world.get::<Ribbon>(child).is_some())
            .count()
    }

    fn prop_label_lines(app: &mut App) -> Vec<String> {
        let mut labels = app
            .world_mut()
            .query_filtered::<&Children, With<PropLabel>>();
        let world = app.world();
        labels
            .iter(world)
            .flat_map(|children| children.iter())
            .filter_map(|child| world.get::<Text>(child).map(|text| text.0.clone()))
            .collect()
    }

    #[test]
    fn the_say_spawns_one_prop_with_a_ribbon() {
        let mut app = props_app(staged_save("say_people_win"));
        assert_eq!(count::<UseProp>(&mut app), 1);
        assert_eq!(prop_ribbons(&mut app), 1);
        assert_eq!(count::<NoticeBoard>(&mut app), 1);
        assert!(
            prop_label_lines(&mut app).is_empty(),
            "the board has no label"
        );
    }

    #[test]
    fn a_home_before_the_say_has_no_props_and_no_notice_board() {
        let mut app = props_app(staged(Staged::ShelfDayEight));
        assert_eq!(count::<UseProp>(&mut app), 0);
        assert_eq!(count::<NoticeBoard>(&mut app), 0);
        assert_eq!(count::<PropLabel>(&mut app), 0);
        assert_eq!(count::<TallyWallLine>(&mut app), 0);
    }

    #[test]
    fn the_tally_wall_shows_one_line_after_the_say() {
        // R86, V2 L2073: under the nine names, the losing Tender cut in shallower letters.
        let mut app = props_app(staged_save("say_people_win"));
        let world = app.world_mut();
        let mut lines = world.query_filtered::<(&WorldAnchor, &Children), With<TallyWallLine>>();
        let (anchor, children) = lines.single(world).unwrap();
        let (anchor, cut) = (anchor.0, children[0]);
        let [x, south, altitude] = builtin_table().tally_wall.name_points[8];
        assert_eq!(anchor, Vec3::new(x as f32, altitude as f32, south as f32));
        assert_eq!(
            world.get::<Text>(cut).unwrap().0,
            "Year 340, Month 1, day 15: Long Count, Carried, 1,050 to 450"
        );
        let next_lines: Vec<(String, Color)> = world
            .get::<Children>(cut)
            .unwrap()
            .iter()
            .map(|span| {
                (
                    world.get::<TextSpan>(span).unwrap().0.clone(),
                    world.get::<TextColor>(span).unwrap().0,
                )
            })
            .collect();
        assert_eq!(
            next_lines,
            [
                (
                    "\nTidewardens: People, Season Board".to_owned(),
                    UiTheme::PRIMARY_TEXT
                ),
                (
                    "\nIroncrown: Science, Season Tables".to_owned(),
                    UiTheme::PRIMARY_TEXT.with_alpha(SHALLOW_LETTERS_ALPHA)
                ),
            ]
        );
    }

    #[test]
    fn the_ribbon_comes_off_the_standing_prop_when_the_lamp_goes_out() {
        let mut app = props_app(staged_save("say_people_win"));
        {
            let mut game = app.world_mut().resource_mut::<HomeGame>();
            let mut state = state_of(&game.sim);
            state.ledger.covenant.as_mut().unwrap().out = true;
            let (data, setup) = (game.sim.data().clone(), game.sim.setup().clone());
            game.sim = from_state(data, setup, state);
        }
        app.update();
        assert_eq!(count::<UseProp>(&mut app), 1);
        assert_eq!(prop_ribbons(&mut app), 0);
        assert_eq!(count::<NoticeBoard>(&mut app), 1);
    }

    #[test]
    fn the_planet_say_numbers_its_trim_on_the_watch_stair() {
        let mut app = props_app(after_the_say("say_planet_tidewardens"));
        assert_eq!(count::<UseProp>(&mut app), 1);
        assert_eq!(prop_ribbons(&mut app), 1);
        assert_eq!(count::<NoticeBoard>(&mut app), 0);
        assert_eq!(prop_label_lines(&mut app), ["Relics trimmed this Month: 3"]);
    }

    #[test]
    fn the_science_say_hangs_its_tables_line_over_bench_1() {
        let mut app = props_app(after_the_say("say_science_tidewardens"));
        assert_eq!(count::<UseProp>(&mut app), 1);
        assert_eq!(
            prop_label_lines(&mut app),
            ["Count House tables: Planetary research 20% faster"]
        );
    }

    /// Home loaded from the staged save `free_use_d46`: the lamp out at the dawn of day 46, the
    /// Say's Season Tables standing and Season Board readied.
    fn free_use_sim() -> HomeSim {
        let sim = staged_save("free_use_d46");
        let ledger = sim.ledger();
        assert!(ledger.prompts.contains(&Prompt::FreeUse));
        assert!(
            ledger
                .covenant
                .as_ref()
                .is_some_and(|covenant| covenant.out)
        );
        assert_eq!(ledger.built.len(), 1);
        assert_eq!(ledger.built[0].use_id, "PLA-2c.Science");
        assert!(ledger.marks.is_empty());
        sim
    }

    #[test]
    fn a_button_build_adds_its_prop_without_a_ribbon() {
        let mut app = props_app(free_use_sim());
        assert_eq!(count::<UseProp>(&mut app), 1);
        assert_eq!(count::<SeasonBoardProp>(&mut app), 0);
        // The Say's prop lost its ribbon when the lamp went out (V2 L1928).
        assert_eq!(prop_ribbons(&mut app), 0);

        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::BuildUse {
                use_id: "PLA-2c.People".into(),
            });
        for _ in 0..5 {
            app.update();
        }
        let sim = &app.world().resource::<HomeGame>().sim;
        assert!(refusal(sim.events()).is_none());
        assert_eq!(sim.ledger().built.len(), 2);
        assert_eq!(count::<UseProp>(&mut app), 2);
        assert_eq!(count::<SeasonBoardProp>(&mut app), 1);
        assert_eq!(prop_ribbons(&mut app), 0);
        // A button sets no Mark, so no notice board (V2 L2026).
        assert_eq!(count::<NoticeBoard>(&mut app), 0);
        assert_eq!(
            prop_label_lines(&mut app),
            ["Count House tables: Planetary research 20% faster"]
        );
    }

    #[test]
    fn a_lamp_that_is_out_shows_out_and_no_stack_row() {
        let mut app = home_app_mounting(free_use_sim(), |app| {
            add_hud(app);
            add_sealed_case(app);
        });
        app.update();
        let model = app.world().resource::<HudState>().0.as_ref().unwrap();
        assert!(model.stack.is_none());
        assert_eq!(model.lamp.lit, 0);
        let world = app.world_mut();
        let rows: Vec<Visibility> = world
            .query_filtered::<&Visibility, With<StackRowButton>>()
            .iter(world)
            .copied()
            .collect();
        assert_eq!(rows, [Visibility::Hidden]);
        let plate = world
            .query_filtered::<&Children, With<LampPlate>>()
            .single(world)
            .unwrap()[0];
        assert_eq!(world.get::<Text>(plate).unwrap().0, "Out");
    }

    #[test]
    fn the_covenant_lamp_has_one_label_its_plate_in_live_home() {
        let mut app = live_table_app(home());
        let labels = laid_out_labels(&mut app, "Covenant lamp");
        assert_eq!(labels.len(), 1);
        assert!(app.world().get::<LampPlate>(labels[0]).is_some());
        assert_eq!(laid_out_labels(&mut app, "Vault").len(), 1);
    }

    #[test]
    fn the_covenant_lamp_keeps_its_place_label_where_no_plate_hangs() {
        let scratch = Scratch::new("table-lamp-label");
        let mut app = table_app(&scratch);
        let labels = laid_out_labels(&mut app, "Covenant lamp");
        assert_eq!(labels.len(), 1);
        assert!(app.world().get::<PlaceLabel>(labels[0]).is_some());
    }

    #[test]
    fn every_table_label_is_drawn_below_every_hud_panel() {
        // After the Say the Tally Wall's line hangs too, beside the place labels and the plate.
        let mut app = live_table_app(staged_save("say_people_win"));
        assert_eq!(count::<TallyWallLine>(&mut app), 1);
        let world = app.world_mut();
        let layer = |z: Option<&GlobalZIndex>| z.map_or(0, |z| z.0);
        let top_label = world
            .query_filtered::<Option<&GlobalZIndex>, With<WorldAnchor>>()
            .iter(world)
            .map(layer)
            .max()
            .expect("the Table has labels");
        let lowest_panel = world
            .query_filtered::<Option<&GlobalZIndex>, (With<HomeHud>, Without<ChildOf>)>()
            .iter(world)
            .map(layer)
            .min()
            .expect("live Home has HUD panels");
        assert!(
            top_label < lowest_panel,
            "labels reach layer {top_label}, panels start at {lowest_panel}"
        );
    }

    /// Home with Long Count proved at the dusk of day 10 and the Tender card open, nothing filed.
    fn tender_open() -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dusk_of(10) + 1);
        assert!(sim.ledger().prompts.contains(&Prompt::Tender));
        assert!(sim.ledger().tenders.is_empty());
        sim
    }

    /// `tender_open` with Planet filed by the player at the dusk of day 10.
    fn planet_filed() -> HomeSim {
        let mut sim = tender_open();
        let events = act(&mut sim, HomeAction::FileTender { area: Area::Planet });
        assert_eq!(refusal(&events), None);
        assert_eq!(sim.ledger().tenders.len(), 1);
        sim
    }

    /// `planet_filed`, run to noon of day 12: the rival filed at the dawn of day 11.
    fn day_twelve() -> HomeSim {
        let mut sim = planet_filed();
        run_to_tick(&mut sim, dawn_of(12) + TICKS_PER_DAY / 2);
        let ledger = sim.ledger();
        assert_eq!(ledger.tenders.len(), 2);
        assert_eq!(ledger.tenders[1].faction, Faction::Ironcrown);
        assert_eq!(ledger.tenders[1].day_filed, 11);
        assert!(ledger.weighing.as_ref().is_some_and(|w| w.report.is_none()));
        sim
    }

    /// Each part of the sealed case: its material and its bounds about the case's deck point.
    fn case_parts(app: &mut App) -> Vec<(StandardMaterial, Vec3, Vec3)> {
        let world = app.world_mut();
        let children = world
            .query_filtered::<&Children, With<SealedCase>>()
            .single(world)
            .unwrap();
        let meshes = world.resource::<Assets<Mesh>>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        children
            .iter()
            .map(|part| {
                let part = world.entity(part);
                let mesh = meshes.get(&part.get::<Mesh3d>().unwrap().0).unwrap();
                let material = &part.get::<MeshMaterial3d<StandardMaterial>>().unwrap().0;
                let pose = part.get::<Transform>().unwrap();
                let bounds = mesh.get_aabb().unwrap();
                let centre = pose.transform_point(bounds.center.into());
                let half = (pose.rotation * (pose.scale * Vec3::from(bounds.half_extents))).abs();
                let material = materials.get(material).unwrap().clone();
                (material, centre - half, centre + half)
            })
            .collect()
    }

    #[test]
    fn the_sealed_case_is_a_banded_chest_with_a_seal_and_a_lit_strip_on_its_south_face() {
        let mut app = props_app(tender_open());
        let parts = case_parts(&mut app);
        let painted = |colour| {
            parts
                .iter()
                .filter(move |(material, ..)| material.base_color == colour)
        };
        assert_eq!(painted(CASE_BODY_BRONZE).count(), 1);
        assert_eq!(painted(CASE_BRASS).count(), CASE_BANDS_EAST_M.len() + 1);
        assert_eq!(painted(CASE_AMBER).count(), 1);

        let &(_, _, body_max) = painted(CASE_BODY_BRONZE).next().unwrap();
        let (_, seal_min, seal_max) = painted(CASE_BRASS)
            .find(|(_, min, max)| (max.x - min.x - 2.0 * CASE_SEAL_RADIUS_M).abs() < 0.01)
            .expect("the case has a round seal");
        let (strip, strip_min, strip_max) = painted(CASE_AMBER).next().unwrap();
        assert_ne!(strip.emissive, LinearRgba::BLACK);
        for (min, max) in [(seal_min, seal_max), (strip_min, strip_max)] {
            assert!(min.z <= body_max.z + 0.01 && max.z > body_max.z, "{max}");
            assert!(min.y > 0.0 && max.y < body_max.y, "{min} to {max}");
        }
    }

    /// The corners of the box all the case's parts fill, about the case's deck point.
    fn case_extent(app: &mut App) -> (Vec3, Vec3) {
        case_parts(app)
            .into_iter()
            .map(|(_, min, max)| (min, max))
            .reduce(|(min, max), (part_min, part_max)| (min.min(part_min), max.max(part_max)))
            .unwrap()
    }

    #[test]
    fn the_case_parts_fill_the_case_size_and_stay_smaller_than_the_hall() {
        let mut app = props_app(tender_open());
        let (min, max) = case_extent(&mut app);
        let half = CASE_SIZE_M * 0.5;
        assert!(min.abs_diff_eq(Vec3::new(-half.x, 0.0, -half.z), 0.01));
        assert!(max.abs_diff_eq(Vec3::new(half.x, CASE_SIZE_M.y, half.z), 0.01));

        let hall = box_size(
            builtin_table()
                .place_box(Place::BenchHall(BenchId(0)))
                .size_m,
        );
        assert!(CASE_SIZE_M.cmplt(hall).all());
    }

    #[test]
    fn the_drawn_case_box_is_the_box_its_parts_fill_at_the_hall_and_at_the_vault_door() {
        for (sim, spot) in [
            (tender_open(), CaseSpot::BenchHall),
            (planet_filed(), CaseSpot::VaultDoor),
        ] {
            let mut app = props_app(sim);
            let (min, max) = case_extent(&mut app);
            let world = app.world_mut();
            let foot = case_point(&world.resource::<HomeLook>().table, spot);
            let mut drawn = SystemState::<DrawnCase>::new(world);
            let bounds = drawn
                .get(world)
                .unwrap()
                .bounds()
                .expect("the case is drawn");
            for (corner, part) in [(bounds.min, min), (bounds.max, max)] {
                assert!(
                    Vec3::from(corner).abs_diff_eq(foot + part, 0.01),
                    "{spot:?}: {bounds:?}"
                );
            }
        }
    }

    #[test]
    fn drawn_case_leaves_the_ray_to_the_hall_when_hidden_directly_or_by_a_parent() {
        use crate::home::pick::{Solid, TableSolids, ray_toward};

        let mut app = props_app(tender_open());
        let world = app.world_mut();
        let case = world
            .query_filtered::<Entity, With<SealedCase>>()
            .single(world)
            .unwrap();
        let parent = world
            .spawn((Transform::default(), Visibility::Inherited))
            .id();
        world.entity_mut(case).insert(ChildOf(parent));
        let table = builtin_table();
        let target = case_point(&table, CaseSpot::BenchHall) + Vec3::Y * 5.0;
        let ray = ray_toward(target + Vec3::Z * 20.0, target);
        let mut drawn = SystemState::<DrawnCase>::new(world);
        let mut first = |world: &World| {
            TableSolids {
                layout: &table,
                case: drawn.get(world).unwrap().bounds(),
            }
            .first_under(ray)
        };
        let hall = Some(Solid::Place(Place::BenchHall(BenchId(0))));
        assert_eq!(first(world), Some(Solid::SealedCase));
        world.entity_mut(case).insert(Visibility::Hidden);
        assert_eq!(first(world), hall);
        world.entity_mut(case).insert(Visibility::Inherited);
        world.entity_mut(parent).insert(Visibility::Hidden);
        assert_eq!(first(world), hall);
        world.entity_mut(parent).insert(Visibility::Visible);
        assert_eq!(first(world), Some(Solid::SealedCase));
    }

    #[test]
    fn drawn_case_follows_the_moving_chest() {
        let mut app = props_app(tender_open());
        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::FileTender { area: Area::Planet });
        crate::home::tests::run(&mut app, 10);
        let world = app.world_mut();
        let (transform, step) = world
            .query::<(&Transform, &CaseMove)>()
            .single(world)
            .unwrap();
        let foot = transform.translation;
        assert!(foot != step.from && foot != step.to);
        let mut drawn = SystemState::<DrawnCase>::new(world);
        assert_eq!(drawn.get(world).unwrap().bounds(), Some(case_bounds(foot)));
    }

    #[test]
    fn drawn_case_returns_in_the_first_input_on_f3() {
        use crate::home::{live_home_app, tests::add_headless_visibility};
        use crate::tests::{key, tap};
        use bevy::input::ButtonState;

        #[derive(Resource, Default)]
        struct Samples(Vec<(HomeMode, bool, bool)>);

        let scratch = Scratch::new("case-f3");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        app.world_mut().resource_mut::<HomeGame>().sim = tender_open();
        app.update();
        app.insert_resource(NewCity::showing())
            .init_resource::<Samples>();
        // The headless launch has no city asset source. Reproduce hide.rs's writes around
        // real F3, Home input and visibility propagation for the inherited case root.
        app.add_systems(
            PreUpdate,
            |mut case: Single<&mut Visibility, With<SealedCase>>| {
                **case = Visibility::Inherited;
            },
        );
        app.add_systems(
            PostUpdate,
            (|mut case: Single<&mut Visibility, With<SealedCase>>| {
                **case = Visibility::Hidden;
            })
            .run_if(city::shows)
            .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        );
        fn sample(
            drawn: DrawnCase,
            mode: Res<HomeMode>,
            inherited: Single<&InheritedVisibility, With<SealedCase>>,
            mut samples: ResMut<Samples>,
        ) {
            samples
                .0
                .push((*mode, inherited.get(), drawn.bounds().is_some()));
        }
        // Preview suppresses Input. Only the real input set may record the return frame.
        app.add_systems(
            Update,
            (
                sample
                    .before(HomeSystems::Input)
                    .run_if(crate::home::previewing),
                sample.in_set(HomeSystems::Input),
            ),
        );
        tap(&mut app, KeyCode::F3);
        key(&mut app, KeyCode::F3, ButtonState::Pressed);
        app.update();
        assert_eq!(
            app.world().resource::<Samples>().0,
            [
                (HomeMode::Preview, true, false),
                (HomeMode::Preview, false, false),
                (HomeMode::Live, false, true),
            ]
        );
    }

    fn ring_visibility(app: &mut App) -> Visibility {
        let world = app.world_mut();
        *world
            .query_filtered::<&Visibility, With<FallowRing>>()
            .single(world)
            .unwrap()
    }

    /// Each flagship impostor's visibility and its (east, south) point, in `fallow.flagships` order.
    fn flagships(app: &mut App) -> Vec<(Visibility, [f32; 2])> {
        let world = app.world_mut();
        let mut found: Vec<(u8, Visibility, [f32; 2])> = world
            .query::<(&FlagshipImpostor, &Visibility, &Transform)>()
            .iter(world)
            .map(|(flagship, visibility, transform)| {
                let at = transform.translation;
                (flagship.0, *visibility, [at.x, at.z])
            })
            .collect();
        found.sort_by_key(|(index, ..)| *index);
        assert_eq!(found.len(), 2);
        found
            .into_iter()
            .map(|(_, visibility, point)| (visibility, point))
            .collect()
    }

    /// Each Vault card's index and the text it shows, in index order.
    fn vault_cards(app: &mut App) -> Vec<(u8, String)> {
        let mut cards = app.world_mut().query::<(&VaultCard, &Children)>();
        let world = app.world();
        let mut found: Vec<(u8, String)> = cards
            .iter(world)
            .map(|(card, children)| {
                let text = children
                    .iter()
                    .find_map(|child| world.get::<Text>(child))
                    .expect("a Vault card shows its line");
                (card.0, text.0.clone())
            })
            .collect();
        found.sort();
        found
    }

    #[test]
    fn the_ring_lights_when_the_tender_is_filed() {
        let mut app = props_app(tender_open());
        assert_eq!(ring_visibility(&mut app), Visibility::Hidden);
        assert!(vault_cards(&mut app).is_empty());

        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::FileTender { area: Area::Planet });
        for _ in 0..5 {
            app.update();
        }
        let sim = &app.world().resource::<HomeGame>().sim;
        assert_eq!(refusal(sim.events()), None);
        assert_eq!(sim.ledger().tenders.len(), 1);
        assert_eq!(ring_visibility(&mut app), Visibility::Visible);
        // The flagships wait for the rival's Tender.
        assert!(
            flagships(&mut app)
                .iter()
                .all(|(visibility, _)| *visibility == Visibility::Hidden)
        );
        assert_eq!(
            vault_cards(&mut app),
            [(0, "Tidewardens: Planet, Fallow Trim".to_owned())]
        );
    }

    #[test]
    fn the_impostors_show_from_the_rival_and_stand_at_the_ring_at_the_call() {
        // Noon of day 12 is 360 of the 960 ticks from the dawn of day 11 to the dawn of day 15:
        // 375 thousandths of each 80 m slide, 30 m in from the rim.
        let mut app = props_app(day_twelve());
        assert_eq!(
            flagships(&mut app),
            [
                (Visibility::Visible, [1_310.0, -250.0]),
                (Visibility::Visible, [1_690.0, -250.0]),
            ]
        );
        assert_eq!(ring_visibility(&mut app), Visibility::Visible);

        let mut called = planet_filed();
        run_to_block(&mut called, TICKS_PER_DAY * 5);
        assert!(called.ledger().prompts.contains(&Prompt::Call));
        assert!(called.tick() >= dawn_of(15));
        let mut app = props_app(called);
        let ring_points: Vec<_> = builtin_table()
            .fallow
            .flagships
            .iter()
            .map(|flagship| {
                (
                    Visibility::Visible,
                    flagship.ring.map(|metres| metres as f32),
                )
            })
            .collect();
        assert_eq!(flagships(&mut app), ring_points);
    }

    #[test]
    fn the_vault_carries_both_tender_cards_after_the_rival() {
        let mut app = props_app(day_twelve());
        assert_eq!(
            vault_cards(&mut app),
            [
                (0, "Tidewardens: Planet, Fallow Trim".to_owned()),
                (1, "Ironcrown: People, Season Board".to_owned()),
            ]
        );
        let table = builtin_table();
        let vault = table.place_box(Place::Vault);
        let foot = map_point(vault.centre_m, table.deck.top_alt_m as f32);
        let world = app.world_mut();
        let mut anchors: Vec<(u8, Vec3)> = world
            .query::<(&VaultCard, &WorldAnchor)>()
            .iter(world)
            .map(|(card, anchor)| (card.0, anchor.0))
            .collect();
        anchors.sort_by_key(|(index, _)| *index);
        let hung: Vec<(u8, Vec3)> = table
            .vault
            .card_offsets
            .iter()
            .zip(0..)
            .map(|(&[east, south, up], index)| {
                (
                    index,
                    foot + Vec3::new(east as f32, up as f32, south as f32),
                )
            })
            .collect();
        assert_eq!(anchors, hung);
    }

    #[test]
    fn the_flagships_leave_once_the_report_is_in_and_the_ring_and_cards_stay() {
        let sim = staged_save("say_people_win");
        let weighing = sim.ledger().weighing.as_ref().unwrap();
        assert!(weighing.report.is_some());
        let mut app = props_app(sim);
        assert!(
            flagships(&mut app)
                .iter()
                .all(|(visibility, _)| *visibility == Visibility::Hidden)
        );
        assert_eq!(ring_visibility(&mut app), Visibility::Visible);
        assert_eq!(vault_cards(&mut app).len(), 2);
    }
}
