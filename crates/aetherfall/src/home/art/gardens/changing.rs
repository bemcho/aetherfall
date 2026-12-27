//! How a plant with a close mesh for near views changes to its next form, and back: in time.
//!
//! The two forms look so different that a plant resting half way between them is soft and doubled.
//! Bevy's ranges would leave it there for as long as the camera rests in the band. Here the near
//! form comes in where the camera crosses the band's far end, and takes [`CHANGE`] for it. It goes
//! again a little farther out ([`TURNS_BACK_BEYOND_M`]), so that a camera resting on the line does
//! not turn the plant to and fro. At rest one form alone is drawn, and the other is hidden.
//!
//! The band still counts as a floor: at no distance has the near form a smaller share than the band
//! gives it. So a camera that comes in fast never sees a coarser plant than by Bevy's ranges.
//!
//! The ranges stand still meanwhile. Bevy takes in the ranges of all plants anew in every picture
//! in which one of them is written. Both forms are in range wherever either can show, and each
//! carries its share of the change in the upper bits of its `MeshTag`, which `garden_motion.wesl`
//! takes in place of the share by distance: in the picture, in the prepass and in the sun's shadow
//! maps alike. The lower bits are the shadow's (`casting.rs`).
//!
//! The forms of one plant do not know of each other. They reckon with the same place, the same zone
//! and the same time, so what one leaves empty the other fills.

use std::{ops::Range, time::Duration};

use bevy::{camera::visibility::VisibilityRange, mesh::MeshTag, prelude::*};

use super::{ActiveEyes, layout::Tier};
use crate::GameFlags;

/// How long a plant takes to change its form.
const CHANGE: Duration = Duration::from_millis(1500);
/// How much farther out than it comes in the near form goes again.
const TURNS_BACK_BEYOND_M: f32 = 2.0;
/// The steps of a change, one for each texel of Bevy's dither.
const STEPS: u32 = 16;
/// The bits of a plant's tag that are its shadow's: `SHADOW_BITS` of `garden_motion.wesl`.
const SHADOW_BITS: u32 = 0xff;
/// Where the change's bits begin: `CHANGE_SHIFT` of `garden_motion.wesl`.
const CHANGE_SHIFT: u32 = 8;
/// What is added to a level of -16 to 16, so that no level is 0 in the tag: `NO_LEVEL` of
/// `garden_motion.wesl`.
const NO_LEVEL: i32 = 17;
/// A camera that moves farther in one picture has jumped: nothing was seen that a new form could
/// pop against. The fastest zoom near the plants moves less.
const JUMP_M: f32 = 20.0;

/// Which of the two forms a mesh is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Near,
    Next,
}

/// The part of one mesh in the change of its plant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Part {
    form: Form,
    /// The tier of the next form. The near form is told when another one takes that place, so that
    /// both are looked at anew together.
    next: Tier,
    /// The near form alone shows nearer than this, however fast the camera came.
    near_to_m: f32,
    /// The near form comes in nearer than this.
    next_from_m: f32,
}

/// On each mesh of a plant that changes in time.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Visibility)]
pub(super) struct ChangesInTime {
    /// Where the near form stands in the chunk: both forms count their distance from there.
    root: Vec3,
    /// `None` for a mesh that shows by its range alone in this picture's lines.
    part: Option<Part>,
    /// How far the plant is on its way, once it has been looked at.
    way: Option<Way>,
}

/// How far a plant is on its way from its near form to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    heads_for: Form,
    /// The time spent on the way out: none for the near form alone, [`CHANGE`] for the next.
    done: Duration,
}

impl Way {
    fn arrived(at: Form) -> Self {
        Self {
            heads_for: at,
            done: at.end_of_the_way(),
        }
    }

    fn is_under_way(self) -> bool {
        self.done != self.heads_for.end_of_the_way()
    }

    fn steps(self) -> u32 {
        if self.done.is_zero() {
            return 0;
        }
        if self.done == CHANGE {
            return STEPS;
        }
        let steps = u128::from(STEPS) * self.done.as_micros() / CHANGE.as_micros();
        u32::try_from(steps).unwrap_or(STEPS)
    }
}

impl Form {
    fn end_of_the_way(self) -> Duration {
        match self {
            Self::Near => Duration::ZERO,
            Self::Next => CHANGE,
        }
    }

