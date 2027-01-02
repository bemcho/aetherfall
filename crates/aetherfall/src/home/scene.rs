//! Table anchors, live labels, case picking and selection feedback.

use af_home::{
    command::HomeEvent,
    data::HomeData,
    ids::{BenchId, PlotId},
    ledger::{DiscoveryState, Ledger},
};
use af_sim::ids::Faction;
use bevy::{
    ecs::system::SystemParam,
    light::NotShadowCaster,
    prelude::*,
    shape::Aabb3d,
    ui_widgets::{Activate, Button},
};
use std::time::Duration;

use super::{
    HomeMode, HomeScene, HomeSystems, LiveLabel,
    art::{
        city::{self, NewCity},
        glow::GlowInsert,
    },
    covenant_scene::{PropKind, TallyText, props, tally_text},
    driver::{HomeEventMsg, HomeGame, HomeLook},
    hud::{HudState, update_hud_state},
    input::ShelfTool,
    layout::{Place, PlaceBox, TableLayout, segment_pose},
    library::{LibraryMarker, OpenLibrary},
    pick::HomeSelection,
    text::{HomeText, vault_line},
    views::case_at_vault,
};
use crate::{
    AppState,
    ui_feedback::{Interactive, ReduceMotion, Skin, Tween},
    ui_theme::{ButtonLook, UiFont, UiTheme},
    widgets::{self, Fanned, WorldAnchor},
};

pub(super) const PROP_GREY: Color = Color::srgb(0.54, 0.54, 0.54);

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

// The original pick volume extends south of the hall, clear of the stair-street.
const CASE_SIZE_M: Vec3 = Vec3::new(40.0, 18.0, 30.0);

// M12 Task 9: a filed Tender carries the case from Bench 1's hall to the Vault door in 2 s.
const CASE_MOVE: Duration = Duration::from_secs(2);

// The losing Tender is cut in shallower letters (V2 L2073, R86): drawn at half alpha.
const SHALLOW_LETTERS_ALPHA: f32 = 0.5;
// The Table's labels belong to the world, so every HUD panel (layer 0 and up) covers them.
const TABLE_LABEL_LAYER: GlobalZIndex = GlobalZIndex(-1);

/// Identity parent shared by the authored districts, gameplay anchors and art.
#[derive(Component)]
pub(super) struct TableGeometry;

/// Old street layout and its amber light share the deck's city visibility.
#[derive(Component)]
pub struct TableDeck;

#[derive(Component)]
pub struct PlaceView(
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "semantic place for Table art mounting")
    )]
    pub Place,
);

/// A Plot's flat outline, shown while the shelf tool is armed.
#[derive(Component)]
pub struct PlotOutline;

/// Selection outline over a Bench hall.
#[derive(Component)]
pub struct HallView(pub BenchId);

