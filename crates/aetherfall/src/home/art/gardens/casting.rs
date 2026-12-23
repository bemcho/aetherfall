//! Which garden plants throw a shadow: those near the camera.
//!
//! From far away a plant's shadow is a few pixels of ground, and thousands of them cost more than
//! all else the sun's shadow maps draw. So a plant is planted with Bevy's `NotShadowCaster` and
//! loses it only while the camera is within its limit. Distance decides and not the picture: a tree
//! just outside the picture still throws its shadow into it.
//!
//! A plant that throws no shadow has none on itself either, and a tree would lose its dark side. So
//! it carries a tag instead by which `garden_motion.wesl` shades it with its own crown.
//!
//! While a close mesh throws a shadow it has a stand-in for the coarser shadow maps
//! (`shadow_maps.rs`).
//!
//! The limits of the plants are spread over the last part of the reach, so that their shadows come
//! and go one by one and not in a ring round the camera.

use std::f32::consts::FRAC_1_SQRT_2;

use bevy::{light::NotShadowCaster, mesh::MeshTag, prelude::*};

use super::{
    active_eyes,
    planting::{CELL_M, GardenChunk},
    shadow_maps::{ShadowedBy, StandIn, StandInForm},
};

/// No plant farther from the camera throws a shadow.
pub(super) const REACH_M: f32 = 60.0;
/// The share of the reach over which the plants' limits are spread.
const SPREAD: f32 = 1.0 / 6.0;
/// From the middle of a chunk to its farthest corner, on the ground: half the diagonal of its
/// cell, and a metre for a plant on the edge.
const CHUNK_RADIUS_M: f32 = CELL_M * FRAC_1_SQRT_2 + 1.0;

/// The tag of a plant whose crown shades it: `OWN_SHADE` of `garden_motion.wesl`.
pub(super) const OWN_SHADE: u32 = 1;

/// On a plant that throws no shadow. The two go on and off together: a plant has either the shadow
/// map's shade or its own.
#[derive(Bundle)]
pub(super) struct ThrowsNoShadow {
    not_a_caster: NotShadowCaster,
    own_shade: MeshTag,
}

impl Default for ThrowsNoShadow {
    fn default() -> Self {
        Self {
            not_a_caster: NotShadowCaster,
            own_shade: MeshTag::new(OWN_SHADE),
        }
    }
}

/// On a chunk that could have plants within reach when it was last looked into.
#[derive(Component)]
pub(super) struct NearTheCamera;

type PlantShadow = (
    &'static GlobalTransform,
    Has<NotShadowCaster>,
    Option<&'static StandInForm>,
    Option<&'static ShadowedBy>,
);

/// Lets the plants near an active camera throw shadows, and no others. Chunks out of reach now and
/// before are not looked into.
pub(super) fn cast_only_near_the_camera(
    mut commands: Commands,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    chunks: Query<(Entity, &GlobalTransform, &Children, Has<NearTheCamera>), With<GardenChunk>>,
    plants: Query<PlantShadow, (With<Mesh3d>, Without<StandIn>)>,
) {
    let eyes = active_eyes(&cameras);
    for (chunk, middle, chunk_plants, was_near) in &chunks {
        let is_near = chunk_is_near(middle.translation(), &eyes);
        if !(is_near || was_near) {
            continue;
        }
        if is_near && !was_near {
            commands.entity(chunk).insert(NearTheCamera);
        } else if !is_near {
            commands.entity(chunk).remove::<NearTheCamera>();
        }
        for &plant in chunk_plants {
            let Ok((stands, casts_none, form, shadowed_by)) = plants.get(plant) else {
                continue;
            };
            let casts = casts_a_shadow(stands.translation(), &eyes);
            if casts && casts_none {
                commands.entity(plant).remove::<ThrowsNoShadow>();
                if let Some(form) = form {
                    let stand_in = form.spawn(&mut commands, chunk, middle);
                    commands.entity(plant).insert(stand_in);
                }
            } else if !casts && !casts_none {
                commands.entity(plant).insert(ThrowsNoShadow::default());
                if let Some(&ShadowedBy(stand_in)) = shadowed_by {
                    commands.entity(stand_in).despawn();
                    commands.entity(plant).remove::<ShadowedBy>();
                }
            }
        }
    }
}

/// Whether a plant of a chunk with this middle can be within reach. Heights are left out: the
/// middle lies on the deck, and the plants stand on roofs and terraces over and under it.
fn chunk_is_near(middle: Vec3, eyes: &[Vec3]) -> bool {
    eyes.iter()
        .any(|eye| eye.xz().distance(middle.xz()) <= REACH_M + CHUNK_RADIUS_M)
}

fn casts_a_shadow(at: Vec3, eyes: &[Vec3]) -> bool {
    let limit_m = limit_m(at);
    eyes.iter().any(|eye| eye.distance(at) <= limit_m)
}

