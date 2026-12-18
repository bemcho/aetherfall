//! Read-only projections for the Home Table, and the hall rings and labels and the Garden shelves
//! that show them live.

use std::f32::consts::TAU;

use super::{
    HomeScene, HomeSystems, OldCity,
    driver::{HomeGame, HomeLook},
    layout::{Place, RingLayout, TableLayout},
    scene::{
        PLACE_GREY, box_size, grounded_box, label_at, mesh_box, outline_bars, place_roof, plot_top,
    },
    text::{HomeText, area_name},
};
use crate::{AppState, ui_theme::UiTheme};
use af_cards::{
    tree::{Playable, TreeEntry},
    use_row::Area,
};
use af_home::{
    data::HomeData,
    ids::{BenchId, PlotId},
    jobs::JobChoice,
    ledger::{DiscoveryState, Job, Project},
    sim::HomeSim,
    time::BenchDays,
};
use bevy::{ecs::system::SystemParam, prelude::*};

// A ring counts in brass on slate; an idle Bench's waiting segments sink to the panel colour.
const RING_LIT: Color = UiTheme::ACCENT;
const RING_UNLIT: Color = UiTheme::PANEL_BORDER;
const RING_DIMMED: Color = UiTheme::PANEL_BG;
// Each segment fills this share of its arc, so the gaps can be counted.
const SEGMENT_FILL: f32 = 0.7;
const SEGMENT_THICKNESS_M: f32 = 2.0;
// A placed shelf is a pale outline on its Plot; a built one is a box in the places' grey.
const PLACED_SHELF: Color = Color::srgb(0.78, 0.78, 0.74);
// A shelf's label stands this far over the shelf, clear of the Plot's own label.
const SHELF_LABEL_RISE_M: f32 = 30.0;

pub fn ring_lit(done: BenchDays, needed: BenchDays, segments: u16) -> u16 {
    if needed == 0 {
        return 0;
    }
    (u32::from(done.min(needed)) * u32::from(segments) / u32::from(needed)) as u16
}

#[derive(Debug, PartialEq, Eq)]
pub struct HallLine {
    pub bench: BenchId,
    pub line: String,
    pub ring_lit: u16,
    pub case: bool,
}

pub fn hall_lines(sim: &HomeSim, text: &HomeText, segments: u16) -> [HallLine; 2] {
    let ledger = sim.ledger();
    let data = sim.data();
    let research_bench = BenchId(data.jobs.long_count.bench);

    ledger.benches.map(|bench| {
        let project = bench.project.map(|id| &ledger.projects[&id]).or_else(|| {
            if bench.id == research_bench {
                ledger.projects.values().find(|project| {
                    project.bench.is_none() && matches!(project.job, Job::Research { .. })
                })
            } else {
                None
            }
        });
        let number = bench_number(bench.id);
        let (line, ring_lit) = match project {
            Some(project) => {
                let key = if project.bench.is_some() {
                    "hall.working"
                } else {
                    "hall.paused"
                };
                let line = text
                    .line(key)
                    .replace("{bench}", &number)
                    .replace("{done}", &project.done.to_string())
                    .replace("{needed}", &project.needed.to_string())
                    .replace("{job}", job_label(&project.job, data, text));
                (line, ring_lit(project.done, project.needed, segments))
            }
            None => (text.line("hall.idle").replace("{bench}", &number), 0),
        };
        HallLine {
            bench: bench.id,
            line,
            ring_lit,
            case: bench.id == BenchId(0)
                && ledger.discoveries.get("PLA-2c") == Some(&DiscoveryState::Proved),
        }
    })
}

/// One box of the progress ring over a Bench hall's roof (V2 L1524).
#[derive(Component, Debug, PartialEq, Eq)]
pub struct RingSegment {
    pub bench: BenchId,
    pub index: u16,
}

/// The label over a Bench hall, kept to its `hall_lines` line.
#[derive(Component)]
pub struct HallLabel(pub BenchId);

/// How one ring segment looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentLook {
    Lit,
    Unlit,
    Dimmed,
}

