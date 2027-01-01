//! What the walk stands on and goes round: the solid stone of the whole city where the installed
//! city has its cells, else the square by the Weigh House. Nobody outside asks which of the two.

use std::path::PathBuf;

use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task},
    window::PrimaryWindow,
};
use gt_camera::OrbitCamera;
use gt_collision::{BodySize, Flown, Over, OverLimits, SolidMesh, StepLimits, Stepped};

use super::{
    OnFoot, Trial, edge,
    ground::{self, CityPins, Ground, GroundState},
    indoors::Indoors,
    solid::{self, SolidError, Square},
    walker::{ANY_VELOCITY, WalkRules, Walker},
};
use crate::home::{
    art::greenhouse::StandingHouse,
    cover_map::{CoverMap, HeightMap},
    driver::HomeLook,
    layout::TableLayout,
};

/// The march along the pointer's ray only finds what to read. The stone itself says where the pointer
/// is.
const MARCH_UNITS: f32 = 1.0;
/// The size of what looks for the place under the pointer.
const POINTER_BALL: f32 = 0.01;
/// How far above and below the point that the pointer meets its floor is looked for.
const FLOOR_NEAR: f32 = 0.05;

/// A new crossing needs the latest layout. One already under way keeps
/// its checked stone. Only a late bystander can be given a time limit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ClimbCheck {
    Launch,
    Crossing,
    AfterCrowdWait,
}

/// What a body stands on and goes round.
pub(super) trait Footing {
    /// Did a person deflect this stride? A detour must not impart sideways speed.
    fn meets_person(&self, _from: Vec3, _along: Vec2, _body: BodySize) -> bool {
        false
    }

    /// As `SolidMesh::step`.
    fn step(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped;
    /// As `SolidMesh::step_in_air`. Nothing also where the ground is not held.
    fn step_in_air(
        &self,
        feet: Vec3,
        velocity: Vec3,
        gravity: f32,
        seconds: f32,
        body: BodySize,
        limits: StepLimits,
    ) -> Option<Flown>;
    /// Whether the body fits here.
    fn is_clear(&self, feet: Vec3, body: BodySize) -> bool;
    /// Whether whoever came down at `feet` is in water too deep to walk in.
    fn is_in_deep_water(&self, feet: Vec3, limits: StepLimits) -> bool;

    /// Only a loaded square or city can vouch for a whole climb.
    fn climbing_stone(&self) -> Option<&Stone> {
        None
    }

    /// Check the occupied corridor again as people, doors and held cells change.
    fn free_for_climb(&self, _from: Vec3, _to: Vec3, _body: BodySize, _check: ClimbCheck) -> bool {
        false
    }
}

impl Footing for SolidMesh {
    fn step(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped {
        SolidMesh::step(self, feet, along, body, limits)
    }

    fn step_in_air(
        &self,
        feet: Vec3,
        velocity: Vec3,
        gravity: f32,
        seconds: f32,
        body: BodySize,
        limits: StepLimits,
    ) -> Option<Flown> {
        SolidMesh::step_in_air(self, feet, velocity, gravity, seconds, body, limits)
    }

    fn is_clear(&self, feet: Vec3, body: BodySize) -> bool {
        SolidMesh::is_clear(self, feet, body)
    }

    fn is_in_deep_water(&self, _: Vec3, _: StepLimits) -> bool {
        false
    }
}

#[derive(Resource)]
#[allow(
    clippy::large_enum_variant,
    reason = "there is one at a time, in the world's resources"
)]
pub(super) enum Stone {
    /// Lives while the start mark or the walk does.
    City(Ground),
    /// Stays once it is read.
    Square(Square),
}

