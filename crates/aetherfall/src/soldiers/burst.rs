//! Admission and recycling for a burst of visual falls.

use std::cmp::Reverse;

/// Measured limits supplied by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BurstLimits {
    pub(crate) active: usize,
    /// Frozen poses retained within the skin budget.
    pub(crate) frozen: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Priority {
    Background,
    Foreground,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Falling,
    /// An active fall that the caller has confirmed is safe to freeze on its support.
    Settled,
    /// A retained pose with no active record.
    Frozen,
}

pub(crate) type ResidentId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Resident {
    /// Unique within the borrowed slice. Lower IDs break otherwise equal ranks.
    pub(crate) id: ResidentId,
    pub(crate) phase: Phase,
    pub(crate) priority: Priority,
    pub(crate) offscreen: bool,
    /// Comparable caller-supplied age. Larger is older.
    pub(crate) age: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Degradation {
    /// The caller supplied zero active capacity.
    ZeroCapacity,
    /// The existing effects leave no room for this casualty.
    ActiveFull,
    /// A frozen pose gave up its slot to a settled contact.
    FrozenReplaced,
    /// An offscreen resting record could not be frozen.
    OffscreenRemains,
    /// A lower-priority active record was reused for a foreground casualty.
    Recycled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Move a settled contact from the active budget to the frozen budget.
    Sleep {
        id: ResidentId,
    },
    Retire {
        id: ResidentId,
        reason: Degradation,
    },
    /// Start a fall for the casualty at this index in the incoming slice.
    Admit {
        casualty: usize,
    },
    Reject {
        casualty: usize,
        reason: Degradation,
    },
}

impl Action {
    pub(crate) fn degradation(self) -> Option<Degradation> {
        match self {
            Self::Retire { reason, .. } | Self::Reject { reason, .. } => Some(reason),
            Self::Sleep { .. } | Self::Admit { .. } => None,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct BurstPlan {
    /// In application order. Each casualty gets one admission or rejection.
    pub(crate) actions: Vec<Action>,
}

impl BurstPlan {
    pub(crate) fn is_clean(&self) -> bool {
        self.actions
            .iter()
            .all(|action| action.degradation().is_none())
    }
}

/// Admit foreground first, preserving arrival order within each priority.
/// At active capacity, try sleeping a settled contact, discarding offscreen background
/// remains, then recycling a lower-priority active fall. A frozen pose is eligible for
/// replacement by a sleeper when its priority is at most that of the incoming casualty.
/// Within each step, prefer background, offscreen, older, then lower ID.
/// Admissions and newly frozen poses are protected for the rest of the burst.
pub(crate) fn plan_burst(
    limits: BurstLimits,
    residents: &[Resident],
    incoming: &[Priority],
) -> BurstPlan {
    let mut order: Vec<_> = (0..incoming.len()).collect();
    order.sort_by_key(|&casualty| Reverse(incoming[casualty]));

    let mut occupancy = Occupancy::new(residents);
    let mut actions = Vec::new();
    for casualty in order {
        let priority = incoming[casualty];
        let action = if limits.active == 0 {
            Action::Reject {
                casualty,
                reason: Degradation::ZeroCapacity,
            }
        } else if occupancy.active < limits.active
            || occupancy.make_room(limits, priority, &mut actions)
        {
            occupancy.active += 1;
            Action::Admit { casualty }
        } else {
            Action::Reject {
                casualty,
                reason: Degradation::ActiveFull,
            }
        };
        actions.push(action);
    }
    BurstPlan { actions }
}

#[derive(Clone)]
struct Occupancy<'a> {
    /// Eligible for consideration, in eviction order. Counts also include new admissions
    /// and newly frozen poses, which are absent from this list.
    candidates: Vec<&'a Resident>,
    active: usize,
    frozen: usize,
}

impl<'a> Occupancy<'a> {
    fn new(residents: &'a [Resident]) -> Self {
        let mut candidates: Vec<_> = residents.iter().collect();
        candidates.sort_unstable_by_key(|resident| {
            (
                resident.priority,
                !resident.offscreen,
                Reverse(resident.age),
                resident.id,
            )
        });
        let frozen = residents
            .iter()
            .filter(|r| r.phase == Phase::Frozen)
            .count();
        Self {
            candidates,
            active: residents.len() - frozen,
            frozen,
        }
    }

    fn make_room(
        &mut self,
        limits: BurstLimits,
        priority: Priority,
        actions: &mut Vec<Action>,
    ) -> bool {
        if self.active == limits.active {
            return self.free_active(limits.frozen, priority, actions);
        }

        // A reduced limit can require freeing several records for one casualty.
        let mut trial = self.clone();
        let start = actions.len();
        while trial.active >= limits.active {
            if !trial.free_active(limits.frozen, priority, actions) {
                actions.truncate(start);
                return false;
            }
        }
        *self = trial;
        true
    }

    fn free_active(
        &mut self,
        frozen_limit: usize,
        priority: Priority,
        actions: &mut Vec<Action>,
    ) -> bool {
        if !self.sleep_contact(frozen_limit, priority, actions) {
            let victim = self
                .candidates
                .iter()
                .position(|resident| {
                    resident.phase == Phase::Settled
                        && resident.offscreen
                        && resident.priority == Priority::Background
                })
                .map(|index| (index, Degradation::OffscreenRemains))
                .or_else(|| {
                    self.candidates
                        .iter()
                        .position(|r| r.phase != Phase::Frozen && r.priority < priority)
                        .map(|index| (index, Degradation::Recycled))
                });
            let Some((index, reason)) = victim else {
                return false;
            };
            let id = self.candidates.remove(index).id;
            actions.push(Action::Retire { id, reason });
        }
        self.active -= 1;
        true
    }

    fn sleep_contact(
        &mut self,
        frozen_limit: usize,
        priority: Priority,
        actions: &mut Vec<Action>,
    ) -> bool {
        if frozen_limit == 0 {
            return false;
        }
        let Some(sleeper) = self
            .candidates
            .iter()
            .position(|r| r.phase == Phase::Settled)
        else {
            return false;
        };
        let can_replace = |r: &Resident| r.phase == Phase::Frozen && r.priority <= priority;
        let needed = (self.frozen + 1).saturating_sub(frozen_limit);
        let available = self
            .candidates
            .iter()
            .filter(|r| can_replace(r))
            .take(needed);
        if available.count() < needed {
            return false;
        }

        let id = self.candidates.remove(sleeper).id;
        let mut remaining = needed;
        self.candidates.retain(|resident| {
            if remaining == 0 || !can_replace(resident) {
                return true;
            }
            remaining -= 1;
            actions.push(Action::Retire {
                id: resident.id,
                reason: Degradation::FrozenReplaced,
            });
            false
        });
        self.frozen = self.frozen - needed + 1;
        actions.push(Action::Sleep { id });
        true
    }
}

pub(crate) struct AppliedBurst {
    pub(crate) plan: BurstPlan,
    /// In incoming order. Rejected casualties have no resident ID.
    pub(crate) admitted: Vec<Option<ResidentId>>,
}

/// Owns the visual records for a match at caller-supplied capacity.
/// IDs belong to this pool and remain unique across teardowns and slot reuse.
pub(crate) struct FallPool {
    active: Box<[Option<Resident>]>,
    frozen: Box<[Option<Resident>]>,
    next_id: ResidentId,
}

impl FallPool {
    pub(crate) fn new(limits: BurstLimits) -> Self {
        Self {
            active: vec![None; limits.active].into_boxed_slice(),
            frozen: vec![None; limits.frozen].into_boxed_slice(),
            next_id: 0,
        }
    }

    pub(crate) fn admit_burst(&mut self, incoming: &[Priority]) -> AppliedBurst {
        let limits = BurstLimits {
            active: self.active.len(),
            frozen: self.frozen.len(),
        };
        let residents: Vec<_> = self.residents().copied().collect();
        let plan = plan_burst(limits, &residents, incoming);
        let count = plan
            .actions
            .iter()
            .filter(|action| matches!(action, Action::Admit { .. }))
            .count();
        let next_id = self
            .next_id
            .checked_add(count as ResidentId)
            .expect("visual fall IDs exhausted");
        let mut ids = self.next_id..next_id;
        let mut admitted = vec![None; incoming.len()];

        for &action in &plan.actions {
            match action {
                Action::Sleep { id } => {
                    let mut contact = take_resident(&mut self.active, id)
                        .expect("planned sleeper must occupy an active slot");
                    contact.phase = Phase::Frozen;
                    fill_slot(&mut self.frozen, contact);
                }
                Action::Retire { id, .. } => {
                    self.retire(id).expect("planned retiree must occupy a slot");
                }
                Action::Admit { casualty } => {
                    let id = ids.next().expect("each admission reserves a resident ID");
                    fill_slot(
                        &mut self.active,
                        Resident {
                            id,
                            phase: Phase::Falling,
                            priority: incoming[casualty],
                            offscreen: false,
                            age: 0,
                        },
                    );
                    admitted[casualty] = Some(id);
                }
                Action::Reject { .. } => {}
            }
        }
        self.next_id = next_id;
        AppliedBurst { plan, admitted }
    }

    pub(crate) fn resident(&self, id: ResidentId) -> Option<Resident> {
        self.residents().find(|r| r.id == id).copied()
    }

    /// A callback can update a fall only while its ID still owns an active record.
    pub(crate) fn update_active(
        &mut self,
        id: ResidentId,
        priority: Priority,
        offscreen: bool,
        age: u32,
        settled: bool,
    ) -> bool {
        let Some(resident) = self.active.iter_mut().flatten().find(|r| r.id == id) else {
            return false;
        };
        resident.priority = priority;
        resident.offscreen = offscreen;
        resident.age = age;
        resident.phase = if settled {
            Phase::Settled
        } else {
            Phase::Falling
        };
        true
    }

    /// Release a resident in either phase. A repeated or stale request is harmless.
    pub(crate) fn retire(&mut self, id: ResidentId) -> Option<Resident> {
        take_resident(&mut self.active, id).or_else(|| take_resident(&mut self.frozen, id))
    }

    /// Release every record on match teardown while preserving the slot storage.
    pub(crate) fn clear(&mut self) {
        self.active.fill(None);
        self.frozen.fill(None);
    }

    fn residents(&self) -> impl Iterator<Item = &Resident> {
        self.active.iter().chain(self.frozen.iter()).flatten()
    }
}

fn fill_slot(slots: &mut [Option<Resident>], resident: Resident) {
    let slot = slots
        .iter_mut()
        .find(|slot| slot.is_none())
        .expect("a planned admission or sleep must have a vacant slot");
    *slot = Some(resident);
}

fn take_resident(slots: &mut [Option<Resident>], id: ResidentId) -> Option<Resident> {
    slots
        .iter_mut()
        .find(|slot| slot.is_some_and(|r| r.id == id))?
        .take()
}

#[cfg(test)]
mod soldiers_burst {
    use super::{
        Action::{self, Admit, Sleep},
        BurstLimits, Degradation,
        Degradation::{ActiveFull, FrozenReplaced, OffscreenRemains, Recycled, ZeroCapacity},
        FallPool,
        Phase::{self, Falling, Frozen, Settled},
        Priority::{self, Background, Foreground},
        Resident, ResidentId, plan_burst,
    };

    fn limits(active: usize, frozen: usize) -> BurstLimits {
        BurstLimits { active, frozen }
    }

    fn retire(id: ResidentId, reason: Degradation) -> Action {
        Action::Retire { id, reason }
    }

    fn reject(casualty: usize, reason: Degradation) -> Action {
        Action::Reject { casualty, reason }
    }

    fn resident(
        id: ResidentId,
        phase: Phase,
        priority: Priority,
        offscreen: bool,
        age: u32,
    ) -> Resident {
        Resident {
            id,
            phase,
            priority,
            offscreen,
            age,
        }
    }

    #[test]
    fn consecutive_mixed_waves_reuse_slots_with_and_without_a_frozen_reserve() {
        for frozen in [0, 1] {
            let mut pool = FallPool::new(limits(5, frozen));
            let first = pool.admit_burst(&[
                Background, Foreground, Background, Background, Foreground, Background,
            ]);
            assert_eq!(
                first.plan.actions,
                [
                    Admit { casualty: 1 },
                    Admit { casualty: 4 },
                    Admit { casualty: 0 },
                    Admit { casualty: 2 },
                    Admit { casualty: 3 },
                    reject(5, ActiveFull),
                ]
            );

            // Two equally ranked contacts settle offscreen before the next wave.
            let first_contact = first.admitted[0].unwrap();
            let second_contact = first.admitted[2].unwrap();
            for id in [first_contact, second_contact] {
                assert!(pool.update_active(id, Background, true, 0, true));
            }
            let second = pool.admit_burst(&[Background, Foreground, Background, Foreground]);
            let first_action = if frozen == 0 {
                retire(first_contact, OffscreenRemains)
            } else {
                Sleep { id: first_contact }
            };
            assert_eq!(
                second.plan.actions,
                [
                    first_action,
                    Admit { casualty: 1 },
                    retire(second_contact, OffscreenRemains),
                    Admit { casualty: 3 },
                    reject(0, ActiveFull),
                    reject(2, ActiveFull),
                ]
            );

            // A camera move puts the latest admissions in the background.
            let third_contact = second.admitted[1].unwrap();
            let latest_background = second.admitted[3].unwrap();
            assert!(pool.update_active(third_contact, Background, true, 0, true));
            assert!(pool.update_active(latest_background, Background, false, 0, false));
            let third =
                pool.admit_burst(&[Foreground, Background, Foreground, Foreground, Background]);
            let opening: &[Action] = if frozen == 0 {
                &[retire(third_contact, OffscreenRemains)]
            } else {
                &[
                    retire(first_contact, FrozenReplaced),
                    Sleep { id: third_contact },
                ]
            };
            assert_eq!(&third.plan.actions[..opening.len()], opening);
            assert_eq!(
                &third.plan.actions[opening.len()..],
                [
                    Admit { casualty: 0 },
                    retire(first.admitted[3].unwrap(), Recycled),
                    Admit { casualty: 2 },
                    retire(latest_background, Recycled),
                    Admit { casualty: 3 },
                    reject(1, ActiveFull),
                    reject(4, ActiveFull),
                ]
            );

            assert_eq!(pool.residents().count(), 5 + frozen);
        }
    }

    #[test]
    fn repeated_n_plus_one_bursts_reuse_records_and_invalidate_old_ids() {
        let mut pool = FallPool::new(limits(2, 1));
        let first = pool.admit_burst(&[Background, Foreground, Background]);
        let protected = first.admitted[1].unwrap();
        let mut contact = first.admitted[0].unwrap();
        let mut frozen = None;

        for age in 0..10 {
            assert!(pool.update_active(contact, Background, true, age, true));
            let wave = pool.admit_burst(&[Background, Foreground, Foreground]);
            let mut expected = Vec::new();
            if let Some(id) = frozen {
                expected.push(retire(id, FrozenReplaced));
                assert!(pool.resident(id).is_none());
                assert!(!pool.update_active(id, Foreground, false, 0, true));
                assert!(pool.retire(id).is_none());
            }
            expected.extend([
                Sleep { id: contact },
                Admit { casualty: 1 },
                reject(2, ActiveFull),
                reject(0, ActiveFull),
            ]);
            assert_eq!(wave.plan.actions, expected);
            let [None, Some(admitted), None] = wave.admitted.as_slice() else {
                panic!("expected one admission in the foreground");
            };
            assert_eq!(pool.resident(protected).unwrap().phase, Falling);
            assert_eq!(
                pool.resident(contact),
                Some(resident(contact, Frozen, Background, true, age))
            );
            assert!(!pool.update_active(contact, Foreground, false, 0, false));
            assert_eq!(
                pool.resident(*admitted),
                Some(resident(*admitted, Falling, Foreground, false, 0))
            );
            assert!(pool.active.iter().all(Option::is_some));
            assert!(pool.frozen.iter().all(Option::is_some));
            frozen = Some(contact);
            contact = *admitted;
        }
    }

    #[test]
    fn retire_and_match_reset_free_slots_without_reviving_old_ids() {
        let mut pool = FallPool::new(limits(1, 1));
        let first = pool.admit_burst(&[Background]).admitted[0].unwrap();
        let second = pool.admit_burst(&[Foreground]).admitted[0].unwrap();
        assert!(pool.resident(first).is_none());
        assert!(!pool.update_active(first, Background, true, 99, true));
        assert!(pool.retire(first).is_none());
        assert_eq!(
            pool.resident(second),
            Some(resident(second, Falling, Foreground, false, 0))
        );

        assert!(pool.update_active(second, Foreground, false, 3, true));
        let third = pool.admit_burst(&[Background]).admitted[0].unwrap();
        assert_eq!(pool.resident(second).unwrap().phase, Frozen);
        assert_eq!(
            pool.retire(third),
            Some(resident(third, Falling, Background, false, 0))
        );
        let fourth = pool.admit_burst(&[Foreground]).admitted[0].unwrap();
        assert!(pool.retire(third).is_none());

        pool.clear();
        assert_eq!(pool.residents().count(), 0);
        let fresh = pool.admit_burst(&[Foreground]).admitted[0].unwrap();
        for old in [first, second, third, fourth] {
            assert_ne!(fresh, old);
            assert!(!pool.update_active(old, Background, true, 99, true));
            assert!(pool.retire(old).is_none());
        }
        assert_eq!(
            pool.resident(fresh),
            Some(resident(fresh, Falling, Foreground, false, 0))
        );
    }

    #[test]
    fn zero_capacity_rejects_all_casualties_without_reserving_slots() {
        let mut pool = FallPool::new(limits(0, 1));
        let wave = pool.admit_burst(&[Background, Foreground]);
        assert_eq!(
            wave.plan.actions,
            [reject(1, ZeroCapacity), reject(0, ZeroCapacity)]
        );
        assert_eq!(wave.admitted, [None, None]);
        assert!(pool.active.is_empty());
        assert!(pool.frozen.iter().all(Option::is_none));
    }

    #[test]
    fn zero_active_capacity_preserves_the_frozen_reserve() {
        let residents = [resident(1, Frozen, Background, true, 10)];
        let plan = plan_burst(limits(0, 1), &residents, &[Foreground]);
        assert_eq!(plan.actions, [reject(0, ZeroCapacity)]);
    }

    #[test]
    fn n_plus_one_admits_foreground_and_preserves_arrival_order() {
        let plan = plan_burst(limits(2, 3), &[], &[Background, Foreground, Foreground]);
        assert_eq!(
            plan.actions,
            [
                Admit { casualty: 1 },
                Admit { casualty: 2 },
                reject(0, ActiveFull),
            ]
        );
    }

    #[test]
    fn focused_five_fit_with_existing_active_and_frozen_residents() {
        let residents = [
            resident(1, Falling, Background, false, 10),
            resident(2, Frozen, Background, true, 12),
        ];
        let plan = plan_burst(limits(6, 1), &residents, &[Foreground; 5]);
        assert_eq!(
            plan.actions,
            (0..5)
                .map(|casualty| Admit { casualty })
                .collect::<Vec<_>>()
        );
        assert!(plan.is_clean());
    }

    #[test]
    fn sleeping_frees_slots_without_degrading_until_the_frozen_budget_is_full() {
        let residents = [
            resident(1, Settled, Background, false, 20),
            resident(2, Settled, Background, true, 10),
            resident(3, Falling, Background, true, 30),
        ];
        let plan = plan_burst(limits(3, 1), &residents, &[Foreground; 2]);
        assert_eq!(
            plan.actions,
            [
                Sleep { id: 2 },
                Admit { casualty: 0 },
                retire(3, Recycled),
                Admit { casualty: 1 },
            ]
        );
        assert!(!plan.is_clean());
    }

    #[test]
    fn full_reserve_prefers_offscreen_then_older_poses_before_discarding_remains() {
        let residents = [
            resident(1, Settled, Background, true, 10),
            resident(2, Frozen, Background, false, 50),
            resident(3, Frozen, Background, true, 5),
            resident(4, Frozen, Background, true, 8),
        ];
        let plan = plan_burst(limits(1, 3), &residents, &[Background]);
        assert_eq!(
            plan.actions,
            [
                retire(4, FrozenReplaced),
                Sleep { id: 1 },
                Admit { casualty: 0 }
            ]
        );
    }

    #[test]
    fn equal_age_prefers_lower_id_regardless_of_slice_order() {
        let mut residents = [
            resident(9, Falling, Background, false, 10),
            resident(3, Falling, Background, false, 10),
        ];
        let expected = [retire(3, Recycled), Admit { casualty: 0 }];
        assert_eq!(
            plan_burst(limits(2, 0), &residents, &[Foreground]).actions,
            expected
        );
        residents.reverse();
        assert_eq!(
            plan_burst(limits(2, 0), &residents, &[Foreground]).actions,
            expected
        );
    }

    #[test]
    fn full_foreground_protection_covers_offscreen_active_and_frozen_poses() {
        let residents = [
            resident(1, Falling, Foreground, true, 10),
            resident(2, Settled, Foreground, true, 20),
            resident(3, Frozen, Foreground, true, 30),
        ];
        let plan = plan_burst(limits(2, 1), &residents, &[Background]);
        assert_eq!(plan.actions, [reject(0, ActiveFull)]);

        let plan = plan_burst(limits(2, 0), &residents[..2], &[Foreground, Background]);
        assert_eq!(plan.actions, [reject(0, ActiveFull), reject(1, ActiveFull)]);
    }

    #[test]
    fn offscreen_remains_are_discarded_before_recycling_an_active_fall() {
        let residents = [
            resident(1, Settled, Background, true, 10),
            resident(2, Falling, Background, true, 30),
            resident(3, Falling, Background, false, 50),
        ];
        let plan = plan_burst(limits(3, 0), &residents, &[Foreground; 2]);
        assert_eq!(
            plan.actions,
            [
                retire(1, OffscreenRemains),
                Admit { casualty: 0 },
                retire(2, Recycled),
                Admit { casualty: 1 },
            ]
        );
    }

    #[test]
    fn rejection_under_a_reduced_limit_keeps_all_residents() {
        let residents = [
            resident(1, Falling, Background, false, 10),
            resident(2, Falling, Foreground, false, 20),
            resident(3, Falling, Foreground, false, 30),
        ];
        let plan = plan_burst(limits(2, 0), &residents, &[Foreground]);
        assert_eq!(plan.actions, [reject(0, ActiveFull)]);
    }
}
