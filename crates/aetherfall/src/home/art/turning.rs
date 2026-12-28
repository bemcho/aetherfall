//! The parts of the city that turn (`data/home/turning.ron`): the wheels of the engine halls, and
//! of the sphere on the Weigh House the sun, the planets with their rings, the moon, the outermost
//! planet's carriage and its wheels, and the cage.
//!
//! - **What turns.** An own node of a city module's model, known by its name. Its origin lies on
//!   its axis, so only its rotation changes and nothing is spawned or moved for it.
//! - **When.** Its angle follows from [`WeatherClock`]'s time alone. So a part that streams in later
//!   stands right at once, a film's frame always shows the same angle, and Pause, Settings and
//!   Reduce Motion hold it with the steam and the wind.
//! - **One on another.** A part inside another part rides on it: the ringed planet's wheels turn in
//!   a carriage that goes round the sphere. The model keeps still nodes from standing beside such a
//!   part, for the report below would name them.
//! - **No silent failure.** Once the city is drawn, a part of the table that the city lacks and a
//!   node beside the turning ones that the table lacks are each warned of. A release without any
//!   turning part is no fault and is logged once.
//! - **`gt_*`.** None fits: the template has no turning of a model's own nodes.

use std::{collections::BTreeSet, f64::consts::TAU, fmt, time::Duration};

use bevy::{prelude::*, transform::TransformSystems};
use serde::Deserialize;

use super::{city, sky::WeatherClock};
use crate::AppState;

const TURNING_RON: &str = include_str!("../../../../../data/home/turning.ron");

/// Which way round a part goes, seen from its axis' tip.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
enum Way {
    /// Counter-clockwise.
    Forward,
    Back,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    node: String,
    axis: (f32, f32, f32),
    turn_s: f32,
    way: Way,
    start_deg: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Module {
    name: String,
    parts: Vec<Part>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TurningFile {
    modules: Vec<Module>,
}

/// Why the table of turning parts cannot be used.
#[derive(Debug)]
enum TurningDataError {
    Syntax(ron::error::SpannedError),
    DuplicateNode(String),
    NoAxis(String),
    NoTurn(String),
    NoStart(String),
}

impl fmt::Display for TurningDataError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("turning.ron: ")?;
        match self {
            Self::Syntax(error) => write!(formatter, "{error}"),
            Self::DuplicateNode(node) => write!(formatter, "two parts are named {node:?}"),
            Self::NoAxis(node) => write!(formatter, "{node}: axis has no direction"),
            Self::NoTurn(node) => write!(formatter, "{node}: turn_s must be a time above 0"),
            Self::NoStart(node) => write!(formatter, "{node}: start_deg is not a finite number"),
        }
    }
}

impl std::error::Error for TurningDataError {}

/// How one node turns.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(in crate::home) struct Turning {
    axis: Dir3,
    turn: Duration,
    way: Way,
    start_turns: f64,
}

impl Turning {
    fn of(part: &Part) -> Result<Self, TurningDataError> {
        let node = || part.node.clone();
        let axis =
            Dir3::new(Vec3::from(part.axis)).map_err(|_| TurningDataError::NoAxis(node()))?;
        let turn = Duration::try_from_secs_f32(part.turn_s)
            .ok()
            .filter(|turn| !turn.is_zero())
            .ok_or_else(|| TurningDataError::NoTurn(node()))?;
        if !part.start_deg.is_finite() {
            return Err(TurningDataError::NoStart(node()));
        }
        Ok(Self {
            axis,
            turn,
            way: part.way,
            start_turns: f64::from(part.start_deg) / 360.0,
        })
    }

    /// How far round the part is, in radians from 0 up to a whole turn. Whole turns are dropped in
    /// nanoseconds, so the angle is as fine after a month as in the first second.
    fn angle(&self, elapsed: Duration) -> f32 {
        let into_the_turn = elapsed.as_nanos() % self.turn.as_nanos();
        let turned = into_the_turn as f64 / self.turn.as_nanos() as f64;
        let turns = match self.way {
            Way::Forward => self.start_turns + turned,
            Way::Back => self.start_turns - turned,
        };
        (turns.rem_euclid(1.0) * TAU) as f32
    }

