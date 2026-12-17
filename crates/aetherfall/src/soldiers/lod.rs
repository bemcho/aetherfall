//! Screen-space detail and render admission for a whole Hand.

use af_sim::SquadId;
use bevy::{
    math::Vec3,
    prelude::{Camera, GlobalTransform},
};

use crate::soldier_assets::{ShellAssetState, ShellAssets, ShellTier};

const HIGH_ENTER_PX: f32 = 160.0;
const HIGH_KEEP_PX: f32 = 130.0;
const MEDIUM_ENTER_PX: f32 = 18.0;
const MEDIUM_KEEP_PX: f32 = 13.0;
const HAND_SLOTS: u8 = 5;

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

    fn charge(&mut self, tier: LodTier, count: u32) {
        let add = Self::for_tier(tier, count);
        self.high = self.high.saturating_add(add.high);
        self.medium = self.medium.saturating_add(add.medium);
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

    fn allocate_best(
        self,
        used: &mut SkinUsage,
        preferred: LodTier,
        count: u32,
        resolve: &impl Fn(LodTier) -> Option<(LodTier, bool)>,
    ) -> LodTier {
        if count == 0 {
            return LodTier::Marker;
        }
        for requested in [LodTier::High, LodTier::Medium] {
            if requested <= preferred
                && let Some((tier, _)) = resolve(requested)
                && let Some(next) = self.try_allocate(*used, tier, count)
            {
                *used = next;
                return tier;
            }
        }
        LodTier::Marker
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SwapRequestId {
    squad: SquadId,
    generation: u64,
}

#[derive(Debug)]
pub(super) struct PendingSwap {
    request: SwapRequestId,
    tier: LodTier,
    living: u8,
    ready_slots: [bool; HAND_SLOTS as usize],
}

impl PendingSwap {
    fn all_ready(&self, living: u8) -> bool {
        // Casualties spend slots from the end. Only surviving slots can block a swap.
        self.ready_slots
            .get(..usize::from(living))
            .is_some_and(|slots| slots.iter().all(|&ready| ready))
    }
}

/// Keep one tracker for the lifetime of the Hand view, including marker frames.
#[derive(Default)]
pub(super) struct SwapReadiness {
    generation: u64,
    pending: Option<PendingSwap>,
}

impl SwapReadiness {
    pub(super) fn pending(&self) -> Option<&PendingSwap> {
        self.pending.as_ref()
    }

    /// Apply a planned reservation. Capture the returned ID in each slot's
    /// callback when starting a new request. An unchanged request keeps its ID.
    pub(super) fn apply(&mut self, decision: HandLod, living: u8) -> Option<SwapRequestId> {
        let Some(tier) = decision.pending else {
            self.pending = None;
            return None;
        };
        if let Some(swap) = &mut self.pending
            && swap.request.squad == decision.squad
            && swap.tier == tier
        {
            swap.living = living;
            return None;
        }

        self.generation = self
            .generation
            .checked_add(1)
            .expect("LOD request ID exhausted");
        let request = SwapRequestId {
            squad: decision.squad,
            generation: self.generation,
        };
        self.pending = Some(PendingSwap {
            request,
            tier,
            living,
            ready_slots: [false; HAND_SLOTS as usize],
        });
        Some(request)
    }

    /// Accept a completion for a living slot at most once per request.
    pub(super) fn report_ready(&mut self, request: SwapRequestId, slot: u8) -> bool {
        let Some(swap) = self.pending.as_mut() else {
            return false;
        };
        if swap.request != request || slot >= swap.living {
            return false;
        }
        swap.ready_slots
            .get_mut(usize::from(slot))
            .is_some_and(|ready| !std::mem::replace(ready, true))
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct HandCandidate<'a> {
    pub(super) squad: SquadId,
    pub(super) selected: bool,
    pub(super) living: u8,
    pub(super) height_px: f32,
    pub(super) previous_preference: LodTier,
    pub(super) visible: LodTier,
    /// One reservation for the whole living Hand, including slots still loading.
    pub(super) pending: Option<&'a PendingSwap>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HandLod {
    pub(super) squad: SquadId,
    /// Feed this tier back into hysteresis next frame, including after budget demotion.
    pub(super) preferred: LodTier,
    /// Steady-state target, which can wait for overlap capacity or readiness.
    pub(super) allocated: LodTier,
    /// Publish this tier for all living slots together.
    pub(super) visible: LodTier,
    /// Keep a matching request or start a new one. Release any prior request
    /// that differs, or promote it if it became visible.
    pub(super) pending: Option<LodTier>,
}

impl HandLod {
    fn from_allocation(hand: HandCandidate<'_>, preferred: LodTier, allocated: LodTier) -> Self {
        let matching = hand
            .pending
            .filter(|swap| swap.request.squad == hand.squad && swap.tier == allocated);
        let all_ready = matching.is_some_and(|swap| swap.all_ready(hand.living));
        let visible = if allocated == LodTier::Marker || all_ready {
            allocated
        } else {
            hand.visible
        };
        Self {
            squad: hand.squad,
            preferred,
            allocated,
            visible,
            pending: matching
                .filter(|_| allocated != visible)
                .map(|swap| swap.tier),
        }
    }

    fn request_swap(
        &mut self,
        budget: SkinBudget,
        used: &mut SkinUsage,
        count: u32,
        resolve: &impl Fn(LodTier) -> Option<(LodTier, bool)>,
    ) {
        if self.pending.is_none()
            && self.allocated != self.visible
            && resolve(self.allocated) == Some((self.allocated, true))
            && let Some(next) = budget.try_allocate(*used, self.allocated, count)
        {
            *used = next;
            self.pending = Some(self.allocated);
        }
    }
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

/// Plan one target and transition per onscreen Hand (one candidate per SquadId).
/// `occupied` counts skins outside these candidates. Each candidate supplies its
/// own living visible and pending skins. These existing reservations must fit the
/// budget together. Pass detached skins through `occupied` or `evictable_remains`,
/// depending on the retirement policy. Supply evictable remains oldest first,
/// with a stable age tie-break.
/// A loading asset can be a target. Starting a swap requires a ready asset at
/// the same tier that the budget allocated.
/// Apply visibility changes, cancellations, lost-slot cleanup and remain
/// evictions before admitting new requests. Confirm actual occupancy at spawn.
pub(super) fn select_hands(
    assets: &ShellAssets,
    budget: SkinBudget,
    occupied: SkinUsage,
    evictable_remains: &[LodTier],
    focused: Option<SquadId>,
    candidates: &[HandCandidate<'_>],
) -> LodPlan {
    plan_hands(
        budget,
        occupied,
        evictable_remains,
        focused,
        candidates,
        |tier| {
            let requested = match tier {
                LodTier::Marker => return None,
                LodTier::Medium => ShellTier::Medium,
                LodTier::High => ShellTier::High,
            };
            let (actual, state) = assets.resolve(requested);
            let actual = match actual {
                ShellTier::High => LodTier::High,
                ShellTier::Medium => LodTier::Medium,
            };
            match state {
                ShellAssetState::Loading => Some((actual, false)),
                ShellAssetState::Ready(_) => Some((actual, true)),
                ShellAssetState::Failed(_) => None,
            }
        },
    )
}

fn plan_hands(
    budget: SkinBudget,
    occupied: SkinUsage,
    evictable_remains: &[LodTier],
    focused: Option<SquadId>,
    candidates: &[HandCandidate<'_>],
    resolve: impl Fn(LodTier) -> Option<(LodTier, bool)>,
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
    let mut priority = ranked.iter().copied().peekable();
    let mut allocate_hand = |hand: HandCandidate<'_>, used: &mut SkinUsage| {
        let preferred = hand.previous_preference.at_height(hand.height_px);
        let allocated = budget.allocate_best(used, preferred, u32::from(hand.living), &resolve);
        hands.push(HandLod::from_allocation(hand, preferred, allocated));
        allocated
    };

    // The focused Hand spends its share first. Reserve any unused share before
    // admitting the background, or keep room for one future focus at the best fit.
    let mut reserve_tier = LodTier::High;
    let mut reserve_count = u32::from(HAND_SLOTS);
    if let Some(hand) = priority.next_if(|hand| Some(hand.squad) == focused) {
        let allocated = allocate_hand(hand, &mut used);
        if allocated != LodTier::Marker {
            reserve_tier = allocated;
            reserve_count = u32::from(HAND_SLOTS.saturating_sub(hand.living));
        }
    }
    budget.allocate_best(&mut used, reserve_tier, reserve_count, &resolve);
    for hand in priority {
        allocate_hand(hand, &mut used);
    }

    // Targets use steady-state costs. Before starting any swaps, count the
    // visible tier and surviving reservations that will actually occupy slots.
    let mut used = occupied;
    for (hand, decision) in ranked.iter().zip(&hands) {
        let count = u32::from(hand.living);
        used.charge(decision.visible, count);
        if let Some(tier) = decision.pending {
            used.charge(tier, count);
        }
    }

    let mut priority = ranked.iter().zip(&mut hands).peekable();
    if let Some((hand, decision)) = priority.next_if(|(hand, _)| Some(hand.squad) == focused) {
        decision.request_swap(budget, &mut used, u32::from(hand.living), &resolve);
    }
    let reserve_tier = budget.allocate_best(&mut used, reserve_tier, reserve_count, &resolve);
    let foreground_reserve = SkinUsage::for_tier(reserve_tier, reserve_count);
    for (hand, decision) in priority {
        decision.request_swap(budget, &mut used, u32::from(hand.living), &resolve);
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

    fn select_hands(
        budget: SkinBudget,
        occupied: SkinUsage,
        evictable_remains: &[LodTier],
        focused: Option<SquadId>,
        candidates: &[HandCandidate<'_>],
    ) -> LodPlan {
        plan_hands(
            budget,
            occupied,
            evictable_remains,
            focused,
            candidates,
            |tier| Some((tier, true)),
        )
    }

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

    fn hand(id: u32, px: f32) -> HandCandidate<'static> {
        HandCandidate {
            squad: SquadId(id),
            selected: false,
            living: 5,
            height_px: px,
            previous_preference: LodTier::Marker,
            visible: LodTier::Marker,
            pending: None,
        }
    }

    fn advance_focused_hand(
        budget: SkinBudget,
        candidate: &mut HandCandidate<'_>,
        readiness: &mut SwapReadiness,
    ) -> (HandLod, Option<SwapRequestId>) {
        let decision = select_hands(
            budget,
            SkinUsage::default(),
            &[],
            Some(candidate.squad),
            &[HandCandidate {
                pending: readiness.pending(),
                ..*candidate
            }],
        )
        .hands[0];
        candidate.previous_preference = decision.preferred;
        candidate.visible = decision.visible;
        (decision, readiness.apply(decision, candidate.living))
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

    #[test]
    fn soldiers_motion_focus_transfer_waits_for_capacity_and_both_whole_hands() {
        use std::collections::BTreeMap;

        use LodTier::{High, Medium};

        type Hands = BTreeMap<SquadId, (HandCandidate<'static>, SwapReadiness)>;

        let budget = budget(10, 80, 1_280_000);
        let mut hands = Hands::new();
        for id in 1..=18 {
            let mut candidate = hand(id, 160.0);
            candidate.visible = if id <= 2 { High } else { Medium };
            hands.insert(candidate.squad, (candidate, SwapReadiness::default()));
        }

        let frame = |hands: &mut Hands,
                     focus: u32,
                     visible_high: &[u32],
                     pending: Option<(u32, LodTier)>,
                     expected_usage: (u32, u32, u64)| {
            let candidates: Vec<_> = hands
                .values()
                .map(|(candidate, readiness)| HandCandidate {
                    pending: readiness.pending(),
                    ..*candidate
                })
                .collect();
            let plan = select_hands(
                budget,
                SkinUsage::default(),
                &[],
                Some(SquadId(focus)),
                &candidates,
            );
            assert_eq!(plan.hands.len(), hands.len());
            let mut used = SkinUsage::default();
            let mut started = None;
            for decision in plan.hands {
                let id = decision.squad.0;
                let (candidate, readiness) = hands.get_mut(&decision.squad).unwrap();
                let target = if id == 1 || id == focus { High } else { Medium };
                let visible = if visible_high.contains(&id) {
                    High
                } else {
                    Medium
                };
                assert_eq!(decision.allocated, target, "target for {id}");
                assert_eq!(decision.visible, visible, "visible for {id}");
                assert_eq!(
                    decision.pending.map(|tier| (id, tier)),
                    pending.filter(|&(squad, _)| squad == id)
                );

                candidate.previous_preference = decision.preferred;
                candidate.visible = decision.visible;
                if let Some(request) = readiness.apply(decision, candidate.living) {
                    assert!(started.replace(request).is_none());
                }
                used.charge(candidate.visible, candidate.living.into());
                if let Some(swap) = readiness.pending() {
                    used.charge(swap.tier, swap.living.into());
                }
            }
            let triangles = u64::from(used.high) * u64::from(budget.high_triangles_per_skin)
                + u64::from(used.medium) * u64::from(budget.medium_triangles_per_skin);
            assert_eq!((used.high, used.medium, triangles), expected_usage);
            started
        };

        let ready = |hands: &mut Hands, request: SwapRequestId, slot| {
            let (_, readiness) = hands.get_mut(&request.squad).unwrap();
            assert!(readiness.report_ready(request, slot));
        };

        let full = (10, 80, 1_280_000);
        assert_eq!(frame(&mut hands, 2, &[1, 2], None, full), None);
        assert_eq!(frame(&mut hands, 3, &[1, 2], None, full), None);

        hands.remove(&SquadId(18)).unwrap();
        let demoting = Some((2, Medium));
        let demotion = frame(&mut hands, 3, &[1, 2], demoting, full).unwrap();
        for slot in 0..4 {
            ready(&mut hands, demotion, slot);
            assert_eq!(frame(&mut hands, 3, &[1, 2], demoting, full), None);
        }
        ready(&mut hands, demotion, 4);

        let promoting = Some((3, High));
        let promotion = frame(&mut hands, 3, &[1], promoting, full).unwrap();
        for slot in 0..4 {
            ready(&mut hands, promotion, slot);
            assert_eq!(frame(&mut hands, 3, &[1], promoting, full), None);
        }
        ready(&mut hands, promotion, 4);
        for _ in 0..3 {
            assert_eq!(
                frame(&mut hands, 3, &[1, 3], None, (10, 75, 1_250_000)),
                None
            );
        }
    }

    #[test]
    fn soldiers_motion_swap_ignores_late_callbacks_after_a_zoom_reversal() {
        use LodTier::{High, Medium};

        let budget = budget(5, 5, 430_000);
        let mut candidate = HandCandidate {
            visible: Medium,
            ..hand(1, 160.0)
        };
        let mut readiness = SwapReadiness::default();
        let (decision, request) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!(decision.pending, Some(High));
        let cancelled = request.unwrap();
        assert!(readiness.report_ready(cancelled, 0));

        candidate.height_px = 145.0;
        let (decision, request) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!((decision.visible, decision.pending), (Medium, Some(High)));
        assert_eq!(request, None);

        candidate.height_px = 129.0;
        let (decision, _) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!((decision.visible, decision.pending), (Medium, None));
        assert!(!readiness.report_ready(cancelled, 1));

        candidate.height_px = 145.0;
        let (decision, _) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!(decision.pending, None);

        candidate.height_px = 160.0;
        let (_, request) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        let fresh = request.unwrap();
        assert_ne!(fresh, cancelled);
        for slot in 0..HAND_SLOTS {
            assert!(!readiness.report_ready(cancelled, slot));
        }
        assert!(!readiness.report_ready(fresh, HAND_SLOTS));
        for slot in (1..HAND_SLOTS).rev() {
            assert!(readiness.report_ready(fresh, slot));
            assert!(!readiness.report_ready(fresh, slot));
        }
        let (decision, request) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!((decision.visible, decision.pending), (Medium, Some(High)));
        assert_eq!(request, None);

        assert!(readiness.report_ready(fresh, 0));
        let (decision, _) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!((decision.visible, decision.pending), (High, None));
        assert!(!readiness.report_ready(fresh, 0));
    }

    #[test]
    fn soldiers_motion_swap_releases_the_request_at_marker() {
        use LodTier::{High, Marker, Medium};

        let budget = budget(5, 5, 430_000);
        let mut candidate = HandCandidate {
            visible: High,
            previous_preference: High,
            ..hand(1, 129.0)
        };
        let mut readiness = SwapReadiness::default();
        let (decision, request) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!((decision.visible, decision.pending), (High, Some(Medium)));
        let cancelled = request.unwrap();
        for slot in 0..HAND_SLOTS {
            assert!(readiness.report_ready(cancelled, slot));
        }

        candidate.height_px = 12.0;
        let (decision, _) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!((decision.visible, decision.pending), (Marker, None));
        assert!(readiness.pending().is_none());

        candidate.height_px = 15.0;
        let (decision, _) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!((decision.visible, decision.pending), (Marker, None));

        candidate.height_px = 18.0;
        let (decision, request) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!((decision.visible, decision.pending), (Marker, Some(Medium)));
        let fresh = request.unwrap();
        assert!(!readiness.report_ready(cancelled, 0));
        for slot in 0..HAND_SLOTS {
            assert!(readiness.report_ready(fresh, slot));
        }

        candidate.height_px = 15.0;
        let (decision, _) = advance_focused_hand(budget, &mut candidate, &mut readiness);
        assert_eq!((decision.visible, decision.pending), (Medium, None));
    }

    #[test]
    fn soldiers_motion_swap_checks_surviving_slots_and_leaves_detached_skins_charged() {
        use LodTier::{High, Marker, Medium};

        let budget = budget(5, 5, 430_000);
        let mut focused = HandCandidate {
            visible: Medium,
            previous_preference: High,
            ..hand(1, 145.0)
        };
        let background = HandCandidate {
            living: 3,
            ..hand(2, 100.0)
        };
        let mut readiness = SwapReadiness::default();
        let (_, request) = advance_focused_hand(budget, &mut focused, &mut readiness);
        let request = request.unwrap();
        for slot in 0..3 {
            assert!(readiness.report_ready(request, slot));
        }
        for (living, expected_visible, expected_pending) in [
            (5, Medium, Some(High)),
            (4, Medium, Some(High)),
            (3, High, None),
        ] {
            focused.living = living;
            let occupied = SkinUsage::for_tier(Medium, u32::from(5 - living));
            let plan = select_hands(
                budget,
                occupied,
                &[Medium],
                Some(focused.squad),
                &[
                    HandCandidate {
                        pending: readiness.pending(),
                        ..focused
                    },
                    background,
                ],
            );
            assert_eq!(plan.hands[0].visible, expected_visible);
            assert_eq!(plan.hands[0].pending, expected_pending);
            assert_eq!(plan.hands[1].visible, Marker);
            assert_eq!(plan.hands[1].allocated, Medium);
            assert_eq!(
                plan.hands[1].pending,
                (expected_visible == High).then_some(Medium)
            );
            assert_eq!(
                plan.foreground_reserve,
                SkinUsage::for_tier(High, u32::from(5 - living))
            );
            assert_eq!(plan.evict_oldest, 1);
            assert_eq!(readiness.apply(plan.hands[0], living), None);
            assert!(!readiness.report_ready(request, living));
        }
    }

    #[test]
    fn soldiers_motion_swap_admits_only_whole_hands_within_overlap_budget() {
        use LodTier::{High, Marker, Medium};

        let mut focused = HandCandidate {
            visible: Medium,
            ..hand(1, 160.0)
        };
        let mut readiness = SwapReadiness::default();
        let (_, request) =
            advance_focused_hand(budget(5, 5, 430_000), &mut focused, &mut readiness);
        assert!(readiness.report_ready(request.unwrap(), 0));
        let candidates = [
            HandCandidate {
                pending: readiness.pending(),
                ..focused
            },
            hand(2, 100.0),
        ];
        for (budget, expected_pending) in [
            (budget(5, 9, 460_000), None),
            (budget(5, 10, 454_000), None),
            (budget(5, 10, 460_000), Some(Medium)),
        ] {
            let plan = select_hands(
                budget,
                SkinUsage::default(),
                &[Medium],
                Some(SquadId(1)),
                &candidates,
            );
            let [focused, background] = plan.hands.as_slice() else {
                panic!("expected one decision for each Hand");
            };
            assert_eq!(focused.visible, Medium);
            assert_eq!(focused.pending, Some(High));
            assert_eq!(background.allocated, Medium);
            assert_eq!(background.visible, Marker);
            assert_eq!(background.pending, expected_pending);
            assert_eq!(plan.evict_oldest, usize::from(expected_pending.is_some()));

            let plan = select_hands(
                budget,
                SkinUsage::default(),
                &[Medium],
                Some(SquadId(1)),
                &[
                    HandCandidate {
                        height_px: 12.0,
                        previous_preference: High,
                        ..candidates[0]
                    },
                    candidates[1],
                ],
            );
            assert_eq!(plan.hands[1].pending, Some(Medium));
            assert_eq!(plan.evict_oldest, 0);
        }
    }
}
