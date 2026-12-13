//! Screen-space detail and render admission for a whole Hand.

use af_sim::SquadId;
use bevy::{
    math::Vec3,
    prelude::{Camera, GlobalTransform},
};

const HIGH_ENTER_PX: f32 = 160.0;
const HIGH_KEEP_PX: f32 = 130.0;
const MEDIUM_ENTER_PX: f32 = 18.0;
const MEDIUM_KEEP_PX: f32 = 13.0;
const FOREGROUND_SLOTS: u32 = 5;

/// Project the nominal standing sole and crown on the rendered support pose.
/// Use the shared standing height and apply Hand visibility and viewport culling separately.
pub(super) fn projected_height_px(
    camera: &Camera,
    eye: &GlobalTransform,
    foot: Vec3,
    head: Vec3,
) -> Option<f32> {
    let viewport = camera.physical_viewport_size()?;
    if viewport.x == 0 || viewport.y == 0 {
        return None;
    }
    let foot = camera.world_to_ndc(eye, foot)?;
    let head = camera.world_to_ndc(eye, head)?;
    if !(0.0..=1.0).contains(&foot.z) || !(0.0..=1.0).contains(&head.z) {
        return None;
    }

    let span_px = (head - foot).truncate() * viewport.as_vec2() * 0.5;
    let height = span_px.length();
    height.is_finite().then_some(height)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum LodTier {
    #[default]
    Marker,
    Medium,
    High,
}

impl LodTier {
    fn at_height(self, height_px: f32) -> Self {
        let height_px = valid_height(height_px);
        if height_px >= HIGH_ENTER_PX || (self == Self::High && height_px >= HIGH_KEEP_PX) {
            Self::High
        } else if height_px >= MEDIUM_ENTER_PX
            || (self >= Self::Medium && height_px >= MEDIUM_KEEP_PX)
        {
            Self::Medium
        } else {
            Self::Marker
        }
    }
}

fn valid_height(height_px: f32) -> f32 {
    if height_px.is_finite() && height_px > 0.0 {
        height_px
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct SkinUsage {
    pub(super) high: u32,
    pub(super) medium: u32,
}

impl SkinUsage {
    fn for_tier(tier: LodTier, count: u32) -> Self {
        match tier {
            LodTier::High => Self {
                high: count,
                medium: 0,
            },
            LodTier::Medium => Self {
                high: 0,
                medium: count,
            },
            LodTier::Marker => Self::default(),
        }
    }
}

/// Measured render limits and triangle costs per skin of the chosen assets.
#[derive(Clone, Copy, Debug)]
pub(super) struct SkinBudget {
    pub(super) max_skins: SkinUsage,
    pub(super) max_triangles: u64,
    pub(super) high_triangles_per_skin: u32,
    pub(super) medium_triangles_per_skin: u32,
}

impl SkinBudget {
    /// Also use this at spawn time with actual occupancy, including the old
    /// rig until its replacement is ready and every spawn already in flight.
    pub(super) fn try_allocate(
        self,
        used: SkinUsage,
        tier: LodTier,
        count: u32,
    ) -> Option<SkinUsage> {
        let add = SkinUsage::for_tier(tier, count);
        let high = used.high.checked_add(add.high)?;
        let medium = used.medium.checked_add(add.medium)?;
        if high > self.max_skins.high || medium > self.max_skins.medium {
            return None;
        }
        let high_triangles = u64::from(high) * u64::from(self.high_triangles_per_skin);
        let medium_triangles = u64::from(medium) * u64::from(self.medium_triangles_per_skin);
        let triangles_left = self.max_triangles.checked_sub(high_triangles)?;
        (medium_triangles <= triangles_left).then_some(SkinUsage { high, medium })
    }

    fn allocate_best(self, used: &mut SkinUsage, preferred: LodTier, count: u32) -> LodTier {
        if count == 0 {
            return LodTier::Marker;
        }
        for tier in [LodTier::High, LodTier::Medium] {
            if tier <= preferred
                && let Some(next) = self.try_allocate(*used, tier, count)
            {
                *used = next;
                return tier;
            }
        }
        LodTier::Marker
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct HandCandidate {
    pub(super) squad: SquadId,
    pub(super) selected: bool,
    pub(super) living: u8,
    pub(super) height_px: f32,
    pub(super) previous_preference: LodTier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HandLod {
    pub(super) squad: SquadId,
    /// Feed this tier back into hysteresis next frame, including after budget demotion.
    pub(super) preferred: LodTier,
    pub(super) allocated: LodTier,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct LodPlan {
    /// In allocation order, with exactly one decision per candidate.
    pub(super) hands: Vec<HandLod>,
    /// Length of the prefix to retire before applying the plan.
    pub(super) evict_oldest: usize,
    /// Unspent headroom to preserve when admitting background spawns.
    pub(super) foreground_reserve: SkinUsage,
}

/// Plan one target tier per visible, onscreen Hand (one candidate per SquadId).
/// `occupied` covers skins outside those targets, including in-flight swap overlap
/// and remains that cannot yet retire. Supply evictable remains separately, oldest
/// first, with a stable age tie-break. Confirm actual occupancy before any spawn.
pub(super) fn select_hands(
    budget: SkinBudget,
    occupied: SkinUsage,
    evictable_remains: &[LodTier],
    focused: Option<SquadId>,
    candidates: &[HandCandidate],
) -> LodPlan {
    let mut ranked = candidates.to_vec();
    ranked.sort_unstable_by(|a, b| {
        (Some(b.squad) == focused)
            .cmp(&(Some(a.squad) == focused))
            .then_with(|| b.selected.cmp(&a.selected))
            .then_with(|| valid_height(b.height_px).total_cmp(&valid_height(a.height_px)))
            .then_with(|| a.squad.cmp(&b.squad))
    });

    let mut used = occupied;
    let mut hands = Vec::with_capacity(ranked.len());
    let mut ranked = ranked.into_iter().peekable();
    let mut allocate_hand = |hand: HandCandidate, used: &mut SkinUsage| {
        let preferred = hand.previous_preference.at_height(hand.height_px);
        let allocated = budget.allocate_best(used, preferred, u32::from(hand.living));
        hands.push(HandLod {
            squad: hand.squad,
            preferred,
            allocated,
        });
        allocated
    };

    // The focused Hand spends its share first. Reserve any unused share before
    // admitting the background, or keep room for one future focus at the best fit.
    let mut reserve_tier = LodTier::High;
    let mut reserve_count = FOREGROUND_SLOTS;
    if let Some(hand) = ranked.next_if(|hand| Some(hand.squad) == focused) {
        let allocated = allocate_hand(hand, &mut used);
        if allocated != LodTier::Marker {
            reserve_tier = allocated;
            reserve_count = FOREGROUND_SLOTS.saturating_sub(u32::from(hand.living));
        }
    }
    let reserve_tier = budget.allocate_best(&mut used, reserve_tier, reserve_count);
    let foreground_reserve = SkinUsage::for_tier(reserve_tier, reserve_count);
    for hand in ranked {
        allocate_hand(hand, &mut used);
    }

    let mut evict_oldest = evictable_remains.len();
    for &tier in evictable_remains.iter().rev() {
        let Some(next) = budget.try_allocate(used, tier, 1) else {
            break;
        };
        used = next;
        evict_oldest -= 1;
    }
    LodPlan {
        hands,
        evict_oldest,
        foreground_reserve,
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::{CameraProjection, PerspectiveProjection, RenderTargetInfo};
    use bevy::math::UVec2;

    use super::*;
    use crate::soldier_assets::SHELL_HEIGHT_M;

    fn camera(width: u32, height: u32, scale_factor: f32) -> Camera {
        let mut camera = Camera::default();
        camera.computed.clip_from_view = PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_4,
            aspect_ratio: width as f32 / height as f32,
            ..Default::default()
        }
        .get_clip_from_view();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: UVec2::new(width, height),
            scale_factor,
        });
        camera
    }

    fn height(camera: &Camera, distance: f32) -> Option<f32> {
        let foot = Vec3::new(0.0, 0.0, -distance);
        projected_height_px(
            camera,
            &GlobalTransform::IDENTITY,
            foot,
            foot + Vec3::Y * SHELL_HEIGHT_M,
        )
    }

    fn budget(high: u32, medium: u32, max_triangles: u64) -> SkinBudget {
        SkinBudget {
            max_skins: SkinUsage { high, medium },
            max_triangles,
            high_triangles_per_skin: 80_000,
            medium_triangles_per_skin: 6_000,
        }
    }

    fn hand(id: u32, px: f32) -> HandCandidate {
        HandCandidate {
            squad: SquadId(id),
            selected: false,
            living: 5,
            height_px: px,
            previous_preference: LodTier::Marker,
        }
    }

    #[test]
    fn soldiers_motion_tier_hysteresis_has_inclusive_entry_and_retention() {
        use LodTier::{High, Marker, Medium};

        let mut tier = Marker;
        for (height, expected) in [
            (17.99, Marker),
            (18.0, Medium),
            (13.0, Medium),
            (12.99, Marker),
            (159.99, Medium),
            (160.0, High),
            (130.0, High),
            (129.99, Medium),
            (13.0, Medium),
            (12.99, Marker),
            (160.0, High),
            (0.0, Marker),
            (f32::NAN, Marker),
            (f32::INFINITY, Marker),
        ] {
            tier = tier.at_height(height);
            assert_eq!(tier, expected, "at {height} px");
        }
    }

    #[test]
    fn soldiers_motion_projects_standing_height_at_two_resolutions() {
        use LodTier::{High, Marker, Medium};

        let small = camera(1280, 720, 1.0);
        let large = camera(1920, 1080, 1.0);
        let scaled = camera(1920, 1080, 2.0);
        for (camera, expected) in [(&small, Medium), (&large, High), (&scaled, High)] {
            let near = height(camera, 10.0).unwrap();
            assert_eq!(Marker.at_height(near), expected);
            assert_eq!(High.at_height(near), High);
            assert_eq!(Marker.at_height(height(camera, 300.0).unwrap()), Marker);
            assert!(height(camera, -10.0).is_none());
        }
        assert_eq!(height(&large, 10.0), height(&scaled, 10.0));
        assert_eq!(Marker.at_height(height(&small, 110.0).unwrap()), Marker);
        assert_eq!(Marker.at_height(height(&large, 110.0).unwrap()), Medium);
        assert_eq!(Medium.at_height(height(&small, 110.0).unwrap()), Medium);
    }

    #[test]
    fn soldiers_motion_budget_ranks_focus_selection_height_and_id() {
        use LodTier::{High, Marker, Medium};

        let mut candidates = [
            hand(4, 225.0),
            hand(3, 225.0),
            hand(6, 250.0),
            hand(2, 170.0),
            hand(5, 180.0),
        ];
        candidates[3].selected = true;
        let budget = budget(20, 5, 2_000_000);
        let plan = select_hands(
            budget,
            SkinUsage::default(),
            &[],
            Some(SquadId(5)),
            &candidates,
        );
        let tiers: Vec<_> = plan
            .hands
            .iter()
            .map(|hand| (hand.squad.0, hand.allocated))
            .collect();
        assert_eq!(
            tiers,
            [(5, High), (2, High), (6, High), (3, High), (4, Medium)]
        );
        assert_eq!(plan.hands[4].preferred, High);
        candidates.reverse();
        assert_eq!(
            plan,
            select_hands(
                budget,
                SkinUsage::default(),
                &[],
                Some(SquadId(5)),
                &candidates
            )
        );
        assert_eq!(
            select_hands(budget, SkinUsage::default(), &[], None, &[hand(1, 0.0)]).hands[0]
                .allocated,
            Marker
        );
    }

    #[test]
    fn soldiers_motion_budget_charges_pending_skins_and_evicts_old_remains() {
        use LodTier::{High, Marker, Medium};

        let budget = budget(10, 10, 450_000);
        let occupied = SkinUsage { high: 0, medium: 2 };
        let remains = [High, Medium, Medium];
        let plan = select_hands(
            budget,
            occupied,
            &remains,
            Some(SquadId(1)),
            &[hand(1, 200.0), hand(2, 190.0), hand(3, 180.0)],
        );
        let tiers: Vec<_> = plan.hands.iter().map(|hand| hand.allocated).collect();
        assert_eq!(tiers, [High, Medium, Marker]);
        assert_eq!(plan.evict_oldest, 2);

        let resident = SkinUsage { high: 5, medium: 2 };
        let pending = budget.try_allocate(resident, Medium, 5).unwrap();
        assert_eq!(pending, SkinUsage { high: 5, medium: 7 });
        assert_eq!(budget.try_allocate(pending, High, 1), None);
        assert_eq!(budget.try_allocate(pending, Medium, 2), None);
    }

    #[test]
    fn soldiers_motion_budget_reserves_five_foreground_slots() {
        use LodTier::{High, Medium};

        let candidates = [hand(1, 200.0), hand(2, 190.0), hand(3, 180.0)];
        let budget = budget(10, 10, 860_000);
        let wide = select_hands(budget, SkinUsage::default(), &[], None, &candidates);
        assert_eq!(wide.foreground_reserve, SkinUsage { high: 5, medium: 0 });
        assert_eq!(wide.hands[0].allocated, High);
        assert_eq!(wide.hands[1].allocated, Medium);

        let mut damaged = candidates;
        damaged[2].living = 3;
        let focused = select_hands(
            budget,
            SkinUsage::default(),
            &[],
            Some(SquadId(3)),
            &damaged,
        );
        assert_eq!(focused.foreground_reserve, SkinUsage { high: 2, medium: 0 });
        assert_eq!(focused.hands[0].squad, SquadId(3));
        assert_eq!(focused.hands[0].allocated, High);
        assert_eq!(focused.hands[2].allocated, Medium);
    }

    #[test]
    fn soldiers_motion_budget_stays_bounded_across_repeated_zoom_sweeps() {
        use LodTier::{High, Marker, Medium};

        let budget = budget(10, 80, 1_280_000);
        let occupied = SkinUsage { high: 1, medium: 2 };
        let mut candidates: Vec<_> = (0..40).map(|id| hand(id, 0.0)).collect();
        for _ in 0..10 {
            for (height, preference, high_hands, medium_hands) in [
                (160.0, High, 1, 15),
                (145.0, High, 1, 15),
                (129.0, Medium, 0, 15),
                (15.0, Medium, 0, 15),
                (12.0, Marker, 0, 0),
                (15.0, Marker, 0, 0),
            ] {
                for hand in &mut candidates {
                    hand.height_px = height;
                }
                let plan = select_hands(budget, occupied, &[], Some(SquadId(0)), &candidates);
                let mut used = occupied;
                let mut represented = [0; 2];
                for (hand, decision) in candidates.iter_mut().zip(plan.hands) {
                    assert_eq!(hand.squad, decision.squad);
                    assert_eq!(decision.preferred, preference);
                    hand.previous_preference = decision.preferred;
                    match decision.allocated {
                        Marker => continue,
                        High => represented[0] += 1,
                        Medium => represented[1] += 1,
                    }
                    used = budget
                        .try_allocate(used, decision.allocated, hand.living.into())
                        .unwrap();
                }
                assert_eq!(represented, [high_hands, medium_hands]);
            }
        }
    }
}