    fn rotation(&self, elapsed: Duration) -> Quat {
        Quat::from_axis_angle(*self.axis, self.angle(elapsed))
    }
}

/// The table: each turning node, and the modules they belong to.
#[derive(Resource, Clone, Debug, PartialEq)]
pub(in crate::home) struct TurningParts {
    parts: Vec<(String, Turning)>,
    modules: Vec<String>,
}

impl TurningParts {
    fn parse(text: &str) -> Result<Self, TurningDataError> {
        let file: TurningFile = ron::from_str(text).map_err(TurningDataError::Syntax)?;
        let mut parts: Vec<(String, Turning)> = Vec::new();
        for part in file.modules.iter().flat_map(|module| &module.parts) {
            if parts.iter().any(|(node, _)| *node == part.node) {
                return Err(TurningDataError::DuplicateNode(part.node.clone()));
            }
            parts.push((part.node.clone(), Turning::of(part)?));
        }
        let modules = file.modules.into_iter().map(|module| module.name).collect();
        Ok(Self { parts, modules })
    }

    fn of_node(&self, name: &str) -> Option<Turning> {
        let part = self.parts.iter().find(|(node, _)| node == name);
        part.map(|(_, turning)| *turning)
    }

    /// The axis the node turns about, in the frame its model holds it in; none for a node that
    /// stands still. A node turns by its name alone, whichever module's model it is in.
    pub(in crate::home) fn axis_of(&self, node: &str) -> Option<Dir3> {
        self.of_node(node).map(|turning| turning.axis)
    }

    /// Only the node and its axis affect the space swept over a whole turn.
    pub(in crate::home) fn axes(&self) -> impl Iterator<Item = (&str, Dir3)> {
        self.parts
            .iter()
            .map(|(name, part)| (name.as_str(), part.axis))
    }

    /// The parts of the table that are not among the `turning` nodes.
    fn missing<'a>(&'a self, turning: &BTreeSet<&str>) -> Vec<&'a str> {
        let nodes = self.parts.iter().map(|(node, _)| node.as_str());
        nodes.filter(|node| !turning.contains(node)).collect()
    }

    /// Whether the table accounts for a node of a turning module.
    fn knows(&self, name: &str) -> bool {
        self.of_node(name).is_some() || self.modules.iter().any(|module| module == name)
    }
}

#[cfg(test)]
impl Turning {
    pub(in crate::home) fn a_wheel() -> Self {
        Self {
            axis: Dir3::Z,
            turn: Duration::from_secs(10),
            way: Way::Forward,
            start_turns: 0.0,
        }
    }
}

#[cfg(test)]
impl TurningParts {
    /// The table the game ships.
    pub(in crate::home) fn shipped() -> Self {
        Self::parse(TURNING_RON).expect("the shipped table parses")
    }

    /// A table of one module whose nodes turn about these axes.
    pub(in crate::home) fn about(axes: &[(&str, Vec3)]) -> Self {
        let parts = axes.iter().map(|&(node, axis)| {
            let turning = Turning {
                axis: Dir3::new(axis).expect("the axis has a direction"),
                turn: Duration::from_secs(10),
                way: Way::Forward,
                start_turns: 0.0,
            };
            (node.to_owned(), turning)
        });
        Self {
            parts: parts.collect(),
            modules: Vec::new(),
        }
    }
}

pub(in crate::home) fn add(app: &mut App) {
    let parts = TurningParts::parse(TURNING_RON)
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    app.insert_resource(parts).add_systems(
        PostUpdate,
        (
            tag_turning_parts,
            turn_the_parts,
            compare_with_the_city
                .pipe(report_parts)
                .run_if(home_first_shows_the_city()),
        )
            .chain()
            .before(TransformSystems::Propagate)
            .run_if(in_state(AppState::Home)),
    );
}