/// How near the camera must be to a plant that stands at `at`. It hangs on the place alone, so all
/// tiers of a plant have one limit and planting anew changes nothing.
fn limit_m(at: Vec3) -> f32 {
    let scattered = (at.xz().dot(Vec2::new(12.989_8, 78.233)).sin() * 43_758.547).rem_euclid(1.0);
    REACH_M * (1.0 - SPREAD * scattered)
}

#[cfg(test)]
mod tests {
    use bevy::{
        camera::{
            primitives::Aabb,
            visibility::{RenderLayers, VisibilityRange},
        },
        ecs::system::RunSystemOnce,
    };

    use super::*;
    use crate::home::art::{city::HeldForFirstPicture, gardens::planting::GardenDecoration};

    const NEAREST_LIMIT_M: f32 = REACH_M * (1.0 - SPREAD);

    fn camera_at(world: &mut World, at: Vec3) -> Entity {
        world
            .spawn((Camera3d::default(), GlobalTransform::from_translation(at)))
            .id()
    }

    /// A chunk round `middle` with one plant at each of the places, planted as the gardens do.
    fn chunk_of(world: &mut World, middle: Vec3, places: &[Vec3]) -> Vec<Entity> {
        let chunk = world
            .spawn((
                GardenChunk { reach_m: 1000.0 },
                GlobalTransform::from_translation(middle),
            ))
            .id();
        places
            .iter()
            .map(|&at| {
                world
                    .spawn((
                        ChildOf(chunk),
                        Mesh3d::default(),
                        ThrowsNoShadow::default(),
                        GlobalTransform::from_translation(at),
                    ))
                    .id()
            })
            .collect()
    }

    /// Whether each plant casts after a frame. One that does not has its own shade, and one that
    /// does has none.
    fn casting(world: &mut World, plants: &[Entity]) -> Vec<bool> {
        world.run_system_once(cast_only_near_the_camera).unwrap();
        plants
            .iter()
            .map(|&plant| {
                let plant = world.entity(plant);
                let casts = !plant.contains::<NotShadowCaster>();
                let tag = plant.get::<MeshTag>().map(|tag| tag.value);
                assert_eq!(tag, (!casts).then_some(OWN_SHADE), "both shades or none");
                casts
            })
            .collect()
    }

    fn move_to(world: &mut World, camera: Entity, at: Vec3) {
        *world.get_mut::<GlobalTransform>(camera).unwrap() = GlobalTransform::from_translation(at);
    }

    #[test]
    fn a_plant_casts_only_within_its_limit() {
        let mut world = World::new();
        camera_at(&mut world, Vec3::ZERO);
        let near = Vec3::X * (NEAREST_LIMIT_M - 1.0);
        let far = Vec3::X * (REACH_M + 1.0);
        let plants = chunk_of(&mut world, Vec3::X * 32.0, &[near, far]);
        assert_eq!(casting(&mut world, &plants), [true, false]);
    }

    #[test]
    fn height_counts_as_distance() {
        let mut world = World::new();
        camera_at(&mut world, Vec3::Y * (REACH_M + 1.0));
        let plants = chunk_of(&mut world, Vec3::ZERO, &[Vec3::ZERO]);
        assert_eq!(casting(&mut world, &plants), [false]);
    }

    #[test]
    fn a_jump_away_takes_every_shadow_of_the_chunk_at_once() {
        let mut world = World::new();
        let camera = camera_at(&mut world, Vec3::ZERO);
        let plants = chunk_of(&mut world, Vec3::ZERO, &[Vec3::X, Vec3::Z * 30.0]);
        assert_eq!(casting(&mut world, &plants), [true, true]);
        move_to(&mut world, camera, Vec3::X * 5000.0);
        assert_eq!(casting(&mut world, &plants), [false, false]);
        move_to(&mut world, camera, Vec3::ZERO);
        assert_eq!(casting(&mut world, &plants), [true, true]);
    }

    #[test]
    fn a_chunk_out_of_reach_is_looked_into_once_more_and_then_left_alone() {
        let mut world = World::new();
        let camera = camera_at(&mut world, Vec3::ZERO);
        let plants = chunk_of(&mut world, Vec3::ZERO, &[Vec3::X]);
        let marked = |world: &mut World| {
            let mut chunks = world.query_filtered::<(), With<NearTheCamera>>();
            chunks.iter(world).count()
        };
        assert_eq!(casting(&mut world, &plants), [true]);
        assert_eq!(marked(&mut world), 1);
        assert_eq!(casting(&mut world, &plants), [true], "a camera at rest");
        move_to(&mut world, camera, Vec3::X * 5000.0);
        assert_eq!(casting(&mut world, &plants), [false]);
        assert_eq!(marked(&mut world), 0);
    }