#[derive(Component)]
pub struct AmberWindowAnchor(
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
pub struct SilhouetteLabel(pub u8);

/// One of the Nine Falls cut on the Tally Wall, by its `nine_falls` index, top first (R19).
#[derive(Component)]
pub struct TallyName(
    #[cfg_attr(not(test), expect(dead_code, reason = "stable layout index"))] pub u8,
);

/// The Covenant lamp's light anchor (R23).
#[derive(Component)]
pub struct LampPost;

/// The world-anchored plate under the lamp, showing `HudState.lamp.plate`. It is the lamp's only
/// label in live Home play (V2 L1526, R23).
#[derive(Component)]
pub struct LampPlate;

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
        .spawn((TableGeometry, Transform::IDENTITY, Visibility::Inherited))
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

    let deck = commands
        .spawn((
            ChildOf(geometry),
            TableDeck,
            Transform::IDENTITY,
            Visibility::Inherited,
        ))
        .id();
    let cube = meshes.add(Cuboid::default());
    let selected = materials.add(StandardMaterial {
        base_color: SELECTED_HALL,
        unlit: true,
        ..default()
    });
    for place in &table.places {
        let size = box_size(place.size_m);
        let mut anchor = commands.spawn((
            ChildOf(geometry),
            PlaceView(place.place),
            grounded_box(place_foot(table, place), size),
            Visibility::Inherited,
        ));
        if place.place == Place::CovenantLamp {
            anchor
                .insert(LampPost)
                .with_child(glow_insert(&cube, GlowInsert::Teal, 0.18, 0.40));
        }
        // Keep feedback independent of old-city visibility and the names toggle.
        if let Place::BenchHall(bench) = place.place {
            commands
                .spawn((
                    ChildOf(geometry),
                    HallView(bench),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                ))
                .with_children(|outline| {
                    for bar in outline_bars(place_roof(table, place), [size.x, size.z]) {
                        outline.spawn((
                            mesh_box(&cube, &selected, bar),
                            Pickable::IGNORE,
                            NotShadowCaster,
                        ));
                    }
                });
        }
        commands
            .spawn((
                ChildOf(labels),
                PlaceLabel(place.place),
                LiveLabel,
                Fanned,
                label_at(
                    map_point(place.centre_m, table.label_alt_m(place)),
                    theme,
                    text.line(&format!("places.{}", place.place.key())),
                    marks.tidewardens,
                ),
            ))
            // A label lets the pointer through to the Table; a live place name takes the click.
            .insert(Pickable::default())
            .observe(super::input::select_the_place_of_the_chip);
    }

    spawn_plot_outlines(commands, geometry, table, &cube, materials);

    if let Some(&centre) = table.window_boxes.get(usize::from(PREVIEW_AMBER_WINDOW)) {
        commands
            .spawn((
                ChildOf(deck),
                AmberWindowAnchor(PREVIEW_AMBER_WINDOW),
                grounded_box(
                    ground_point(table, metres(centre)),
                    box_size(table.window_box_size_m),
                ),
                Visibility::Inherited,
            ))
            .with_child(glow_insert(&cube, GlowInsert::Amber, 0.0, 0.60));
    }

    for (index, &[a, b]) in table.stair_segments.iter().enumerate() {
        let index = u8::try_from(index).expect("stair segment index fits in u8");
        let (centre, length, yaw) = segment_pose(a, b);
        let size = Vec3::new(length, STAIR_STRIP_HEIGHT_M, table.stair_width_m as f32);
        let transform = grounded_box(ground_point(table, centre), size)
            .with_rotation(Quat::from_rotation_y(yaw));
        commands.spawn((ChildOf(deck), StairSegment(index), transform));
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
            Fanned,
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
            LiveLabel,
            Fanned,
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
            LiveLabel,
            Fanned,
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

/// The case stands at Bench 1's hall once its finding is proved and at the Vault door once a
/// Tender is filed (Decision M12-10). Before the proof there is no case.
pub(super) fn case_spot(ledger: &Ledger, discovery: &str) -> Option<CaseSpot> {
    let state = ledger.discoveries.get(discovery)?;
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

/// Nonrendering interaction anchor for the sealed case.
#[derive(SystemParam)]
pub(super) struct DrawnCase<'w, 's> {
    cases: Query<'w, 's, (Entity, &'static Transform), With<SealedCase>>,
    visibility: Query<'w, 's, (&'static Visibility, Option<&'static ChildOf>)>,
    city: Option<Res<'w, NewCity>>,
    mode: Option<Res<'w, HomeMode>>,
}

impl DrawnCase<'_, '_> {
    /// The current pick volume, including during the filing animation.
    pub(super) fn bounds(&self) -> Option<Aabb3d> {
        let (mut entity, transform) = self.cases.single().ok()?;
        // F3 switches before input, while inherited visibility still reflects last frame.
        if let Some(mode) = &self.mode
            && !city::can_interact(self.city.as_ref().map(Res::clone), Res::clone(mode))
        {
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
pub(super) fn add_sealed_case(app: &mut App) {
    app.add_systems(
        Update,
        (spawn_missing_case, place_sealed_case, move_sealed_case)
            .chain()
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<HomeGame>),
    );
    add_covenant_props(app);
}

type Cases<'w, 's> =
    Query<'w, 's, (Entity, &'static mut Transform, Has<CaseMove>), With<SealedCase>>;

/// Where the Month's one sealed case stands, if it has one yet. It holds the first finding proved.
pub(super) fn sealed_case_spot(ledger: &Ledger, data: &HomeData) -> Option<CaseSpot> {
    case_spot(ledger, proved_findings(ledger, data).next()?)
}

/// The findings proved this Month, oldest first: the one a Tender names, each a quiet Say
/// settled, then each that still waits.
pub(super) fn proved_findings<'a>(
    ledger: &'a Ledger,
    data: &'a HomeData,
) -> impl DoubleEndedIterator<Item = &'a str> {
    let filed = ledger.tenders.first().map(|tender| &tender.discovery);
    let settled = ledger.quiet_says.iter().map(|say| &say.discovery);
    let waiting = data
        .jobs
        .research
        .topics
        .iter()
        .map(|topic| &topic.discovery)
        .filter(move |&id| ledger.discoveries.get(id) == Some(&DiscoveryState::Proved));
    filed
        .into_iter()
        .chain(settled)
        .chain(waiting)
        .map(String::as_str)
}

/// A proved finding puts the case on the Table, standing where the ledger puts it: on
/// entering Home as on the proof.
fn spawn_missing_case(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    cases: Query<(), With<SealedCase>>,
) {
    let Some(spot) = sealed_case_spot(game.sim.ledger(), game.sim.data()) else {
        return;
    };
    if cases.is_empty() {
        let at = case_point(&look.table, spot);
        commands.spawn((
            SealedCase,
            HomeScene,
            Transform::from_translation(at),
            Visibility::Inherited,
        ));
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
    let Some(spot) = sealed_case_spot(game.sim.ledger(), game.sim.data()) else {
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

/// A Tender card on the Vault, its index in `ledger.tenders` (V2 L1523, R20).
#[derive(Component)]
pub struct VaultCard(pub u8);

/// The line a Vault card shows, so that a changed ledger hangs the cards again.
#[derive(Component)]
struct VaultCardLine(String);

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
            LiveLabel,
            VaultCard(index),
            label_at(point, &theme, &line, UiTheme::PRIMARY_TEXT),
            VaultCardLine(line),
        ));
    }
}

/// Keep the source position even when L or F3 removes the projection anchor.
#[derive(Component, PartialEq, Debug)]
pub struct PropLabel(Vec3, String);

fn add_covenant_props(app: &mut App) {
    app.add_systems(
        Update,
        (hang_vault_cards, show_prop_labels, show_tally_line)
            .in_set(HomeSystems::Sync)
            .run_if(covenant_labels_changed),
    )
    .add_systems(
        OnEnter(AppState::Home),
        spawn_lamp_plate.run_if(resource_exists::<HudState>),
    )
    .add_systems(
        Update,
        (show_lamp_plate, hide_lamp_place_label)
            .after(update_hud_state)
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<HudState>),
    );
}

/// A held action can alter the ledger at the same tick. A return to Home
/// needs the labels again even when the ledger itself has not changed.
fn covenant_labels_changed(
    game: Option<Res<HomeGame>>,
    look: Option<Res<HomeLook>>,
    state: Option<Res<State<AppState>>>,
    mut cards: RemovedComponents<VaultCard>,
    mut props: RemovedComponents<PropLabel>,
    mut tallies: RemovedComponents<TallyWallLine>,
) -> bool {
    let removed = !cards.is_empty() || !props.is_empty() || !tallies.is_empty();
    cards.clear();
    props.clear();
    tallies.clear();
    game.is_some_and(|game| {
        game.is_changed()
            || removed
            || look.is_some_and(|look| look.is_changed())
            || state.is_some_and(|state| state.is_changed())
    })
}

/// The plate hangs under the lamp post's south face; its words come from `HudState` each frame.
fn spawn_lamp_plate(mut commands: Commands, look: Res<HomeLook>, theme: Res<UiTheme>) {
    let post = look.table.place_box(Place::CovenantLamp);
    commands.spawn((
        LampPlate,
        LiveLabel,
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
        .map(|line| tally_text(line, &game.sim, &look.text));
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
        LiveLabel,
        table_label(point, Val2::percent(-50.0, 0.0), cut),
        TallyWallLine(tally),
    )
}

fn show_prop_labels(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    labels: Query<(Entity, &PropLabel)>,
) {
    let mut stale: Vec<_> = labels.iter().collect();
    let sim = &game.sim;
    for wanted in prop_labels(sim.ledger(), sim.data(), &look.table, &look.text) {
        if let Some(index) = stale.iter().position(|(_, label)| **label == wanted) {
            stale.swap_remove(index);
        } else {
            commands.spawn((
                HomeScene,
                LiveLabel,
                label_at(wanted.0, &theme, &wanted.1, UiTheme::PRIMARY_TEXT),
                wanted,
            ));
        }
    }
    for (entity, _) in stale {
        commands.entity(entity).despawn();
    }
}

/// One label per place: the lines of the uses that stand there, one under the other in the order
/// they were built.
fn prop_labels(
    ledger: &Ledger,
    data: &HomeData,
    table: &TableLayout,
    text: &HomeText,
) -> Vec<PropLabel> {
    let mut labels: Vec<PropLabel> = Vec::new();
    for prop in props(ledger, data, table, text) {
        let line = match prop.kind {
            PropKind::SeasonBoard { .. } => continue,
            PropKind::FallowTrim { raised, .. } => {
                text.line("trim_number").replace("{n}", &raised.to_string())
            }
            PropKind::Line { line } => line,
        };
        let point = map_point(
            prop.at_m,
            prop.foot_alt_m + table.prop_label_height_m as f32,
        );
        match labels.iter_mut().find(|label| label.0 == point) {
            Some(PropLabel(_, lines)) => {
                lines.push('\n');
                lines.push_str(&line);
            }
            None => labels.push(PropLabel(point, line)),
        }
    }
    labels
}

/// Show the selected footprints only in live Home.
pub(super) fn show_selected_halls(
    selection: Res<HomeSelection>,
    mode: Option<Res<HomeMode>>,
    mut halls: Query<(&HallView, &mut Visibility)>,
) {
    for (hall, mut visibility) in &mut halls {
        visibility.set_if_neq(
            if mode.as_deref() == Some(&HomeMode::Live) && selection.benches.contains(&hall.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        );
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

/// The middle of a Plot's top face in the world, where its outline and its Garden shelf stand.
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

fn glow_insert(
    mesh: &Handle<Mesh>,
    colour: GlowInsert,
    height: f32,
    face_height: f32,
) -> impl Bundle {
    // Parent anchors supply scale. Keep the insert inset on the south face below the label.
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
    use af_cards::use_row::Area;
    use af_home::{
        command::{HomeAction, Prompt},
        ledger::BuiltUse,
        measures::BuildFrom,
        sim::HomeSim,
        testkit::{Staged, act, home, refusal, run_to_tick, staged},
        time::{TICKS_PER_DAY, dawn_of},
    };
    use bevy::{ecs::system::SystemState, text::FontSize};

    use super::super::{
        covenant_scene::say_homes::{after_the_say, staged_save},
        ground::StreetGrid,
        home_app_mounting,
        hud::{HomeHud, StackRowButton, add_hud},
        layout::builtin_table,
        tests::tender_open,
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
        assert_all_rise::<LampPlate>(flat, raised);
        assert_all_rise::<VaultCard>(flat, raised);
    }

    #[test]
    fn a_raised_hall_takes_its_season_tables_along() {
        let sim = || after_the_say("say_science_tidewardens");
        let flat = &mut live_table_app(sim());
        let raised = &mut city_app(city_with_raised_places(), sim());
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
            let hall = Place::BenchHall(bench);
            assert_eq!(
                place_roof(&raised, raised.place_box(hall)),
                place_roof(&flat, flat.place_box(hall)) + rise
            );
        }
    }

    #[test]
    fn whatever_stands_in_the_streets_rises_with_them() {
        // The high streets reach from the case at the Vault's door to the Season Board.
        let high_streets = city_with_high_streets([-340, -70], [480, 380]);
        let flat = &mut live_table_app(staged_save("say_people_win"));
        let risen = &mut city_app(high_streets, staged_save("say_people_win"));
        assert_rise_with_the_ground::<AmberWindowAnchor>(flat, risen);
        assert_rise_with_the_ground::<StairSegment>(flat, risen);
        assert_rise_with_the_ground::<SealedCase>(flat, risen);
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
    fn table_anchors_labels_and_districts_are_unique() {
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
        assert_eq!(
            world.query::<&AmberWindowAnchor>().single(world).unwrap().0,
            PREVIEW_AMBER_WINDOW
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
                world.get::<LiveLabel>(entity).is_none(),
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
        let mut labels = world.query::<(&SilhouetteLabel, Has<LiveLabel>)>();
        for (label, live) in labels.iter(world) {
            assert!(
                !live,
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
    fn static_anchors_have_no_mesh_or_material_and_watch_has_no_steps() {
        let scratch = Scratch::new("table-anchors");
        let mut app = table_app(&scratch);
        let world = app.world_mut();
        type Anchor = Or<(
            With<TableDeck>,
            With<PlaceView>,
            With<AmberWindowAnchor>,
            With<StairSegment>,
        )>;
        let mut anchors =
            world.query_filtered::<(Has<Mesh3d>, Has<MeshMaterial3d<StandardMaterial>>), Anchor>();
        assert_eq!(anchors.iter(world).count(), 1 + 11 + 1 + 12);
        assert!(
            anchors
                .iter(world)
                .all(|(mesh, material)| !mesh && !material)
        );
        for (place, children) in world.query::<(&PlaceView, Option<&Children>)>().iter(world) {
            assert_eq!(children.is_some(), place.0 == Place::CovenantLamp);
        }
    }

    #[test]
    fn only_districts_glow_and_outlines_render_on_the_static_table() {
        let scratch = Scratch::new("table-meshes");
        let mut app = table_app(&scratch);
        assert_eq!(count::<PointLight>(&mut app), 0);
        let world = app.world_mut();
        type Fitting = Or<(With<SilhouetteView>, With<GlowInsert>)>;
        let mut fittings = world.query_filtered::<(), Fitting>();
        let mut meshes = world.query_filtered::<Entity, With<Mesh3d>>();
        for entity in meshes.iter(world) {
            if fittings.get(world, entity).is_ok() {
                continue;
            }
            let parent = world.entity(world.get::<ChildOf>(entity).unwrap().parent());
            assert!(
                parent.contains::<PlotOutline>() || parent.contains::<HallView>(),
                "unexpected Table mesh {entity:?}"
            );
        }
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
                // A live place name takes the click that selects its place.
                Pickable::default(),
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
                Pickable::IGNORE,
            );
        }
    }

    fn assert_label(
        world: &World,
        entity: Entity,
        text: &str,
        colour: Color,
        point: Vec3,
        pickable: Pickable,
    ) {
        let label = world.entity(entity);
        assert_eq!(label.get::<WorldAnchor>().unwrap().0, point);
        assert_eq!(label.get::<Children>().unwrap().len(), 1);
        let contents = world.entity(label.get::<Children>().unwrap()[0]);
        assert_eq!(contents.get::<Text>().unwrap().0.as_str(), text);
        assert_eq!(contents.get::<TextColor>().unwrap().0, colour);
        assert!(!contents.contains::<BackgroundGradient>());
        assert!(label.contains::<BackgroundGradient>() && label.contains::<BorderGradient>());
        assert_eq!(label.get::<Pickable>(), Some(&pickable));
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
    fn ledger_labels_and_case_never_spawn_placeholder_geometry() {
        for sim in [
            tender_open(),
            day_twelve(),
            staged_save("say_people_win"),
            after_the_say("say_planet_tidewardens"),
            after_the_say("say_science_tidewardens"),
        ] {
            let mut app = props_app(sim);
            app.update();
            assert_eq!(count::<Mesh3d>(&mut app), 0);
            assert_eq!(count::<PointLight>(&mut app), 0);
            assert!(count::<SealedCase>(&mut app) <= 1);
        }
    }

    #[test]
    fn a_home_before_the_say_has_no_covenant_labels() {
        let mut app = props_app(staged(Staged::ShelfDayEight));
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

    /// The labels of a Month with `use_ids` built, in that order.
    fn labels_with_built(use_ids: &[&str]) -> Vec<PropLabel> {
        let mut ledger = home().ledger().clone();
        ledger.built = use_ids
            .iter()
            .map(|&use_id| BuiltUse {
                use_id: use_id.to_owned(),
                from: BuildFrom::Say,
                day: 16,
            })
            .collect();
        let data = HomeData::builtin().unwrap();
        let text = HomeText::builtin().unwrap();
        prop_labels(&ledger, &data, &builtin_table(), &text)
    }

    fn lines_of(labels: &[PropLabel]) -> Vec<String> {
        labels
            .iter()
            .flat_map(|label| label.1.lines().map(str::to_owned))
            .collect()
    }

    #[test]
    fn no_two_labels_share_a_point_for_any_pair_of_uses() {
        let data = HomeData::builtin().unwrap();
        let uses: Vec<&str> = data
            .jobs
            .research
            .topics
            .iter()
            .flat_map(|topic| &data.entry(&topic.discovery).unwrap().uses)
            .map(|row| row.id.as_str())
            .collect();
        assert_eq!(uses.len(), 6);
        for &first in &uses {
            for &second in uses.iter().filter(|&&second| second != first) {
                let labels = labels_with_built(&[first, second]);
                for (index, label) in labels.iter().enumerate() {
                    let apart = labels[index + 1..].iter().all(|other| other.0 != label.0);
                    assert!(apart, "{first} and {second}: {labels:?}");
                }
                let mut wanted = lines_of(&labels_with_built(&[first]));
                wanted.extend(lines_of(&labels_with_built(&[second])));
                let mut shown = lines_of(&labels);
                wanted.sort();
                shown.sort();
                assert_eq!(shown, wanted, "{first} and {second}");
            }
        }
    }

    #[test]
    fn two_uses_of_one_place_share_one_label_in_the_order_built() {
        let tables = "PLA-2c.Science";
        let weighed_salt = "PLA-2d.Science";
        let first_lines = lines_of(&labels_with_built(&[tables]));
        let second_lines = lines_of(&labels_with_built(&[weighed_salt]));
        for (order, lines) in [
            ([tables, weighed_salt], [&first_lines, &second_lines]),
            ([weighed_salt, tables], [&second_lines, &first_lines]),
        ] {
            let labels = labels_with_built(&order);
            assert_eq!(labels.len(), 1, "{order:?}");
            let wanted: Vec<String> = lines.into_iter().flatten().cloned().collect();
            assert_eq!(lines_of(&labels), wanted, "{order:?}");
        }
    }

    #[test]
    fn the_planet_say_numbers_its_trim_on_the_watch_stair() {
        let mut app = props_app(after_the_say("say_planet_tidewardens"));
        assert_eq!(prop_label_lines(&mut app), ["Relics trimmed this Month: 3"]);
    }

    #[test]
    fn the_science_say_hangs_its_tables_line_over_bench_1() {
        let mut app = props_app(after_the_say("say_science_tidewardens"));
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
    fn a_board_build_preserves_the_tables_label_without_geometry() {
        let mut app = props_app(free_use_sim());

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
        assert_eq!(count::<Mesh3d>(&mut app), 0);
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

    #[test]
    fn case_pick_volume_tracks_the_hall_and_vault_without_meshes() {
        for (sim, spot) in [
            (tender_open(), CaseSpot::BenchHall),
            (planet_filed(), CaseSpot::VaultDoor),
        ] {
            let mut app = props_app(sim);
            let world = app.world_mut();
            let foot = case_point(&world.resource::<HomeLook>().table, spot);
            let mut drawn = SystemState::<DrawnCase>::new(world);
            assert_eq!(drawn.get(world).unwrap().bounds(), Some(case_bounds(foot)));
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
        use crate::home::{live_home_playtest_app, tests::add_headless_visibility};
        use crate::tests::{key, tap};
        use bevy::input::ButtonState;

        #[derive(Resource, Default)]
        struct Samples(Vec<(HomeMode, bool)>);

        let scratch = Scratch::new("case-f3");
        let mut app = live_home_playtest_app(&scratch, add_headless_visibility);
        app.world_mut().resource_mut::<HomeGame>().sim = tender_open();
        app.update();
        app.init_resource::<Samples>();
        fn sample(drawn: DrawnCase, mode: Res<HomeMode>, mut samples: ResMut<Samples>) {
            samples.0.push((*mode, drawn.bounds().is_some()));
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
                (HomeMode::Preview, false),
                (HomeMode::Preview, false),
                (HomeMode::Live, true),
            ]
        );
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
    fn the_first_tender_hangs_one_card() {
        let mut app = props_app(tender_open());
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

        assert_eq!(
            vault_cards(&mut app),
            [(0, "Tidewardens: Planet, Fallow Trim".to_owned())]
        );
    }

    #[test]
    fn a_missing_vault_card_is_restored_even_on_a_held_tick() {
        let mut app = props_app(day_twelve());
        app.update();
        let before = vault_cards(&mut app);
        assert_eq!(before.len(), 2);
        let world = app.world_mut();
        let first = world
            .query_filtered::<Entity, With<VaultCard>>()
            .iter(world)
            .next()
            .unwrap();
        world.despawn(first);
        app.update();
        assert_eq!(vault_cards(&mut app), before);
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
    fn vault_cards_stay_after_the_report() {
        let sim = staged_save("say_people_win");
        let weighing = sim.ledger().weighing.as_ref().unwrap();
        assert!(weighing.report.is_some());
        let mut app = props_app(sim);
        assert_eq!(count::<Mesh3d>(&mut app), 0);
        assert_eq!(vault_cards(&mut app).len(), 2);
    }
}