impl SegmentLook {
    /// The first `lit` segments are lit. The rest wait unlit while the Bench works and dim
    /// while no project runs on it.
    pub fn of(index: u16, lit: u16, working: bool) -> Self {
        if index < lit {
            Self::Lit
        } else if working {
            Self::Unlit
        } else {
            Self::Dimmed
        }
    }
}

/// The three ring materials, shared by every segment.
#[derive(Resource)]
struct RingMaterials {
    lit: Handle<StandardMaterial>,
    unlit: Handle<StandardMaterial>,
    dimmed: Handle<StandardMaterial>,
}

impl RingMaterials {
    fn new(materials: &mut Assets<StandardMaterial>) -> Self {
        let mut flat = |colour: Color| {
            materials.add(StandardMaterial {
                base_color: colour,
                unlit: true,
                ..default()
            })
        };
        Self {
            lit: flat(RING_LIT),
            unlit: flat(RING_UNLIT),
            dimmed: flat(RING_DIMMED),
        }
    }

    fn of(&self, look: SegmentLook) -> &Handle<StandardMaterial> {
        match look {
            SegmentLook::Lit => &self.lit,
            SegmentLook::Unlit => &self.unlit,
            SegmentLook::Dimmed => &self.dimmed,
        }
    }
}

/// Spawns the hall rings and labels on entering Home, then keeps them to the ledger in
/// `HomeSystems::Sync`, only on frames where the Home game changed. The Garden shelves follow
/// the ledger the same way.
pub(super) fn add_hall_views(app: &mut App) {
    add_shelf_views(app);
    app.add_systems(
        OnEnter(AppState::Home),
        spawn_hall_views.run_if(resource_exists::<HomeGame>),
    )
    .add_systems(
        Update,
        (show_hall_rings, show_hall_labels)
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists::<RingMaterials>)
            .run_if(resource_exists_and_changed::<HomeGame>),
    );
}

fn spawn_hall_views(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let rings = RingMaterials::new(&mut materials);
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let ring = &look.table.ring;
    for hall in hall_lines(&game.sim, &look.text, ring.segments) {
        let working = bench_works(&game.sim, hall.bench);
        let centre = ring_centre(&look.table, hall.bench);
        for index in 0..ring.segments {
            let material = rings.of(SegmentLook::of(index, hall.ring_lit, working));
            commands.spawn((
                RingSegment {
                    bench: hall.bench,
                    index,
                },
                HomeScene,
                OldCity,
                mesh_box(&cube, material, ring_segment_pose(ring, centre, index)),
            ));
        }
        commands.spawn((
            HallLabel(hall.bench),
            HomeScene,
            OldCity,
            label_at(centre, &theme, &hall.line, UiTheme::PRIMARY_TEXT),
        ));
    }
    commands.insert_resource(rings);
}

