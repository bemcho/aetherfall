//! Read-only projections for the Home Table, and the hall labels and the Garden shelves
//! that show them live.

use super::{
    HomeScene, HomeSystems, LiveLabel, ShownHouse,
    art::greenhouse::StandingHouse,
    driver::{HomeGame, HomeLook},
    hud_format::whole_aether,
    layout::{Place, TableLayout},
    scene::{
        CaseSpot, PROP_GREY, grounded_box, label_at, mesh_box, outline_bars, place_roof, plot_top,
        proved_findings, sealed_case_spot,
    },
    text::{HomeText, area_name, use_line},
};
use crate::{AppState, ui_theme::UiTheme};
use af_cards::{
    tree::{Playable, TreeEntry},
    use_row::Area,
};
use af_home::{
    data::{HomeData, ShelfRules},
    ids::{BenchId, PlotId},
    jobs::{self, JobChoice},
    ledger::{DiscoveryState, Job, Project, Shelf},
    sim::HomeSim,
    time::BenchDays,
};
use bevy::{ecs::system::SystemParam, prelude::*};

// A placed shelf is a pale outline on its Plot; a built one is the greenhouse or a grey box.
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

impl HallLine {
    /// What the hall does, without its name: "Long Count 3 / 10", "idle".
    pub(super) fn status(&self) -> &str {
        self.line
            .split_once(": ")
            .map_or(self.line.as_str(), |(_, status)| status)
    }
}

pub fn hall_lines(sim: &HomeSim, text: &HomeText, segments: u16) -> [HallLine; 2] {
    let ledger = sim.ledger();
    let data = sim.data();
    let research_bench = BenchId(data.jobs.research.bench);
    let case_waits = sealed_case_spot(ledger, data) == Some(CaseSpot::BenchHall);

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
            case: bench.id == BenchId(0) && case_waits,
        }
    })
}

/// The label over a Bench hall, kept to its `hall_lines` line.
#[derive(Component)]
pub struct HallLabel(pub BenchId);

/// Spawns the hall labels on entering Home, then keeps them to the ledger in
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
        show_hall_labels
            .in_set(HomeSystems::Sync)
            .run_if(resource_exists_and_changed::<HomeGame>),
    );
}

