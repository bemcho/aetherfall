//! The residents on the city's square and great stair, and the walkers of the Table's streets and
//! Bench halls (V2 L1524, L1529). Each is as large as its own model. Nearby walkers are drawn as
//! their animated figures. Distant walkers share two meshes and, for instanced drawing, one
//! material a colour: a person's is that of their coat (`clothes.rs`). They walk in real time.
//! `life.rs` decides what the street walkers do.

use std::{collections::BTreeMap, f32::consts::TAU};

use af_home::{ids::BenchId, time::tick_of_day};
use bevy::{
    asset::RenderAssetUsages,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use gt_settings::settings_closed;

use super::{
    HomeScene, HomeSystems,
    city_scale::CityScale,
    crowd::{
        HallCrew, distance, hall_crew, hall_loop_m, hall_point, visible_walkers, walker_altitude_m,
        walking_ways,
    },
    driver::{HomeGame, HomeLook},
    layout::{Place, TableLayout},
    on_foot::{OnFoot, OnFootSystems},
};
use crate::{AppState, pause::pause_closed};

pub(super) mod actors;
pub mod clothes;
pub mod figures;
pub(super) mod gives_way;
mod playground;
mod visits;

// Mounted here because the walkers run it.
#[path = "life.rs"]
pub mod life;

use actors::{HomeCamera, holds_some_of, picture_of};
use clothes::{ClothesRules, CoatColour, Outfit};
use figures::ResidentRules;
use gives_way::{GivesWay, Player, Surroundings};
use life::{
    Activity, Headcount, LifeState, Moment, Role, StreetLife, Walker, WalkerId, crew_member,
    crew_state, playground::PlayPlan,
};

// The stair-street strips' height, `STAIR_STRIP_HEIGHT_M` in `scene.rs`.
const STREET_TOP_M: f32 = 1.0;

// The figure is one unit tall and stands on its origin; a walker scales it to its height.
const CLOAK_RADIUS: f32 = 0.28;
const CLOAK_TOP: f32 = 0.82;
const HEAD_RADIUS: f32 = 0.11;
const HEAD_BOTTOM: f32 = 0.74;
const HEAD_MIDDLE: f32 = 0.88;

/// The highest point of the simple dog, the top of its head: a dog's height is scaled to it.
const DOG_HEAD_TOP: f32 = 1.26;

// The dog is one unit tall at the shoulder, stands on its origin and looks along -Z. Each part is
// its size and its middle.
const DOG_PARTS: [(Vec3, Vec3); 6] = [
    (Vec3::new(0.36, 0.4, 1.0), Vec3::new(0.0, 0.8, 0.0)), // body
    (Vec3::new(0.3, 0.32, 0.45), Vec3::new(0.0, 1.1, -0.6)), // head
    (Vec3::new(0.1, 0.6, 0.12), Vec3::new(-0.12, 0.3, -0.4)), // legs
    (Vec3::new(0.1, 0.6, 0.12), Vec3::new(0.12, 0.3, -0.4)),
    (Vec3::new(0.1, 0.6, 0.12), Vec3::new(-0.12, 0.3, 0.4)),
    (Vec3::new(0.1, 0.6, 0.12), Vec3::new(0.12, 0.3, 0.4)),
];

// How a dog lies on the ground: along the line that fits the ground under it best.
/// How far before and behind its middle the ground counts, as a share of its reach to a side. The
/// paws stand within three quarters of that.
const LIES_OVER: f32 = 1.6;
/// How many places are looked at on each side of the middle.
const LIES_ON: i8 = 8;
/// Ground this much higher or lower than a slope may be is a wall, a drop or another storey: a tall
/// kerb. In real metres.
const TALLEST_STEP_M: f32 = 0.15;
/// The steepest that a dog lies, as rise over run. The great stair has 0.3.
const STEEPEST: f32 = 0.6;

/// A person or a dog of the street life.
#[derive(Component)]
pub struct StreetWalker;

/// A walker at a Bench hall.
#[derive(Component)]
pub struct HallWalker {
    pub bench: BenchId,
    pub slot: u8,
}

/// Seconds everybody has walked since this visit to Home began: real time without the menus.
#[derive(Resource, Default)]
pub struct WalkClock(pub f32);

/// Holds the [`WalkClock`]: everybody stands where their walk begins. The playtest
/// walks ask for it, so that pictures taken moments apart compare.
#[derive(Resource)]
pub(super) struct StillPeople;

/// Who takes less of the picture's height than this is too small for their coming or going to be
/// seen: 16 points of 1440, a person of 1.75 m from 190 real metres on. The whole city is seen from farther,
/// with everybody in the picture, and there the crowd has to follow the hour.
const LEAST_SEEN_SHARE: f32 = 1.0 / 90.0;

/// Whether each party of the street life shows, by its number. Empty until the first are chosen.
#[derive(Resource, Default)]
struct ShownParties {
    shown: Vec<bool>,
    /// Scratch for switches delayed until everybody in a party leaves the picture.
    seen: Vec<bool>,
}

/// The meshes the walkers share, one cloak for each of `table.ron`'s `faction_colours`, which the
/// dogs and the hall crews wear, and one for each coat colour of the people in the streets.
#[derive(Resource)]
pub struct WalkerAssets {
    pub person: Handle<Mesh>,
    pub dog: Handle<Mesh>,
    pub cloaks: Vec<Handle<StandardMaterial>>,
    pub coats: BTreeMap<CoatColour, Handle<StandardMaterial>>,
}

impl WalkerAssets {
    fn new(
        table: &TableLayout,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Self {
        Self {
            person: meshes.add(walker_mesh()),
            dog: meshes.add(dog_mesh()),
            cloaks: table
                .faction_colours
                .iter()
                .map(|(_, [red, green, blue])| materials.add(Color::srgb(*red, *green, *blue)))
                .collect(),
            coats: BTreeMap::new(),
        }
    }

    /// A walker at its figure's height, hidden until it is placed.
    fn figure(
        &self,
        walker: Walker,
        cloak: Handle<StandardMaterial>,
        outfit: Outfit,
        state: LifeState,
    ) -> impl Bundle {
        let mesh = match walker.role {
            Role::Adult | Role::Child => &self.person,
            Role::Dog => &self.dog,
        };
        (
            Mesh3d(mesh.clone()),
            MeshMaterial3d(cloak),
            Transform::from_scale(figure_scale(&walker)),
            Visibility::Hidden,
            NotShadowCaster,
            Pickable::IGNORE,
            actors::Actor::default(),
            walker,
            outfit,
            state,
        )
    }

    /// A household's cloaks share a colour. Only the distant figure of a dog wears it.
    fn household_cloak(&self, walker: &Walker) -> Handle<StandardMaterial> {
        let cloak = walker
            .household
            .map_or(0, |household| usize::from(household.0) % self.cloaks.len());
        self.cloaks[cloak].clone()
    }

    /// The one material of all distant people whose coats are `coat`.
    fn coat_cloak(
        &mut self,
        coat: CoatColour,
        clothes: &ClothesRules,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        self.coats
            .entry(coat)
            .or_insert_with(|| materials.add(clothes.colour(coat)))
            .clone()
    }
}

/// Spawns the walkers with the Home scene, then walks them in `HomeSystems::Sync`. The walking
/// clock keeps real time whatever the Home clock does. Only the menus and [`StillPeople`] stop it.
pub fn add_walkers(app: &mut App) {
    actors::install(app);
    app.init_resource::<CityScale>()
        .init_resource::<WalkClock>()
        .init_resource::<GivesWay>()
        .insert_resource(ResidentRules::as_written())
        .insert_resource(ClothesRules::as_written())
        .add_systems(
            OnEnter(AppState::Home),
            spawn_walkers.run_if(resource_exists::<HomeGame>),
        )
        .add_systems(
            Update,
            (
                advance_walk_clock
                    .run_if(pause_closed)
                    .run_if(settings_closed())
                    .run_if(not(resource_exists::<StillPeople>)),
                (
                    (
                        choose_shown_parties,
                        visits::bring_the_streets_on.after(OnFootSystems::Step),
                        playground::bring_the_children_on,
                        give_way_on_foot.after(OnFootSystems::Step),
                        place_street_walkers,
                        playground::place_the_riders,
                    )
                        .chain(),
                    place_hall_walkers,
                ),
            )
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<StreetLife>)
                .run_if(resource_exists::<HomeGame>),
        );
}

/// The one parent of everyone who walks.
#[derive(Component)]
pub(super) struct Crowd;

fn crowd_root() -> impl Bundle {
    (HomeScene, Crowd, Transform::IDENTITY, Visibility::Inherited)
}

/// The residents' rules in the units of `table`: the city's ways are in city units, and the old
/// Table is drawn one unit to a real metre.
fn residents_on(table: &TableLayout, scale: CityScale) -> ResidentRules {
    let written = ResidentRules::as_written();
    match table.street_grid {
        Some(_) => written.in_city(scale),
        None => written,
    }
}

fn spawn_walkers(
    mut commands: Commands,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    scale: Res<CityScale>,
    clothes: Res<ClothesRules>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let table = &look.table;
    let residents = residents_on(table, *scale);
    let mut assets = WalkerAssets::new(table, &mut meshes, &mut materials);
    // Each visit starts its own walk clock, so it replays the same.
    commands.insert_resource(WalkClock::default());
    commands.insert_resource(ShownParties::default());
    commands.insert_resource(GivesWay::default());
    let street_life = walking_ways(table, &residents.berth)
        .map_err(|error| format!("no ways to walk, nobody spawned: {error}"))
        .and_then(|ways| {
            StreetLife::on(table, ways, &residents)
                .map_err(|error| format!("no room to stand, nobody spawned: {error}"))
        });
    let streets = match street_life {
        // The playgrounds stand in the city alone.
        Ok(streets) if table.street_grid.is_some() => {
            streets.with_playgrounds(PlayPlan::shipped(), &residents)
        }
        Ok(streets) => streets,
        Err(why) => {
            error!("Home life: {why}");
            commands.spawn(crowd_root());
            commands.remove_resource::<StreetLife>();
            commands.insert_resource(assets);
            commands.insert_resource(residents);
            return;
        }
    };
    let outfits = clothes.dress(&streets);
    commands.spawn(crowd_root()).with_children(|crowd| {
        for walker in streets.walkers() {
            let outfit = outfits.get(&walker.id).copied().unwrap_or_default();
            // A dog has no coat.
            let cloak = match clothes.coat(walker.figure, outfit) {
                Some(coat) => assets.coat_cloak(coat, &clothes, &mut materials),
                None => assets.household_cloak(walker),
            };
            let state = streets.moment(walker.id, 0.0).state;
            let figure = assets.figure(walker.clone(), cloak, outfit, state);
            crowd.spawn((StreetWalker, figure));
        }
        let benches = game.sim.ledger().benches.iter().map(|bench| bench.id);
        let per_hall = crew_size(table);
        let posts = benches.flat_map(|bench| (0..per_hall).map(move |slot| (bench, slot)));
        for ((bench, slot), id) in posts.zip(streets.free_ids()) {
            let state = hall_state(table, residents.pace_m_s, bench, false, 0.0);
            let member = crew_member(id, &residents);
            let rust = assets.cloaks[table.hall_crew_cloak()].clone();
            crowd.spawn((
                HallWalker { bench, slot },
                assets.figure(member, rust, Outfit::AS_MODELLED, state),
            ));
        }
    });
    let Headcount {
        people,
        dogs,
        groups,
    } = streets.headcount();
    info!("Home life: people {people} dogs {dogs} groups {groups}");
    commands.insert_resource(residents);
    commands.insert_resource(assets);
    commands.insert_resource(streets);
}

/// How many walk each Bench hall's loop. A city's walk map carries no hall loop, so its halls have
/// no crews.
fn crew_size(table: &TableLayout) -> u8 {
    match table.street_grid {
        Some(_) => 0,
        None => table.walkers.per_hall,
    }
}

/// What the crew of `bench` does at `clock_s` on the walk clock.
fn hall_state(
    table: &TableLayout,
    pace_m_s: f32,
    bench: BenchId,
    is_working: bool,
    clock_s: f32,
) -> LifeState {
    let [width, depth, _] = table.place_box(Place::BenchHall(bench)).size_m;
    let size_m = [width, depth].map(|metres| metres as f32);
    let lap_s = hall_loop_m(size_m, table.walkers.hall_loop_offset_m as f32) / pace_m_s;
    crew_state(is_working, clock_s, lap_s, pace_m_s)
}

fn advance_walk_clock(time: Res<Time<Virtual>>, mut clock: ResMut<WalkClock>) {
    clock.0 += time.delta_secs();
}

/// Asks the last picture, with everybody where they stood in it.
fn choose_shown_parties(
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    residents: Res<ResidentRules>,
    streets: Res<StreetLife>,
    cameras: HomeCamera,
    walkers: Query<(&Walker, &Transform), With<StreetWalker>>,
    mut parties: ResMut<ShownParties>,
) {
    let people = visible_walkers(
        &residents.crowding(look.table.walkers.ramp_ticks),
        game.sim.phase(),
        tick_of_day(game.sim.tick()),
    );
    // On the first picture nobody has been seen. Once all parties have their
    // requested visibility, no camera motion can change the decision.
    if parties.shown.is_empty() {
        parties.shown.extend(streets.parties_among(people));
        return;
    }
    if parties
        .shown
        .iter()
        .copied()
        .eq(streets.parties_among(people))
    {
        return;
    }
    let ShownParties { shown, seen } = &mut *parties;
    seen.clear();
    seen.resize(shown.len(), false);
    if let Ok((camera, eye)) = cameras.single() {
        let picture = picture_of(camera, eye);
        for (walker, transform) in &walkers {
            let feet = transform.translation;
            let share = share_of_picture(camera, eye.translation(), feet, walker.height_m);
            if share >= LEAST_SEEN_SHARE && holds_some_of(&picture, feet, walker.height_m) {
                seen[streets.party_of(walker.id)] = true;
            }
        }
    }
    // Keep checking delayed switches even on a held tick. A party must only
    // appear or vanish when every one of its members is out of sight.
    for (index, due) in streets.parties_among(people).enumerate() {
        if !seen[index] {
            shown[index] = due;
        }
    }
}

/// How much of the picture's height somebody `height_m` tall takes with their feet at `feet`.
fn share_of_picture(camera: &Camera, eye: Vec3, feet: Vec3, height_m: f32) -> f32 {
    let picture_heights_per_m_at_1_m = camera.clip_from_view().y_axis.y / 2.0;
    height_m * picture_heights_per_m_at_1_m / eye.distance(feet)
}

/// Lets people step aside for whoever is on foot.
fn give_way_on_foot(
    clock: Res<WalkClock>,
    look: Res<HomeLook>,
    residents: Res<ResidentRules>,
    walk: Option<Res<OnFoot>>,
    parties: Res<ShownParties>,
    streets: Res<StreetLife>,
    mut gives_way: ResMut<GivesWay>,
) {
    let player = walk.map(|walk| player_on(&walk, &residents));
    let around = Surroundings {
        table: &look.table,
        streets: &streets,
        residents: &residents,
        shown: &parties.shown,
    };
    gives_way.bring_to(clock.0, around, player);
}

fn player_on(walk: &OnFoot, residents: &ResidentRules) -> Player {
    let feet = walk.feet();
    Player {
        at: Vec2::new(feet.x, feet.z),
        altitude_m: feet.y,
        goes_m_s: walk.goes_m_s() * residents.metres(1.0),
    }
}

fn place_street_walkers(
    clock: Res<WalkClock>,
    look: Res<HomeLook>,
    residents: Res<ResidentRules>,
    gives_way: Res<GivesWay>,
    parties: Res<ShownParties>,
    streets: Res<StreetLife>,
    mut walkers: Query<
        (&Walker, &mut LifeState, &mut Transform, &mut Visibility),
        With<StreetWalker>,
    >,
) {
    let table = &look.table;
    for (walker, mut state, mut transform, mut visibility) in &mut walkers {
        if let Some((visit, altitude)) = streets.visit_pose(walker.id) {
            state.set_if_neq(visit.state);
            visibility.set_if_neq(shown_if(parties.shown[streets.party_of(walker.id)]));
            transform.set_if_neq(
                stood_at(*transform, visit.at, altitude).with_rotation(facing(visit.facing)),
            );
            continue;
        }
        let planned = streets.moment(walker.id, clock.0);
        let moment = gives_way.beside(walker.id, planned, residents.pace_m_s);
        state.set_if_neq(moment.state);
        let places = [moment.at, planned.at];
        let Some(altitude) = street_altitude_m(table, &streets, walker.id, places) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        // On the great stair the walk map rounds the drawn steps off.
        let altitude = streets
            .step_height_m(moment.at)
            .map_or(altitude, |height_m| table.root_height_m() + height_m);
        let is_out = moment.state.activity != Activity::Inside;
        visibility.set_if_neq(shown_if(
            is_out && parties.shown[streets.party_of(walker.id)],
        ));
        let facing = facing(moment.facing);
        // Only the old Table has no walk map, and its deck is level.
        let stood = if walker.role == Role::Dog && table.street_grid.is_some() {
            let tallest_step_m = residents.metres(TALLEST_STEP_M);
            let over_m = walker.reach_m * LIES_OVER;
            let lies = Lies::in_street(table, &streets, &moment, altitude, over_m, tallest_step_m);
            stood_at(*transform, moment.at, altitude + lies.rise_m)
                .with_rotation(facing * Quat::from_rotation_x(lies.grade.atan()))
        } else {
            stood_at(*transform, moment.at, altitude).with_rotation(facing)
        };
        transform.set_if_neq(stood);
    }
}

/// The altitude of `walker`'s ground: that of their group's own floor, or else of the first of
/// `places` with ground. None where there is none.
fn street_altitude_m(
    table: &TableLayout,
    streets: &StreetLife,
    walker: WalkerId,
    places: [[f32; 2]; 2],
) -> Option<f32> {
    if let Some(floor_m) = streets.own_floor_m(walker) {
        return Some(table.root_height_m() + floor_m);
    }
    let mut places = places.into_iter();
    places.find_map(|at| walker_altitude_m(table, at, || STREET_TOP_M * streets.strip_rise(at)))
}

fn place_hall_walkers(
    clock: Res<WalkClock>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    residents: Res<ResidentRules>,
    mut walkers: Query<(&HallWalker, &mut LifeState, &mut Transform, &mut Visibility)>,
) {
    let table = &look.table;
    let rules = &table.walkers;
    for (walker, mut state, mut transform, mut visibility) in &mut walkers {
        let crew = hall_crew(&game.sim.ledger().benches[usize::from(walker.bench.0)]);
        let is_working = crew == HallCrew::Working;
        state.set_if_neq(hall_state(
            table,
            residents.pace_m_s,
            walker.bench,
            is_working,
            clock.0,
        ));
        let hall = table.place_box(Place::BenchHall(walker.bench));
        let [width, depth, _] = hall.size_m;
        let at = hall_point(
            hall.centre_m.map(|metres| metres as f32),
            [width, depth].map(|metres| metres as f32),
            rules.hall_loop_offset_m as f32,
            walker.slot,
            rules.per_hall,
            clock.0,
            residents.pace_m_s,
            is_working,
        );
        let Some(altitude) = walker_altitude_m(table, at, || 0.0) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(shown_if(crew != HallCrew::Away));
        let stood = stood_at(*transform, at, altitude);
        transform.set_if_neq(stood);
    }
}

fn shown_if(shown: bool) -> Visibility {
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// The simple figure of a walker scaled to its figure's height, the same way on every axis.
fn figure_scale(walker: &Walker) -> Vec3 {
    let simple_height = match walker.role {
        Role::Adult | Role::Child => 1.0,
        Role::Dog => DOG_HEAD_TOP,
    };
    Vec3::splat(walker.height_m / simple_height)
}

/// A walker's transform with its feet at a map point.
fn stood_at(transform: Transform, [east, south]: [f32; 2], altitude: f32) -> Transform {
    transform.with_translation(Vec3::new(east, altitude, south))
}

/// How something long lies on the ground under it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lies {
    /// Of its middle over the ground there.
    rise_m: f32,
    /// Its rise over its run, more than 0 where it looks up.
    grade: f32,
}

/// Whether ground `rise_m` over that under the middle can carry something `away_m` from it.
fn carries(rise_m: f32, away_m: f32, tallest_step_m: f32) -> bool {
    rise_m.abs() <= tallest_step_m + STEEPEST * away_m
}

impl Lies {
    /// Along its way where it is at this `moment`, on ground that is at `altitude` there: the drawn
    /// steps of the great stair, else the walk map.
    fn in_street(
        table: &TableLayout,
        streets: &StreetLife,
        moment: &Moment,
        altitude: f32,
        over_m: f32,
        tallest_step_m: f32,
    ) -> Self {
        // A wall or another storey beside its way must not lift the ground between the cells.
        let cell_m = |cell| {
            walker_altitude_m(table, cell, || 0.0).filter(|height_m| {
                carries(
                    height_m - altitude,
                    distance(cell, moment.at),
                    tallest_step_m,
                )
            })
        };
        let rise_m = |along_m: f32| {
            let at = [0, 1].map(|axis| moment.at[axis] + moment.facing[axis] * along_m);
            let height_m = match streets.step_height_m(at) {
                Some(height_m) => table.root_height_m() + height_m,
                None => between_cells(at, cell_m)?,
            };
            Some(height_m - altitude)
        };
        Self::on(rise_m, over_m, tallest_step_m)
    }

    /// Along the line nearest to the ground up to `over_m` before and behind its middle.
    /// `ground_m` gives the ground's height over that at the middle, None where there is none. The
    /// nearer ground counts the more, so that none that comes under it or leaves it moves it at once.
    fn on(ground_m: impl Fn(f32) -> Option<f32>, over_m: f32, tallest_step_m: f32) -> Self {
        let places = (-LIES_ON..=LIES_ON).map(|place| {
            let share = f32::from(place) / f32::from(LIES_ON);
            (share * over_m, 1.0 - share * share)
        });
        let (mut weight, mut along, mut height) = (0.0, 0.0, 0.0);
        let (mut along_squared, mut along_height) = (0.0, 0.0);
        let (mut whole_weight, mut whole_squared) = (0.0, 0.0);
        for (at_m, counts) in places {
            whole_weight += counts;
            whole_squared += counts * at_m * at_m;
            let Some(height_m) = ground_m(at_m) else {
                continue;
            };
            if !carries(height_m, at_m.abs(), tallest_step_m) {
                continue;
            }
            weight += counts;
            along += counts * at_m;
            height += counts * height_m;
            along_squared += counts * at_m * at_m;
            along_height += counts * at_m * height_m;
        }
        if weight == 0.0 {
            return Self {
                rise_m: 0.0,
                grade: 0.0,
            };
        }
        let [along, height] = [along, height].map(|sum| sum / weight);
        let spread = along_squared / weight - along * along;
        // Half the ground under it tells the grade with a quarter of the spread. Less tells less.
        let least_spread = whole_squared / whole_weight * 0.25;
        let grade = (along_height / weight - along * height) / spread.max(least_spread);
        let grade = grade.clamp(-STEEPEST, STEEPEST);
        Self {
            rise_m: height - grade * along,
            grade,
        }
    }
}

/// The height at a map point from those in the middles of the four cells of 1 m round it, the nearer
/// the more, so that the walk map's cells are no steps. Cells without ground do not count.
fn between_cells(at: [f32; 2], height_m: impl Fn([f32; 2]) -> Option<f32>) -> Option<f32> {
    let first = at.map(|metres| (metres - 0.5).floor() + 0.5);
    let share = [0, 1].map(|axis| at[axis] - first[axis]);
    let mut nearest: Option<f32> = None;
    let (mut weight, mut higher) = (0.0, 0.0);
    for [east, south] in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] {
        let counts = (1.0 - (share[0] - east).abs()) * (1.0 - (share[1] - south).abs());
        if counts == 0.0 {
            continue;
        }
        let Some(height_m) = height_m([first[0] + east, first[1] + south]) else {
            continue;
        };
        // Over one of them, so that level ground keeps its height to the bit.
        let from_m = *nearest.get_or_insert(height_m);
        weight += counts;
        higher += counts * (height_m - from_m);
    }
    nearest.map(|from_m| from_m + higher / weight)
}