    /// Bevy's dither level of this form after `steps`: 0 draws the whole form. The near form counts
    /// up to 16 and the next one from -16, so that one fills the texels that the other leaves.
    fn level(self, steps: u32) -> i32 {
        let steps = steps.min(STEPS) as i32;
        match self {
            Self::Near => steps,
            Self::Next => steps - STEPS as i32,
        }
    }
}

impl Part {
    /// The form for a camera `distance_m` away from a plant that heads for `now`. Between the line
    /// where the near form comes in and the one where it goes, the plant stays as it is.
    fn form_at(self, distance_m: f32, now: Option<Form>) -> Form {
        let stays_near = now == Some(Form::Near);
        let near_ends_m = if stays_near {
            self.next_from_m + TURNS_BACK_BEYOND_M
        } else {
            self.next_from_m
        };
        if distance_m < near_ends_m {
            Form::Near
        } else {
            Form::Next
        }
    }

    /// The most of the way out that a plant may have gone for a camera `distance_m` away: as far as
    /// the band alone would take it.
    fn farthest_done(self, distance_m: f32) -> Duration {
        let band_m = self.next_from_m - self.near_to_m;
        CHANGE.mul_f32(((distance_m - self.near_to_m) / band_m).clamp(0.0, 1.0))
    }
}

impl ChangesInTime {
    pub(super) fn new(root: Vec3, part: Option<Part>) -> Self {
        Self {
            root,
            part,
            way: None,
        }
    }

    /// Gives the mesh its part in a picture of other lines. A plant whose zone moves, or whose
    /// next form is another one, is looked at anew, and stands in its form at once.
    pub(super) fn take_the_part(&mut self, part: Option<Part>) {
        self.part = part;
        self.way = None;
    }

    #[cfg(test)]
    pub(super) fn takes_turns(&self) -> bool {
        self.part.is_some()
    }

    /// Whether this mesh and `other` are the two forms of one change.
    #[cfg(test)]
    pub(super) fn takes_turns_with(&self, other: &Self) -> bool {
        let (Some(one), Some(two)) = (self.part, other.part) else {
            return false;
        };
        let turned = Part {
            form: two.form,
            ..one
        };
        self.root == other.root && one.form != two.form && turned == two
    }

    pub(super) fn has_the_part(&self, part: Option<Part>) -> bool {
        self.part == part
    }

    /// The way after `passed` more, for a camera `distance_m` away.
    fn next_way(&self, part: Part, distance_m: f32, passed: Duration) -> Way {
        let heads_for = part.form_at(distance_m, self.way.map(|way| way.heads_for));
        let Some(way) = self.way else {
            return Way::arrived(heads_for);
        };
        // A settled near form has no time left to subtract. A settled next form
        // stays beyond the whole band until the camera crosses back into it.
        if way.heads_for == heads_for && !way.is_under_way() {
            return way;
        }
        let done = match heads_for {
            Form::Near => way.done.saturating_sub(passed),
            Form::Next => (way.done + passed).min(CHANGE),
        };
        Way {
            heads_for,
            done: done.min(part.farthest_done(distance_m)),
        }
    }
}

/// Takes the change from the near form to the next out of `ranges`, nearest first: both forms are
/// in range as far as the next one shows. Gives the parts of the meshes, in the order of `ranges`,
/// or nothing where the near form does not give way to another.
pub(super) fn change_in_time(ranges: &mut [(Tier, VisibilityRange)]) -> Option<Vec<Option<Part>>> {
    let (Tier::Close, near) = ranges.first()? else {
        return None;
    };
    let Range { start, end } = near.end_margin.clone();
    let next = ranges
        .iter()
        .skip(1)
        .position(|(_, range)| range.start_margin == (start..end))?
        + 1;
    let ends = ranges[next].1.end_margin.clone();
    for index in [0, next] {
        let range = &mut ranges[index].1;
        range.start_margin = 0.0..0.0;
        range.end_margin = ends.clone();
    }
    let next_tier = ranges[next].0;
    let part = |form| Part {
        form,
        next: next_tier,
        near_to_m: start,
        next_from_m: end,
    };
    let mut parts = vec![None; ranges.len()];
    parts[0] = Some(part(Form::Near));
    parts[next] = Some(part(Form::Next));
    Some(parts)
}