/// Swaps a segment's material only when its look changes.
fn show_hall_rings(
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    rings: Res<RingMaterials>,
    mut segments: Query<(&RingSegment, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let halls = hall_lines(&game.sim, &look.text, look.table.ring.segments);
    for (segment, mut material) in &mut segments {
        let hall = hall_of(&halls, segment.bench);
        let working = bench_works(&game.sim, segment.bench);
        let wanted = rings.of(SegmentLook::of(segment.index, hall.ring_lit, working));
        if material.0 != *wanted {
            material.0 = wanted.clone();
        }
    }
}

/// Rewrites a hall label's text only when its line changes.
fn show_hall_labels(
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    labels: Query<(&HallLabel, &Children)>,
    mut texts: Query<&mut Text>,
) {
    let halls = hall_lines(&game.sim, &look.text, look.table.ring.segments);
    for (label, children) in &labels {
        let line = &hall_of(&halls, label.0).line;
        for &child in children {
            if let Ok(mut text) = texts.get_mut(child)
                && text.0 != *line
            {
                text.0.clone_from(line);
            }
        }
    }
}

fn hall_of(halls: &[HallLine], bench: BenchId) -> &HallLine {
    halls
        .iter()
        .find(|hall| hall.bench == bench)
        .expect("every Bench has a hall line")
}

/// Whether a project runs on `bench` now; a paused one keeps its progress but not its Bench.
fn bench_works(sim: &HomeSim, bench: BenchId) -> bool {
    sim.ledger()
        .benches
        .iter()
        .any(|held| held.id == bench && held.project.is_some())
}

/// The centre of a hall's ring: `ring.height_m` over the middle of its roof.
fn ring_centre(table: &TableLayout, bench: BenchId) -> Vec3 {
    let hall = table.place_box(Place::BenchHall(bench));
    place_roof(table, hall) + Vec3::Y * table.ring.height_m as f32
}

/// Segment `index` of a level ring around `centre`, counted clockwise from east as seen from
/// above, and turned along the ring.
fn ring_segment_pose(ring: &RingLayout, centre: Vec3, index: u16) -> Transform {
    let radius = ring.radius_m as f32;
    let turn = TAU * f32::from(index) / f32::from(ring.segments);
    let at = centre + Vec3::new(radius * turn.cos(), 0.0, radius * turn.sin());
    let arc = TAU * radius / f32::from(ring.segments);
    // Facing the centre leaves the box's width along the ring.
    Transform::from_translation(at)
        .looking_at(centre, Vec3::Y)
        .with_scale(Vec3::new(
            arc * SEGMENT_FILL,
            SEGMENT_THICKNESS_M,
            SEGMENT_THICKNESS_M,
        ))
}

fn job_label<'a>(job: &Job, data: &'a HomeData, text: &'a HomeText) -> &'a str {
    match job {
        Job::Research { discovery } => &data.entry(discovery).expect("validated research row").name,
        Job::MendingNets => text.line("jobs.mending_nets"),
        Job::ReadyUse { .. } => text.line("jobs.ready_use"),
        Job::AskQuestion => text.line("jobs.ask_question"),
    }
}

/// Whether the sealed case rests at the Vault door: from the filing of a Tender on (M12-10).
/// While Long Count is only `Proved` it stands at Bench 1's hall.
pub fn case_at_vault(state: &DiscoveryState) -> bool {
    use DiscoveryState::*;
    match state {
        Sealed | Docketed | Weighed | Covenanted | Free => true,
        Open | Running | Proved => false,
    }
}

/// The Tender card's Confirm for a picked seal: "Confirm: break the People seal".
pub fn confirm_label(area: Area, text: &HomeText) -> String {
    text.line("tender_card.confirm")
        .replace("{area}", area_name(area, text))
}

#[derive(Debug, PartialEq, Eq)]
pub struct ShelfView {
    pub plot: PlotId,
    pub built: bool,
    pub line: String,
}

pub fn shelf_views(sim: &HomeSim, text: &HomeText) -> Vec<ShelfView> {
    let delay = sim.data().shelf.appears_after_days;
    let mut views: Vec<_> = sim
        .ledger()
        .shelves
        .iter()
        .map(|shelf| {
            let line = if shelf.built {
                text.line("shelf.built").to_owned()
            } else {
                let ready_day = shelf.placed_day + delay;
                text.line("shelf.placed")
                    .replace("{day}", &ready_day.to_string())
            };
            ShelfView {
                plot: shelf.plot,
                built: shelf.built,
                line,
            }
        })
        .collect();
    views.sort_unstable_by_key(|view| view.plot);
    views
}

/// A Garden shelf on its Plot (V2 L1528): a flat outline until it is built, then a grey box.
#[derive(Component, Debug, PartialEq, Eq)]
pub struct ShelfProp {
    pub plot: PlotId,
    pub built: bool,
}

/// The label over a Garden shelf, with its `shelf_views` line.
#[derive(Component)]
pub struct ShelfLabel;

/// The shelf views the Table shows now; the shelves are drawn again only when these change.
#[derive(Resource, Default)]
struct ShownShelves(Vec<ShelfView>);

/// Draws the ledger's shelves on entering Home and again whenever their views change.
fn add_shelf_views(app: &mut App) {
    app.init_resource::<ShownShelves>()
        .add_systems(
            OnEnter(AppState::Home),
            (
                forget_shown_shelves,
                show_shelves.run_if(resource_exists::<HomeGame>),
            )
                .chain(),
        )
        .add_systems(
            Update,
            show_shelves
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists_and_changed::<HomeGame>),
        );
}