impl Footing for Stone {
    fn step(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped {
        match self {
            Self::City(ground) => ground.step(feet, along, body, limits),
            Self::Square(square) => square.mesh.step(feet, along, body, limits),
        }
    }

    fn step_in_air(
        &self,
        feet: Vec3,
        velocity: Vec3,
        gravity: f32,
        seconds: f32,
        body: BodySize,
        limits: StepLimits,
    ) -> Option<Flown> {
        match self {
            Self::City(ground) => {
                ground.step_in_air(feet, velocity, gravity, seconds, body, limits)
            }
            Self::Square(square) => square
                .mesh
                .step_in_air(feet, velocity, gravity, seconds, body, limits),
        }
    }

    fn is_clear(&self, feet: Vec3, body: BodySize) -> bool {
        match self {
            Self::City(ground) => ground.is_clear(feet, body),
            Self::Square(square) => square.mesh.is_clear(feet, body),
        }
    }

    fn is_in_deep_water(&self, feet: Vec3, limits: StepLimits) -> bool {
        match self {
            Self::City(ground) => ground.is_in_deep_water(feet, limits),
            Self::Square(square) => square.mesh.is_in_deep_water(feet, limits),
        }
    }

    fn climbing_stone(&self) -> Option<&Stone> {
        Some(self)
    }

    fn free_for_climb(&self, from: Vec3, to: Vec3, body: BodySize, check: ClimbCheck) -> bool {
        let margin = Vec2::splat(body.radius_m);
        let low = from.xz().min(to.xz()) - margin;
        let high = from.xz().max(to.xz()) + margin;
        match self {
            Self::City(ground) => ground.covers_climb(low, high, from, to, body, check),
            Self::Square(square) => square.bounds.contains(low) && square.bounds.contains(high),
        }
    }
}

/// Where the walk's stone lies, and the city that it has to be of. A resource only where that is not
/// where this launch has it.
#[derive(Resource, Clone)]
pub(super) struct StoneFiles {
    /// The folder of the city's cells.
    pub(super) cells: Option<PathBuf>,
    pub(super) square: Option<PathBuf>,
    pub(super) city: CityPins,
}

impl StoneFiles {
    fn of_this_launch() -> Self {
        Self {
            cells: super::place_of("AETHERFALL_WALK_CELLS", "cells", "walk/cells"),
            square: super::place_of("AETHERFALL_WALK_SOLID", "square.solid", "walk/square.solid"),
            city: CityPins::installed(),
        }
    }
}

/// The stone of `named`, else of this launch, read off the picture's thread.
pub(super) fn load(named: Option<&StoneFiles>, root: f32) -> Task<Result<Stone, SolidError>> {
    let named = named.cloned();
    AsyncComputeTaskPool::get().spawn(async move {
        let files = named.unwrap_or_else(StoneFiles::of_this_launch);
        Stone::read(files, root).await
    })
}

impl Stone {
    /// The city's cells where there are some that fit it, else the square. The heights count from
    /// `root`.
    pub(super) async fn read(files: StoneFiles, root: f32) -> Result<Self, SolidError> {
        let StoneFiles {
            cells,
            square,
            city,
        } = files;
        let register = city.register.clone();
        if let Some(folder) = cells.filter(|folder| folder.join(ground::INDEX).is_file()) {
            match Ground::open(folder, city, root).await {
                Ok(ground) => return Ok(Self::City(ground)),
                Err(error) => warn!("Walk on foot: only the square can be walked. {error}"),
            }
        }
        let path = square.ok_or(SolidError::NoFolder)?;
        solid::read_solid(&path, &register, root).map(Self::Square)
    }

    /// As `SolidMesh::ball_way`.
    pub(super) fn ball_way(&self, from: Vec3, to: Vec3, radius: f32) -> f32 {
        match self {
            Self::City(ground) => ground.ball_way(from, to, radius),
            Self::Square(square) => square.mesh.ball_way(from, to, radius),
        }
    }

    pub(super) fn over(
        &self,
        feet: Vec3,
        ahead: Vec2,
        body: BodySize,
        limits: OverLimits,
    ) -> Option<Over> {
        match self {
            Self::City(ground) => ground.over(feet, ahead, body, limits),
            Self::Square(square) => square.mesh.over(feet, ahead, body, limits),
        }
    }

    pub(super) fn floor(&self, at: Vec3, up: f32, down: f32) -> Option<(f32, Vec3)> {
        match self {
            Self::City(ground) => ground.floor(at, up, down),
            Self::Square(square) => square.mesh.floor(at, up, down),
        }
    }

    /// Whether the stone at `at` is here. Past it the height map keeps the eye over the roofs, and
    /// no walk begins.
    pub(super) fn knows(&self, at: Vec3) -> bool {
        match self {
            Self::City(ground) => ground.state_at(at) == GroundState::Held,
            Self::Square(square) => square.bounds.contains(at.xz()),
        }
    }