/// The turn that points a figure's -Z along a way on the map.
fn facing([east, south]: [f32; 2]) -> Quat {
    Quat::from_rotation_y((-east).atan2(-south))
}

/// A low four-legged figure of boxes.
pub fn dog_mesh() -> Mesh {
    let [body, rest @ ..] =
        DOG_PARTS.map(|(size, middle)| Mesh::from(Cuboid::from_size(size)).translated_by(middle));
    rest.iter().fold(body, |mut dog, part| {
        dog.merge(part).expect("every part is a box");
        dog
    })
}

/// A cloaked figure one unit tall: a four-sided pyramid with its base, and a three-sided double
/// pyramid for the head; 12 triangles.
pub fn walker_mesh() -> Mesh {
    let hem = ring::<4>(CLOAK_RADIUS, 0.0);
    let brow = ring::<3>(HEAD_RADIUS, HEAD_MIDDLE);
    let mut brow_from_below = brow;
    brow_from_below.reverse();

    let mut triangles = vec![[hem[0], hem[1], hem[2]], [hem[0], hem[2], hem[3]]];
    triangles.extend(sides(hem, Vec3::Y * CLOAK_TOP));
    triangles.extend(sides(brow, Vec3::Y));
    triangles.extend(sides(brow_from_below, Vec3::Y * HEAD_BOTTOM));

    // No corner is shared, so each face keeps its own flat normal.
    let corners: Vec<Vec3> = triangles.into_flattened();
    let indices = (0..).take(corners.len()).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, corners)
    .with_computed_flat_normals()
    .with_inserted_indices(Indices::U16(indices))
}

