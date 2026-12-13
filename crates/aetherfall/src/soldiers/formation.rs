//! Support-local formation geometry for a Hand's five visual slots.

use af_sim::SectionId;
use bevy::{
    math::{Quat, Vec2, Vec3},
    prelude::Transform,
};

const CORNER_OFFSET_M: f32 = 0.60;
// Slot zero is the centre. Spend slots from the end without reflowing survivors.
const SLOT_OFFSETS: [Vec2; 5] = [
    Vec2::ZERO,
    Vec2::new(-1.0, -1.0),
    Vec2::new(1.0, -1.0),
    Vec2::new(-1.0, 1.0),
    Vec2::new(1.0, 1.0),
];

/// A finite section top face. Local coordinates are X and Z in metres from
/// the centre of the unscaled section root, with local Y at the deck surface.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SupportPose {
    origin: Vec3,
    rotation: Quat,
    half: Vec2,
}

/// A visible Hand's centre in its section's local X/Z coordinates, in metres.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FormationSample {
    pub section: SectionId,
    pub local: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SlotPose {
    /// Nominal sole origin in support space, before individual foot placement.
    pub local: Vec2,
    pub world: Transform,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FormationPose {
    /// Array indices are stable slot IDs, including after a casualty.
    pub slots: [SlotPose; SLOT_OFFSETS.len()],
    /// Accepted support-local displacement for one completed simulation tick.
    pub travel: Vec2,
}

impl SupportPose {
    /// Use the rendered section root and its DeckSurface half extents.
    pub(crate) fn new(deck: &Transform, half: Vec2) -> Option<Self> {
        (half.is_finite()
            && half.min_element() > 0.0
            && deck.translation.is_finite()
            && deck.rotation.is_normalized()
            && deck.scale == Vec3::ONE)
            .then_some(Self {
                origin: deck.translation,
                rotation: deck.rotation,
                half,
            })
    }

    pub(crate) fn contains(&self, local: Vec2) -> bool {
        local.abs().cmple(self.half).all()
    }

    pub(crate) fn world_point(&self, local: Vec2) -> Vec3 {
        self.origin + self.rotation * Vec3::new(local.x, 0.0, local.y)
    }

    /// Sample against the rendered pose of `current.section`. Pass `None` for
    /// `previous` if the immediately preceding sample was absent or concealed.
    /// Teleports explicitly restart interpolation, including within a section.
    pub(crate) fn sample_slots(
        &self,
        previous: Option<FormationSample>,
        current: FormationSample,
        teleported: bool,
        alpha: f32,
        resting_facing: Vec2,
    ) -> Option<FormationPose> {
        let previous = match previous {
            Some(previous) if previous.section == current.section && !teleported => previous.local,
            _ => current.local,
        };
        self.place_slots(previous, current.local, alpha, resting_facing)
    }

    /// Place slots from an already continuous pair in this support's local axes.
    /// At rest, use a visible target direction or the last facing in local space.
    pub(crate) fn place_slots(
        &self,
        previous: Vec2,
        current: Vec2,
        alpha: f32,
        resting_facing: Vec2,
    ) -> Option<FormationPose> {
        if !previous.is_finite() || !current.is_finite() || !alpha.is_finite() {
            return None;
        }
        let centre = previous.lerp_monotonic(current, alpha.clamp(0.0, 1.0));
        if !self.contains(centre) {
            return None;
        }

        // Compress each axis independently. Within half a corner offset of the
        // rim, inset the visual centre enough to keep both rows distinct.
        let max_spread = self.half.min(Vec2::splat(CORNER_OFFSET_M));
        let centre_limit = self.half - max_spread * 0.5;
        let centre = centre.clamp(-centre_limit, centre_limit);
        let spread = (self.half - centre.abs()).min(max_spread);

        let travel = current - previous;
        let facing = travel
            .try_normalize()
            .or_else(|| resting_facing.try_normalize())
            .unwrap_or(Vec2::Y);
        let yaw = Quat::from_rotation_y(facing.x.atan2(facing.y));
        let rotation = self.rotation * yaw;
        let slots = SLOT_OFFSETS.map(|offset| {
            let local = (centre + offset * spread).clamp(-self.half, self.half);
            let world =
                Transform::from_translation(self.world_point(local)).with_rotation(rotation);
            SlotPose { local, world }
        });
        Some(FormationPose { slots, travel })
    }
}

#[cfg(test)]
mod tests {
    use af_sim::IslandId;

    use super::*;
    use crate::pick::DeckSurface;

    fn flat(half: Vec2) -> SupportPose {
        SupportPose::new(&Transform::IDENTITY, half).unwrap()
    }

    fn still(support: &SupportPose, centre: Vec2) -> FormationPose {
        support.place_slots(centre, centre, 0.5, Vec2::Y).unwrap()
    }

    fn assert_distinct_and_supported(support: &SupportPose, formation: &FormationPose) {
        for (index, slot) in formation.slots.iter().enumerate() {
            assert!(support.contains(slot.local));
            assert!(slot.world.translation.is_finite());
            for earlier in &formation.slots[..index] {
                assert_ne!(earlier.local, slot.local);
            }
        }
    }

    fn assert_interior_formation(
        formation: &FormationPose,
        deck: &Transform,
        centre: Vec2,
        facing: Vec3,
    ) {
        for (slot, offset) in formation.slots.iter().zip(SLOT_OFFSETS) {
            let local = centre + offset * CORNER_OFFSET_M;
            assert_eq!(slot.local, local);
            let expected = deck.transform_point(Vec3::new(local.x, 0.0, local.y));
            assert!(slot.world.translation.abs_diff_eq(expected, 1e-6));
            assert!((slot.world.rotation * Vec3::Z).abs_diff_eq(deck.rotation * facing, 1e-6));
        }
    }

    #[test]
    fn soldiers_motion_places_five_stable_slots_in_a_two_metre_cell() {
        let support = flat(Vec2::ONE);
        let formation = still(&support, Vec2::ZERO);
        assert_eq!(
            formation.slots.map(|slot| slot.local),
            [
                Vec2::ZERO,
                Vec2::new(-0.6, -0.6),
                Vec2::new(0.6, -0.6),
                Vec2::new(-0.6, 0.6),
                Vec2::new(0.6, 0.6),
            ]
        );
        assert_eq!(formation.slots, still(&support, Vec2::ZERO).slots);
        assert_distinct_and_supported(&support, &formation);
    }

    #[test]
    fn soldiers_motion_compresses_inward_and_opens_up_again_away_from_a_rim() {
        let support = flat(Vec2::ONE);
        let rim = still(&support, Vec2::ONE);
        assert_distinct_and_supported(&support, &rim);
        assert!(rim.slots[0].local.abs_diff_eq(Vec2::splat(0.7), 1e-6));
        assert!(rim.slots[1].local.abs_diff_eq(Vec2::splat(0.4), 1e-6));
        assert_eq!(rim.slots[4].local, Vec2::ONE);

        let halfway_in = still(&support, Vec2::new(0.5, 0.0));
        assert_eq!(halfway_in.slots[0].local, Vec2::new(0.5, 0.0));
        assert_eq!(halfway_in.slots[1].local, Vec2::new(0.0, -0.6));
        assert_eq!(halfway_in.slots[4].local, Vec2::new(1.0, 0.6));
        let interior = still(&support, Vec2::ZERO);
        assert_eq!(interior.slots[1].local, Vec2::new(-0.6, -0.6));
        assert_eq!(interior.slots[4].local, Vec2::new(0.6, 0.6));
    }

    #[test]
    fn soldiers_motion_keeps_distinct_slots_on_a_narrow_face() {
        let support = flat(Vec2::new(0.2, 1.0));
        let formation = still(&support, Vec2::new(0.2, 0.0));
        assert_distinct_and_supported(&support, &formation);
        assert_eq!(formation.slots[1].local.y, -0.6);
        assert_eq!(formation.slots[4].local.y, 0.6);
        assert!(formation.slots[4].local.x - formation.slots[1].local.x <= 0.4);
    }

    #[test]
    fn soldiers_motion_rejects_an_unsupported_centre_or_invalid_face() {
        let support = flat(Vec2::ONE);
        let beyond_edge = Vec2::new(0.0, 1.01);
        assert!(
            support
                .place_slots(beyond_edge, beyond_edge, 0.5, Vec2::Y)
                .is_none()
        );
        assert!(
            support
                .place_slots(Vec2::ZERO, Vec2::NAN, 1.0, Vec2::Y)
                .is_none()
        );
        assert!(SupportPose::new(&Transform::IDENTITY, Vec2::new(1.0, 0.0)).is_none());
    }

    #[test]
    fn soldiers_motion_follows_a_three_degree_lean_and_descent_without_travel() {
        let deck = DeckSurface {
            island: IslandId(0),
            centre: Vec2::ZERO,
            half: Vec2::splat(4.0),
        };
        let origin = Vec3::new(100.0, 340.0, 205.0);
        let flat = Transform::from_translation(origin);
        let lowered = Transform::from_translation(origin - Vec3::Y * 7.0)
            .with_rotation(Quat::from_rotation_x(3.0_f32.to_radians()));
        let sample = FormationSample {
            section: SectionId(3),
            local: Vec2::new(-0.4, 1.0),
        };
        let before = SupportPose::new(&flat, deck.half)
            .unwrap()
            .sample_slots(None, sample, false, 0.1, Vec2::Y)
            .unwrap();
        let after = SupportPose::new(&lowered, deck.half)
            .unwrap()
            .sample_slots(Some(sample), sample, false, 0.1, Vec2::Y)
            .unwrap();

        assert_eq!(after.travel, Vec2::ZERO);
        for (before, after) in before.slots.into_iter().zip(after.slots) {
            assert_eq!(before.local, after.local);
            let at = after.world.translation;
            assert!((at.y - deck.height_at(&lowered, at.x, at.z).unwrap()).abs() < 1e-4);
            assert!((after.world.rotation * Vec3::Y).abs_diff_eq(lowered.rotation * Vec3::Y, 1e-6));
        }
        assert_interior_formation(&after, &lowered, sample.local, Vec3::Z);
    }

    #[test]
    fn soldiers_motion_interpolates_in_support_space_and_faces_travel() {
        let earlier_deck = Transform::from_xyz(8.0, 27.0, -3.0);
        let deck = Transform::from_xyz(1.0, 20.0, -3.0)
            .with_rotation(Quat::from_rotation_x(3.0_f32.to_radians()));
        let support = SupportPose::new(&deck, Vec2::splat(4.0)).unwrap();
        let previous = FormationSample {
            section: SectionId(3),
            local: Vec2::new(-1.0, 0.5),
        };
        let current = FormationSample {
            local: Vec2::new(1.0, 0.5),
            ..previous
        };
        let before = SupportPose::new(&earlier_deck, Vec2::splat(4.0))
            .unwrap()
            .sample_slots(None, previous, false, 0.0, Vec2::NEG_Y)
            .unwrap();
        let formation = support
            .sample_slots(Some(previous), current, false, 0.25, Vec2::NEG_Y)
            .unwrap();

        assert_eq!(formation.travel, Vec2::new(2.0, 0.0));
        assert!(formation.slots[0].world.translation.x < before.slots[0].world.translation.x);
        assert_interior_formation(&formation, &deck, Vec2::new(-0.5, 0.5), Vec3::X);
    }

    #[test]
    fn soldiers_motion_snaps_all_slots_on_first_sight_reveal_support_change_or_teleport() {
        let deck = Transform::from_xyz(6.0, 20.0, -3.0)
            .with_rotation(Quat::from_rotation_x(3.0_f32.to_radians()));
        let support = SupportPose::new(&deck, Vec2::splat(4.0)).unwrap();
        let current = FormationSample {
            section: SectionId(3),
            local: Vec2::new(1.0, 0.5),
        };
        let previous = FormationSample {
            local: Vec2::new(-1.0, 0.5),
            ..current
        };
        let other_section = FormationSample {
            section: SectionId(4),
            ..previous
        };

        for (previous, teleported) in [
            (None, false), // First sight or reveal after a missing sample.
            (Some(other_section), false),
            (Some(previous), true),
        ] {
            for alpha in [0.0, 0.5, 1.0] {
                let formation = support
                    .sample_slots(previous, current, teleported, alpha, Vec2::NEG_Y)
                    .unwrap();
                assert_eq!(formation.travel, Vec2::ZERO);
                assert_interior_formation(&formation, &deck, current.local, Vec3::NEG_Z);
            }
        }
    }
}