    /// Whether stone that cannot be read begins within `reach` of `feet` on their `way`.
    pub(super) fn is_lost_ahead(&self, feet: Vec3, way: Vec2, reach: f32) -> bool {
        match self {
            Self::City(ground) => {
                let ahead = way.normalize_or_zero() * reach;
                way != Vec2::ZERO
                    && ground.state_at(feet + Vec3::new(ahead.x, 0., ahead.y))
                        == GroundState::Failed
            }
            Self::Square(_) => false,
        }
    }

    fn indoors(&self) -> Option<Indoors> {
        match self {
            Self::City(ground) => ground.indoors(),
            Self::Square(square) => square.indoors(),
        }
    }

    pub(super) fn is_indoors(&self, at: Vec3) -> bool {
        self.indoors().is_some_and(|house| house.is_at(at))
    }

    /// Whether the straight way from one place to the other leads through the house's rooms.
    pub(super) fn leads_indoors(&self, from: Vec3, to: Vec3) -> bool {
        self.indoors()
            .is_some_and(|house| house.is_on_the_way(from, to))
    }

    /// The eye's farthest distance from a person at `at`, in real metres, where a room limits it.
    pub(super) fn reach_m(&self, at: Vec3) -> Option<f32> {
        self.indoors()?.reach_m(at)
    }

    /// Whether the Weigh House's rooms belong to this stone.
    pub(super) fn has_rooms(&self) -> bool {
        match self {
            Self::City(ground) => ground.has_rooms(),
            Self::Square(square) => square.rooms.is_some(),
        }
    }

    /// The velocities, in real metres a second, that somebody at `feet` may have.
    pub(super) fn velocities(&self, feet: Vec3, gate_is_open: bool, rules: &WalkRules) -> Rect {
        match self {
            Self::City(_) => ANY_VELOCITY,
            Self::Square(square) => {
                edge::velocities_before_the_edge(feet, square, gate_is_open, rules)
            }
        }
    }

    /// Where a walk can begin under a pointer whose ray is `ray`: on known stone out of doors that
    /// nothing unknown can hide, level enough, on the street and with room for a body.
    pub(super) fn paving(
        &self,
        ray: Ray3d,
        rules: WalkRules,
        table: &TableLayout,
        map: Option<&HeightMap>,
    ) -> Option<Vec3> {
        if let Self::City(ground) = self
            && !ground.is_held_at(&sight_of_the_street(ray, &rules, table, map, ground)?)
        {
            return None;
        }
        let reach = crate::camera::FAR_M;
        let way = self.ball_way(ray.origin, ray.get_point(reach), POINTER_BALL);
        let hit = ray.get_point(way * reach);
        // Through the open gateway of the stone the pointer would find the hall behind the gate
        // that the picture shows shut.
        if way >= 1.0 || !self.knows(hit) || self.is_indoors(hit) {
            return None;
        }
        let (y, normal) = self.floor(hit, FLOOR_NEAR, FLOOR_NEAR)?;
        if normal.y < rules.limits().steepest_rad.cos() {
            return None;
        }
        // A flat roof can take a capsule too. Start only at the street level.
        if table.street_grid.is_some()
            && (table.ground_height_m(hit.xz().to_array()) - y).abs() > rules.limits().up_m
        {
            return None;
        }
        let feet = hit.with_y(y);
        // Whoever began in a pond would come back into it with every jump.
        let can_begin =
            self.is_clear(feet, rules.body()) && !self.is_in_deep_water(feet, rules.limits());
        can_begin.then_some(feet)
    }

    /// Read and release the stone around the whole body without waiting. Under a climb on its checked
    /// way nothing changes: no new greenhouse and no tile let go until the feet are down.
    pub(super) fn hold_around(&mut self, walker: &Walker, rules: &WalkRules) {
        // The square is all there from the start.
        if let Self::City(ground) = self
            && !walker.is_on_a_checked_way()
        {
            ground.hold_for_walker(walker.feet, walker.velocity_m_s, walker.reach(rules));
        }
    }