    /// The stand-in goes with the shadow: in the plant's chunk, in its place from the first frame,
    /// hidden from every camera, on the sun's own layer and without a range, by which Bevy would
    /// leave it out.
    #[test]
    fn a_plant_with_a_form_for_it_has_a_stand_in_just_while_it_casts() {
        let mut world = World::new();
        let middle = Vec3::Z * 10.0;
        let plant_stands = Transform::from_translation(Vec3::X)
            .with_rotation(Quat::from_rotation_y(0.7))
            .with_scale(Vec3::new(22.4, 15.9, 22.4));
        let camera = camera_at(&mut world, Vec3::ZERO);
        let plants = chunk_of(&mut world, middle, &[middle + Vec3::X, middle + Vec3::Z]);
        world.entity_mut(plants[0]).insert(StandInForm {
            mesh: Handle::default(),
            material: Handle::default(),
            transform: plant_stands,
            aabb: Aabb::default(),
        });
        for _ in 0..2 {
            assert_eq!(casting(&mut world, &plants), [true, true]);
            let mut stand_ins = world.query_filtered::<Entity, With<StandIn>>();
            let stand_in = stand_ins.single(&world).expect("one stand-in");
            assert_eq!(world.get::<ShadowedBy>(plants[0]).unwrap().0, stand_in);
            assert!(world.get::<ShadowedBy>(plants[1]).is_none());
            let stands_in = world.entity(stand_in);
            assert_eq!(
                stands_in.get::<ChildOf>(),
                world.entity(plants[0]).get::<ChildOf>()
            );
            assert!(!stands_in.contains::<VisibilityRange>());
            assert!(!stands_in.contains::<RenderLayers>());
            assert!(
                !stands_in.contains::<GardenDecoration>(),
                "the camera's height map would read the city again"
            );
            assert!(
                stands_in.contains::<HeldForFirstPicture>(),
                "the loading cover waits for a kind of material it does not know"
            );
            assert_eq!(stands_in.get::<Visibility>(), Some(&Visibility::Hidden));
            assert_eq!(
                stands_in.get::<GlobalTransform>(),
                Some(&(GlobalTransform::from_translation(middle) * plant_stands)),
                "Bevy works its place out again only in the next frame"
            );
        }
        move_to(&mut world, camera, Vec3::X * 5000.0);
        assert_eq!(casting(&mut world, &plants), [false, false]);
        assert_eq!(world.query::<&StandIn>().iter(&world).count(), 0);
        assert!(world.get::<ShadowedBy>(plants[0]).is_none());
    }

    #[test]
    fn any_of_two_active_cameras_brings_the_shadows_near_it() {
        let mut world = World::new();
        camera_at(&mut world, Vec3::ZERO);
        camera_at(&mut world, Vec3::X * 1000.0);
        let mut plants = chunk_of(&mut world, Vec3::ZERO, &[Vec3::X]);
        for middle in [Vec3::X * 500.0, Vec3::X * 1000.0] {
            plants.extend(chunk_of(&mut world, middle, &[middle]));
        }
        assert_eq!(casting(&mut world, &plants), [true, false, true]);
    }

    #[test]
    fn a_camera_that_is_off_brings_no_shadow() {
        let mut world = World::new();
        let camera = camera_at(&mut world, Vec3::ZERO);
        world.get_mut::<Camera>(camera).unwrap().is_active = false;
        let plants = chunk_of(&mut world, Vec3::ZERO, &[Vec3::X]);
        assert_eq!(casting(&mut world, &plants), [false]);
    }

    #[test]
    fn a_plant_in_the_corner_of_its_cell_is_looked_at_as_soon_as_it_can_cast() {
        let corner = Vec3::new(CELL_M / 2.0, 0.0, CELL_M / 2.0);
        let outward = Vec3::new(1.0, 0.0, 1.0).normalize();
        assert!(chunk_is_near(Vec3::ZERO, &[corner + outward * REACH_M]));
    }

    #[test]
    fn the_limits_are_spread_over_the_last_part_of_the_reach() {
        let limits: Vec<f32> = (0..1000)
            .map(|step| limit_m(Vec3::new(step as f32 * 0.37, 0.0, step as f32 * 0.91)))
            .collect();
        assert!(
            limits
                .iter()
                .all(|limit| (NEAREST_LIMIT_M..=REACH_M).contains(limit))
        );
        for tenth in 0..10 {
            let from = NEAREST_LIMIT_M + tenth as f32 * (REACH_M - NEAREST_LIMIT_M) / 10.0;
            let to = from + (REACH_M - NEAREST_LIMIT_M) / 10.0;
            let count = limits.iter().filter(|&&limit| from <= limit && limit < to);
            assert!(count.count() > 50, "few limits from {from} to {to} m");
        }
    }
}