/// `tag` with `level` as the mesh's share of its plant's change, or with none.
fn with_level(tag: u32, level: Option<i32>) -> u32 {
    let level = level.map_or(0, |level| (level + NO_LEVEL).unsigned_abs());
    (tag & SHADOW_BITS) | (level << CHANGE_SHIFT)
}

fn camera_jumped(eyes: &[Vec3], previous: &[Vec3]) -> bool {
    let moved_far = |(eye, before): (&Vec3, &Vec3)| eye.distance(*before) > JUMP_M;
    eyes.len() != previous.len() || eyes.iter().zip(previous).any(moved_far)
}

type ChangingMesh = (
    Entity,
    &'static ChildOf,
    &'static mut ChangesInTime,
    &'static mut Visibility,
    Option<&'static MeshTag>,
);

/// Shows each plant's form for where the camera is, and takes a plant that changes one picture
/// further. It runs after the shadows, which write their part of the tag alone.
pub(super) fn change_the_forms(
    mut commands: Commands,
    mut cameras: ActiveEyes,
    chunks: Query<&GlobalTransform>,
    mut meshes: Query<ChangingMesh>,
    time: Res<Time<Real>>,
    flags: Option<Res<GameFlags>>,
    mut was_changing: Local<bool>,
) {
    let (eyes, previous) = cameras.sample();
    let passed = if camera_jumped(eyes, previous) {
        CHANGE
    } else {
        time.delta()
    };
    let mut changing = false;
    for (mesh, chunk, mut plant, mut visibility, tag) in &mut meshes {
        let steps = plant.part.and_then(|part| {
            let stands = chunks.get(chunk.parent()).ok()?;
            let root = stands.transform_point(plant.root);
            let nearest = eyes.iter().map(|eye| eye.distance(root));
            // No camera is as good as one far away: one form alone stands there as well.
            let distance_m = nearest.min_by(f32::total_cmp).unwrap_or(f32::INFINITY);
            let way = plant.next_way(part, distance_m, passed);
            if plant.way != Some(way) {
                plant.way = Some(way);
            }
            changing |= way.is_under_way();
            Some((part.form, way.steps()))
        });
        let level = steps.map_or(0, |(form, steps)| form.level(steps));
        let is_left_out = level.unsigned_abs() >= STEPS;
        visibility.set_if_neq(if is_left_out {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        let share = (level != 0 && !is_left_out).then_some(level);
        write_the_share(&mut commands, mesh, tag, share);
    }
    // A walk waits for this line before it takes a picture.
    let is_told = flags.is_some_and(|flags| flags.0.agent_playtest);
    if is_told && !changing && *was_changing {
        info!("Plant forms at rest");
    }
    *was_changing = changing;
}

/// Writes the mesh's share into its tag where the tag has another. A tag left with nothing goes.
fn write_the_share(
    commands: &mut Commands,
    mesh: Entity,
    tag: Option<&MeshTag>,
    share: Option<i32>,
) {
    let has = tag.map_or(0, |tag| tag.value);
    let wanted = with_level(has, share);
    if wanted == has {
        return;
    }
    if wanted == 0 {
        commands.entity(mesh).remove::<MeshTag>();
    } else {
        commands.entity(mesh).insert(MeshTag::new(wanted));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{
            GardenChoice,
            casting::OWN_SHADE,
            tiers::{Finest, NearForms, SizeClass, ViewLines, tier_ranges},
        },
        *,
    };

    /// The change of a plant of 16 m in a picture of 2160 lines.
    const NEAR_TO_M: f32 = 30.0;
    const NEXT_FROM_M: f32 = 40.0;
    const IN_THE_ZONE_M: f32 = 35.0;
    const TURNS_BACK_AT_M: f32 = NEXT_FROM_M + TURNS_BACK_BEYOND_M;
    const PICTURE: Duration = Duration::from_millis(40);
    const PLANT_AT: Vec3 = Vec3::new(3.0, 1.0, -2.0);
    const CHUNK_AT: Vec3 = Vec3::new(32.0, 1_600.0, 96.0);

    fn part(form: Form) -> Part {
        Part {
            form,
            next: Tier::Detail,
            near_to_m: NEAR_TO_M,
            next_from_m: NEXT_FROM_M,
        }
    }

    /// One plant of two forms and a camera.
    struct Stage {
        app: App,
        near: Entity,
        next: Entity,
        camera: Entity,
    }

    /// What a mesh shows of its form: the texels of 16 that it fills.
    fn texels(level: i32) -> Vec<bool> {
        // `visibility_range_dither` of Bevy's `pbr_functions.wesl`, for each threshold.
        (0..STEPS as i32)
            .map(|threshold| match level {
                0 => true,
                ..=-16 | 16.. => false,
                1..=15 => level + threshold < 16,
                -15..=-1 => 1 + level + threshold > 0,
            })
            .collect()
    }

    impl Stage {
        fn with_the_camera_at(distance_m: f32) -> Self {
            let mut app = App::new();
            app.init_resource::<Time<Real>>()
                .add_systems(Update, change_the_forms);
            let world = app.world_mut();
            let chunk = world
                .spawn(GlobalTransform::from_translation(CHUNK_AT))
                .id();
            let mut mesh = |form| {
                let change = ChangesInTime::new(PLANT_AT, Some(part(form)));
                let tag = MeshTag::new(OWN_SHADE);
                world.spawn((ChildOf(chunk), change, tag)).id()
            };
            let (near, next) = (mesh(Form::Near), mesh(Form::Next));
            let camera = world.spawn(Camera3d::default()).id();
            let mut stage = Self {
                app,
                near,
                next,
                camera,
            };
            stage.picture_from(distance_m, Duration::ZERO);
            stage
        }

        fn picture_from(&mut self, distance_m: f32, passed: Duration) {
            let at = CHUNK_AT + PLANT_AT + Vec3::X * distance_m;
            let world = self.app.world_mut();
            world
                .entity_mut(self.camera)
                .insert(GlobalTransform::from_translation(at));
            world.resource_mut::<Time<Real>>().advance_by(passed);
            self.app.update();
        }

        fn level(&self, mesh: Entity) -> Option<i32> {
            let mesh = self.app.world().entity(mesh);
            let shown = *mesh.get::<Visibility>().expect("a visibility") != Visibility::Hidden;
            let tag = mesh.get::<MeshTag>().map_or(0, |tag| tag.value);
            let change = (tag >> CHANGE_SHIFT) as i32;
            shown.then_some(if change == 0 { 0 } else { change - NO_LEVEL })
        }

        /// The levels of the near and the next form, after a look that each texel is filled by one
        /// of them alone.
        fn levels(&self) -> [Option<i32>; 2] {
            let levels = [self.near, self.next].map(|mesh| self.level(mesh));
            let filled = levels.map(|level| texels(level.unwrap_or(16)));
            for (texel, (near, next)) in filled[0].iter().zip(&filled[1]).enumerate() {
                assert!(
                    near != next,
                    "{levels:?}: texel {texel} is empty or drawn twice"
                );
            }
            levels
        }
    }

    const NEAR_ALONE: [Option<i32>; 2] = [Some(0), None];
    const NEXT_ALONE: [Option<i32>; 2] = [None, Some(0)];

    #[test]
    fn resting_forms_match_the_full_transition_at_both_switches() {
        let part = part(Form::Near);
        for form in [Form::Near, Form::Next] {
            let mut plant = ChangesInTime::new(PLANT_AT, Some(part));
            let resting = Way::arrived(form);
            plant.way = Some(resting);
            for line in [NEAR_TO_M, NEXT_FROM_M, TURNS_BACK_AT_M] {
                for distance in [line.next_down(), line, line.next_up()] {
                    let heads_for = part.form_at(distance, Some(form));
                    let done = match heads_for {
                        Form::Near => resting.done.saturating_sub(PICTURE),
                        Form::Next => (resting.done + PICTURE).min(CHANGE),
                    };
                    let expected = Way {
                        heads_for,
                        done: done.min(part.farthest_done(distance)),
                    };
                    let actual = plant.next_way(part, distance, PICTURE);
                    assert_eq!(actual, expected);
                    let steps = u128::from(STEPS) * expected.done.as_micros() / CHANGE.as_micros();
                    assert_eq!(u128::from(actual.steps()), steps);
                }
            }
        }
    }

    #[test]
    fn a_plant_first_looked_at_shows_one_form_at_every_distance() {
        for (distance_m, expected) in [
            (1.0, NEAR_ALONE),
            (30.0, NEAR_ALONE),
            (39.9, NEAR_ALONE),
            (40.1, NEXT_ALONE),
            (41.9, NEXT_ALONE),
            (900.0, NEXT_ALONE),
        ] {
            let stage = Stage::with_the_camera_at(distance_m);
            assert_eq!(stage.levels(), expected, "{distance_m} m");
        }
    }

    #[test]
    fn a_plant_that_no_camera_sees_shows_one_form_and_the_right_one_once_seen() {
        let mut stage = Stage::with_the_camera_at(28.0);
        let camera = stage.camera;
        stage.app.world_mut().despawn(camera);
        stage.app.update();
        assert_eq!(stage.levels(), NEXT_ALONE);

        stage.camera = stage.app.world_mut().spawn(Camera3d::default()).id();
        stage.picture_from(28.0, PICTURE);
        assert_eq!(stage.levels(), NEAR_ALONE);
    }

    #[test]
    fn a_camera_resting_on_a_line_turns_no_plant_to_and_fro() {
        // The camera sways over each of the two lines; the plant comes in once and goes once.
        for (from_m, line_m, expected) in [
            (28.0, NEXT_FROM_M, NEAR_ALONE),
            (48.0, NEXT_FROM_M, NEAR_ALONE),
            (28.0, TURNS_BACK_AT_M, NEXT_ALONE),
            (48.0, TURNS_BACK_AT_M, NEXT_ALONE),
        ] {
            let mut stage = Stage::with_the_camera_at(from_m);
            let steps = |stage: &Stage| stage.levels()[0].unwrap_or(16);
            let mut seen = vec![steps(&stage)];
            for picture in 0..100 {
                let sway_m = if picture % 2 == 0 { 0.4 } else { -0.4 };
                stage.picture_from(line_m + sway_m, PICTURE);
                seen.push(steps(&stage));
            }
            let is_one_way = seen.is_sorted() || seen.iter().rev().is_sorted();
            assert!(is_one_way, "from {from_m} on {line_m} m: {seen:?}");
            assert_eq!(stage.levels(), expected, "from {from_m} on {line_m} m");
        }
    }

    #[test]
    fn the_near_form_goes_two_metres_farther_out_than_it_comes_in() {
        let mut stage = Stage::with_the_camera_at(28.0);
        for distance_m in [IN_THE_ZONE_M, 39.9, 40.1, 41.9] {
            stage.picture_from(distance_m, CHANGE);
            assert_eq!(stage.levels(), NEAR_ALONE, "going away, {distance_m} m");
        }
        for distance_m in [42.1, 41.9, 40.1] {
            stage.picture_from(distance_m, CHANGE);
            assert_eq!(stage.levels(), NEXT_ALONE, "{distance_m} m");
        }
        stage.picture_from(39.9, CHANGE);
        assert_eq!(stage.levels(), NEAR_ALONE, "coming back");
    }

    /// The near form's dither level at `distance_m` by Bevy's range alone, as
    /// `get_visibility_range_dither_level` of its `mesh_functions.wesl` rounds it.
    fn level_by_way(distance_m: f32) -> i32 {
        let share = (distance_m - NEAR_TO_M) / (NEXT_FROM_M - NEAR_TO_M);
        ((share * STEPS as f32).round() as i32).clamp(0, STEPS as i32)
    }

    #[test]
    fn at_no_speed_is_a_plant_coarser_than_by_its_way_alone() {
        for metres_a_picture in [0.05, 0.3, 1.0, 2.5, 7.0, 19.0] {
            let mut stage = Stage::with_the_camera_at(60.0);
            let mut distance_m: f32 = 60.0;
            for toward_m in [20.0, 37.0, 33.0, 60.0, 34.0, 60.0] {
                let way_m = toward_m - distance_m;
                let pictures = (way_m.abs() / metres_a_picture).ceil() as u32;
                let from_m = distance_m;
                for picture in 1..=pictures {
                    distance_m = from_m + way_m * picture as f32 / pictures as f32;
                    stage.picture_from(distance_m, PICTURE);
                    let level = stage.levels()[0].unwrap_or(16);
                    let by_way = level_by_way(distance_m);
                    assert!(
                        level <= by_way,
                        "{metres_a_picture} m a picture, {distance_m} m: {level}, by way {by_way}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_change_takes_its_time_and_fills_every_texel_once_all_the_way() {
        let pictures = u32::try_from(CHANGE.as_micros() / PICTURE.as_micros()).expect("a few");
        for (begins_m, to_m, start, end) in [
            (29.0, TURNS_BACK_AT_M + 0.1, NEAR_ALONE, NEXT_ALONE),
            (45.0, NEXT_FROM_M - 0.1, NEXT_ALONE, NEAR_ALONE),
        ] {
            let mut stage = Stage::with_the_camera_at(begins_m);
            assert_eq!(stage.levels(), start);
            // The last of the 16 steps takes more than two pictures.
            for picture in 1..pictures - 2 {
                stage.picture_from(to_m, PICTURE);
                assert_ne!(stage.levels(), end, "{to_m} m: picture {picture}");
            }
            stage.picture_from(to_m, 4 * PICTURE);
            assert_eq!(stage.levels(), end, "{to_m} m: when its time is over");
        }
    }

    #[test]
    fn a_plant_that_turns_back_goes_back_from_where_it_is() {
        let mut stage = Stage::with_the_camera_at(28.0);
        let quarter = CHANGE / 4;
        stage.picture_from(43.0, quarter);
        stage.picture_from(43.0, quarter);
        assert_eq!(stage.levels(), [Some(8), Some(-8)]);
        stage.picture_from(39.9, quarter);
        assert_eq!(stage.levels(), [Some(4), Some(-12)]);
        stage.picture_from(39.9, quarter);
        assert_eq!(stage.levels(), NEAR_ALONE);
    }

    #[test]
    fn a_change_goes_on_to_its_end_between_the_two_lines() {
        let mut stage = Stage::with_the_camera_at(28.0);
        stage.picture_from(43.0, CHANGE / 2);
        stage.picture_from(41.0, CHANGE / 2);
        assert_eq!(stage.levels(), NEXT_ALONE);
    }

    #[test]
    fn a_camera_that_jumps_or_has_just_opened_sees_the_new_form_at_once() {
        let mut stage = Stage::with_the_camera_at(10.0);
        stage.picture_from(10.0 + 3.0 * JUMP_M, PICTURE);
        assert_eq!(stage.levels(), NEXT_ALONE, "a jump");

        let near_too = CHUNK_AT + PLANT_AT + Vec3::Z * 5.0;
        stage.app.world_mut().spawn((
            Camera3d::default(),
            GlobalTransform::from_translation(near_too),
        ));
        stage.picture_from(10.0 + 3.0 * JUMP_M, PICTURE);
        assert_eq!(stage.levels(), NEAR_ALONE, "the nearest camera counts");
    }

    #[test]
    fn the_shadows_part_of_the_tag_stays_as_it_is() {
        let mut stage = Stage::with_the_camera_at(28.0);
        stage.picture_from(43.0, CHANGE / 2);
        for shadow in [20, OWN_SHADE] {
            for mesh in [stage.near, stage.next] {
                stage
                    .app
                    .world_mut()
                    .entity_mut(mesh)
                    .insert(MeshTag::new(shadow));
            }
            stage.picture_from(43.0, Duration::ZERO);
            assert_eq!(
                stage.levels(),
                [Some(8), Some(-8)],
                "written over by a shadow"
            );
            for mesh in [stage.near, stage.next] {
                let tag = stage.app.world().get::<MeshTag>(mesh).expect("a tag").value;
                assert_eq!(tag & SHADOW_BITS, shadow);
            }
        }
        stage.picture_from(43.0, CHANGE);
        let tag = |mesh| stage.app.world().get::<MeshTag>(mesh).expect("a tag").value;
        assert_eq!(
            [tag(stage.near), tag(stage.next)],
            [OWN_SHADE; 2],
            "at rest"
        );
    }

    /// A plant with its whole shadow has no tag, and at rest it gets none.
    #[test]
    fn a_plant_without_a_tag_has_one_only_while_it_changes() {
        let mut stage = Stage::with_the_camera_at(28.0);
        for mesh in [stage.near, stage.next] {
            stage.app.world_mut().entity_mut(mesh).remove::<MeshTag>();
        }
        let has_one = |stage: &Stage| {
            [stage.near, stage.next].map(|mesh| stage.app.world().get::<MeshTag>(mesh).is_some())
        };
        stage.picture_from(43.0, CHANGE / 2);
        assert_eq!(has_one(&stage), [true, true]);
        stage.picture_from(43.0, CHANGE / 2);
        assert_eq!(has_one(&stage), [false, false]);
    }

    /// Whether `range` draws its mesh whole at `distance_m`.
    fn is_whole(range: &VisibilityRange, distance_m: f32) -> bool {
        (range.start_margin.end..=range.end_margin.start).contains(&distance_m)
    }

    /// At every distance to where the next form gives way both forms are in range and whole, so
    /// whichever is shown is there; and no other mesh is.
    #[test]
    fn both_forms_are_in_range_wherever_either_can_show() {
        for lines in [ViewLines::L720, ViewLines::L1440, ViewLines::L2160] {
            for tenths in 68..=306 {
                let class = SizeClass::of(tenths as f32 / 10.0);
                let near = Finest::CloseOnlyNear.into();
                let mut ranges = tier_ranges(GardenChoice::Ultra, lines, near, class);
                let by_way = ranges.clone();
                let parts = change_in_time(&mut ranges).expect("a change");
                let zone = parts[0].expect("the near form's part");
                assert_eq!(zone.near_to_m..zone.next_from_m, by_way[0].1.end_margin);
                let turns_back_m = zone.next_from_m + TURNS_BACK_BEYOND_M;
                assert!(
                    by_way[1].1.end_margin.start > turns_back_m,
                    "the next form is there"
                );
                assert!(ranges[2..] == by_way[2..], "the other levels stay");
                let mut distance_m = 0.5;
                while distance_m < by_way[1].1.end_margin.start {
                    let whole = [0, 1, 2].map(|level| is_whole(&ranges[level].1, distance_m));
                    assert_eq!(whole, [true, true, false], "{lines:?}, {distance_m} m");
                    distance_m += 0.5;
                }
            }
        }
    }

    #[test]
    fn a_middle_form_is_the_next_one_only_where_it_has_room() {
        for (until_m, next) in [(140.0, 1), (31.0, 2)] {
            let near = NearForms {
                finest: Finest::CloseOnlyNear,
                middle_until_m: Some(until_m),
            };
            let class = SizeClass::of(16.0);
            let mut ranges = tier_ranges(GardenChoice::Ultra, ViewLines::L2160, near, class);
            let parts = change_in_time(&mut ranges).expect("a change");
            let forms: Vec<_> = parts
                .iter()
                .map(|part| part.map(|part| part.form))
                .collect();
            let mut expected = vec![None; 4];
            expected[0] = Some(Form::Near);
            expected[next] = Some(Form::Next);
            assert_eq!(forms, expected, "to {until_m} m");
        }
    }

    #[test]
    fn a_plant_without_a_close_mesh_keeps_its_ranges() {
        let class = SizeClass::of(16.0);
        let mut ranges = tier_ranges(
            GardenChoice::High,
            ViewLines::L720,
            Finest::Detail.into(),
            class,
        );
        let before = ranges.clone();
        assert_eq!(change_in_time(&mut ranges), None);
        assert!(ranges == before);
    }

    #[test]
    fn the_shader_reads_the_tag_as_it_is_written() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/shaders/garden_motion.wesl"
        );
        let shader = std::fs::read_to_string(path).expect("the garden shader");
        for step in [
            format!("const SHADOW_BITS: u32 = {SHADOW_BITS:#x}u;"),
            format!("const CHANGE_SHIFT: u32 = {CHANGE_SHIFT}u;"),
            format!("const NO_LEVEL: i32 = {NO_LEVEL};"),
            "let change = mesh_functions::get_tag(vertex_in.instance_index) >> CHANGE_SHIFT;"
                .into(),
            "out.visibility_range_dither = i32(change) - NO_LEVEL;".into(),
        ] {
            assert!(shader.contains(&step), "the shader changed: {step}");
        }
        const { assert!(OWN_SHADE <= SHADOW_BITS) };
    }
}
