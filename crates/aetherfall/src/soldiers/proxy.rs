//! Selection geometry for one Hand's living slots or far glyph.

use af_sim::SquadId;
use bevy::prelude::*;

use crate::{
    pick::DeckHit,
    select::{Candidate, Outline, outline},
};

#[derive(Clone, Copy)]
pub(crate) struct SlotEnvelope {
    pub pose: Transform,
    /// Bounds in metres relative to the rendered slot's sole origin.
    pub min: Vec3,
    pub max: Vec3,
}

impl SlotEnvelope {
    fn is_valid(&self) -> bool {
        self.pose.is_finite()
            && self.min.is_finite()
            && self.max.is_finite()
            && self.min.cmplt(self.max).all()
    }
}

#[derive(Component)]
pub(crate) struct SquadPick {
    pub id: SquadId,
    /// The interpolated Hand origin for the footprint and camera-distance tie-break.
    pub anchor: Vec3,
    /// Stable formation order. Spent slots and detached rigs are absent.
    pub slots: [Option<SlotEnvelope>; 5],
    /// Bounds of the visible far glyph in logical target pixels, when used in
    /// place of the slots. The caller supplies the rendered rectangle.
    pub glyph: Option<Rect>,
}

impl SquadPick {
    /// Radius in metres about `anchor` in the plane of the rendered support.
    /// `None` leaves sizing to the caller's existing fallback when the glyph
    /// replaces the slots or the full living footprint cannot be measured.
    pub(crate) fn footprint_radius(&self, support_normal: Vec3) -> Option<f32> {
        if self.glyph.is_some() || !self.anchor.is_finite() {
            return None;
        }
        let normal = support_normal.try_normalize()?;
        let mut radius_squared = 0.0_f32;
        for slot in self.slots.iter().flatten() {
            if !slot.is_valid()
                || !slot.pose.rotation.is_normalized()
                || slot.pose.scale.abs().min_element() == 0.0
            {
                return None;
            }
            // The projected base is convex. A circle covering its four
            // corners covers the whole boot footprint.
            for x in [slot.min.x, slot.max.x] {
                for z in [slot.min.z, slot.max.z] {
                    let offset =
                        slot.pose.transform_point(Vec3::new(x, slot.min.y, z)) - self.anchor;
                    // A cross product with the unit normal gives the in-plane length.
                    let distance_squared = offset.cross(normal).length_squared();
                    if !distance_squared.is_finite() {
                        return None;
                    }
                    radius_squared = radius_squared.max(distance_squared);
                }
            }
        }
        (radius_squared > 0.0).then(|| radius_squared.sqrt())
    }

    /// The caller applies visibility and island eligibility and supplies ground
    /// distance only where the existing picker permits ground reach.
    pub(crate) fn candidate(
        &self,
        camera: &Camera,
        eye: &GlobalTransform,
        cursor: Vec2,
        deck: Option<(Ray3d, DeckHit)>,
        ground_squared: Option<f32>,
    ) -> Option<Candidate> {
        if !self.anchor.is_finite() {
            return None;
        }
        let hit = if let Some(glyph) = self.glyph {
            if !glyph.min.is_finite() || !glyph.max.is_finite() || glyph.is_empty() {
                return None;
            }
            Self::glyph_outline(glyph, camera, cursor)
        } else {
            let mut slots = self
                .slots
                .iter()
                .flatten()
                .filter(|slot| slot.is_valid())
                .peekable();
            slots.peek()?;
            Self::slot_outline(slots, camera, eye, cursor, deck)
        };
        Some(Candidate {
            id: self.id,
            screen: hit.map(|hit| (hit, eye.translation().distance_squared(self.anchor))),
            ground_squared,
        })
    }