fn spawn_hall_views(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    let ring = &look.table.ring;
    for hall in hall_lines(&game.sim, &look.text, ring.segments) {
        let centre = hall_label_point(&look.table, hall.bench);
        commands.spawn((
            HallLabel(hall.bench),
            HomeScene,
            LiveLabel,
            label_at(centre, &theme, &hall.line, UiTheme::PRIMARY_TEXT),
        ));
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

/// Hall labels retain their authored height above the roof.
fn hall_label_point(table: &TableLayout, bench: BenchId) -> Vec3 {
    let hall = table.place_box(Place::BenchHall(bench));
    place_roof(table, hall) + Vec3::Y * table.ring.height_m as f32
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

/// What the Table says of a shelf: that it stands, or the day it will.
pub fn shelf_line(shelf: &Shelf, rules: &ShelfRules, text: &HomeText) -> String {
    if shelf.built {
        return text.line("shelf.built").to_owned();
    }
    let ready_day = shelf.placed_day + rules.appears_after_days;
    text.line("shelf.placed")
        .replace("{day}", &ready_day.to_string())
}

pub fn shelf_views(sim: &HomeSim, text: &HomeText) -> Vec<ShelfView> {
    let rules = &sim.data().shelf;
    let mut views: Vec<_> = sim
        .ledger()
        .shelves
        .iter()
        .map(|shelf| ShelfView {
            plot: shelf.plot,
            built: shelf.built,
            line: shelf_line(shelf, rules, text),
        })
        .collect();
    views.sort_unstable_by_key(|view| view.plot);
    views
}

/// A Garden shelf on its Plot (V2 L1528): a flat outline until it is built, then the greenhouse, or
/// a grey box where it cannot be shown.
#[derive(Component, Debug, PartialEq, Eq)]
pub struct ShelfProp {
    pub plot: PlotId,
    pub built: bool,
}

/// The label over a Garden shelf, with its `shelf_views` line.
#[derive(Component)]
pub struct ShelfLabel;

/// The shelf views and the house the Table shows now; the shelves are drawn again only when these
/// change.
#[derive(Resource, Default)]
struct ShownShelves {
    views: Vec<ShelfView>,
    house: ShownHouse,
}

/// Draws the ledger's shelves on entering Home and again whenever their views change.
fn add_shelf_views(app: &mut App) {
    app.init_resource::<ShownShelves>()
        .init_resource::<ShownHouse>()
        .add_systems(
            OnEnter(AppState::Home),
            show_shelves.run_if(resource_exists::<HomeGame>),
        )
        .add_systems(OnExit(AppState::Home), forget_shown_shelves)
        .add_systems(
            Update,
            show_shelves
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>)
                .run_if(
                    resource_exists_and_changed::<HomeGame>.or_else(resource_changed::<ShownHouse>),
                ),
        );
}

/// The drawn shelves despawn with the scene, so the next entry draws them all. A house held here
/// through a battle would keep its memory on the graphics card.
fn forget_shown_shelves(mut shown: ResMut<ShownShelves>) {
    *shown = ShownShelves::default();
}

fn show_shelves(
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    house: Res<ShownHouse>,
    mut shown: ResMut<ShownShelves>,
    mut painter: ShelfPainter,
) {
    let views = shelf_views(&game.sim, &look.text);
    if views != shown.views || *house != shown.house {
        painter.paint(&look.table, &views, &house);
        *shown = ShownShelves {
            views,
            house: house.clone(),
        };
    }
}

/// The middle of a Plot on the city's ground. Its box is a metre high, and nothing is drawn of it.
fn plot_ground(table: &TableLayout, plot: PlotId) -> Vec3 {
    plot_top(table, plot).with_y(table.foot_alt_m(table.place_box(Place::Plot(plot))))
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
    fn paint(&mut self, table: &TableLayout, views: &[ShelfView], house: &ShownHouse) {
        for entity in &self.drawn {
            self.commands.entity(entity).despawn();
        }
        let cube = self.meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        let built = self.materials.add(PROP_GREY);
        let placed = self.materials.add(PLACED_SHELF);
        for view in views {
            let ground = plot_ground(table, view.plot);
            let extent = if view.built {
                house.built_extent(table)
            } else {
                house.placed_extent(table)
            };
            let (foot, size) = (ground + extent.foot(), extent.size());
            let mut prop = self.commands.spawn((
                ShelfProp {
                    plot: view.plot,
                    built: view.built,
                },
                HomeScene,
                Transform::IDENTITY,
                Visibility::Inherited,
            ));
            match house.model() {
                Some(model) if view.built => {
                    prop.with_child((
                        WorldAssetRoot(model.clone()),
                        StandingHouse(ground),
                        Transform::from_translation(ground),
                    ));
                }
                _ if view.built => {
                    prop.with_child(mesh_box(&cube, &built, grounded_box(foot, size)));
                }
                _ => {
                    for bar in outline_bars(foot, [size.x, size.z]) {
                        prop.with_child(mesh_box(&cube, &placed, bar));
                    }
                }
            }
            let over = foot + Vec3::Y * (size.y + SHELF_LABEL_RISE_M);
            self.commands.spawn((
                ShelfLabel,
                HomeScene,
                LiveLabel,
                label_at(over, &self.theme, &view.line, UiTheme::PRIMARY_TEXT),
            ));
        }
    }
}

/// One card on the tree wall: its id and tier, name, state in words, the common use's text and
/// the areas its uses name (M10 Task 11, MOCK TreeWall). A card that can be picked up also says
/// what each area gets from it (`brings`, one line per area), so the player sees that first.
#[derive(Debug, PartialEq, Eq)]
pub struct CardView {
    pub id: String,
    pub name: String,
    pub tier: u8,
    pub state_line: String,
    pub body: String,
    pub areas: Vec<Area>,
    pub brings: Vec<(Area, String)>,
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

/// The Tier 2 header: what a tier 2 card that a Bench can research costs today, every discount
/// off, and the bench-days it takes if it starts today.
pub fn tier2_header(sim: &HomeSim, text: &HomeText) -> String {
    let card = sim
        .data()
        .tree
        .iter()
        .find(|entry| entry.tier == 2 && entry.first_playable == Playable::Researchable)
        .expect("a tier 2 card can be researched");
    let research = Job::Research {
        discovery: card.id.clone(),
    };
    let days = jobs::needed(sim.data(), &research, sim.tables_in_effect());
    text.line("tree_wall.tier2")
        .replace(
            "{aether}",
            &whole_aether(sim.research_price(&card.id)).to_string(),
        )
        .replace("{days}", &days.to_string())
}

/// A drop target's name: "Bench 1 - Bench hall 1".
pub fn target_name(bench: BenchId, text: &HomeText) -> String {
    text.line("tree_wall.target")
        .replace("{bench}", &bench_number(bench))
}

fn card_view(sim: &HomeSim, entry: &TreeEntry, text: &HomeText) -> CardView {
    let state = sim.ledger().discoveries[&entry.id];
    let can_pick_up = can_pick_up(sim, &entry.id);
    CardView {
        id: entry.id.clone(),
        name: entry.name.clone(),
        tier: entry.tier,
        state_line: card_state_line(sim, entry, state, text),
        body: entry.common_use.first_use.clone(),
        areas: card_areas(entry, state),
        brings: if can_pick_up {
            area_brings(entry, sim.data(), text)
        } else {
            Vec::new()
        },
        can_pick_up,
    }
}

/// "War: Guard +2, counted in battles later", one line for each of the card's uses.
fn area_brings(entry: &TreeEntry, data: &HomeData, text: &HomeText) -> Vec<(Area, String)> {
    entry
        .uses
        .iter()
        .map(|row| {
            let gets = use_line("tree_brings", row, data, text);
            (row.area, format!("{}: {gets}", area_name(row.area, text)))
        })
        .collect()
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
        | DiscoveryState::Covenanted => proved_line(sim, &entry.id, text),
    }
}

/// The Month's one sealed case holds the first finding proved; a later one names the area it was
/// settled for, or says that its use is still to be chosen.
fn proved_line(sim: &HomeSim, discovery: &str, text: &HomeText) -> String {
    let ledger = sim.ledger();
    if proved_findings(ledger, sim.data()).next() == Some(discovery) {
        return text.line("tree_wall.proved").to_owned();
    }
    let settled = ledger
        .quiet_says
        .iter()
        .find(|say| say.discovery == discovery);
    match settled {
        Some(say) => text
            .line("tree_wall.proved_used_for")
            .replace("{area}", area_name(say.area, text)),
        None => text.line("tree_wall.proved_use_at_dawn").to_owned(),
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
        testkit::{
            act, act_nothing, carried, dismiss_start_card, home, home_with, run_to_tick,
            start_day1, to_covenant,
        },
        time::{HomeTick, dawn_of, dusk_of},
    };

    use af_cards::testkit::test_pack;
    use af_sim::ids::Faction;
    use bevy::world_serialization::WorldAsset;

    use crate::home::{
        Extent,
        cards::card_homes::quiet_say_sim,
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
    fn the_tree_wall_lists_seven_cards_and_the_two_topics_can_be_picked_up() {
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
        assert_eq!(pickable, ["PLA-2c", "PLA-2d"]);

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
        assert_eq!(storm_salt.state_line, text.line("tree_wall.open"));
        assert_eq!(storm_salt.areas, [Area::War, Area::Science, Area::Planet]);
        assert!(held.brings.is_empty());
    }

    #[test]
    fn a_card_that_can_be_picked_up_says_what_each_area_gets_first() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        let text = HomeText::builtin().unwrap();
        let cards = tree_cards(&sim, &text);

        let areas = |card: &CardView| card.brings.iter().map(|(area, _)| *area).collect();
        let long_count_areas: Vec<Area> = areas(&cards[LONG_COUNT]);
        assert_eq!(long_count_areas, cards[LONG_COUNT].areas);
        let lines: Vec<&str> = cards[STORM_SALT]
            .brings
            .iter()
            .map(|(_, line)| line.as_str())
            .collect();
        assert_eq!(
            lines,
            [
                "War: Guard +2, counted in battles later",
                "Science: A question costs 180 Aether, not 200",
                "Planet: Hearth -1, Aether -1 a day, counted later: Ground +3",
            ]
        );
    }

    #[test]
    fn only_the_cased_finding_names_the_sealed_case() {
        let sim = quiet_say_sim();
        let cards = tree_cards(&sim, &HomeText::builtin().unwrap());
        let state_of = |id: &str| {
            let card = cards.iter().find(|card| card.id == id).unwrap();
            card.state_line.clone()
        };
        assert_eq!(
            state_of("PLA-2c"),
            "Proved: the sealed case is at Bench 1's hall"
        );
        assert_eq!(state_of("PLA-2d"), "Proved. You choose its use at dawn.");
    }

    #[test]
    fn a_second_finding_names_the_area_it_is_used_for() {
        let mut sim = quiet_say_sim();
        act(&mut sim, HomeAction::NameQuietArea { area: Area::War });
        let cards = tree_cards(&sim, &HomeText::builtin().unwrap());
        assert_eq!(cards[STORM_SALT].state_line, "Proved, used for War");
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
            tier2_header(&sim, &text),
            "Tier 2 - an open card costs 200 Aether, 10 bench-days"
        );
        assert_eq!(target_name(BenchId(1), &text), "Bench 2 - Bench hall 2");
    }

    #[test]
    fn the_tier_2_header_counts_season_tables_bench_days() {
        let mut sim = home();
        // Ironcrown carries the People Tender and names Science: Season Tables is built.
        to_covenant(&mut sim, Area::People, carried(Faction::Ironcrown));
        assert_eq!(
            tier2_header(&sim, &HomeText::builtin().unwrap()),
            "Tier 2 - an open card costs 200 Aether, 8 bench-days"
        );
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

    #[test]
    fn a_raised_hall_takes_its_label_along() {
        let mut table = builtin_table();
        let bench = BenchId(0);
        let on_the_root = hall_label_point(&table, bench);
        for place in &mut table.places {
            place.foot_cm = 1_000;
        }
        assert_eq!(
            hall_label_point(&table, bench),
            on_the_root + Vec3::Y * 10.0
        );
    }

    #[test]
    fn hall_progress_uses_two_labels_and_no_meshes() {
        let mut app = hall_app_at(dawn_of(4) + 1);
        let world = app.world_mut();
        assert_eq!(world.query::<&HallLabel>().iter(world).count(), 2);
        assert_eq!(world.query::<&Mesh3d>().iter(world).count(), 0);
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

        let mut app = home_app_mounting(sim, add_hall_views);
        app.insert_resource(HomePack(Ok(test_pack())));
        app.update();

        assert_eq!(
            hall_label(&mut app, BenchId(0)),
            "Bench 1: Ask a question 0 / 10"
        );
    }

    #[test]
    fn the_label_shows_an_idle_bench_after_the_proof() {
        let mut app = hall_app_at(dusk_of(10) + 1);

        assert_eq!(hall_label(&mut app, BenchId(0)), "Bench 1: idle");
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

    const HOUSE: Extent = Extent {
        west_m: 19.9,
        north_m: 4.0,
        east_m: 19.9,
        south_m: 16.0,
        height_m: 8.8,
    };

    /// The live shelf views over a Month with shelves on `plots`, all of them built.
    fn app_with_built_shelves(plots: &[PlotId]) -> App {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        for &plot in plots {
            act(&mut sim, HomeAction::PlaceShelf { plot });
        }
        run_to_tick(&mut sim, dawn_of(5));
        act_nothing(&mut sim);
        let mut app = home_app_mounting(sim, |app| {
            app.init_asset::<WorldAsset>();
            add_shelf_views(app);
        });
        app.update();
        app
    }

    fn show_house(app: &mut App, model: Option<Handle<WorldAsset>>) {
        app.insert_resource(ShownHouse::made(HOUSE, model));
        app.update();
    }

    fn a_model(app: &App) -> Handle<WorldAsset> {
        app.world()
            .resource::<Assets<WorldAsset>>()
            .reserve_handle()
    }

    /// How many houses and how many plain boxes the shelves are drawn with.
    fn drawn_with(app: &mut App) -> [usize; 2] {
        let world = app.world_mut();
        let mut props = world.query_filtered::<&Children, With<ShelfProp>>();
        let parts: Vec<Entity> = props.iter(world).flatten().copied().collect();
        let houses = parts
            .iter()
            .filter(|&&part| world.get::<WorldAssetRoot>(part).is_some())
            .count();
        [houses, parts.len() - houses]
    }

    #[test]
    fn a_built_shelf_is_the_house_while_its_model_is_there_and_else_the_box() {
        let mut app = app_with_built_shelves(&[PlotId(0)]);
        assert_eq!(drawn_with(&mut app), [0, 1], "nothing is known of a house");
        let model = a_model(&app);
        show_house(&mut app, Some(model));
        assert_eq!(drawn_with(&mut app), [1, 0]);
        show_house(&mut app, None);
        assert_eq!(drawn_with(&mut app), [0, 1], "the card dropped it");
    }

    #[test]
    fn two_built_shelves_show_the_same_model_each_on_the_ground_of_its_plot() {
        let mut app = app_with_built_shelves(&[PlotId(0), PlotId(1)]);
        let model = a_model(&app);
        show_house(&mut app, Some(model.clone()));
        let table = &app.world().resource::<HomeLook>().table;
        let plots = [PlotId(0), PlotId(1)].map(|plot| {
            let box_ = table.place_box(Place::Plot(plot));
            plot_top(table, plot) - Vec3::Y * box_.size_m[2] as f32
        });
        let world = app.world_mut();
        let mut houses = world.query::<(&WorldAssetRoot, &Transform)>();
        let mut at: Vec<Vec3> = houses
            .iter(world)
            .map(|(house, placed)| {
                assert_eq!(house.0, model);
                placed.translation
            })
            .collect();
        at.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(at, plots);
    }

    /// How high the lowest edge of the drawn shelves' boxes and bars lies over the first Plot's ground.
    fn lowest_edge_over_the_ground_m(app: &mut App) -> f32 {
        let ground = plot_ground(&app.world().resource::<HomeLook>().table, PlotId(0));
        let world = app.world_mut();
        let mut solids = world.query_filtered::<(&Transform, &ChildOf), With<Mesh3d>>();
        let lowest_m = solids
            .iter(world)
            .filter(|(_, parent)| world.get::<ShelfProp>(parent.parent()).is_some())
            .map(|(solid, _)| solid.translation.y - solid.scale.y * 0.5)
            .fold(f32::MAX, f32::min);
        lowest_m - ground.y
    }

    #[test]
    fn the_box_of_a_built_shelf_stands_on_the_ground_as_its_house_does() {
        let mut app = app_with_built_shelves(&[PlotId(0)]);
        let over_m = lowest_edge_over_the_ground_m(&mut app);
        assert!(over_m.abs() < 1e-3, "{over_m}");
    }

    #[test]
    fn a_placed_shelf_is_outlined_as_far_as_the_house_will_reach() {
        let mut sim = home();
        dismiss_start_card(&mut sim);
        act(&mut sim, HomeAction::PlaceShelf { plot: PlotId(0) });
        let mut app = home_app_mounting(sim, |app| {
            app.init_asset::<WorldAsset>();
            add_shelf_views(app);
        });
        let model = a_model(&app);
        show_house(&mut app, Some(model));
        assert_eq!(drawn_with(&mut app), [0, 4], "an outline, and no house yet");
        let south_edge_m = plot_top(&app.world().resource::<HomeLook>().table, PlotId(0)).z + 16.0;
        let world = app.world_mut();
        let mut bars = world.query_filtered::<(&Transform, &ChildOf), With<Mesh3d>>();
        let reaches_m = bars
            .iter(world)
            .filter(|(_, parent)| world.get::<ShelfProp>(parent.parent()).is_some())
            .map(|(bar, _)| bar.translation.z + bar.scale.z * 0.5)
            .fold(f32::MIN, f32::max);
        assert!((reaches_m - south_edge_m).abs() < 1e-3, "{reaches_m}");
        let over_m = lowest_edge_over_the_ground_m(&mut app);
        assert!(over_m.abs() < 1e-3, "{over_m}");
    }
}