    /// Whether what `paving` says of `ray` is the last word: no more stone on its way will be read,
    /// or it meets no street.
    pub(super) fn knows_the_sight(
        &self,
        ray: Ray3d,
        rules: &WalkRules,
        table: &TableLayout,
        map: Option<&HeightMap>,
    ) -> bool {
        match self {
            Self::City(ground) => sight_of_the_street(ray, rules, table, map, ground)
                .is_none_or(|places| ground.is_settled_at(&places)),
            Self::Square(_) => true,
        }
    }

    /// As `hold_around`, for what `paving` asks of the same ray.
    fn hold_in_sight(
        &mut self,
        ray: Ray3d,
        rules: &WalkRules,
        table: &TableLayout,
        map: Option<&HeightMap>,
    ) {
        if let Self::City(ground) = self
            && let Some(places) = sight_of_the_street(ray, rules, table, map, ground)
        {
            ground.hold_in_sight(&places);
        }
    }

    /// What a player reads who shall point at a place to start.
    pub(super) fn point_words(&self) -> &'static str {
        match self {
            Self::City(_) => "Click any clear street to start. Right click to cancel.",
            Self::Square(_) => "Click clear paving by the Weigh House. Right click to cancel.",
        }
    }
}

/// Where stone could hide the street from a pointer whose ray is `ray`: the places on the ray under
/// the height map, which keeps room over all stone, and those in a greenhouse, which it does not know.
/// From the street back to the eye. None where the ray meets no street.
pub(super) fn sight_of_the_street(
    ray: Ray3d,
    rules: &WalkRules,
    table: &TableLayout,
    map: Option<&HeightMap>,
    ground: &Ground,
) -> Option<Vec<Vec3>> {
    if ray.direction.y >= 0.0 {
        return None;
    }
    let mut places = Vec::new();
    for step in 1..=(crate::camera::FAR_M / MARCH_UNITS) as u32 {
        let at = ray.get_point(step as f32 * MARCH_UNITS);
        // Paving is looked for as far over and under the street as a body steps.
        let over_the_street = at.y - table.ground_height_m(at.xz().to_array());
        let is_at_the_street = over_the_street <= rules.limits().up_m;
        let could_be_in_stone = map
            .and_then(|map| map.height_m(at))
            .is_some_and(|height_m| at.y <= height_m)
            || ground.is_in_a_house(at);
        if is_at_the_street || could_be_in_stone {
            places.push(at);
        }
        if over_the_street <= -rules.limits().up_m {
            places.reverse();
            return Some(places);
        }
    }
    None
}

/// Before `hold`: a greenhouse that the picture shows is stone too. The square's one file knows none.
pub(super) fn take_in_the_greenhouses(stone: Option<ResMut<Stone>>, houses: Query<&StandingHouse>) {
    if let Some(Stone::City(ground)) = stone.map(ResMut::into_inner) {
        ground.show_houses_on(houses.iter().map(|house| house.0).collect());
    }
}

/// Before `Step`: the stone round the walker, or on the way of the ray of a click that waits, else of
/// the pointer's, while the start mark is out. Step, eye and mark of one picture then meet the same stone.
pub(super) fn hold(
    stone: Option<ResMut<Stone>>,
    walk: Option<Res<OnFoot>>,
    trial: Res<Trial>,
    cover: Res<CoverMap>,
    look: Res<HomeLook>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
) {
    let Some(mut stone) = stone else {
        return;
    };
    if let Some(walk) = walk {
        stone.hold_around(&walk.walker, &walk.rules);
        return;
    }
    if trial.mark.is_none() {
        return;
    }
    let pointer = windows.single().ok().and_then(Window::cursor_position);
    let ray = pointer
        .zip(cameras.single().ok())
        .and_then(|(at, (camera, eye))| camera.viewport_to_world(eye, at).ok());
    if let Some(ray) = trial.asked.or(ray) {
        stone.hold_in_sight(ray, &trial.rules, &look.table, cover.standing());
    }
}

/// The city's stone goes with the start mark and with the walk: the next one reads it anew.
pub(super) fn let_go_of_the_city(world: &mut World) {
    if matches!(world.get_resource::<Stone>(), Some(Stone::City(_))) {
        world.remove_resource::<Stone>();
    }
}