/// True once: when Home first runs with its city shown. The city can be shown under the splash
/// already, and Bevy asks every condition of a system each frame, so Home's state belongs in here,
/// before `run_once` is used up.
fn home_first_shows_the_city() -> impl SystemCondition<()> {
    in_state(AppState::Home)
        .and_then(city::ready)
        .and_then(run_once)
}

/// A name that has just appeared on a node. A drawn piece is a child of its node and can carry the
/// same name: only the node turns.
type NewNode = (Added<Name>, Without<Mesh3d>);

/// Models arrive whenever their module has loaded, so parts are tagged as their names appear.
fn tag_turning_parts(
    mut commands: Commands,
    table: Res<TurningParts>,
    names: Query<(Entity, &Name, &Transform), NewNode>,
) {
    for (entity, name, transform) in &names {
        let Some(turning) = table.of_node(name) else {
            continue;
        };
        if transform.rotation != Quat::IDENTITY {
            warn!("City turning parts: {name} has a rotation of its own, which is lost");
        }
        commands.entity(entity).insert(turning);
    }
}

fn turn_the_parts(clock: Res<WeatherClock>, mut parts: Query<(&Turning, &mut Transform)>) {
    for (turning, mut transform) in &mut parts {
        let rotation = turning.rotation(clock.elapsed());
        if transform.rotation != rotation {
            transform.rotation = rotation;
        }
    }
}

/// How the table and the city that is shown fit together.
#[derive(Debug, Default, PartialEq)]
struct Comparison {
    turning: usize,
    /// In the table, not in the city.
    missing: Vec<String>,
    /// Beside a turning node, not in the table.
    unknown: BTreeSet<String>,
}

fn compare_with_the_city(
    table: Res<TurningParts>,
    parts: Query<(&Name, &ChildOf), With<Turning>>,
    siblings: Query<&Children>,
    nodes: Query<&Name, Without<Mesh3d>>,
) -> Comparison {
    let turning: BTreeSet<&str> = parts.iter().map(|(name, _)| name.as_str()).collect();
    if turning.is_empty() {
        return Comparison::default();
    }
    let missing = table.missing(&turning).into_iter().map(str::to_owned);
    let unknown = parts
        .iter()
        .filter_map(|(_, parent)| siblings.get(parent.parent()).ok())
        .flat_map(|children| nodes.iter_many(children))
        .filter_map(|name| name.ok().map(Name::as_str))
        .filter(|name| !table.knows(name))
        .map(str::to_owned);
    Comparison {
        turning: turning.len(),
        missing: missing.collect(),
        unknown: unknown.collect(),
    }
}