/// `N` corners round the Y axis at `height`, clockwise seen from above.
fn ring<const N: usize>(radius: f32, height: f32) -> [Vec3; N] {
    std::array::from_fn(|corner| {
        let (south, east) = (corner as f32 / N as f32 * TAU).sin_cos();
        Vec3::new(east * radius, height, south * radius)
    })
}

/// The sides of a pyramid from `base` up to `apex`, facing out. For an apex below the base, the
/// base is given in reverse.
fn sides<const N: usize>(base: [Vec3; N], apex: Vec3) -> [[Vec3; 3]; N] {
    std::array::from_fn(|corner| [base[corner], apex, base[(corner + 1) % N]])
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};

    use af_home::{
        ledger::{Away, AwayReason},
        save::{read_save, write_save},
        sim::HomeSim,
        testkit::{from_state, home, start_day1, state_of},
    };

    use bevy::camera::CameraProjection;
    use gt_settings::SettingsOpen;

    use super::{life::MAX_GROUP, *};
    use crate::{
        home::{
            crowd::PhaseCounts, driver::HomeSpeed, ground::StreetGrid, home_app_mounting,
            live_home_app, live_home_app_with, reach_tick, scene::StairSegment,
        },
        tests::Scratch,
    };

    /// Home on day 1 with its start card answered and Long Count on Bench 1, paused.
    fn day_one_app() -> App {
        home_app_mounting(day_one(), add_walkers)
    }

    fn day_one() -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        sim
    }

    fn set_speed(app: &mut App, speed: HomeSpeed) {
        app.world_mut().resource_mut::<HomeGame>().speed = speed;
    }

    fn walked_s(app: &App) -> f32 {
        app.world().resource::<WalkClock>().0
    }

    /// Shows everybody as they are at `clock_s`. The open Settings hold the clock there.
    fn show_at(app: &mut App, clock_s: f32) {
        app.insert_resource(SettingsOpen);
        app.world_mut().resource_mut::<WalkClock>().0 = clock_s;
        app.update();
        assert_eq!(walked_s(app), clock_s);
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<C>>().iter(world).count()
    }

    type AnyWalker = Or<(With<StreetWalker>, With<HallWalker>)>;

    fn walker_transforms(app: &mut App) -> Vec<Transform> {
        let world = app.world_mut();
        world
            .query_filtered::<&Transform, AnyWalker>()
            .iter(world)
            .copied()
            .collect()
    }

    /// The street walkers with what they show.
    fn street(app: &mut App) -> Vec<(Walker, Visibility)> {
        let world = app.world_mut();
        world
            .query_filtered::<(&Walker, &Visibility), With<StreetWalker>>()
            .iter(world)
            .map(|(walker, visibility)| (walker.clone(), *visibility))
            .collect()
    }

    fn is_person(walker: &Walker) -> bool {
        walker.role != Role::Dog
    }

    /// How many of the residents show now.
    fn due(app: &App) -> u16 {
        let world = app.world();
        let ramp_ticks = world.resource::<HomeLook>().table.walkers.ramp_ticks;
        let crowding = world.resource::<ResidentRules>().crowding(ramp_ticks);
        let sim = &world.resource::<HomeGame>().sim;
        visible_walkers(&crowding, sim.phase(), tick_of_day(sim.tick()))
    }

    fn pace_m_s(app: &App) -> f32 {
        app.world().resource::<ResidentRules>().pace_m_s
    }

    fn shown_people(app: &mut App) -> usize {
        let people = street(app)
            .into_iter()
            .filter(|(walker, _)| is_person(walker));
        let shown = people.filter(|(_, visibility)| *visibility == Visibility::Inherited);
        shown.count()
    }

    /// Parties show as a whole, so there may be a few people more than are due.
    fn assert_shown_people(app: &mut App, due: u16) {
        let shown = shown_people(app);
        let least = usize::from(due);
        assert!(
            (least..least + MAX_GROUP).contains(&shown),
            "{shown} for {due}"
        );
    }

    fn streets(app: &App) -> &StreetLife {
        app.world().resource::<StreetLife>()
    }

    fn hall_visibilities(app: &mut App, bench: BenchId) -> Vec<Visibility> {
        let world = app.world_mut();
        world
            .query::<(&HallWalker, &Visibility)>()
            .iter(world)
            .filter(|(walker, _)| walker.bench == bench)
            .map(|(_, visibility)| *visibility)
            .collect()
    }

    /// Whether every street walker stands on the map where the timetable says.
    fn all_stand_as_planned(app: &mut App) -> bool {
        let clock_s = walked_s(app);
        street_places(app)
            .into_iter()
            .all(|(id, place)| streets(app).moment(WalkerId(id), clock_s).at == [place.x, place.z])
    }

    #[test]
    fn whoever_is_on_foot_is_stepped_aside_for_in_the_running_home() {
        let mut app = day_one_app();
        app.update();
        assert!(all_stand_as_planned(&mut app));
        let somebody = streets(&app)
            .walkers()
            .map(|walker| streets(&app).foreseen(walker.id, walked_s(&app) + 2.0))
            .find(|moment| moment.state.activity == Activity::Walk);
        let at = somebody.expect("somebody is on their way").at;
        let table = &app.world().resource::<HomeLook>().table;
        let altitude_m = walker_altitude_m(table, at, || 0.0).expect("people walk on ground");
        let feet = Vec3::new(at[0], altitude_m, at[1]);
        app.insert_resource(OnFoot::at(feet, Vec2::ZERO));

        let steps_aside = (0..200).any(|_| {
            app.update();
            !all_stand_as_planned(&mut app)
        });

        assert!(steps_aside, "nobody after {} s", walked_s(&app));
    }

    #[test]
    fn the_player_goes_in_the_maps_metres() {
        let residents = ResidentRules::as_written().in_city(CityScale::default());
        let feet = Vec3::new(3.0, 57.0, -4.0);

        let player = player_on(&OnFoot::at(feet, Vec2::new(1.5, 0.0)), &residents);

        assert_eq!((player.at, player.altitude_m), (Vec2::new(3.0, -4.0), 57.0));
        assert_eq!(player.goes_m_s, Vec2::new(4.5, 0.0));
    }

    #[test]
    fn the_walker_figure_has_12_triangles() {
        assert_eq!(walker_mesh().indices().unwrap().len(), 36);
    }

    #[test]
    fn the_walker_figure_is_one_unit_tall_and_faces_out() {
        let mesh = walker_mesh();
        let corners = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let heights = corners.iter().map(|corner| corner[1]);
        assert_eq!(heights.clone().fold(f32::INFINITY, f32::min), 0.0);
        assert_eq!(heights.fold(f32::NEG_INFINITY, f32::max), 1.0);

        let triangles: Vec<[Vec3; 3]> = corners
            .as_chunks()
            .0
            .iter()
            .map(|triangle| triangle.map(Vec3::from))
            .collect();
        let cloak_centre = Vec3::Y * CLOAK_TOP * 0.25;
        let head_centre = Vec3::Y * HEAD_MIDDLE;
        for (index, [a, b, c]) in triangles.into_iter().enumerate() {
            let inside = if index < 6 { cloak_centre } else { head_centre };
            let normal = (b - a).cross(c - a);
            assert!(normal.dot(a - inside) > 0.0, "triangle {index} faces in");
        }
    }

    #[test]
    fn a_table_without_a_walk_map_has_60_residents_and_12_per_bench_hall() {
        let mut app = day_one_app();
        let world = app.world_mut();

        let mut streets = world.query_filtered::<&Walker, With<StreetWalker>>();
        let mut people: Vec<u16> = streets
            .iter(world)
            .filter(|walker| is_person(walker))
            .map(|walker| walker.id.0)
            .collect();
        people.sort_unstable();
        assert!(people.into_iter().eq(0..60)); // owner: about 60
        let mut ids: Vec<u16> = world
            .query::<&Walker>()
            .iter(world)
            .map(|walker| walker.id.0)
            .collect();
        ids.sort_unstable();
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]), "{ids:?}");

        let mut crews: Vec<(u8, u8)> = world
            .query::<&HallWalker>()
            .iter(world)
            .map(|walker| (walker.bench.0, walker.slot))
            .collect();
        crews.sort_unstable();
        let expected = (0..2).flat_map(|bench| (0..12).map(move |slot| (bench, slot)));
        assert!(crews.into_iter().eq(expected)); // V2 L1524
    }

    #[test]
    fn the_walkers_share_a_person_a_dog_and_one_material_a_colour() {
        let mut app = day_one_app();
        let world = app.world_mut();
        let mut bodies = world.query_filtered::<(
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
            Has<NotShadowCaster>,
        ), AnyWalker>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let mut meshes = HashSet::new();
        let mut colours = BTreeMap::new();
        for (mesh, material, casts_no_shadow) in bodies.iter(world) {
            meshes.insert(mesh.0.id());
            let colour = materials.get(&material.0).unwrap().base_color;
            let shared = colours
                .entry(colour.to_srgba().to_hex())
                .or_insert(material.0.id());
            assert_eq!(*shared, material.0.id(), "two materials of one colour");
            assert!(casts_no_shadow);
        }
        assert_eq!(meshes.len(), 2);
    }

    #[test]
    fn a_distant_person_wears_the_colour_of_their_coat_and_a_dog_its_households() {
        let mut app = day_one_app();
        let world = app.world_mut();
        let mut walkers = world.query_filtered::<(
            &Walker,
            &Outfit,
            &MeshMaterial3d<StandardMaterial>,
        ), With<StreetWalker>>();
        let clothes = world.resource::<ClothesRules>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let assets = world.resource::<WalkerAssets>();
        let mut outfits = HashSet::new();
        for (walker, &outfit, cloak) in walkers.iter(world) {
            let Some(coat) = clothes.coat(walker.figure, outfit) else {
                assert_eq!(cloak.0, assets.household_cloak(walker), "{walker:?}");
                continue;
            };
            let worn = materials.get(&cloak.0).unwrap().base_color;
            assert_eq!(worn, clothes.colour(coat), "{walker:?}");
            outfits.insert(outfit.tag());
        }
        assert_eq!(outfits.len(), Outfit::ALL.len());
    }

    #[test]
    fn the_hall_crews_wear_the_tidewardens_rust() {
        let mut app = day_one_app();
        let world = app.world_mut();
        let mut cloaks =
            world.query_filtered::<&MeshMaterial3d<StandardMaterial>, With<HallWalker>>();
        let materials = world.resource::<Assets<StandardMaterial>>();
        for cloak in cloaks.iter(world) {
            let colour = materials.get(&cloak.0).unwrap().base_color.to_srgba();
            assert_eq!(colour.to_hex(), "#B5542D");
        }
    }

    /// Plays a frame and checks that everybody walked for as long as it took.
    fn check_a_frame_is_walked_in_real_time(app: &mut App) {
        let (clock_s, before) = (walked_s(app), walker_transforms(app));
        app.update();
        let frame_s = app.world().resource::<Time<Virtual>>().delta_secs();
        assert!(frame_s > 0.0);
        let walked_s = walked_s(app) - clock_s;
        assert!(
            (walked_s - frame_s).abs() < 1e-4,
            "{walked_s} s in {frame_s} s"
        );
        assert_ne!(walker_transforms(app), before);
    }

    #[test]
    fn the_walkers_keep_real_time_at_every_speed_of_the_home_clock() {
        let mut app = day_one_app();
        for speed in [
            HomeSpeed::Paused,
            HomeSpeed::One,
            HomeSpeed::Two,
            HomeSpeed::Three,
        ] {
            set_speed(&mut app, speed);
            check_a_frame_is_walked_in_real_time(&mut app);
        }
    }

    #[test]
    fn the_walkers_walk_on_at_an_open_card() {
        let mut sim = home();
        sim.step(&[]);
        assert!(sim.blocked(), "the start card holds the clock");
        let mut app = home_app_mounting(sim, add_walkers);
        check_a_frame_is_walked_in_real_time(&mut app);
    }

    #[test]
    fn still_people_stand_where_their_walk_begins_and_are_drawn() {
        let scratch = Scratch::new("still-people");
        let mut app = live_home_app_with(&scratch, &["--still-people"], |_| {});
        set_speed(&mut app, HomeSpeed::One);
        app.update();
        let before = walker_transforms(&mut app);
        for _ in 0..20 {
            app.update();
            assert_eq!(walked_s(&app), 0.0);
        }
        assert_eq!(walker_transforms(&mut app), before);
        let shown = |(walker, visibility): &(Walker, Visibility)| {
            is_person(walker) && *visibility != Visibility::Hidden
        };
        assert!(street(&mut app).iter().any(shown), "nobody is drawn");
    }

    #[test]
    fn open_settings_freeze_the_walkers() {
        let mut app = day_one_app();
        set_speed(&mut app, HomeSpeed::One);
        app.update();
        app.insert_resource(SettingsOpen);
        let (clock, before) = (walked_s(&app), walker_transforms(&mut app));
        for _ in 0..20 {
            app.update();
            assert_eq!(walked_s(&app), clock);
            assert_eq!(walker_transforms(&mut app), before);
        }
        app.world_mut().remove_resource::<SettingsOpen>();
        app.update();
        assert!(walked_s(&app) > clock);
        assert_ne!(walker_transforms(&mut app), before);
    }

    #[test]
    fn street_life_changes_no_home_tick_or_hash() {
        let hashes = |mut app: App| -> Vec<u64> {
            set_speed(&mut app, HomeSpeed::One);
            let start = app.world().resource::<HomeGame>().sim.tick();
            (start + 1..start + 90)
                .map(|tick| {
                    reach_tick(&mut app, tick);
                    app.world().resource::<HomeGame>().sim.state_hash()
                })
                .collect()
        };
        let with_life = hashes(day_one_app());
        let without_life = hashes(home_app_mounting(day_one(), |_| {}));
        assert_eq!(with_life, without_life);
    }

    /// Every street walker's place, by id.
    fn street_places(app: &mut App) -> Vec<(u16, Vec3)> {
        let world = app.world_mut();
        let mut places: Vec<(u16, Vec3)> = world
            .query_filtered::<(&Walker, &Transform), With<StreetWalker>>()
            .iter(world)
            .map(|(walker, transform)| (walker.id.0, transform.translation))
            .collect();
        places.sort_by_key(|(id, _)| *id);
        places
    }

    /// Leaves Home and comes back, with nobody walking yet.
    fn visit_again(app: &mut App) {
        app.insert_resource(SettingsOpen);
        for state in [AppState::Menu, AppState::Home] {
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(state);
            app.update();
        }
        app.world_mut().remove_resource::<SettingsOpen>();
    }

    #[test]
    fn every_visit_starts_the_walk_clock_and_the_street_life_again() {
        let mut app = day_one_app();
        visit_again(&mut app);
        let first = street_places(&mut app);
        for _ in 0..40 {
            app.update();
        }
        assert_ne!(street_places(&mut app), first);

        visit_again(&mut app);
        assert_eq!(walked_s(&app), 0.0);
        assert_eq!(street_places(&mut app), first);
    }

    #[test]
    fn an_away_bench_hides_its_hall_walkers() {
        // The nursing answer that sends a Bench away is M17 Task 3's; the ledger stands in for it.
        let sim = day_one();
        let mut state = state_of(&sim);
        state.ledger.benches[1].away = Some(Away {
            back_on: 4,
            reason: AwayReason::Nursing,
            pay_on_return: 0,
        });
        let away = from_state(sim.data().clone(), sim.setup().clone(), state);
        let mut app = home_app_mounting(away, add_walkers);
        app.update();

        assert_eq!(
            hall_visibilities(&mut app, BenchId(0)),
            [Visibility::Inherited; 12]
        );
        assert_eq!(
            hall_visibilities(&mut app, BenchId(1)),
            [Visibility::Hidden; 12]
        );
        // The crew does not turn up on the streets instead.
        let shown = due(&app);
        assert_shown_people(&mut app, shown);
        let is_of_a_household = |(walker, _): &(Walker, _)| walker.household.is_some();
        assert!(street(&mut app).iter().all(is_of_a_household));
    }

    #[test]
    fn only_the_phases_share_of_the_street_walkers_shows() {
        let mut app = day_one_app();
        app.update();
        let shown = due(&app);
        assert!((1..60).contains(&shown));
        assert_shown_people(&mut app, shown);
        let due: Vec<bool> = streets(&app).parties_among(shown).collect();
        for (walker, visibility) in street(&mut app) {
            let expected = shown_if(due[streets(&app).party_of(walker.id)]);
            assert_eq!(visibility, expected, "{walker:?}");
        }
    }

    #[test]
    fn the_shown_people_ramp_from_dawns_count_to_works() {
        let mut app = day_one_app();
        set_speed(&mut app, HomeSpeed::One);
        // Dawn shows all 60, Work 900 thousandths of them.
        for (tick, people) in [(59, 60), (60, 60), (70, 57), (80, 54)] {
            reach_tick(&mut app, tick);
            assert_eq!(due(&app), people, "at tick {tick}");
            assert_shown_people(&mut app, people);
        }
    }

    /// The place of the walker with the most others within 20 m.
    fn most_crowded_place(app: &mut App) -> Vec3 {
        let feet: Vec<Vec3> = feet_of_the_street(app).into_values().collect();
        let near = |at: &Vec3| {
            feet.iter()
                .filter(|other| at.distance(**other) < 20.0)
                .count()
        };
        *feet.iter().max_by_key(|at| near(at)).unwrap()
    }

    /// An eye `back_m` south of the most crowded place and 10 m over it, looking north.
    fn eye_behind_them(app: &mut App, back_m: f32) -> Entity {
        let place = most_crowded_place(app);
        let mut camera = Camera::default();
        camera.computed.clip_from_view = PerspectiveProjection::default().get_clip_from_view();
        let at = Transform::from_translation(place + Vec3::new(0.0, 10.0, back_m));
        let eye = (HomeScene, Camera3d::default(), camera, at);
        let world = app.world_mut();
        world.spawn((eye, GlobalTransform::from(at))).id()
    }

    fn feet_of_the_street(app: &mut App) -> BTreeMap<u16, Vec3> {
        let world = app.world_mut();
        let mut walkers = world.query_filtered::<(&Walker, &Transform), With<StreetWalker>>();
        let feet = walkers.iter(world);
        feet.map(|(walker, at)| (walker.id.0, at.translation))
            .collect()
    }

    /// Whether the picture of `eye` holds the feet, the middle or the head of a grown person at
    /// `feet`: asked of the picture's own edges, not of the walkers' rule.
    fn is_in_picture(app: &App, eye: Entity, feet: Vec3) -> bool {
        let world = app.world();
        let camera = world.get::<Camera>(eye).unwrap();
        let from_world = world.get::<GlobalTransform>(eye).unwrap().to_matrix();
        let clip_from_world = camera.clip_from_view() * from_world.inverse();
        [0.0, 1.0, 2.0].into_iter().any(|up_m| {
            let at = clip_from_world * (feet + Vec3::Y * up_m).extend(1.0);
            at.w > 0.0 && at.x.abs() <= at.w && at.y.abs() <= at.w
        })
    }

    /// Plays `updates` frames, after each of which `eye` turns by `turn`, and says how many walkers
    /// appeared or vanished. Nobody did so in the picture before or in the one after, as the eye
    /// turns in the game too: between the walkers' choice and the drawing. No party did so in part.
    fn changes_while_watching(app: &mut App, eye: Entity, turn: f32, updates: usize) -> usize {
        let mut changes = 0;
        for _ in 0..updates {
            let stood = feet_of_the_street(app);
            let before = street(app);
            app.update();
            let mut shows = BTreeMap::new();
            let mut changed = Vec::new();
            for ((walker, was), (_, is)) in before.into_iter().zip(street(app)) {
                let party = streets(app).party_of(walker.id);
                assert_eq!(*shows.entry(party).or_insert(is), is, "a part of {party}");
                if was != is {
                    changed.push(walker.id.0);
                }
            }
            assert_unseen(app, eye, &stood, &changed);
            turn_eye(app, eye, turn);
            let stands = feet_of_the_street(app);
            assert_unseen(app, eye, &stands, &changed);
            changes += changed.len();
        }
        changes
    }

    fn assert_unseen(app: &App, eye: Entity, feet: &BTreeMap<u16, Vec3>, walkers: &[u16]) {
        let from = app.world().get::<Transform>(eye).unwrap().translation;
        for &id in walkers {
            let is_near = from.distance(feet[&id]) < surely_seen_within_m(app, eye, id);
            let is_seen = is_near && is_in_picture(app, eye, feet[&id]);
            assert!(!is_seen, "walker {id} in the picture");
        }
    }

    /// How near walker `id` must be to count as seen for sure: well short of the distance at which
    /// someone so tall takes too little of the picture.
    fn surely_seen_within_m(app: &App, eye: Entity, id: u16) -> f32 {
        const SHORT_OF_THE_LIMIT: f32 = 0.9;
        let camera = app.world().get::<Camera>(eye).unwrap();
        let walker = streets(app).walkers().find(|walker| walker.id.0 == id);
        let height_m = walker.unwrap().height_m;
        let share_at_1_m = share_of_picture(camera, Vec3::ZERO, Vec3::X, height_m);
        SHORT_OF_THE_LIMIT * share_at_1_m / LEAST_SEEN_SHARE
    }

    fn turn_eye(app: &mut App, eye: Entity, turn: f32) {
        let mut at = *app.world().get::<Transform>(eye).unwrap();
        at.rotate_y(turn);
        app.world_mut()
            .entity_mut(eye)
            .insert((at, GlobalTransform::from(at)));
    }

    /// How many walkers do not show as they would if nobody saw them, with `due` people due.
    fn kept_as_they_were(app: &mut App, due: u16) -> usize {
        let is_due: Vec<bool> = streets(app).parties_among(due).collect();
        let walkers = street(app).into_iter();
        let kept = walkers.filter(|(walker, visibility)| {
            *visibility != shown_if(is_due[streets(app).party_of(walker.id)])
        });
        kept.count()
    }

    /// The same thousandths of the people are due in every phase.
    fn set_shares(app: &mut App, share_pm: u16) {
        app.world_mut().resource_mut::<ResidentRules>().visible = PhaseCounts {
            dawn_pm: share_pm,
            work_pm: share_pm,
            commons_pm: share_pm,
            night_pm: share_pm,
        };
    }

    #[test]
    fn before_an_eye_far_away_the_crowd_follows_the_hour() {
        let mut app = day_one_app();
        let eye = eye_behind_them(&mut app, 600.0);
        for share_pm in [1000, 200] {
            set_shares(&mut app, share_pm);
            app.update();
            let due = due(&app);
            assert_shown_people(&mut app, due);
        }
        let feet = feet_of_the_street(&mut app);
        let in_picture = feet.values().filter(|&&at| is_in_picture(&app, eye, at));
        assert!(in_picture.count() > feet.len() / 3, "an eye that sees them");
    }

    #[test]
    fn nobody_appears_or_vanishes_in_the_picture_and_no_party_in_part() {
        const FULL_TURN_UPDATES: usize = 360;
        let mut app = day_one_app();
        let eye = eye_behind_them(&mut app, 40.0);
        app.update();
        set_speed(&mut app, HomeSpeed::One);
        // First more people are due, then fewer, whatever the phase.
        for share_pm in [1000, 200] {
            set_shares(&mut app, share_pm);
            let outside = changes_while_watching(&mut app, eye, 0.0, 1);
            assert!(outside > 0, "nobody outside the picture changed");
            let due = due(&app);
            assert!(kept_as_they_were(&mut app, due) > 0, "nobody seen was kept");

            let turn = TAU / FULL_TURN_UPDATES as f32;
            changes_while_watching(&mut app, eye, turn, FULL_TURN_UPDATES);
            assert_eq!(
                kept_as_they_were(&mut app, due),
                0,
                "still kept after a turn"
            );
        }
    }

    /// Whether on the street, the id, figure, height and outfit of one walker.
    type Dressed = (bool, u16, usize, u32, Outfit);

    /// Every street and hall walker's body and clothes, by id and kind.
    fn walker_bodies(app: &mut App) -> Vec<Dressed> {
        let world = app.world_mut();
        let mut bodies: Vec<Dressed> = world
            .query_filtered::<(&Walker, &Outfit, Has<StreetWalker>), AnyWalker>()
            .iter(world)
            .map(|(walker, &outfit, on_street)| {
                (
                    on_street,
                    walker.id.0,
                    walker.figure,
                    walker.height_m.to_bits(),
                    outfit,
                )
            })
            .collect();
        bodies.sort_unstable();
        bodies
    }

    /// Saves the Month to a file, reads it back and opens Home on it, as Load game does.
    fn saved_and_reloaded(app: &App, scratch: &Scratch) -> App {
        let sim = &app.world().resource::<HomeGame>().sim;
        let path = scratch.0.join("save.ron");
        write_save(&path, &sim.save()).unwrap();
        let save = read_save(&path).unwrap();
        let loaded = HomeSim::from_save(sim.data().clone(), save, sim.pack().cloned()).unwrap();
        let mut reloaded = home_app_mounting(loaded, add_walkers);
        reloaded.update();
        reloaded
    }

    #[test]
    fn every_walker_keeps_its_figure_height_and_clothes_through_a_save_and_a_reload() {
        let scratch = Scratch::new("walker-bodies-reload");
        let mut app = day_one_app();
        set_speed(&mut app, HomeSpeed::One);
        reach_tick(&mut app, 30);
        let before = walker_bodies(&mut app);
        let on_street = |bodies: &[Dressed]| bodies.iter().filter(|(is, ..)| *is).count();
        assert!(on_street(&before) > 0 && on_street(&before) < before.len());

        let mut reloaded = saved_and_reloaded(&app, &scratch);
        assert_eq!(walker_bodies(&mut reloaded), before);
    }

    #[test]
    fn every_simple_figure_is_as_tall_as_its_walker_and_no_wider_than_it_is_scaled() {
        let mut app = day_one_app();
        let world = app.world_mut();
        let tops = [walker_mesh(), dog_mesh()].map(|mesh| {
            let corners = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
            let heights = corners.as_float3().unwrap().iter().map(|corner| corner[1]);
            heights.fold(f32::NEG_INFINITY, f32::max)
        });
        for (walker, transform) in world.query::<(&Walker, &Transform)>().iter(world) {
            let [person, dog] = tops;
            let top = if walker.role == Role::Dog {
                dog
            } else {
                person
            };
            assert_eq!(transform.scale, Vec3::splat(transform.scale.y));
            let drawn_m = top * transform.scale.y;
            let own_m = walker.height_m;
            assert!((drawn_m - own_m).abs() < 1e-5, "{walker:?}: {drawn_m} m");
        }
    }

    #[test]
    fn a_figure_looks_the_way_it_walks() {
        for way in [
            [1.0, 0.0],
            [0.0, 1.0],
            [-1.0, 0.0],
            [0.0, -1.0],
            [0.6, -0.8],
        ] {
            let ahead = facing(way) * Vec3::NEG_Z;
            assert!((ahead - Vec3::new(way[0], 0.0, way[1])).length() < 1e-5);
        }
    }

    #[test]
    fn the_dog_stands_on_its_origin_one_unit_tall_at_the_shoulder() {
        let mesh = dog_mesh();
        let corners = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let low = corners.iter().map(|corner| corner[1]).fold(1.0, f32::min);
        assert!(low.abs() < 1e-5, "{low}");
        let behind_the_head = corners.iter().filter(|corner| corner[2] > 0.0);
        let shoulder = behind_the_head.map(|corner| corner[1]).fold(0.0, f32::max);
        assert!((shoulder - 1.0).abs() < 1e-5, "{shoulder}");
    }

    #[test]
    fn home_stands_its_street_walkers_on_the_ground_and_its_crews_on_the_deck() {
        let scratch = Scratch::new("home-walkers");
        let mut app = live_home_app(&scratch, |_| {});
        let people = street(&mut app).into_iter();
        assert_eq!(people.filter(|(walker, _)| is_person(walker)).count(), 60);
        assert_eq!(count::<HallWalker>(&mut app), 24);

        let deck_top = app.world().resource::<HomeLook>().table.deck.top_alt_m as f32;
        let world = app.world_mut();
        let strip = world
            .query_filtered::<&Transform, With<StairSegment>>()
            .iter(world)
            .next()
            .unwrap();
        let strip_top = strip.translation.y + strip.scale.y * 0.5;
        let feet: Vec<f32> = world
            .query_filtered::<&Transform, With<StreetWalker>>()
            .iter(world)
            .map(|foot| foot.translation.y)
            .collect();
        assert!(
            feet.iter()
                .all(|foot| (deck_top..=strip_top).contains(foot))
        );
        let on_strips = feet.iter().filter(|&&foot| foot == strip_top).count();
        assert!(on_strips * 2 > feet.len(), "{on_strips} on the strips");
        for foot in world
            .query_filtered::<&Transform, With<HallWalker>>()
            .iter(world)
        {
            assert_eq!(foot.translation.y, deck_top);
        }
    }

    const DOG_OVER_M: f32 = 1.4;
    const KERB_M: f32 = 0.45;

    fn lies_on(ground_m: impl Fn(f32) -> Option<f32>) -> Lies {
        Lies::on(ground_m, DOG_OVER_M, KERB_M)
    }

    /// How a dog lies `along_m` up ground of this height.
    fn lies_along(height_m: impl Fn(f32) -> f32, along_m: f32) -> (f32, f32) {
        let middle_m = height_m(along_m);
        let lies = lies_on(|by_m| Some(height_m(along_m + by_m) - middle_m));
        (middle_m + lies.rise_m, lies.grade)
    }

    fn assert_lies(lies: Lies, rise_m: f32, grade: f32) {
        assert!(
            (lies.rise_m - rise_m).abs() < 1e-4 && (lies.grade - grade).abs() < 1e-4,
            "{lies:?}, not {rise_m} m and {grade}"
        );
    }

    #[test]
    fn a_dog_lies_level_on_paving_and_along_a_slope_up_and_down() {
        let level = Lies {
            rise_m: 0.0,
            grade: 0.0,
        };
        assert_eq!(lies_on(|_| Some(0.0)), level);
        for grade in [0.1, 0.3, -0.1, -0.3] {
            assert_lies(lies_on(|along_m| Some(along_m * grade)), 0.0, grade);
        }
    }

    /// The great stair's steps, 0.3 up in each 1.0.
    #[test]
    fn a_dog_lies_along_a_stair_and_goes_on_and_off_it_without_a_jump() {
        const STEPS: u16 = 6;
        // A picture's way at 60 a second, and the most it may turn by in one.
        const PICTURE_M: f32 = 0.07;
        const MOST_TURN_DEG: f32 = 1.2;
        let stair_m = |along_m: f32| {
            let steps = (0..STEPS).map(|step| {
                // Feet go over an edge on a slope 0.3 long.
                ((along_m - f32::from(step)) / 0.3 + 0.5).clamp(0.0, 1.0)
            });
            steps.sum::<f32>() * 0.3
        };
        let mut before = lies_along(stair_m, -3.0);
        assert_eq!(before, (0.0, 0.0));
        for picture in 1..=160_u16 {
            let along_m = f32::from(picture) * PICTURE_M - 3.0;
            let (height_m, grade) = lies_along(stair_m, along_m);
            let turned_deg = (grade.atan() - before.1.atan()).abs().to_degrees();
            assert!(turned_deg <= MOST_TURN_DEG, "{turned_deg}° at {along_m}");
            assert!((height_m - before.0).abs() < 0.06, "a jump at {along_m}");
            if (1.5..=3.5).contains(&along_m) {
                assert!((grade - 0.3).abs() < 0.03, "{grade} at {along_m}");
                for paw_m in [-1.0, -0.6, 0.7] {
                    let off_m = height_m + grade * paw_m - stair_m(along_m + paw_m);
                    assert!(off_m.abs() < 0.2, "a paw {off_m} off at {along_m}");
                }
            }
            before = (height_m, grade);
        }
        assert!((before.0 - 1.8).abs() < 1e-4 && before.1.abs() < 1e-4);
    }

    #[test]
    fn where_ground_ends_a_dog_keeps_to_what_carries_it() {
        // The slope ends under it, before or behind, in a drop or in a wall.
        for end in [None, Some(-6.0), Some(4.0)] {
            for side in [-1.0, 1.0] {
                let slope = |along_m: f32| {
                    if along_m * side > 0.0 {
                        end
                    } else {
                        Some(along_m * 0.2)
                    }
                };
                assert_lies(lies_on(slope), 0.0, 0.2);
            }
        }
        // With no more than its middle carried it lies level, and with nothing too.
        assert_lies(lies_on(|along_m| (along_m == 0.0).then_some(0.0)), 0.0, 0.0);
        assert_lies(lies_on(|_| None), 0.0, 0.0);
        // It never lies steeper than a dog can stand.
        let steep = lies_on(|along_m| Some(along_m.clamp(-0.5, 0.5) * 1.4));
        assert!(steep.grade <= STEEPEST, "{steep:?}");
    }

    #[test]
    fn between_the_walk_maps_cells_the_ground_has_no_steps() {
        let slope = |[east, south]: [f32; 2]| Some(east.floor() * 0.1 - south.floor() * 0.2);
        for at in [[3.5, 8.5], [3.9, 8.2], [4.1, 8.0], [-2.3, -7.7]] {
            let height_m = between_cells(at, slope).unwrap();
            let expected_m = (at[0] - 0.5) * 0.1 - (at[1] - 0.5) * 0.2;
            assert!((height_m - expected_m).abs() < 1e-4, "{height_m} at {at:?}");
        }
        assert_eq!(between_cells([3.3, 4.9], |_| Some(1601.7)), Some(1601.7));
        assert_eq!(between_cells([3.3, 4.9], |_| None), None);
        // Beside ground that ends the rest keeps its height.
        let ends = |[east, _]: [f32; 2]| (east < 4.0).then_some(2.5);
        assert_eq!(between_cells([3.9, 6.0], ends), Some(2.5));
    }

    /// On a hill every dog lies along its own way, also when it walks across or stands turned, with the
    /// ground at its middle. People stay upright on their cells. The hill falls the other way after,
    /// so that whoever went up it goes down it.
    #[test]
    fn on_a_hill_dogs_lie_along_their_way_and_people_stay_upright() {
        const SIDE: usize = 1200;
        let mut app = day_one_app();
        app.update();
        let level = street_transforms(&mut app);
        app.insert_resource(SettingsOpen);
        let half = SIDE as i32 / 2;
        let (mut up, mut down) = (0, 0);
        for rises in [Vec2::new(0.1, 0.2), Vec2::new(-0.1, -0.2)] {
            let cells: Vec<Option<f32>> = (0..SIDE * SIDE)
                .map(|cell| Some(rises.dot(Vec2::new((cell % SIDE) as f32, (cell / SIDE) as f32))))
                .collect();
            let mut look = app.world_mut().resource_mut::<HomeLook>();
            look.table.street_grid = Some(StreetGrid::new([-half; 2], SIDE, &cells).unwrap());
            let root_m = look.table.root_height_m();
            app.update();

            for ((walker, was), (_, is)) in level.iter().zip(street_transforms(&mut app)) {
                let context = format!("{:?} {is:?}", walker.id);
                assert_eq!(was.translation.xz(), is.translation.xz(), "{context}");
                if is_person(walker) {
                    assert_eq!(was.rotation, is.rotation, "{context}");
                    continue;
                }
                let way = was.forward().xz();
                let grade = way.dot(rises);
                let ahead = is.forward();
                assert!((ahead.y - grade.atan().sin()).abs() < 1e-3, "{context}");
                assert!(ahead.xz().perp_dot(way).abs() < 1e-3, "{context}");
                assert!(is.right().y.abs() < 1e-3, "it leans over: {context}");
                let from_corner = is.translation.xz() + Vec2::splat(half as f32 - 0.5);
                let ground_m = root_m + rises.dot(from_corner);
                assert!((is.translation.y - ground_m).abs() < 1e-2, "{context}");
                up += usize::from(ahead.y > 0.02);
                down += usize::from(ahead.y < -0.02);
            }
        }
        assert!(up > 0 && down > 0, "{up} up, {down} down");
    }

    /// Every dog of the installed city through ten minutes, twice a second.
    #[test]
    fn on_the_citys_great_stair_dogs_lie_along_the_steps_both_ways() {
        const HALF_SECONDS: u16 = 10 * 60 * 2;
        /// The stair's rise over its run.
        const STAIR: f32 = 0.3;
        // Where the paws stand along the way, and how far each may be from its step. In city units.
        const PAWS_M: [f32; 3] = [-1.05, -0.57, 0.69];
        const MOST_OFF_M: f32 = 0.2;
        // At its sides the walk map joins the drawn steps, and rounds them off.
        const WELL_ON_IT_M: std::ops::RangeInclusive<f32> = -10.0..=15.0;
        let Some(table) = life::city_table() else {
            return;
        };
        let residents = ResidentRules::shipped();
        let ways = walking_ways(&table, &residents.berth).unwrap_or_else(|error| panic!("{error}"));
        let mut streets =
            StreetLife::on(&table, ways, &residents).unwrap_or_else(|error| panic!("{error}"));
        let dogs: Vec<(WalkerId, f32)> = streets
            .walkers()
            .filter(|walker| walker.role == Role::Dog)
            .map(|walker| (walker.id, walker.reach_m))
            .collect();
        let (mut up, mut down) = (0, 0);
        for step in 0..HALF_SECONDS {
            let clock_s = f32::from(step) * 0.5;
            streets.advance(clock_s);
            for &(id, reach_m) in &dogs {
                let moment = streets.moment(id, clock_s);
                if !WELL_ON_IT_M.contains(&moment.at[0]) {
                    continue;
                }
                let Some(step_m) = streets.step_height_m(moment.at) else {
                    continue;
                };
                let altitude = table.root_height_m() + step_m;
                let lies = Lies::in_street(
                    &table,
                    &streets,
                    &moment,
                    altitude,
                    reach_m * LIES_OVER,
                    residents.metres(TALLEST_STEP_M),
                );
                let context = format!("{id:?} at {clock_s} s, {:?}: {lies:?}", moment.at);
                assert!(lies.grade.abs() < STAIR + 0.03, "{context}");
                for paw_m in PAWS_M {
                    let at = [0, 1].map(|axis| moment.at[axis] + moment.facing[axis] * paw_m);
                    let Some(under_m) = streets.step_height_m(at) else {
                        continue;
                    };
                    let off_m = step_m + lies.rise_m + lies.grade * paw_m - under_m;
                    assert!(off_m.abs() < MOST_OFF_M, "a paw {off_m} off, {context}");
                }
                up += usize::from(lies.grade > STAIR * 0.8);
                down += usize::from(lies.grade < -STAIR * 0.8);
            }
        }
        assert!(up > 0 && down > 0, "{up} up, {down} down");
    }

    /// Each dog on one low cell, with walls six units high all round it.
    #[test]
    fn a_dog_beside_a_wall_keeps_to_the_ground_it_walks_on() {
        const SIDE: usize = 1200;
        let mut app = day_one_app();
        app.update();
        let half = SIDE as i32 / 2;
        let dogs: Vec<(Walker, Transform)> = street_transforms(&mut app)
            .into_iter()
            .filter(|(walker, _)| !is_person(walker))
            .collect();
        assert!(!dogs.is_empty());
        let mut cells = vec![Some(8.0); SIDE * SIDE];
        for (_, stands) in &dogs {
            let [column, row] = [stands.translation.x, stands.translation.z]
                .map(|metres| (metres.floor() as i32 + half) as usize);
            cells[row * SIDE + column] = Some(2.0);
        }
        let mut look = app.world_mut().resource_mut::<HomeLook>();
        look.table.street_grid = Some(StreetGrid::new([-half; 2], SIDE, &cells).unwrap());
        let ground_m = look.table.root_height_m() + 2.0;
        app.insert_resource(SettingsOpen);
        app.update();

        for (walker, is) in street_transforms(&mut app) {
            if !is_person(&walker) {
                assert_eq!(is.translation.y, ground_m, "{:?}", walker.id);
                assert_eq!(is.forward().y, 0.0, "{:?}", walker.id);
            }
        }
    }

    /// The street's walkers and where they stand, by their numbers.
    fn street_transforms(app: &mut App) -> Vec<(Walker, Transform)> {
        let world = app.world_mut();
        let mut walkers: Vec<(Walker, Transform)> = world
            .query_filtered::<(&Walker, &Transform), With<StreetWalker>>()
            .iter(world)
            .map(|(walker, transform)| (walker.clone(), *transform))
            .collect();
        walkers.sort_by_key(|(walker, _)| walker.id.0);
        walkers
    }

    // Raise only the cell under the feet of a walker whom Settings hold. Clear the previous position
    // so sampling it instead of the newly computed point would miss the cell.
    fn check_raised_cell(app: &mut App, entity: Entity) {
        let world = app.world_mut();
        let feet = world.get::<Transform>(entity).unwrap().translation;
        let cell = [feet.x.floor() as i32, feet.z.floor() as i32];
        let root = world.resource::<HomeLook>().table.root_height_m();
        world.resource_mut::<HomeLook>().table.street_grid =
            Some(StreetGrid::new(cell, 1, &[Some(7.5)]).unwrap());
        world.get_mut::<Transform>(entity).unwrap().translation = Vec3::ZERO;
        world.insert_resource(SettingsOpen);
        app.update();
        assert_eq!(
            app.world().get::<Transform>(entity).unwrap().translation,
            Vec3::new(feet.x, root + 7.5, feet.z)
        );

        app.world_mut().resource_mut::<HomeLook>().table.street_grid = None;
        app.update();
        assert_eq!(
            app.world().get::<Transform>(entity).unwrap().translation,
            feet
        );
    }

    #[test]
    fn street_grid_replaces_the_strip_rise_at_the_walkers_feet() {
        let mut app = day_one_app();
        app.update();
        let world = app.world_mut();
        let mut walkers = world.query_filtered::<(Entity, &Transform), With<StreetWalker>>();
        let table = &world.resource::<HomeLook>().table;
        let (entity, _) = walkers
            .iter(world)
            .find(|(_, transform)| {
                let feet = transform.translation;
                let cell = [feet.x.floor() as i32, feet.z.floor() as i32];
                feet.y == table.root_height_m() + STREET_TOP_M
                    && table.stair_segments.iter().all(|[a, b]| {
                        let centre = [a[0].midpoint(b[0]), a[1].midpoint(b[1])];
                        cell != centre
                    })
            })
            .unwrap();
        check_raised_cell(&mut app, entity);
    }

    #[test]
    fn hall_crew_samples_the_loop_point_instead_of_the_hall_centre() {
        let mut app = day_one_app();
        app.update();
        let world = app.world_mut();
        let (entity, walker, transform) = world
            .query::<(Entity, &HallWalker, &Transform)>()
            .iter(world)
            .next()
            .unwrap();
        let table = &world.resource::<HomeLook>().table;
        let hall = table.place_box(Place::BenchHall(walker.bench));
        let feet = transform.translation;
        assert_eq!(feet.y, table.root_height_m());
        assert_ne!(
            [feet.x.floor() as i32, feet.z.floor() as i32],
            hall.centre_m
        );
        check_raised_cell(&mut app, entity);
    }

    #[test]
    fn a_group_member_crosses_a_gap_beside_a_supported_lane_centre() {
        use crate::home::crowd::Streets;
        use std::f32::consts::SQRT_2;

        let mut app = day_one_app();
        app.update();
        let world = app.world_mut();
        let mut walkers =
            world.query_filtered::<(Entity, &Walker, &Visibility), With<StreetWalker>>();
        let life = world.resource::<StreetLife>();
        let lanes = Streets::of(&world.resource::<HomeLook>().table);
        let (entity, gap) = walkers
            .iter(world)
            .find_map(|(entity, walker, visibility)| {
                let start = life.moment(walker.id, 0.0);
                if *visibility == Visibility::Hidden
                    || walker.group.is_none()
                    || start.state.side != life::Side::Behind
                    || start.state.activity != Activity::Walk
                    || start.state.ends_s <= GAP_STEP_S * 2.0
                {
                    return None;
                }
                let gap = life.moment(walker.id, GAP_STEP_S).at;
                // More than a cell diagonal from the centre line and both valid samples.
                let end = life.moment(walker.id, GAP_STEP_S * 2.0).at;
                (lanes.off_lane_m(gap) > SQRT_2
                    && distance(start.at, gap) > SQRT_2
                    && distance(end, gap) > SQRT_2)
                    .then_some((entity, gap))
            })
            .expect("a companion walking behind the front row, off the lane centre");
        check_crossing_gap(&mut app, entity, gap);
    }

    #[test]
    fn a_working_crew_crosses_a_gap_on_the_offset_loop() {
        let mut app = day_one_app();
        show_at(&mut app, 0.0);
        let speed = pace_m_s(&app);
        let world = app.world_mut();
        let (entity, _, transform) = world
            .query::<(Entity, &HallWalker, &Transform)>()
            .iter(world)
            .find(|(_, hall, _)| hall.bench == BenchId(0) && hall.slot == 0)
            .unwrap();
        // Slot zero starts at the north-west corner and heads east.
        let start = transform.translation;
        check_crossing_gap(&mut app, entity, [start.x + speed * GAP_STEP_S, start.z]);
    }

    /// How long a walker takes to the missing cell, and again beyond it: more than a cell diagonal
    /// at a real pace.
    const GAP_STEP_S: f32 = 2.0;

    // Cover the lane, hall and surrounding ground except for the actual footfall between them.
    fn check_crossing_gap(app: &mut App, entity: Entity, gap: [f32; 2]) {
        const SIDE: usize = 129;
        let mut cells = vec![Some(-2.5); SIDE * SIDE];
        cells[SIDE * SIDE / 2] = None;
        let origin = gap.map(|metres| metres.floor() as i32 - (SIDE / 2) as i32);
        let grid = StreetGrid::new(origin, SIDE, &cells).unwrap();
        assert_eq!(grid.street_height_m(gap), None);
        app.world_mut().resource_mut::<HomeLook>().table.street_grid = Some(grid);
        let table = &app.world().resource::<HomeLook>().table;
        let height = table.root_height_m() - 2.5;
        assert_eq!(table.ground_height_m(gap), height);

        let mut previous_phase = None;
        for (step, shown) in [(0.0, true), (1.0, false), (2.0, true)] {
            let clock = step * GAP_STEP_S;
            show_at(app, clock);
            let world = app.world();
            let state = world.get::<LifeState>(entity).unwrap();
            assert_eq!(state.activity, Activity::Walk);
            assert!(previous_phase.is_none_or(|phase| state.phase > phase));
            previous_phase = Some(state.phase);
            assert_eq!(*world.get::<Visibility>(entity).unwrap(), shown_if(shown));
            if shown {
                let feet = world.get::<Transform>(entity).unwrap().translation;
                assert_eq!(feet.y, height);
            }
        }
    }

    /// How long a walker must go straight to walk every column of the bridge.
    const CROSSING_S: f32 = 9.0;

    /// A companion who at `start_s` walks beside another in its row, straight towards `direction`
    /// long enough to cross the bridge: its entity, where it is and its velocity.
    fn companion_beside(app: &mut App, start_s: f32, direction: f32) -> Option<Crossing> {
        use crate::home::crowd::Streets;
        const CELL_M: f32 = 1.0;

        show_at(app, start_s);
        let world = app.world_mut();
        let mut people =
            world.query_filtered::<(Entity, &Walker, &Visibility), With<StreetWalker>>();
        let life = world.resource::<StreetLife>();
        let lanes = Streets::of(&world.resource::<HomeLook>().table);
        let figures = &world.resource::<ResidentRules>().figures;
        let widths_m = figures.iter().map(|figure| figure.reach_m);
        let narrowest_m = widths_m.fold(f32::INFINITY, f32::min);
        // Beside another, a body is at least its own reach off the middle of their half of the
        // lane. A cell or more from the lane's middle, it crosses the seams in a row of its own.
        let half_middle_m = lanes.half_width_m * 0.5;
        let is_beside = |at| {
            let off_m = lanes.off_lane_m(at);
            (off_m - half_middle_m).abs() >= narrowest_m && off_m >= CELL_M
        };
        // Choose by id on a straight leg. The offset file can cover a different distance from the
        // middle line when the route turns at either end.
        people
            .iter(world)
            .filter(|&(_, walker, visibility)| {
                is_person(walker) && walker.group.is_some() && *visibility != Visibility::Hidden
            })
            .filter_map(|(entity, walker, _)| {
                let start = life.moment(walker.id, start_s);
                // At its full pace until it has crossed, its halting step still to come.
                let keeps_its_pace = matches!(
                    start.state.gait,
                    life::Gait::Walks { left_s, .. } if left_s >= CROSSING_S
                );
                if !keeps_its_pace
                    || start.state.side == life::Side::Behind
                    || start.facing != [direction, 0.0]
                {
                    return None;
                }
                let end = life.moment(walker.id, start_s + CROSSING_S);
                let velocity = (end.at[0] - start.at[0]) / CROSSING_S;
                let crossing = Crossing {
                    entity,
                    start_s,
                    start: start.at,
                    velocity,
                };
                (end.facing == start.facing
                    && end.at[1] == start.at[1]
                    && velocity * direction > 1.0
                    && is_beside(start.at)
                    && is_beside(end.at))
                .then_some((walker.id, crossing))
            })
            .min_by_key(|&(id, _)| id)
            .map(|(_, crossing)| crossing)
    }

    #[test]
    fn street_companions_cross_both_bridge_seams_in_each_direction() {
        // The parties walk their own trips: wait for one to head each way.
        const WAIT_S: u16 = 600;

        for direction in [1.0, -1.0] {
            for broken in [false, true] {
                // Finish the Dawn ramp so the whole street population is available.
                let mut sim = day_one();
                for _ in sim.tick()..20 {
                    sim.step(&[]);
                }
                let mut app = home_app_mounting(sim, add_walkers);
                let crossing = (1..=WAIT_S)
                    .find_map(|second| companion_beside(&mut app, f32::from(second), direction))
                    .expect("a companion walking beside another, straight long enough");
                check_bridge_crossing(&mut app, crossing, broken);
            }
        }
    }

    #[test]
    fn working_hall_crew_crosses_both_bridge_seams_in_each_direction() {
        for direction in [1.0, -1.0] {
            for broken in [false, true] {
                let mut app = day_one_app();
                let pace_m_s = pace_m_s(&app);
                let world = app.world_mut();
                let mut crews = world.query::<(Entity, &HallWalker)>();
                let table = &world.resource::<HomeLook>().table;
                let rules = &table.walkers;
                let hall = table.place_box(Place::BenchHall(BenchId(0)));
                // Opposite slots start at the north-west and south-east loop corners.
                let opposite = rules.per_hall / 2;
                let slot = if direction > 0.0 { 0 } else { opposite };
                let (entity, _) = crews
                    .iter(world)
                    .find(|(_, crew)| crew.bench == BenchId(0) && crew.slot == slot)
                    .unwrap();
                let [x, z] = hall.centre_m.map(|m| m as f32);
                let [width, depth, _] = hall.size_m;
                let offset = rules.hall_loop_offset_m as f32;
                let velocity = direction * pace_m_s;
                let start = [
                    x - direction * (width as f32 * 0.5 + offset) + velocity,
                    z - direction * (depth as f32 * 0.5 + offset),
                ];
                let crossing = Crossing {
                    entity,
                    start_s: 1.0,
                    start,
                    velocity,
                };
                check_bridge_crossing(&mut app, crossing, broken);
            }
        }
    }

    /// A walker about to cross the bridge: where it is at `start_s`, and how fast it goes east.
    #[derive(Clone, Copy)]
    struct Crossing {
        entity: Entity,
        start_s: f32,
        start: [f32; 2],
        velocity: f32,
    }

    // At its start the walker is one cell short of the crossing. Sample the centre
    // of every column in travel order, keeping the same grid and walker throughout.
    fn check_bridge_crossing(app: &mut App, crossing: Crossing, broken: bool) {
        let Crossing {
            entity,
            start_s,
            start: [x, z],
            velocity,
        } = crossing;
        const WIDTH: usize = 11;
        let eastbound = velocity > 0.0;
        let west = x.floor() as i32 + if eastbound { 1 } else { -(WIDTH as i32) };
        // The neighbouring rows stand higher, so even a supported centre-line
        // sample cannot substitute for the walker's actual offset.
        let mut rows = [[Some(2.375); WIDTH]; 3];
        rows[1][..2].fill(Some(2.0));
        rows[1][2..9].fill(Some(2.25));
        rows[1][9..].fill(Some(2.125));
        if broken {
            rows[1][3] = None; // A single gap with supported neighbours on every side.
            for row in &mut rows {
                row[6..8].fill(None); // Exposed water across the full width of the deck.
            }
        }
        let grid = StreetGrid::new([west, z.floor() as i32 - 1], WIDTH, rows.as_flattened());
        app.world_mut().resource_mut::<HomeLook>().table.street_grid = Some(grid.unwrap());
        let mut previous_phase = None;
        for step in 0..WIDTH {
            let column = if eastbound { step } else { WIDTH - 1 - step };
            let east = west as f32 + column as f32 + 0.5;
            let clock = start_s + (east - x) / velocity;
            show_at(app, clock);

            let world = app.world();
            let table = &world.resource::<HomeLook>().table;
            let state = world.get::<LifeState>(entity).unwrap();
            assert_eq!(state.activity, Activity::Walk);
            assert!(previous_phase.is_none_or(|phase| state.phase > phase));
            previous_phase = Some(state.phase);
            let at = [east, z];
            let support = rows[1][column];
            let grid = table.street_grid.as_ref().unwrap();
            assert_eq!(grid.street_height_m(at), support, "at {at:?}");
            let visibility = *world.get::<Visibility>(entity).unwrap();
            let root = table.root_height_m();
            if let Some(rise) = support {
                assert_eq!(visibility, Visibility::Inherited, "at {at:?}, time {clock}");
                let feet = world.get::<Transform>(entity).unwrap().translation;
                let expected = Vec3::new(east, root + rise, z);
                assert!(feet.distance(expected) < 0.001, "{feet:?} vs {expected:?}");
                assert_eq!(grid.street_height_m([feet.x, feet.z]), Some(rise));
            } else {
                assert_eq!(visibility, Visibility::Hidden, "at {at:?}, time {clock}");
                let filled = if column == 3 { 2.375 } else { 2.25 };
                assert_eq!(table.ground_height_m(at), root + filled, "at {at:?}");
            }
        }
    }

    #[test]
    fn a_walk_map_that_carries_no_way_leaves_nobody_and_no_street_life() {
        let mut app = day_one_app();
        let grid = StreetGrid::new([0, 0], 1, &[Some(0.0)]).unwrap();
        app.world_mut().resource_mut::<HomeLook>().table.street_grid = Some(grid);
        visit_again(&mut app);
        assert_eq!(count::<Walker>(&mut app), 0);
        assert_eq!(count::<Crowd>(&mut app), 1);
        assert!(!app.world().contains_resource::<StreetLife>());
    }

    #[test]
    fn the_walkers_leave_with_the_home_scene() {
        let mut app = day_one_app();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Menu);
        app.update();
        assert_eq!(count::<StreetWalker>(&mut app), 0);
        assert_eq!(count::<HallWalker>(&mut app), 0);
    }
}