/// The shelves drawn before despawned with the scene, so a new entry draws them all.
fn forget_shown_shelves(mut shown: ResMut<ShownShelves>) {
    shown.0.clear();
}

fn show_shelves(
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    mut shown: ResMut<ShownShelves>,
    mut painter: ShelfPainter,
) {
    let views = shelf_views(&game.sim, &look.text);
    if views != shown.0 {
        painter.paint(&look.table, &views);
        shown.0 = views;
    }
}

/// A shelf prop or its label: what a repaint of the shelves clears.
type IsDrawnShelf = Or<(With<ShelfProp>, With<ShelfLabel>)>;

/// What drawing the shelves needs: the drawn shelves to clear, and the meshes, materials and
/// theme for the new ones.
#[derive(SystemParam)]
struct ShelfPainter<'w, 's> {
    commands: Commands<'w, 's>,
    drawn: Query<'w, 's, Entity, IsDrawnShelf>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    theme: Res<'w, UiTheme>,
}

impl ShelfPainter<'_, '_> {
    /// Replaces the drawn shelves with one prop and one label per view.
    fn paint(&mut self, table: &TableLayout, views: &[ShelfView]) {
        for entity in &self.drawn {
            self.commands.entity(entity).despawn();
        }
        let cube = self.meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        let built = self.materials.add(PLACE_GREY);
        let placed = self.materials.add(PLACED_SHELF);
        let size = box_size(table.shelf_box_m);
        for view in views {
            let foot = plot_top(table, view.plot);
            let parts = if view.built {
                vec![mesh_box(&cube, &built, grounded_box(foot, size))]
            } else {
                outline_bars(foot, [size.x, size.z])
                    .map(|bar| mesh_box(&cube, &placed, bar))
                    .into()
            };
            self.commands
                .spawn((
                    ShelfProp {
                        plot: view.plot,
                        built: view.built,
                    },
                    HomeScene,
                    OldCity,
                    Transform::IDENTITY,
                    Visibility::Inherited,
                ))
                .with_children(|prop| {
                    for part in parts {
                        prop.spawn(part);
                    }
                });
            let over = foot + Vec3::Y * (size.y + SHELF_LABEL_RISE_M);
            self.commands.spawn((
                ShelfLabel,
                HomeScene,
                OldCity,
                label_at(over, &self.theme, &view.line, UiTheme::PRIMARY_TEXT),
            ));
        }
    }
}

/// One card on the tree wall: its id and tier, name, state in words, the common use's text and
/// the areas its uses name (M10 Task 11, MOCK TreeWall).
#[derive(Debug, PartialEq, Eq)]
pub struct CardView {
    pub id: String,
    pub name: String,
    pub tier: u8,
    pub state_line: String,
    pub body: String,
    pub areas: Vec<Area>,
    pub can_pick_up: bool,
}

/// The tree wall's cards, in `tree_pla.ron` order.
pub fn tree_cards(sim: &HomeSim, text: &HomeText) -> Vec<CardView> {
    sim.data()
        .tree
        .iter()
        .map(|entry| card_view(sim, entry, text))
        .collect()
}

/// Whether some Bench offers the research of `discovery` now, so its card can be picked up (R22).
pub fn can_pick_up(sim: &HomeSim, discovery: &str) -> bool {
    let research = JobChoice::Research {
        discovery: discovery.to_owned(),
    };
    sim.ledger()
        .benches
        .iter()
        .any(|bench| sim.offers(bench.id).contains(&research))
}

/// Whether a card is data only this Month: lit but locked, never picked up (V2 L3381).
pub fn is_locked(data: &HomeData, discovery: &str) -> bool {
    data.entry(discovery)
        .is_some_and(|entry| entry.first_playable == Playable::DataOnly)
}

/// The Tier 2 header, with Long Count's price and length from its tree row.
pub fn tier2_header(data: &HomeData, text: &HomeText) -> String {
    let long_count = data
        .entry(&data.jobs.long_count.discovery)
        .expect("validated research row");
    let cost = long_count.cost.expect("a researched discovery has a cost");
    text.line("tree_wall.tier2")
        .replace("{aether}", &cost.aether.to_string())
        .replace("{days}", &cost.bench_days.to_string())
}