fn report_parts(In(found): In<Comparison>) {
    let Comparison {
        turning,
        missing,
        unknown,
    } = found;
    if turning == 0 {
        info!("City turning parts: this release has none");
        return;
    }
    info!("City turning parts: {turning} turn");
    if !missing.is_empty() {
        warn!("City turning parts: not in the city: {missing:?}");
    }
    if !unknown.is_empty() {
        warn!("City turning parts: not in turning.ron, so they stand still: {unknown:?}");
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI, TAU as TURN};

    use bevy::{ecs::system::RunSystemOnce, state::app::StatesPlugin};

    use super::*;
    use crate::{
        home::{art::city::NewCity, live_home_app},
        tests::{Scratch, tap},
    };

    const NEAR: f32 = 1e-4;

    fn table(rows: &str) -> Result<TurningParts, TurningDataError> {
        TurningParts::parse(&format!(r#"(modules: [(name: "works", parts: [{rows}])])"#))
    }

    fn turning(way: &str, start_deg: f32) -> Turning {
        let row = format!(
            r#"(node: "wheel", axis: (0.0, 0.0, 2.0), turn_s: 10.0, way: {way}, start_deg: {start_deg:?})"#
        );
        table(&row).unwrap().of_node("wheel").unwrap()
    }

    fn refusal(row: &str) -> String {
        table(row).unwrap_err().to_string()
    }

    #[test]
    fn the_shipped_table_turns_both_halls_out_of_step_and_the_sphere_slowly() {
        let shipped = TurningParts::parse(TURNING_RON).unwrap();
        let part = |node: &str| shipped.of_node(node).unwrap();

        assert_eq!(shipped.modules, ["north-works", "south-works", "armillary"]);
        assert_ne!(
            part("north-flywheel").angle(Duration::ZERO),
            part("south-flywheel").angle(Duration::ZERO)
        );
        let file: TurningFile = ron::from_str(TURNING_RON).unwrap();
        for module in &file.modules {
            let is_sphere = module.name == "armillary";
            for part in &module.parts {
                let goes_round_it = part.node.starts_with("orbit-") || part.node == "solar-cage";
                let expected_s = match (is_sphere, goes_round_it) {
                    (true, true) => 40.0..=360.0,
                    (true, false) => 3.0..=60.0,
                    (false, _) => 1.0..=12.0,
                };
                assert!(expected_s.contains(&part.turn_s), "{}", part.node);
            }
        }
    }

    /// The planets' rings of the shipped sphere, the inner first, each with its radius in metres.
    fn planets() -> Vec<(f32, Part)> {
        let file: TurningFile = ron::from_str(TURNING_RON).unwrap();
        let sphere = file.modules.into_iter().find(|it| it.name == "armillary");
        let mut planets: Vec<_> = sphere
            .unwrap()
            .parts
            .into_iter()
            .filter_map(|part| {
                let radius_m: f32 = part.node.strip_prefix("orbit-")?.parse().unwrap();
                Some((radius_m, part))
            })
            .collect();
        planets.sort_by(|a, b| a.0.total_cmp(&b.0));
        planets
    }

    #[test]
    fn the_planets_go_round_the_same_way_by_keplers_third_law() {
        let planets = planets();
        let (inner_m, inner) = &planets[0];

        assert_eq!(planets.len(), 4);
        for (radius_m, part) in &planets {
            let by_kepler_s = inner.turn_s * (radius_m / inner_m).powf(1.5);
            assert_eq!(part.way, Way::Forward, "{}", part.node);
            assert_eq!(part.axis, inner.axis, "{}", part.node);
            assert!(
                (part.turn_s / by_kepler_s - 1.0).abs() < 0.02,
                "{}: {} s, by Kepler {by_kepler_s} s",
                part.node,
                part.turn_s
            );
        }
    }

    #[test]
    fn the_cage_of_fixed_stars_is_slower_than_every_planet() {
        let shipped = TurningParts::parse(TURNING_RON).unwrap();
        let cage = shipped.of_node("solar-cage").unwrap();

        for (_, planet) in planets() {
            assert!(
                Duration::from_secs_f32(planet.turn_s) < cage.turn,
                "{}",
                planet.node
            );
        }
    }

    /// How far a point of a part goes in one second of the shipped table.
    fn a_seconds_way(node: &str, point: Vec3) -> Vec3 {
        let part = TurningParts::shipped().of_node(node).unwrap();
        let [start, later] = [0, 1].map(|second| part.rotation(Duration::from_secs(second)));
        later * start.inverse() * point - point
    }

    #[test]
    fn the_ringed_planets_wheels_roll_on_their_rails_and_do_not_slide() {
        const WHEEL_M: f32 = 0.555;
        const OUTER_RAIL_M: f32 = 33.985;
        const INNER_RAIL_M: f32 = 32.415;
        let turn_s = |node: &str| {
            let part = TurningParts::shipped().of_node(node).unwrap();
            part.turn.as_secs_f32()
        };

        for (wheel, rail_m) in [
            ("wheel-33-1", OUTER_RAIL_M),
            ("wheel-33-2", OUTER_RAIL_M),
            ("wheel-33-3", INNER_RAIL_M),
            ("wheel-33-4", INNER_RAIL_M),
        ] {
            let rolls_in_s = turn_s("orbit-33") * WHEEL_M / rail_m;
            let slides = turn_s(wheel) / rolls_in_s - 1.0;
            let top_goes_east = a_seconds_way(wheel, Vec3::Y * WHEEL_M).x > 0.0;

            assert!(slides.abs() < 0.01, "{wheel}: {slides}");
            assert!(top_goes_east, "{wheel} rolls backwards");
        }
        let carriage_south_of_the_axis = Vec3::Z * OUTER_RAIL_M;
        assert!(a_seconds_way("orbit-33", carriage_south_of_the_axis).x > 0.0);
    }

    #[test]
    fn the_sun_and_the_ivory_planet_turn_the_way_the_planets_go() {
        for node in ["sun", "planet-21"] {
            let part = TurningParts::shipped().of_node(node).unwrap();
            assert_eq!((part.axis, part.way), (Dir3::Y, Way::Forward), "{node}");
        }
    }

    /// That the moon clears its planet, that planet's ring and arm, and the cage was measured on this
    /// path. Another one must be measured again.
    #[test]
    fn the_moons_path_leans_as_far_and_the_way_it_was_measured() {
        const PLANET_FROM_THE_AXIS: Vec3 = Vec3::new(-4.892, 0.0, 20.422);
        let moon = TurningParts::shipped().of_node("moon-21").unwrap();
        let level_part = moon.axis.with_y(0.0);
        let leans_deg = moon.axis.angle_between(Vec3::Y).to_degrees();
        let from_outwards_deg = level_part.angle_between(PLANET_FROM_THE_AXIS).to_degrees();

        assert!((leans_deg - 40.0).abs() < 0.5, "{leans_deg}");
        assert!(
            (from_outwards_deg - 60.0).abs() < 0.5,
            "{from_outwards_deg}"
        );
        assert!(level_part.x > 0.0, "{level_part}");
        assert_eq!(moon.way, Way::Forward);
    }

    #[test]
    fn a_part_turns_evenly_and_comes_round_after_its_time() {
        let wheel = turning("Forward", 0.0);

        for (seconds, angle) in [(0.0, 0.0), (2.5, FRAC_PI_2), (5.0, PI), (12.5, FRAC_PI_2)] {
            let turned = wheel.angle(Duration::from_secs_f32(seconds));
            assert!((turned - angle).abs() < NEAR, "{seconds} s: {turned}");
        }
    }

    #[test]
    fn the_way_and_the_start_decide_where_a_part_stands() {
        let quarter = Duration::from_secs_f32(2.5);

        assert!((turning("Back", 0.0).angle(quarter) - 0.75 * TURN).abs() < NEAR);
        assert!((turning("Forward", 90.0).angle(Duration::ZERO) - FRAC_PI_2).abs() < NEAR);
        assert!(turning("Back", 90.0).angle(quarter).abs() < NEAR);
        let right = turning("Forward", 0.0).rotation(quarter) * Vec3::X;
        assert!(right.abs_diff_eq(Vec3::Y, NEAR), "{right}");
    }

    #[test]
    fn a_year_of_play_leaves_the_angle_as_fine_as_the_first_second() {
        let wheel = turning("Forward", 0.0);
        let year = Duration::from_secs(365 * 24 * 3_600);
        let frame = Duration::from_micros(16_667);

        let first = wheel.angle(frame) - wheel.angle(Duration::ZERO);
        let later = wheel.angle(year + frame) - wheel.angle(year);

        assert!((first - later).abs() < 1e-6, "{first} and {later}");
    }

    #[test]
    fn a_row_that_cannot_turn_is_refused_by_name() {
        let row = |axis: &str, turn_s: &str| {
            format!(
                r#"(node: "wheel", axis: {axis}, turn_s: {turn_s}, way: Forward, start_deg: 0.0)"#
            )
        };
        let good = row("(0.0, 1.0, 0.0)", "4.0");

        assert_eq!(
            refusal(&row("(0.0, 0.0, 0.0)", "4.0")),
            "turning.ron: wheel: axis has no direction"
        );
        for turn_s in ["0.0", "-1.0", "inf"] {
            assert_eq!(
                refusal(&row("(0.0, 1.0, 0.0)", turn_s)),
                "turning.ron: wheel: turn_s must be a time above 0"
            );
        }
        assert_eq!(
            refusal(&format!("{good}, {good}")),
            "turning.ron: two parts are named \"wheel\""
        );
        assert_eq!(
            refusal(&good.replace("start_deg: 0.0", "start_deg: inf")),
            "turning.ron: wheel: start_deg is not a finite number"
        );
    }

    #[test]
    fn what_the_city_or_the_table_lacks_is_found() {
        let shipped = TurningParts::parse(TURNING_RON).unwrap();
        let mut turning: BTreeSet<&str> = shipped
            .parts
            .iter()
            .map(|(node, _)| node.as_str())
            .collect();

        assert!(shipped.missing(&turning).is_empty());
        turning.remove("south-flywheel");
        assert_eq!(shipped.missing(&turning), ["south-flywheel"]);
        assert!(shipped.knows("south-works") && shipped.knows("south-flywheel"));
        assert!(!shipped.knows("south-gear"));
    }

    /// A model's part as it streams in, a frame ago.
    fn stream_in(app: &mut App, node: &str) -> Entity {
        let part = app
            .world_mut()
            .spawn((Name::new(node.to_owned()), Transform::default()))
            .id();
        app.update();
        part
    }

    fn rotation(app: &App, part: Entity) -> Quat {
        app.world().get::<Transform>(part).unwrap().rotation
    }

    #[test]
    fn a_part_that_streams_in_late_stands_where_the_first_one_does() {
        let scratch = Scratch::new("turning-late");
        let mut app = live_home_app(&scratch, |_| {});
        let first = stream_in(&mut app, "south-flywheel");
        for _ in 0..5 {
            app.update();
        }
        let late = stream_in(&mut app, "south-flywheel");

        let elapsed = app.world().resource::<WeatherClock>().elapsed();
        assert!(elapsed > Duration::ZERO);
        assert_ne!(rotation(&app, first), Quat::IDENTITY);
        assert_eq!(rotation(&app, first), rotation(&app, late));
        let drawn = app.world().get::<GlobalTransform>(late).unwrap().rotation();
        assert!(drawn.abs_diff_eq(rotation(&app, late), NEAR), "{drawn}");
        let other = stream_in(&mut app, "south-works");
        assert_eq!(rotation(&app, other), Quat::IDENTITY);
    }

    #[test]
    fn a_part_inside_a_part_rides_on_it_and_turns_as_well() {
        const FROM_THE_AXIS: Vec3 = Vec3::new(1.176, -8.1, 33.985);
        let scratch = Scratch::new("turning-nested");
        let mut app = live_home_app(&scratch, |_| {});
        let carriage = stream_in(&mut app, "orbit-33");
        let place = Transform::from_translation(FROM_THE_AXIS);
        let wheel = (Name::new("wheel-33-1"), place, ChildOf(carriage));
        let wheel = app.world_mut().spawn(wheel).id();
        for _ in 0..5 {
            app.update();
        }

        let [round_the_axis, on_its_axle] = [carriage, wheel].map(|part| rotation(&app, part));
        let drawn = app.world().get::<GlobalTransform>(wheel).unwrap();
        let place = round_the_axis * FROM_THE_AXIS;
        let pose = round_the_axis * on_its_axle;
        assert_ne!(on_its_axle, Quat::IDENTITY);
        assert!(drawn.translation().abs_diff_eq(place, 1e-3), "{drawn:?}");
        assert!(drawn.rotation().angle_between(pose) < 1e-3, "{drawn:?}");
    }

    #[test]
    fn pause_holds_a_part_and_it_goes_on_from_there() {
        let scratch = Scratch::new("turning-pause");
        let mut app = live_home_app(&scratch, |_| {});
        let wheel = stream_in(&mut app, "south-flywheel");

        tap(&mut app, KeyCode::Escape);
        app.update();
        let held = rotation(&app, wheel);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(rotation(&app, wheel), held);

        tap(&mut app, KeyCode::Escape);
        app.update();
        app.update();
        assert_ne!(rotation(&app, wheel), held);
    }

    /// What the report finds in a city whose one module has these nodes, each with a drawn piece.
    fn found_in_a_city_of(nodes: &[&str]) -> Comparison {
        let mut world = World::new();
        world.insert_resource(TurningParts::parse(TURNING_RON).unwrap());
        let module = world.spawn_empty().id();
        for node in nodes {
            let piece = (
                Name::new(format!("{node}.Works | Bronze")),
                Transform::default(),
                Mesh3d::default(),
            );
            world.spawn((
                Name::new((*node).to_owned()),
                Transform::default(),
                ChildOf(module),
                children![piece],
            ));
        }
        world.run_system_once(tag_turning_parts).unwrap();
        world.run_system_once(compare_with_the_city).unwrap()
    }

    #[test]
    fn the_report_names_what_stands_still_beside_a_turning_part() {
        let found = found_in_a_city_of(&["south-works", "south-flywheel", "south-gear"]);

        let rows = TurningParts::parse(TURNING_RON).unwrap().parts.len();
        assert_eq!(found.turning, 1);
        assert_eq!(found.missing.len(), rows - 1);
        assert!(!found.missing.contains(&"south-flywheel".to_owned()));
        assert_eq!(found.unknown, BTreeSet::from(["south-gear".to_owned()]));
    }

    #[test]
    fn the_drawn_pieces_of_a_ring_beside_the_planet_it_carries_are_no_still_nodes() {
        let mut world = World::new();
        world.insert_resource(TurningParts::parse(TURNING_RON).unwrap());
        let node = |name: &str| (Name::new(name.to_owned()), Transform::default());
        let module = world.spawn_empty().id();
        let ring = world.spawn((node("orbit-21"), ChildOf(module))).id();
        world.spawn((
            node("orbit-21.Orrery | Chased brass"),
            Mesh3d::default(),
            ChildOf(ring),
        ));
        world.spawn((node("planet-21"), ChildOf(ring)));
        world.run_system_once(tag_turning_parts).unwrap();

        let found = world.run_system_once(compare_with_the_city).unwrap();

        assert_eq!(found.turning, 2);
        assert_eq!(found.unknown, BTreeSet::new());
    }

    #[test]
    fn a_release_without_turning_parts_is_no_fault() {
        let found = found_in_a_city_of(&["south-works"]);

        assert_eq!(found, Comparison::default());
    }

    #[test]
    fn a_drawn_piece_with_its_nodes_name_does_not_turn_as_well() {
        let mut world = World::new();
        world.insert_resource(TurningParts::parse(TURNING_RON).unwrap());
        let name = || (Name::new("south-flywheel"), Transform::default());
        let piece = world.spawn((name(), Mesh3d::default())).id();
        let node = world.spawn(name()).id();

        world.run_system_once(tag_turning_parts).unwrap();

        assert!(world.get::<Turning>(node).is_some());
        assert!(world.get::<Turning>(piece).is_none());
    }

    #[derive(Resource, Default)]
    struct Reports(u32);

    #[test]
    fn the_report_waits_for_home_and_for_the_city_and_comes_once() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<AppState>()
            .init_resource::<Reports>()
            .add_systems(
                Update,
                (|mut reports: ResMut<Reports>| reports.0 += 1)
                    .run_if(home_first_shows_the_city())
                    .run_if(in_state(AppState::Home)),
            );
        app.update();
        assert_eq!(app.world().resource::<Reports>().0, 0);

        app.insert_resource(NewCity::awaiting());
        app.insert_state(AppState::Home);
        app.update();
        assert_eq!(app.world().resource::<Reports>().0, 0);

        app.insert_resource(NewCity::showing());
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Reports>().0, 1);
    }
}