    fn glyph_outline(glyph: Rect, camera: &Camera, cursor: Vec2) -> Option<Outline> {
        let viewport = camera.logical_viewport_rect()?;
        if !viewport.min.is_finite() || !viewport.max.is_finite() || !viewport.contains(cursor) {
            return None;
        }
        let visible = glyph.intersect(viewport);
        if visible.is_empty() {
            return None;
        }
        Some(outline(
            cursor,
            &[
                visible.min.to_array(),
                [visible.min.x, visible.max.y],
                visible.max.to_array(),
                [visible.max.x, visible.min.y],
            ],
        ))
    }

    fn slot_outline<'a>(
        slots: impl Iterator<Item = &'a SlotEnvelope>,
        camera: &Camera,
        eye: &GlobalTransform,
        cursor: Vec2,
        deck: Option<(Ray3d, DeckHit)>,
    ) -> Option<Outline> {
        let viewport = camera.logical_viewport_rect()?;
        if !viewport.min.is_finite()
            || !viewport.max.is_finite()
            || viewport.is_empty()
            || !viewport.contains(cursor)
        {
            return None;
        }
        let view_from_world = eye.affine().inverse();
        let clip_from_view = camera.clip_from_view();
        let occlusion = deck.map(|(ray, hit)| (ray.get_point(hit.distance), ray.direction));

        // Measure each slot independently so the space between slots stays open.
        slots
            .filter_map(|slot| {
                let corners = std::array::from_fn(|index| {
                    let [min, max] = [slot.min, slot.max];
                    let local = Vec3::new(
                        if index & 1 == 0 { min.x } else { max.x },
                        if index & 2 == 0 { min.y } else { max.y },
                        if index & 4 == 0 { min.z } else { max.z },
                    );
                    let world = slot.pose.transform_point(local);
                    ClipPoint {
                        position: clip_from_view
                            * view_from_world.transform_point3(world).extend(1.0),
                        deck_distance: occlusion
                            .map_or(0.0, |(hit, direction)| (hit - world).dot(*direction)),
                    }
                });
                let projected = project_slot(corners, viewport);
                let first = *projected.first()?;
                let hit = outline(cursor, &projected);
                // A clipped edge can contain repeated points but have no area.
                // Only a valid silhouette contains its own first vertex.
                (hit != Outline::Outside || gt_select::hits_outline(first, &projected, 0.0))
                    .then_some(hit)
            })
            .min()
    }
}

#[derive(Clone, Copy)]
struct ClipPoint {
    position: Vec4,
    deck_distance: f32,
}

impl ClipPoint {
    fn near_distance(self) -> f32 {
        // Bevy's reverse-Z near plane is z = w in clip space.
        self.position.w - self.position.z
    }

    fn project(self, viewport: Rect) -> Option<[f32; 2]> {
        if self.position.w <= 0.0 || self.position.z < 0.0 {
            return None;
        }
        let ndc = Vec2::new(self.position.x, self.position.y) / self.position.w;
        let uv = (ndc * Vec2::new(1.0, -1.0) + Vec2::ONE) * 0.5;
        let pixel = viewport.min + uv * viewport.size();
        pixel.is_finite().then_some(pixel.to_array())
    }
}

fn project_slot(corners: [ClipPoint; 8], viewport: Rect) -> Vec<[f32; 2]> {
    let planes: [fn(ClipPoint) -> f32; 6] = [
        ClipPoint::near_distance,
        |point| point.deck_distance,
        |point| point.position.w + point.position.x,
        |point| point.position.w - point.position.x,
        |point| point.position.w + point.position.y,
        |point| point.position.w - point.position.y,
    ];
    if corners
        .iter()
        .any(|point| !point.position.is_finite() || !point.deck_distance.is_finite())
        || planes
            .iter()
            .any(|plane| corners.iter().all(|&point| plane(point) < 0.0))
    {
        return Vec::new();
    }
    if planes
        .iter()
        .all(|plane| corners.iter().all(|&point| plane(point) >= 0.0))
    {
        return corners
            .into_iter()
            .filter_map(|point| point.project(viewport))
            .collect();
    }

    // Clip before dividing by w so only visible geometry contributes an outline.
    const FACES: [[usize; 4]; 6] = [
        [0, 1, 3, 2],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [0, 2, 6, 4],
        [1, 3, 7, 5],
    ];
    let mut projected = Vec::new();
    for face in FACES {
        let face = face.map(|index| corners[index]);
        let mut clipped = clip_face(&face, planes[0]);
        for &plane in &planes[1..] {
            clipped = clip_face(&clipped, plane);
        }
        projected.extend(
            clipped
                .into_iter()
                .filter_map(|point| point.project(viewport)),
        );
    }
    projected
}

