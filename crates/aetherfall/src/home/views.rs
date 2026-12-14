//! Read-only projections for the Home Table, and the hall rings and labels that show them live.

use std::f32::consts::TAU;

use super::{
    HomeScene, HomeSystems,
    driver::{HomeGame, HomeLook},
    layout::{Place, RingLayout, TableLayout},
    scene::{box_size, label_at, map_point, mesh_box},
    text::{HomeText, area_name},
};
use crate::{AppState, ui_theme::UiTheme};
use af_cards::use_row::Area;
use af_home::{
    data::HomeData,
    ids::{BenchId, PlotId},
    ledger::{DiscoveryState, Job},
    sim::HomeSim,
    time::BenchDays,
};
use bevy::prelude::*;

// A ring counts in brass on slate; an idle Bench's waiting segments sink to the panel colour.
const RING_LIT: Color = UiTheme::ACCENT;
const RING_UNLIT: Color = UiTheme::PANEL_BORDER;
const RING_DIMMED: Color = UiTheme::PANEL_BG;
// Each segment fills this share of its arc, so the gaps can be counted.
const SEGMENT_FILL: f32 = 0.7;
const SEGMENT_THICKNESS_M: f32 = 2.0;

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
        let number = (u16::from(bench.id.0) + 1).to_string();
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
/// `HomeSystems::Sync`, only on frames where the Home game changed.
pub(super) fn add_hall_views(app: &mut App) {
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
                mesh_box(&cube, material, ring_segment_pose(ring, centre, index)),
            ));
        }
        commands.spawn((
            HallLabel(hall.bench),
            HomeScene,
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
    let roof = box_size(hall.size_m).y;
    let rise = table.ring.height_m as f32;
    map_point(hall.centre_m, table.deck.top_alt_m as f32) + Vec3::Y * (roof + rise)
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
        Job::AskQuestion => unreachable!("Ask a question is introduced in M16"),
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

pub fn shelf_views(sim: &HomeSim, _text: &HomeText) -> Vec<ShelfView> {
    let delay = sim.data().shelf.appears_after_days;
    let mut views: Vec<_> = sim
        .ledger()
        .shelves
        .iter()
        .map(|shelf| {
            // The shelf text keys arrive with the rest of the Table wiring.
            let line = if shelf.built {
                "Garden shelf".into()
            } else {
                let ready_day = shelf.placed_day + delay;
                format!("Garden shelf: ready on day {ready_day}")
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

#[cfg(test)]
mod tests {
    use super::*;
    use af_home::{
        command::HomeAction,
        sim::HomeSetup,
        testkit::{act, act_nothing, dismiss_start_card, home, home_with, run_to_tick, start_day1},
        time::{HomeTick, dawn_of, dusk_of},
    };

    use crate::home::home_app_mounting;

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