/// A drop target's name: "Bench 1 - Bench hall 1".
pub fn target_name(bench: BenchId, text: &HomeText) -> String {
    text.line("tree_wall.target")
        .replace("{bench}", &bench_number(bench))
}

fn card_view(sim: &HomeSim, entry: &TreeEntry, text: &HomeText) -> CardView {
    let state = sim.ledger().discoveries[&entry.id];
    CardView {
        id: entry.id.clone(),
        name: entry.name.clone(),
        tier: entry.tier,
        state_line: card_state_line(sim, entry, state, text),
        body: entry.common_use.first_use.clone(),
        areas: card_areas(entry, state),
        can_pick_up: can_pick_up(sim, &entry.id),
    }
}

/// The card's state in words, so dim colour is only a second cue (V3 L422).
fn card_state_line(
    sim: &HomeSim,
    entry: &TreeEntry,
    state: DiscoveryState,
    text: &HomeText,
) -> String {
    if is_locked(sim.data(), &entry.id) {
        return text.line("tree_wall.locked").to_owned();
    }
    match state {
        DiscoveryState::Free => text.line("tree_wall.held").to_owned(),
        DiscoveryState::Open => text.line("tree_wall.open").to_owned(),
        DiscoveryState::Running => running_line(research_project(sim, &entry.id), text),
        DiscoveryState::Proved
        | DiscoveryState::Sealed
        | DiscoveryState::Docketed
        | DiscoveryState::Weighed
        | DiscoveryState::Covenanted => text.line("tree_wall.proved").to_owned(),
    }
}

/// "Running - Bench 1, 3 of 10", or "Running - paused, 3 of 10" while it has no Bench.
fn running_line(project: &Project, text: &HomeText) -> String {
    let line = match project.bench {
        Some(bench) => text
            .line("tree_wall.running")
            .replace("{bench}", &bench_number(bench)),
        None => text.line("tree_wall.paused").to_owned(),
    };
    line.replace("{done}", &project.done.to_string())
        .replace("{needed}", &project.needed.to_string())
}

fn research_project<'a>(sim: &'a HomeSim, discovery: &str) -> &'a Project {
    let research = Job::Research {
        discovery: discovery.to_owned(),
    };
    sim.ledger()
        .projects
        .values()
        .find(|project| project.job == research)
        .expect("a running discovery has its research project")
}

/// The areas a card's uses name, in row order. A held card is already known: it names none.
fn card_areas(entry: &TreeEntry, state: DiscoveryState) -> Vec<Area> {
    if state == DiscoveryState::Free {
        return Vec::new();
    }
    let mut areas = Vec::new();
    for area in entry.uses.iter().map(|row| row.area) {
        if area != Area::Common && !areas.contains(&area) {
            areas.push(area);
        }
    }
    areas
}