fn clip_face(face: &[ClipPoint], distance: impl Fn(ClipPoint) -> f32) -> Vec<ClipPoint> {
    let mut clipped = Vec::new();
    for (&start, &end) in face.iter().zip(face.iter().cycle().skip(1)) {
        let from = distance(start);
        let to = distance(end);
        if from >= 0.0 {
            clipped.push(start);
        }
        if (from >= 0.0) != (to >= 0.0) {
            let fraction = from / (from - to);
            clipped.push(ClipPoint {
                position: start.position.lerp(end.position, fraction),
                deck_distance: start.deck_distance
                    + (end.deck_distance - start.deck_distance) * fraction,
            });
        }
    }
    clipped
}

#[cfg(test)]
mod tests {
    use af_sim::IslandId;
    use bevy::camera::{CameraProjection, RenderTargetInfo, Viewport};

    use super::*;
    use crate::{
        pick::{DeckSurface, ray_to_deck},
        select::pick,
    };

    const HAND: SquadId = SquadId(7);

    fn camera(scale: f32) -> Camera {
        let size = UVec2::new(1280, 720) * scale as u32;
        let mut lens = PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_2,
            near: 0.1,
            ..default()
        };
        lens.update(size.x as f32, size.y as f32);
        let mut camera = Camera::default();
        camera.computed.clip_from_view = lens.get_clip_from_view();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: size,
            scale_factor: scale,
        });
        camera
    }

    fn shell(pose: Transform) -> SlotEnvelope {
        SlotEnvelope {
            pose,
            min: Vec3::new(-0.25, 0.0, -0.25),
            max: Vec3::new(0.25, 1.65, 0.25),
        }
    }

    fn single(id: SquadId, pose: Transform) -> SquadPick {
        SquadPick {
            id,
            anchor: pose.translation,
            slots: [Some(shell(pose)), None, None, None, None],
            glyph: None,
        }
    }

    fn glyph(bounds: Rect) -> SquadPick {
        SquadPick {
            id: HAND,
            anchor: Vec3::new(0.0, 0.0, -300.0),
            slots: [None; 5],
            glyph: Some(bounds),
        }
    }

    #[test]
    fn soldiers_camera_footprint_encloses_outside_boots_on_rotated_and_leaning_decks() {
        let offsets = [
            Vec3::ZERO,
            Vec3::new(-0.6, 0.0, -0.6),
            Vec3::new(0.6, 0.0, -0.6),
            Vec3::new(-0.6, 0.0, 0.6),
            Vec3::new(0.6, 0.0, 0.6),
        ];
        for lean in [0.0, 3.0_f32.to_radians()] {
            let deck = Transform::from_xyz(8.0, 12.0, -10.0)
                .with_rotation(Quat::from_rotation_y(0.7) * Quat::from_rotation_x(lean));
            let centre = Vec3::new(2.0, 0.0, -1.0);
            let hand = SquadPick {
                id: HAND,
                anchor: deck.transform_point(centre),
                slots: offsets.map(|offset| {
                    let sole = deck.transform_point(centre + offset + Vec3::Y * 0.4);
                    Some(shell(
                        Transform::from_translation(sole).with_rotation(deck.rotation),
                    ))
                }),
                glyph: None,
            };

            let radius = hand.footprint_radius(deck.rotation * Vec3::Y).unwrap();
            let outer_boot = 0.85_f32.hypot(0.85);
            assert!((radius - outer_boot).abs() < 1e-5, "{lean} rad: {radius}");
        }
    }

    #[test]
    fn soldiers_camera_footprint_uses_transformed_bases_and_shrinks_after_a_loss() {
        let mut hand = single(HAND, Transform::IDENTITY);
        let tilt = std::f32::consts::FRAC_PI_6;
        hand.slots[4] = Some(SlotEnvelope {
            pose: Transform::from_xyz(2.0, 0.0, 0.6)
                .with_rotation(Quat::from_rotation_z(-tilt))
                .with_scale(Vec3::new(2.0, 1.5, 3.0)),
            min: Vec3::new(-0.5, 0.2, -0.1),
            max: Vec3::new(0.25, 1.65, 0.3),
        });
        // The negative Z rotation mixes scaled base X and Y, while Z only
        // receives the slot's scale and translation.
        let far_x = 2.0 + (0.25 * 2.0) * tilt.cos() + (0.2 * 1.5) * tilt.sin();
        let far_z = 0.6 + 0.3 * 3.0;
        let expected = far_x.hypot(far_z);
        let radius = hand.footprint_radius(Vec3::Y).unwrap();
        assert!((radius - expected).abs() < 1e-5, "{radius} vs {expected}");

        hand.slots[4] = None;
        let radius = hand.footprint_radius(Vec3::Y).unwrap();
        assert!((radius - 0.25_f32.hypot(0.25)).abs() < 1e-5);

        hand.slots[0] = None;
        assert_eq!(hand.footprint_radius(Vec3::Y), None);
    }

    #[test]
    fn soldiers_camera_footprint_falls_back_when_a_living_base_is_invalid() {
        let mut hand = single(HAND, Transform::IDENTITY);
        for normal in [
            Vec3::ZERO,
            Vec3::splat(f32::NAN),
            Vec3::splat(f32::INFINITY),
        ] {
            assert_eq!(hand.footprint_radius(normal), None);
        }
        hand.anchor = Vec3::splat(f32::NAN);
        assert_eq!(hand.footprint_radius(Vec3::Y), None);
        hand.anchor = Vec3::ZERO;

        let valid = shell(Transform::IDENTITY);
        for invalid in [
            SlotEnvelope {
                min: valid.max,
                ..valid
            },
            SlotEnvelope {
                max: Vec3::splat(f32::INFINITY),
                ..valid
            },
            shell(Transform::from_xyz(f32::NAN, 0.0, 0.0)),
            shell(Transform::from_scale(Vec3::new(0.0, 1.0, 1.0))),
            shell(Transform::from_rotation(Quat::from_xyzw(
                0.0, 0.0, 0.0, 0.0,
            ))),
            shell(Transform::from_xyz(f32::MAX, 0.0, 0.0)),
        ] {
            hand.slots[4] = Some(invalid);
            assert_eq!(hand.footprint_radius(Vec3::Y), None);
        }
    }

    #[test]
    fn soldiers_camera_glyph_uses_its_logical_bounds_and_existing_slack() {
        let eye = GlobalTransform::IDENTITY;
        let bounds = Rect::new(200.0, 100.0, 237.0, 115.0);
        let mut hand = glyph(bounds);
        assert_eq!(hand.footprint_radius(Vec3::Y), None);
        // The visible glyph takes precedence even if cached slot poses remain.
        hand.slots[0] = Some(shell(Transform::from_translation(hand.anchor)));
        assert_eq!(hand.footprint_radius(Vec3::Y), None);
        let edge = Vec2::new(bounds.max.x, bounds.center().y);

        for scale in [1.0, 2.0] {
            let camera = camera(scale);
            for (cursor, hit, expected) in [
                (bounds.center(), Outline::Direct, Some(HAND)),
                (edge, Outline::Direct, Some(HAND)),
                (edge + Vec2::X * 10.0, Outline::Near, Some(HAND)),
                (edge + Vec2::X * 10.25, Outline::Outside, None),
            ] {
                let candidate = hand.candidate(&camera, &eye, cursor, None, None).unwrap();
                assert_eq!(candidate.screen.unwrap().0, hit);
                assert_eq!(
                    pick(std::iter::once(candidate)),
                    expected,
                    "{scale}x at {cursor}"
                );
            }
        }
    }

    #[test]
    fn soldiers_camera_glyph_clips_to_the_logical_viewport() {
        let eye = GlobalTransform::IDENTITY;
        let across = glyph(Rect::new(25.0, 50.0, 60.0, 70.0));
        let clipped = glyph(Rect::new(25.0, 50.0, 40.0, 70.0));

        for scale in [1.0, 2.0] {
            let mut camera = camera(scale);
            camera.viewport = Some(Viewport {
                physical_position: UVec2::new(40, 24) * scale as u32,
                physical_size: UVec2::new(400, 240) * scale as u32,
                ..default()
            });
            for (hand, x, ground_squared, expected) in [
                (&across, 40.0, None, Some(HAND)),
                (&across, 39.0, None, None),
                (&clipped, 41.0, None, None),
                (&clipped, 41.0, Some(9.0), Some(HAND)),
                (&clipped, 41.0, Some(9.1), None),
            ] {
                let candidates = hand
                    .candidate(&camera, &eye, Vec2::new(x, 60.0), None, ground_squared)
                    .into_iter();
                assert_eq!(pick(candidates), expected, "{scale}x at x={x}");
            }
        }
    }

    #[test]
    fn soldiers_camera_invalid_glyph_bounds_cannot_create_a_candidate() {
        let eye = GlobalTransform::IDENTITY;
        let max = Vec2::new(237.0, 115.0);

        for scale in [1.0, 2.0] {
            let camera = camera(scale);
            for min in [
                Vec2::new(238.0, 100.0),
                Vec2::new(200.0, 115.0),
                Vec2::new(f32::NAN, 100.0),
                Vec2::new(200.0, f32::NEG_INFINITY),
            ] {
                let hand = glyph(Rect { min, max });
                let candidate = hand.candidate(&camera, &eye, max, None, Some(0.0));
                assert!(candidate.is_none(), "{scale}x with minimum {min}");
                assert_eq!(pick(candidate.into_iter()), None);
            }
        }
    }

    #[test]
    fn soldiers_camera_overlapping_glyphs_use_hand_distance_then_id() {
        let eye = GlobalTransform::IDENTITY;
        let cursor = Vec2::new(211.0, 108.0);
        let mut farther = glyph(Rect::new(200.0, 100.0, 237.0, 115.0));
        farther.anchor.z = -400.0;
        let other_id = SquadId(8);
        let nearer = SquadPick {
            id: other_id,
            ..glyph(Rect::new(209.0, 105.0, 249.0, 122.0))
        };

        for scale in [1.0, 2.0] {
            let camera = camera(scale);
            let candidate = |hand: &SquadPick| hand.candidate(&camera, &eye, cursor, None, None);
            let tied = SquadPick {
                id: HAND,
                anchor: nearer.anchor,
                ..farther
            };
            assert_eq!(
                pick([&farther, &nearer].into_iter().filter_map(candidate)),
                Some(other_id)
            );
            assert_eq!(
                pick([&nearer, &tied].into_iter().filter_map(candidate)),
                Some(HAND)
            );
        }
    }

    #[test]
    fn soldiers_camera_each_slot_picks_the_same_hand_at_both_dpi_scales() {
        let support = Transform::from_xyz(0.0, 0.0, -5.0)
            .with_rotation(Quat::from_rotation_x(3.0_f32.to_radians()));
        let slots = [
            Vec3::ZERO,
            Vec3::new(-0.6, 0.0, -0.6),
            Vec3::new(0.6, 0.0, -0.6),
            Vec3::new(-0.6, 0.0, 0.6),
            Vec3::new(0.6, 0.0, 0.6),
        ];
        let hand = SquadPick {
            id: HAND,
            anchor: support.translation,
            slots: slots.map(|at| {
                Some(shell(
                    Transform::from_translation(support.transform_point(at))
                        .with_rotation(support.rotation),
                ))
            }),
            glyph: None,
        };

        for scale in [1.0, 2.0] {
            let camera = camera(scale);
            for eye_at in [Vec3::new(0.0, 2.5, 0.0), Vec3::new(5.0, 2.5, -5.0)] {
                let eye = GlobalTransform::from(
                    Transform::from_translation(eye_at)
                        .looking_at(support.translation + Vec3::Y * 0.825, Vec3::Y),
                );
                for at in slots {
                    let boot = support.transform_point(at + Vec3::Y * 0.05);
                    let cursor = camera.world_to_viewport(&eye, boot).unwrap();
                    let candidate = hand.candidate(&camera, &eye, cursor, None, None).unwrap();
                    assert_eq!(candidate.screen.unwrap().0, Outline::Direct);
                    assert_eq!(pick(std::iter::once(candidate)), Some(HAND));
                }
            }
        }
    }

    #[test]
    fn soldiers_camera_slot_gaps_keep_the_existing_logical_pixel_slack() {
        let eye = GlobalTransform::IDENTITY;
        let mut hand = single(HAND, Transform::from_xyz(-0.6, 0.0, -5.0));
        hand.slots[4] = Some(shell(Transform::from_xyz(0.6, 0.0, -5.0)));
        let point = Vec3::new(-0.35, 0.825, -5.25);
        for scale in [1.0, 2.0] {
            let camera = camera(scale);
            let edge = camera.world_to_viewport(&eye, point).unwrap();
            for (gap, hit, expected) in [
                (9.75, Outline::Near, Some(HAND)),
                (10.25, Outline::Outside, None),
            ] {
                let cursor = edge + Vec2::X * gap;
                let candidate = hand.candidate(&camera, &eye, cursor, None, None).unwrap();
                assert_eq!(candidate.screen.unwrap().0, hit);
                assert_eq!(pick(std::iter::once(candidate)), expected);
            }
        }

        hand.slots[0] = None;
        let camera = camera(1.0);
        for (x, expected) in [(-0.6, None), (0.6, Some(HAND))] {
            let cursor = camera
                .world_to_viewport(&eye, Vec3::new(x, 0.825, -5.0))
                .unwrap();
            let candidate = hand.candidate(&camera, &eye, cursor, None, None).unwrap();
            assert_eq!(pick(std::iter::once(candidate)), expected);
        }
    }

    #[test]
    fn soldiers_camera_keeps_the_visible_slice_of_a_slot_crossing_the_near_plane() {
        let camera = camera(1.0);
        let eye = GlobalTransform::IDENTITY;
        let hand = single(HAND, Transform::from_xyz(0.0, 0.0, -0.2));
        let outside_far_face = Vec3::new(0.195, 0.08, -0.3);
        let cursor = camera.world_to_viewport(&eye, outside_far_face).unwrap();
        let candidate = hand.candidate(&camera, &eye, cursor, None, None).unwrap();
        assert_eq!(candidate.screen.unwrap().0, Outline::Direct);

        let behind = single(HAND, Transform::from_xyz(0.0, 0.0, 0.6));
        let candidate = behind.candidate(&camera, &eye, cursor, None, None).unwrap();
        assert!(candidate.screen.is_none());
    }

    #[test]
    fn soldiers_camera_deck_hit_clips_the_slot_outline() {
        let camera = camera(1.0);
        let eye = GlobalTransform::from(
            Transform::from_xyz(0.0, 5.0, 0.0).looking_at(Vec3::ZERO, Vec3::NEG_Z),
        );
        let deck = DeckSurface {
            island: IslandId(0),
            centre: Vec2::ZERO,
            half: Vec2::ONE,
        };
        let deck_pose = Transform::IDENTITY;
        let cursor = camera.world_to_viewport(&eye, Vec3::ZERO).unwrap();
        let ray = camera.viewport_to_world(&eye, cursor).unwrap();
        let hit = ray_to_deck(ray, std::iter::once((&deck, &deck_pose))).unwrap();
        let deck = Some((ray, hit));
        let across = single(HAND, Transform::from_xyz(0.0, -1.0, 0.0));
        let submerged = single(SquadId(8), Transform::from_xyz(0.0, -2.0, 0.0));

        let visible = across.candidate(&camera, &eye, cursor, deck, None).unwrap();
        let hidden = submerged
            .candidate(&camera, &eye, cursor, deck, None)
            .unwrap();
        assert_eq!(visible.screen.unwrap().0, Outline::Direct);
        assert!(hidden.screen.is_none());
        assert_eq!(pick([hidden, visible].into_iter()), Some(HAND));
    }

    #[test]
    fn soldiers_camera_preserves_screen_ground_and_anchor_ranking() {
        let camera = camera(1.0);
        let eye = GlobalTransform::IDENTITY;
        let mut hand = single(HAND, Transform::from_xyz(0.0, 0.0, -5.0));
        let cursor = camera
            .world_to_viewport(&eye, hand.anchor + Vec3::Y)
            .unwrap();
        let other = single(SquadId(8), Transform::from_xyz(0.0, 0.0, -5.0));
        let candidates = [&other, &hand]
            .into_iter()
            .filter_map(|hand| hand.candidate(&camera, &eye, cursor, None, None));
        assert_eq!(pick(candidates), Some(HAND));

        let off_cursor = single(SquadId(9), Transform::from_xyz(2.0, 0.0, -4.0));
        let ground = off_cursor
            .candidate(&camera, &eye, cursor, None, Some(0.0))
            .unwrap();
        let outline = hand.candidate(&camera, &eye, cursor, None, None).unwrap();
        assert_eq!(pick([ground, outline].into_iter()), Some(HAND));

        // The Hand anchor breaks a silhouette tie even when both slots overlap.
        hand.anchor.z -= 1.0;
        let candidates = [&hand, &other]
            .into_iter()
            .filter_map(|hand| hand.candidate(&camera, &eye, cursor, None, Some(0.0)));
        assert_eq!(pick(candidates), Some(other.id));

        let sky = Vec2::ZERO;
        for (ground_squared, expected) in [(9.0, Some(HAND)), (9.1, None)] {
            let candidate = hand
                .candidate(&camera, &eye, sky, None, Some(ground_squared))
                .unwrap();
            assert_eq!(pick(std::iter::once(candidate)), expected);
        }

        hand.slots[0] = None;
        assert!(
            hand.candidate(&camera, &eye, cursor, None, Some(0.0))
                .is_none()
        );
    }

    #[test]
    fn soldiers_camera_invalid_envelopes_cannot_create_a_ground_only_hand() {
        let camera = camera(1.0);
        let eye = GlobalTransform::IDENTITY;
        let pose = Transform::from_xyz(0.0, 0.0, -5.0);
        let valid = shell(pose);
        let mut hand = single(HAND, pose);
        for invalid in [
            SlotEnvelope {
                min: valid.max,
                ..valid
            },
            SlotEnvelope {
                min: Vec3::splat(f32::NEG_INFINITY),
                ..valid
            },
            SlotEnvelope {
                max: Vec3::splat(f32::INFINITY),
                ..valid
            },
            SlotEnvelope {
                min: Vec3::splat(f32::NAN),
                ..valid
            },
            shell(Transform::from_xyz(f32::NAN, 0.0, -5.0)),
        ] {
            hand.slots[0] = Some(invalid);
            assert!(
                hand.candidate(&camera, &eye, Vec2::ZERO, None, Some(0.0))
                    .is_none()
            );
        }

        hand.slots[4] = Some(valid);
        let candidate = hand
            .candidate(&camera, &eye, Vec2::ZERO, None, Some(0.0))
            .unwrap();
        assert_eq!(pick(std::iter::once(candidate)), Some(HAND));

        hand.anchor.x = f32::NAN;
        assert!(
            hand.candidate(&camera, &eye, Vec2::ZERO, None, Some(0.0))
                .is_none()
        );
    }
}