fn bench_number(bench: BenchId) -> String {
    (u16::from(bench.0) + 1).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_home::{
        command::HomeAction,
        sim::HomeSetup,
        testkit::{act, act_nothing, dismiss_start_card, home, home_with, run_to_tick, start_day1},
        time::{HomeTick, dawn_of, dusk_of},
    };

    use af_cards::testkit::test_pack;

    use crate::home::{
        driver::HomePack,
        home_app_mounting,
        layout::builtin_table,
        library::question_homes::{ask, day16},
    };

    fn hall_text() -> HomeText {
        HomeText::parse(
            r#"{
                "jobs.mending_nets": (text: "Mending nets"),
                "jobs.ready_use": (text: "Ready a use"),
                "hall.working": (text: "Bench {bench}: {job} {done} / {needed}"),
                "hall.paused": (text: "Bench {bench}: paused, {job} {done} / {needed}"),
                "hall.idle": (text: "Bench {bench}: idle"),
            }"#,
        )
        .unwrap()
    }

    const LONG_COUNT: usize = 5;
    const STORM_SALT: usize = 6;

    #[test]
    fn the_tree_wall_lists_seven_cards_and_only_long_count_can_be_picked_up() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        let text = HomeText::builtin().unwrap();
        let cards = tree_cards(&sim, &text);

        let ids: Vec<&str> = cards.iter().map(|card| card.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "PLA-1a", "PLA-1b", "PLA-1c", "PLA-2a", "PLA-2b", "PLA-2c", "PLA-2d"
            ]
        );
        let pickable: Vec<&str> = cards
            .iter()
            .filter(|card| card.can_pick_up)
            .map(|card| card.id.as_str())
            .collect();
        assert_eq!(pickable, ["PLA-2c"]);

        let held = &cards[0];
        assert_eq!(held.state_line, text.line("tree_wall.held"));
        assert_eq!(
            held.body,
            "The tide timer in every match; the Count House bell."
        );
        assert!(held.areas.is_empty());
        let long_count = &cards[LONG_COUNT];
        assert_eq!(long_count.state_line, text.line("tree_wall.open"));
        assert_eq!(
            long_count.areas,
            [Area::People, Area::Planet, Area::Science]
        );
        let storm_salt = &cards[STORM_SALT];
        assert_eq!(storm_salt.state_line, text.line("tree_wall.locked"));
        assert_eq!(storm_salt.areas, [Area::War, Area::Science, Area::Planet]);
    }

    #[test]
    fn after_the_assign_long_count_reads_running() {
        let mut sim = home();
        let text = HomeText::builtin().unwrap();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dawn_of(4) + 1);

        let running = &tree_cards(&sim, &text)[LONG_COUNT];
        assert_eq!(running.state_line, "Running - Bench 1, 3 of 10");
        assert!(!running.can_pick_up);

        act(&mut sim, HomeAction::Stop { bench: BenchId(0) });
        let paused = &tree_cards(&sim, &text)[LONG_COUNT];
        assert_eq!(paused.state_line, "Running - paused, 3 of 10");
        assert!(paused.can_pick_up, "a paused Long Count is offered again");
    }

    #[test]
    fn the_tier_2_header_and_the_targets_read_their_figures_from_data() {
        let sim = home();
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            tier2_header(sim.data(), &text),
            "Tier 2 - an open card costs 200 Aether, 10 bench-days"
        );
        assert_eq!(target_name(BenchId(1), &text), "Bench 2 - Bench hall 2");
    }

    #[test]
    fn ring_lit_truncates_and_stays_within_the_ring() {
        assert_eq!(ring_lit(0, 10, 20), 0);
        assert_eq!(ring_lit(3, 10, 20), 6);
        assert_eq!(ring_lit(1, 8, 20), 2);
        assert_eq!(ring_lit(10, 10, 20), 20);
        assert_eq!(ring_lit(11, 10, 20), 20);
        assert_eq!(ring_lit(1, 0, 20), 0);
        assert_eq!(ring_lit(10, 10, 0), 0);
        assert_eq!(ring_lit(u16::MAX, u16::MAX, u16::MAX), u16::MAX);
    }

    #[test]
    fn hall_lines_read_both_benches_from_the_ledger() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dawn_of(4) + 1);

        assert_eq!(
            hall_lines(&sim, &hall_text(), 20),
            [
                HallLine {
                    bench: BenchId(0),
                    line: "Bench 1: Long Count 3 / 10".into(),
                    ring_lit: 6,
                    case: false,
                },
                HallLine {
                    bench: BenchId(1),
                    line: "Bench 2: Mending nets 3 / 10".into(),
                    ring_lit: 6,
                    case: false,
                },
            ],
        );
    }

    #[test]
    fn paused_research_keeps_its_progress_on_its_hall() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dawn_of(4) + 1);
        act(&mut sim, HomeAction::Stop { bench: BenchId(0) });
        run_to_tick(&mut sim, dawn_of(5) + 1);

        let [research, nets] = hall_lines(&sim, &hall_text(), 20);
        assert_eq!(research.line, "Bench 1: paused, Long Count 3 / 10");
        assert_eq!(research.ring_lit, 6);
        assert!(!research.case);
        assert_eq!(nets.line, "Bench 2: Mending nets 4 / 10");
    }

    #[test]
    fn waiting_for_the_trial_keeps_the_credited_progress() {
        let mut sim = home();
        let text = hall_text();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dawn_of(5));

        let project = sim.ledger().benches[0].project.unwrap();
        let waiting = &sim.ledger().projects[&project];
        assert_eq!(waiting.trial_after, Some(waiting.done));
        assert!(!waiting.trial_fired);

        let lines = hall_lines(&sim, &text, 20);
        assert_eq!(lines[0].line, "Bench 1: Long Count 4 / 10");
        assert_eq!(lines[0].ring_lit, 8);
        assert!(!lines[0].case);

        act_nothing(&mut sim);
        assert!(sim.ledger().projects[&project].trial_fired);
        assert_eq!(hall_lines(&sim, &text, 20), lines);
    }

    #[test]
    fn only_bench_one_shows_the_case_after_completion_at_dusk() {
        let mut sim = home();
        let text = hall_text();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dusk_of(10));

        let before = hall_lines(&sim, &text, 20);
        assert_eq!(before[0].line, "Bench 1: Long Count 9 / 10");
        assert_eq!(before[0].ring_lit, 18);
        assert_eq!(before.map(|hall| hall.case), [false, false]);

        act_nothing(&mut sim);
        let [research, nets] = hall_lines(&sim, &text, 20);
        assert_eq!(research.line, "Bench 1: idle");
        assert_eq!(research.ring_lit, 0);
        assert!(research.case);
        assert_eq!(nets.line, "Bench 2: Mending nets 0 / 10");
        assert_eq!(nets.ring_lit, 0);
        assert!(!nets.case);
    }

    /// The live hall views over a Long Count game run to `tick`, the clock paused.
    fn hall_app_at(tick: HomeTick) -> App {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, tick);
        let mut app = home_app_mounting(sim, add_hall_views);
        app.update();
        app
    }

    /// The looks of `bench`'s ring segments in index order.
    fn ring_looks(app: &mut App, bench: BenchId) -> Vec<SegmentLook> {
        let world = app.world_mut();
        let mut segments = world.query::<(&RingSegment, &MeshMaterial3d<StandardMaterial>)>();
        let rings = world.resource::<RingMaterials>();
        let looks = [SegmentLook::Lit, SegmentLook::Unlit, SegmentLook::Dimmed];
        let mut ring: Vec<(u16, SegmentLook)> = segments
            .iter(world)
            .filter(|(segment, _)| segment.bench == bench)
            .map(|(segment, material)| {
                let look = looks
                    .into_iter()
                    .find(|&look| *rings.of(look) == material.0)
                    .expect("a ring material");
                (segment.index, look)
            })
            .collect();
        ring.sort_unstable_by_key(|&(index, _)| index);
        ring.into_iter().map(|(_, look)| look).collect()
    }

    fn hall_label(app: &mut App, bench: BenchId) -> String {
        let world = app.world_mut();
        let mut labels = world.query::<(&HallLabel, &Children)>();
        let children = labels
            .iter(world)
            .find(|(label, _)| label.0 == bench)
            .map(|(_, children)| children.to_vec())
            .expect("a label over the hall");
        children
            .iter()
            .find_map(|&child| world.get::<Text>(child))
            .map(|text| text.0.clone())
            .expect("the label's text")
    }

    fn ring_of(lit: usize, rest: SegmentLook) -> Vec<SegmentLook> {
        [vec![SegmentLook::Lit; lit], vec![rest; 20 - lit]].concat()
    }

    #[test]
    fn a_raised_hall_takes_its_ring_along() {
        let mut table = builtin_table();
        let bench = BenchId(0);
        let on_the_root = ring_centre(&table, bench);
        for place in &mut table.places {
            place.foot_cm = 1_000;
        }
        assert_eq!(ring_centre(&table, bench), on_the_root + Vec3::Y * 10.0);
    }

    #[test]
    fn the_rings_light_as_many_segments_as_the_ledger_says() {
        let mut app = hall_app_at(dawn_of(4) + 1);

        assert_eq!(
            ring_looks(&mut app, BenchId(0)),
            ring_of(6, SegmentLook::Unlit)
        );
        assert_eq!(
            ring_looks(&mut app, BenchId(1)),
            ring_of(6, SegmentLook::Unlit)
        );
    }

    #[test]
    fn the_hall_labels_read_the_ledger_on_day_4() {
        let mut app = hall_app_at(dawn_of(4) + 1);

        assert_eq!(
            hall_label(&mut app, BenchId(0)),
            "Bench 1: Long Count 3 / 10"
        );
        assert_eq!(
            hall_label(&mut app, BenchId(1)),
            "Bench 2: Mending nets 3 / 10"
        );
    }

    /// The question is funded and runs on Bench 1 while the live hall views draw its label.
    #[test]
    fn a_hall_running_the_question_names_it() {
        let mut sim = day16(Some(test_pack()));
        ask(&mut sim, "weather");
        assert!(bench_works(&sim, BenchId(0)));
        let mut app = home_app_mounting(sim, add_hall_views);
        app.insert_resource(HomePack(Ok(test_pack())));
        app.update();

        assert_eq!(
            hall_label(&mut app, BenchId(0)),
            "Bench 1: Ask a question 0 / 10"
        );
    }

    #[test]
    fn an_idle_bench_dims_its_whole_ring_after_the_proof() {
        let mut app = hall_app_at(dusk_of(10) + 1);

        assert_eq!(hall_label(&mut app, BenchId(0)), "Bench 1: idle");
        assert_eq!(
            ring_looks(&mut app, BenchId(0)),
            ring_of(0, SegmentLook::Dimmed)
        );
        assert_eq!(
            ring_looks(&mut app, BenchId(1)),
            ring_of(0, SegmentLook::Unlit)
        );
    }

    #[test]
    fn a_segment_is_lit_below_the_count_then_unlit_or_dimmed_by_the_bench() {
        assert_eq!(SegmentLook::of(5, 6, true), SegmentLook::Lit);
        assert_eq!(SegmentLook::of(6, 6, true), SegmentLook::Unlit);
        assert_eq!(SegmentLook::of(5, 6, false), SegmentLook::Lit);
        assert_eq!(SegmentLook::of(6, 6, false), SegmentLook::Dimmed);
    }

    #[test]
    fn the_case_rests_at_the_vault_from_the_filing_on() {
        use DiscoveryState::*;
        assert_eq!(
            [Proved, Sealed, Docketed, Weighed].map(|s| case_at_vault(&s)),
            [false, true, true, true]
        );
    }

    #[test]
    fn shelf_views_are_empty_before_placement() {
        let sim = home();
        let text = HomeText::builtin().unwrap();

        assert!(shelf_views(&sim, &text).is_empty());
    }

    #[test]
    fn shelf_views_show_the_ready_day_then_the_built_shelf() {
        let mut sim = home();
        let text = HomeText::builtin().unwrap();
        dismiss_start_card(&mut sim);
        let plot = PlotId(0);
        act(&mut sim, HomeAction::PlaceShelf { plot });

        let pending = [ShelfView {
            plot,
            built: false,
            line: "Garden shelf: ready on day 5".into(),
        }];
        assert_eq!(shelf_views(&sim, &text), pending);

        run_to_tick(&mut sim, dawn_of(5));
        assert_eq!(shelf_views(&sim, &text), pending);

        act_nothing(&mut sim);
        assert_eq!(
            shelf_views(&sim, &text),
            [ShelfView {
                plot,
                built: true,
                line: "Garden shelf".into(),
            }],
        );
    }

    #[test]
    fn shelf_views_use_plot_order_and_the_configured_delay() {
        let mut data = HomeData::builtin().unwrap();
        data.shelf.appears_after_days = 2;
        let mut sim = home_with(
            data,
            HomeSetup {
                age_seed: 1,
                fast_from_start: false,
            },
            None,
        );
        let text = HomeText::builtin().unwrap();
        dismiss_start_card(&mut sim);
        for plot in [PlotId(1), PlotId(0)] {
            act(&mut sim, HomeAction::PlaceShelf { plot });
        }

        assert_eq!(
            shelf_views(&sim, &text),
            [PlotId(0), PlotId(1)].map(|plot| ShelfView {
                plot,
                built: false,
                line: "Garden shelf: ready on day 3".into(),
            }),
        );
    }
}
