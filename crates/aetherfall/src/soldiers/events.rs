//! Ordered Shell losses and Hand visibility changes from completed simulation steps.

use std::collections::{BTreeMap, BTreeSet};

use af_sim::{
    IslandId, Layer, LossCause, Place, Pos3, Seat, SectionId, Sim, SimEvent, Squad, SquadId,
    Target, Tick, map::section_of,
};
#[cfg(test)]
use bevy::math::Vec3;
use bevy::prelude::{Message, Resource};

#[cfg(test)]
use crate::{convert::to_world, soldier_assets::SHELL_SCALE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HandSample {
    #[allow(dead_code, reason = "sampled owner for the rig handoff")]
    pub(crate) seat: Seat,
    pub(crate) place: Place,
    #[allow(dead_code, reason = "sampled support for the rig handoff")]
    pub(crate) section: Option<SectionId>,
    pub(crate) at: Pos3,
    pub(crate) living: u8,
    /// Authorized for the human's view at this sample, including the active layer.
    pub(crate) visible: bool,
    pub(crate) flood_immune: bool,
}

impl HandSample {
    fn from_sim(sim: &Sim, squad: &Squad, viewer: Seat, active_layer: Layer) -> Self {
        let Place::Ground { island, layer, pos } = squad.place else {
            unreachable!("Sim supports ground squads until M5");
        };
        let unit = sim.data().unit(squad.unit);
        // A detached section still supports the Hand until the next step removes it.
        let section = sim
            .grid(island, layer)
            .cell_at(pos)
            .map(|cell| section_of(&sim.islands()[usize::from(island.0)], cell));
        Self {
            seat: squad.seat,
            place: squad.place,
            section,
            at: sim.world_pos(squad),
            living: squad.living(unit),
            visible: layer == active_layer && sim.sees(viewer, squad.id),
            flood_immune: unit.flood_immune,
        }
    }
}

#[derive(Default)]
pub(crate) struct StepSample {
    pub(crate) tick: Tick,
    /// Include concealed Hands and Hands at zero HP. The key is stable across steps.
    pub(crate) hands: BTreeMap<SquadId, HandSample>,
    pub(crate) flooded_islands: BTreeSet<IslandId>,
}

impl StepSample {
    /// Read a snapshot on either side of `Sim::step` for the given view.
    pub(crate) fn from_sim(sim: &Sim, viewer: Seat, active_layer: Layer) -> Self {
        Self {
            tick: sim.tick(),
            hands: sim
                .squads()
                .map(|squad| {
                    let hand = HandSample::from_sim(sim, squad, viewer, active_layer);
                    (squad.id, hand)
                })
                .collect(),
            flooded_islands: sim
                .islands()
                .iter()
                .filter(|island| island.flooded)
                .map(|island| island.id)
                .collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShellFall {
    pub(crate) squad: SquadId,
    #[allow(dead_code, reason = "the rig handoff uses the stable visual slot")]
    pub(crate) slot: u8,
    pub(crate) before: HandSample,
    /// Absent for direct removal. The pre-step sample then supplies place and support.
    pub(crate) after: Option<HandSample>,
    /// Pooled damage can have mixed or unknown causes.
    #[allow(dead_code, reason = "impact cause for the rig handoff")]
    pub(crate) cause: Option<LossCause>,
    /// World position of the last authorized targeting volley, when attribution is safe.
    #[allow(dead_code, reason = "impact direction for the rig handoff")]
    pub(crate) impact_from: Option<Pos3>,
}

// Keep the proposed kick test-only pending B031's capacity decision.
#[cfg(test)]
impl ShellFall {
    /// World-space velocity change in m/s along the sampled, authorized volley.
    fn impact_velocity_change(&self) -> Vec3 {
        let (Some(LossCause::Combat), Some(origin), Some(target)) =
            (self.cause, self.impact_from, self.after)
        else {
            return Vec3::ZERO;
        };

        const ROADSIDE_MODEL_SCALE: f32 = 1.84;
        let height_ratio = SHELL_SCALE / ROADSIDE_MODEL_SCALE;
        let travel = to_world(target.at) - to_world(origin);
        travel.normalize_or_zero() * (2.0 * height_ratio.sqrt())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Casualty {
    ShellFall(ShellFall),
    /// Cancel detached effects and callbacks that the view has already taken from the kernel.
    #[allow(dead_code, reason = "the rig handoff consumes cancellation messages")]
    Concealed {
        squad: SquadId,
    },
    /// Retire a Hand that was visible just before its removal.
    #[allow(dead_code, reason = "the rig handoff consumes retirement messages")]
    SquadLost {
        squad: SquadId,
        seat: Seat,
        cause: LossCause,
    },
}

/// A viewer-filtered batch from a completed step with losses or concealment.
#[derive(Message, Debug, PartialEq, Eq)]
pub(crate) struct StepLosses {
    /// Starting tick, as in SimEventMsg.
    #[allow(dead_code, reason = "the rig handoff consumes the source tick")]
    pub(crate) tick: Tick,
    pub(crate) changes: Vec<Casualty>,
}

#[derive(Resource, Default)]
pub(crate) struct CasualtyEvents {
    last_completed: Option<Tick>,
    pending: Vec<StepLosses>,
}

impl CasualtyEvents {
    /// Capture immediately after the step, while its raw events and both samples are available.
    /// Same-tick, repeated and nonadjacent pairs cannot produce losses.
    pub(crate) fn capture(&mut self, before: &StepSample, after: &StepSample, events: &[SimEvent]) {
        if before.tick.checked_add(1) != Some(after.tick)
            || self.last_completed.is_some_and(|last| last >= after.tick)
        {
            return;
        }
        self.last_completed = Some(after.tick);

        let mut changes = Vec::new();
        let mut removed = BTreeSet::new();
        let mut concealed = BTreeSet::new();
        let mut volleys: BTreeMap<SquadId, Option<Pos3>> = BTreeMap::new();
        for &event in events {
            match event {
                SimEvent::SquadLost { squad, seat, cause } => {
                    let Some(&hand) = before.hands.get(&squad) else {
                        continue;
                    };
                    if !hand.visible || after.hands.contains_key(&squad) || !removed.insert(squad) {
                        continue;
                    }
                    spend_slots(
                        &mut changes,
                        ShellFall {
                            squad,
                            slot: 0,
                            before: hand,
                            after: None,
                            cause: Some(cause),
                            impact_from: None,
                        },
                    );
                    changes.push(Casualty::SquadLost { squad, seat, cause });
                }
                SimEvent::VolleyFired {
                    squad,
                    target: Target::Squad(target),
                } => {
                    let origin = visible_volley_origin(before, after, squad);
                    // Any concealed or missing shooter vetoes direction, even if another volley
                    // is visible. The pool gives us no way to assign slots to particular hits.
                    volleys
                        .entry(target)
                        .and_modify(|previous| *previous = previous.and(origin))
                        .or_insert(origin);
                }
                _ => {}
            }
        }

        // Removals retain event order. Damage on surviving Hand records has no per-hit slot
        // attribution, so order it by squad ID, then spend the highest remaining slot first.
        for (&squad, &old) in &before.hands {
            let Some(&new) = after.hands.get(&squad) else {
                continue;
            };
            if !old.visible {
                continue;
            }
            if !new.visible {
                concealed.insert(squad);
                changes.push(Casualty::Concealed { squad });
                continue;
            }
            if new.living >= old.living {
                continue;
            }
            let volley = volleys.get(&squad).copied();
            let flooded = exposed_to_flood(old, after);
            let cause = match (volley.is_some(), flooded) {
                (true, false) => Some(LossCause::Combat),
                (false, true) => Some(LossCause::Flood),
                _ => None,
            };
            spend_slots(
                &mut changes,
                ShellFall {
                    squad,
                    slot: 0,
                    before: old,
                    after: Some(new),
                    cause,
                    impact_from: volley.flatten().filter(|_| !flooded),
                },
            );
        }

        if !concealed.is_empty() {
            self.pending.retain_mut(|batch| {
                batch.changes.retain(|change| {
                    !matches!(change, Casualty::ShellFall(fall) if concealed.contains(&fall.squad))
                });
                !batch.changes.is_empty()
            });
        }
        if !changes.is_empty() {
            self.pending.push(StepLosses {
                tick: before.tick,
                changes,
            });
        }
    }

    /// Drain in step order. Concealment has already withdrawn earlier undrained falls.
    pub(crate) fn drain(&mut self) -> impl Iterator<Item = StepLosses> + '_ {
        self.pending.drain(..)
    }
}

fn visible_volley_origin(before: &StepSample, after: &StepSample, squad: SquadId) -> Option<Pos3> {
    before.hands.get(&squad).filter(|hand| hand.visible)?;
    let hand = after.hands.get(&squad).filter(|hand| hand.visible)?;
    Some(hand.at)
}

fn exposed_to_flood(hand: HandSample, after: &StepSample) -> bool {
    // Flood damage is applied at the pre-movement place, using the new tide flags.
    match hand.place {
        Place::Ground { island, .. } | Place::Transfer { island, .. } => {
            !hand.flood_immune && after.flooded_islands.contains(&island)
        }
        Place::Span { .. } => false,
    }
}

fn spend_slots(changes: &mut Vec<Casualty>, fall: ShellFall) {
    let remaining = fall.after.map_or(0, |hand| hand.living);
    changes.extend(
        (remaining..fall.before.living)
            .rev()
            .map(|slot| Casualty::ShellFall(ShellFall { slot, ..fall })),
    );
}

#[cfg(test)]
mod soldiers_events {
    use super::*;
    use af_sim::{Order, Pos2, data::GameData, metres, trace::CommandLog};

    const FRIEND: SquadId = SquadId(1);
    const ENEMY: SquadId = SquadId(2);
    const OTHER: SquadId = SquadId(3);
    const ISLAND: IslandId = IslandId(1);
    // M3R's 2 × √s for a 1.65 m Shell and a 0.977325 m bind height at Roadside scale 1.84.
    const EXPECTED_KICK_MPS: f32 = 1.915_77;
    const PLATEAU_FIREFIGHT: &str =
        include_str!("../../../af_sim/tests/fixtures/plateau_firefight.log");
    const SINK_FLOOD: &str = include_str!("../../../af_sim/tests/fixtures/sink_flood_and_fall.log");

    fn replay_fixture(fixture: &str) -> (Sim, CommandLog) {
        let log = CommandLog::from_text(fixture).unwrap();
        let sim = Sim::new(GameData::builtin(), &log.setup).unwrap();
        (sim, log)
    }

    fn hand(seat: Seat, living: u8, visible: bool) -> HandSample {
        HandSample {
            seat,
            place: Place::Ground {
                island: ISLAND,
                layer: Layer::Deck,
                pos: Pos2::default(),
            },
            section: Some(SectionId(2)),
            at: Pos3::default(),
            living,
            visible,
            flood_immune: false,
        }
    }

    fn sample(tick: Tick, hands: &[(SquadId, HandSample)]) -> StepSample {
        StepSample {
            tick,
            hands: hands.iter().copied().collect(),
            flooded_islands: BTreeSet::new(),
        }
    }

    fn volley(squad: SquadId, target: SquadId) -> SimEvent {
        SimEvent::VolleyFired {
            squad,
            target: Target::Squad(target),
        }
    }

    fn loss(squad: SquadId, seat: Seat, cause: LossCause) -> SimEvent {
        SimEvent::SquadLost { squad, seat, cause }
    }

    fn falls(batch: &StepLosses) -> impl Iterator<Item = &ShellFall> {
        batch.changes.iter().filter_map(|change| match change {
            Casualty::ShellFall(fall) => Some(fall),
            _ => None,
        })
    }

    fn slots(batch: &StepLosses) -> Vec<(SquadId, u8)> {
        falls(batch).map(|fall| (fall.squad, fall.slot)).collect()
    }

    #[test]
    fn firefight_samples_keep_concealed_hands_and_respect_the_active_layer() {
        let (mut sim, log) = replay_fixture(PLATEAU_FIREFIGHT);
        let salvage = SquadId(7);
        let owner = StepSample::from_sim(&sim, Seat::East, Layer::Deck);
        let observer = StepSample::from_sim(&sim, Seat::West, Layer::Deck);
        let hand = HandSample {
            seat: Seat::East,
            place: Place::Ground {
                island: ISLAND,
                layer: Layer::Deck,
                pos: Pos2 {
                    x: metres(34),
                    y: metres(6),
                },
            },
            section: Some(SectionId(3)),
            at: Pos3 {
                x: metres(-257),
                y: metres(6),
                alt: metres(420),
            },
            living: 5,
            visible: true,
            flood_immune: true,
        };
        assert_eq!(owner.tick, 0);
        assert_eq!(owner.hands[&salvage], hand);
        assert_eq!(observer.hands.len(), 8);
        assert_eq!(
            observer.hands[&salvage],
            HandSample {
                visible: false,
                ..hand
            }
        );

        sim.step(log.for_tick(sim.tick()));
        let revealed = StepSample::from_sim(&sim, Seat::West, Layer::Deck);
        assert_eq!(revealed.tick, 1);
        assert_eq!(revealed.hands[&salvage], hand);
        assert!(!revealed.hands[&SquadId(8)].visible);
        for seat in Seat::BOTH {
            let underside = StepSample::from_sim(&sim, seat, Layer::Underside);
            assert_eq!(underside.hands.len(), 8);
            assert!(underside.hands.values().all(|hand| !hand.visible));
        }
        let mut accounting = CasualtyEvents::default();
        accounting.capture(&observer, &revealed, sim.events());
        assert_eq!(accounting.drain().count(), 0);
    }

    #[test]
    fn firefight_spends_each_slot_once_before_retiring_the_zero_hp_hand() {
        let (mut sim, log) = replay_fixture(PLATEAU_FIREFIGHT);
        let salvage = SquadId(7);
        let mut accounting = CasualtyEvents::default();
        let mut before = StepSample::from_sim(&sim, Seat::East, Layer::Deck);
        while sim.tick() < 271 {
            sim.step(log.for_tick(sim.tick()));
            let after = StepSample::from_sim(&sim, Seat::East, Layer::Deck);
            accounting.capture(&before, &after, sim.events());
            before = after;
        }
        assert_eq!(before.hands[&salvage].living, 1);

        let west_before = StepSample::from_sim(&sim, Seat::West, Layer::Deck);
        sim.step(log.for_tick(sim.tick()));
        let zero = StepSample::from_sim(&sim, Seat::East, Layer::Deck);
        assert_eq!(zero.hands[&salvage].living, 0);
        assert!(zero.hands[&salvage].visible);
        accounting.capture(&before, &zero, sim.events());
        accounting.capture(&before, &zero, sim.events());

        let west_zero = StepSample::from_sim(&sim, Seat::West, Layer::Deck);
        let mut west = CasualtyEvents::default();
        west.capture(&west_before, &west_zero, sim.events());
        let batch = west.drain().next().unwrap();
        let kick = falls(&batch)
            .find(|fall| fall.squad == salvage)
            .unwrap()
            .impact_velocity_change();
        assert!(kick.is_finite());
        assert!((kick.length() - EXPECTED_KICK_MPS).abs() < 0.000_01);

        sim.step(log.for_tick(sim.tick()));
        let removed = StepSample::from_sim(&sim, Seat::East, Layer::Deck);
        assert!(!removed.hands.contains_key(&salvage));
        accounting.capture(&zero, &removed, sim.events());
        accounting.capture(&zero, &removed, sim.events());

        let batches: Vec<_> = accounting.drain().collect();
        let spent: Vec<_> = batches
            .iter()
            .flat_map(|batch| falls(batch).map(move |fall| (batch.tick, fall)))
            .filter(|(_, fall)| fall.squad == salvage)
            .collect();
        assert_eq!(
            spent.iter().map(|(_, fall)| fall.slot).collect::<Vec<_>>(),
            [4, 3, 2, 1, 0]
        );
        assert_eq!(spent[4].0, 271);
        assert_eq!(spent[4].1.cause, Some(LossCause::Combat));
        assert_eq!(
            batches
                .iter()
                .flat_map(|batch| batch
                    .changes
                    .iter()
                    .map(move |change| (batch.tick, *change)))
                .filter(|(_, change)| {
                    matches!(change, Casualty::SquadLost { squad, .. } if *squad == salvage)
                })
                .collect::<Vec<_>>(),
            [(
                272,
                Casualty::SquadLost {
                    squad: salvage,
                    seat: Seat::East,
                    cause: LossCause::Combat,
                },
            )]
        );
    }

    #[test]
    fn sink_flood_samples_only_spend_visible_nonimmune_slots() {
        let (mut sim, log) = replay_fixture(SINK_FLOOD);
        let sink = IslandId(6);
        while sim.tick() < 3_351 {
            sim.step(log.for_tick(sim.tick()));
        }
        let mut before = Seat::BOTH.map(|seat| StepSample::from_sim(&sim, seat, Layer::Deck));
        let [mut west, mut east] = Seat::BOTH.map(|_| CasualtyEvents::default());
        assert!(!before[0].flooded_islands.contains(&sink));
        assert!(before[0].hands[&FRIEND].visible);
        assert!(!before[0].hands[&FRIEND].flood_immune);
        assert!(!before[1].hands[&FRIEND].visible);
        assert!(before[1].hands[&ENEMY].flood_immune);

        while sim.tick() <= 4_450 {
            let tick = sim.tick();
            sim.step(log.for_tick(tick));
            let after = Seat::BOTH.map(|seat| StepSample::from_sim(&sim, seat, Layer::Deck));
            assert_eq!(after[0].flooded_islands.contains(&sink), tick < 4_450);
            west.capture(&before[0], &after[0], sim.events());
            east.capture(&before[1], &after[1], sim.events());
            before = after;
        }

        assert_eq!(before[1].hands[&FRIEND].living, 2);
        assert_eq!(before[1].hands[&ENEMY].living, 5);
        assert_eq!(east.drain().count(), 0);
        let batches: Vec<_> = west.drain().collect();
        let spent: Vec<_> = batches.iter().flat_map(falls).collect();
        assert!(
            spent
                .iter()
                .all(|fall| fall.impact_velocity_change() == Vec3::ZERO)
        );
        assert_eq!(
            spent
                .iter()
                .map(|fall| (fall.squad, fall.slot, fall.cause, fall.impact_from))
                .collect::<Vec<_>>(),
            [4, 3, 2].map(|slot| (FRIEND, slot, Some(LossCause::Flood), None))
        );
    }

    #[test]
    fn bulwark_loses_one_slot_at_the_exact_milli_hp_boundary() {
        let data = GameData::builtin();
        let unit = data.unit_named("Bulwark Squad").unwrap();
        let mut sample_hand = hand(Seat::West, 5, true);
        let mut squad = Squad {
            id: FRIEND,
            seat: sample_hand.seat,
            unit,
            hp: 700_000,
            place: sample_hand.place,
            order: Order::Idle,
            step_carry: 0,
            still_ticks: 0,
            accumulator: 0,
            suppression: 0,
            last_fired_on: 0,
            target: None,
        };
        let mut sample_hp = |tick, hp| {
            squad.hp = hp;
            sample_hand.living = squad.living(data.unit(unit));
            sample(tick, &[(FRIEND, sample_hand)])
        };
        let full = sample_hp(19, 700_000);
        let partial = sample_hp(20, 560_001);
        let threshold = sample_hp(21, 560_000);
        let mut accounting = CasualtyEvents::default();
        accounting.capture(&full, &partial, &[volley(ENEMY, FRIEND)]);
        assert_eq!(accounting.drain().count(), 0);
        accounting.capture(&partial, &threshold, &[volley(ENEMY, FRIEND)]);
        let batches: Vec<_> = accounting.drain().collect();
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].tick, 20);
        assert_eq!(slots(&batches[0]), [(FRIEND, 4)]);
    }

    #[test]
    fn consecutive_steps_before_a_draw_keep_all_slots_and_retire_at_removal() {
        let five = hand(Seat::West, 5, true);
        let two = HandSample { living: 2, ..five };
        let zero = HandSample { living: 0, ..five };
        let mut accounting = CasualtyEvents::default();
        accounting.capture(
            &sample(40, &[(FRIEND, five)]),
            &sample(41, &[(FRIEND, two)]),
            &[],
        );
        accounting.capture(
            &sample(41, &[(FRIEND, two)]),
            &sample(42, &[(FRIEND, zero)]),
            &[],
        );
        accounting.capture(
            &sample(42, &[(FRIEND, zero)]),
            &sample(43, &[]),
            &[loss(FRIEND, Seat::West, LossCause::Combat)],
        );
        let batches: Vec<_> = accounting.drain().collect();
        assert_eq!(
            batches.iter().map(|batch| batch.tick).collect::<Vec<_>>(),
            [40, 41, 42]
        );
        assert_eq!(slots(&batches[0]), [(FRIEND, 4), (FRIEND, 3), (FRIEND, 2)]);
        assert_eq!(slots(&batches[1]), [(FRIEND, 1), (FRIEND, 0)]);
        assert_eq!(
            batches[2].changes,
            [Casualty::SquadLost {
                squad: FRIEND,
                seat: Seat::West,
                cause: LossCause::Combat,
            }]
        );
        assert_eq!(accounting.drain().count(), 0);
    }

    #[test]
    fn mutual_zero_uses_id_order_but_following_removals_keep_sim_order() {
        let west = hand(Seat::West, 1, true);
        let east = hand(Seat::East, 1, true);
        let before = sample(10, &[(ENEMY, east), (FRIEND, west)]);
        let zero = sample(
            11,
            &[
                (ENEMY, HandSample { living: 0, ..east }),
                (FRIEND, HandSample { living: 0, ..west }),
            ],
        );
        let mut accounting = CasualtyEvents::default();
        accounting.capture(
            &before,
            &zero,
            &[volley(FRIEND, ENEMY), volley(ENEMY, FRIEND)],
        );
        accounting.capture(
            &zero,
            &sample(12, &[]),
            &[
                loss(ENEMY, Seat::East, LossCause::Combat),
                loss(FRIEND, Seat::West, LossCause::Combat),
            ],
        );
        let batches: Vec<_> = accounting.drain().collect();
        assert_eq!(batches.len(), 2);
        assert_eq!(slots(&batches[0]), [(FRIEND, 0), (ENEMY, 0)]);
        assert_eq!(
            batches[1].changes,
            [
                Casualty::SquadLost {
                    squad: ENEMY,
                    seat: Seat::East,
                    cause: LossCause::Combat
                },
                Casualty::SquadLost {
                    squad: FRIEND,
                    seat: Seat::West,
                    cause: LossCause::Combat
                },
            ]
        );
    }

    #[test]
    fn a_five_to_zero_hit_then_removal_spends_five_even_before_the_first_draw() {
        let target = hand(Seat::West, 5, true);
        let shooter = hand(Seat::East, 5, true);
        let before = sample(10, &[(FRIEND, target), (ENEMY, shooter)]);
        let zero = sample(
            11,
            &[
                (
                    FRIEND,
                    HandSample {
                        living: 0,
                        ..target
                    },
                ),
                (ENEMY, shooter),
            ],
        );
        let removed = sample(12, &[(ENEMY, shooter)]);
        let mut accounting = CasualtyEvents::default();
        accounting.capture(&before, &zero, &[volley(ENEMY, FRIEND)]);
        accounting.capture(
            &zero,
            &removed,
            &[loss(FRIEND, Seat::West, LossCause::Combat)],
        );
        let batches: Vec<_> = accounting.drain().collect();
        assert_eq!(batches.len(), 2);
        assert_eq!(
            slots(&batches[0]),
            [
                (FRIEND, 4),
                (FRIEND, 3),
                (FRIEND, 2),
                (FRIEND, 1),
                (FRIEND, 0)
            ]
        );
        assert_eq!(
            batches[1].changes,
            [Casualty::SquadLost {
                squad: FRIEND,
                seat: Seat::West,
                cause: LossCause::Combat,
            }]
        );
    }

    #[test]
    fn last_authorized_volley_supplies_the_origin_for_each_spent_slot() {
        let target = hand(Seat::West, 5, true);
        let first = HandSample {
            at: Pos3 {
                x: metres(20),
                ..Pos3::default()
            },
            ..hand(Seat::East, 5, true)
        };
        let last = HandSample {
            at: Pos3 {
                x: metres(40),
                ..Pos3::default()
            },
            ..first
        };
        let moved = HandSample {
            at: Pos3 {
                x: metres(45),
                y: metres(-10),
                alt: metres(100),
            },
            ..last
        };
        let after = HandSample {
            at: Pos3 {
                x: metres(42),
                y: metres(-6),
                alt: metres(88),
            },
            living: 2,
            ..target
        };
        let mut accounting = CasualtyEvents::default();
        accounting.capture(
            &sample(0, &[(FRIEND, target), (ENEMY, last), (OTHER, first)]),
            &sample(1, &[(FRIEND, after), (ENEMY, moved), (OTHER, first)]),
            &[
                volley(OTHER, FRIEND),
                volley(ENEMY, FRIEND),
                volley(SquadId(90), ENEMY),
            ],
        );
        let batch = accounting.drain().next().unwrap();
        assert_eq!(slots(&batch), [(FRIEND, 4), (FRIEND, 3), (FRIEND, 2)]);
        // In Bevy, altitude is Y and the simulation's Y is Z.
        let expected = Vec3::new(-3.0, -12.0, 4.0) * (EXPECTED_KICK_MPS / 13.0);
        for fall in falls(&batch) {
            assert_eq!(fall.before, target);
            assert_eq!(fall.after, Some(after));
            assert_eq!(fall.cause, Some(LossCause::Combat));
            assert_eq!(fall.impact_from, Some(moved.at));
            assert!(
                fall.impact_velocity_change()
                    .abs_diff_eq(expected, 0.000_01)
            );
        }
    }

    #[test]
    fn an_authorized_volley_at_the_same_position_has_no_kick() {
        let target = hand(Seat::West, 5, true);
        let shooter = hand(Seat::East, 5, true);
        let hurt = HandSample {
            living: 4,
            ..target
        };
        let mut accounting = CasualtyEvents::default();
        accounting.capture(
            &sample(0, &[(FRIEND, target), (ENEMY, shooter)]),
            &sample(1, &[(FRIEND, hurt), (ENEMY, shooter)]),
            &[volley(ENEMY, FRIEND)],
        );
        let batch = accounting.drain().next().unwrap();
        let fall = falls(&batch).next().unwrap();
        assert_eq!(fall.impact_from, Some(target.at));
        assert_eq!(fall.impact_velocity_change(), Vec3::ZERO);
    }

    #[test]
    fn a_concealed_new_or_missing_shooter_vetoes_direction_in_either_volley_order() {
        let target = hand(Seat::West, 5, true);
        let visible = HandSample {
            at: Pos3 {
                x: metres(20),
                ..Pos3::default()
            },
            ..hand(Seat::East, 5, true)
        };
        let hidden = HandSample {
            visible: false,
            ..visible
        };
        for (old, new) in [
            (Some(hidden), Some(hidden)),
            (Some(hidden), Some(visible)),
            (Some(visible), Some(hidden)),
            (None, Some(visible)),
            (Some(visible), None),
            (None, None),
        ] {
            let mut before = sample(0, &[(FRIEND, target), (ENEMY, visible)]);
            let mut after = sample(
                1,
                &[
                    (
                        FRIEND,
                        HandSample {
                            living: 4,
                            ..target
                        },
                    ),
                    (ENEMY, visible),
                ],
            );
            before.hands.extend(old.map(|sample| (OTHER, sample)));
            after.hands.extend(new.map(|sample| (OTHER, sample)));
            for volleys in [
                [volley(OTHER, FRIEND), volley(ENEMY, FRIEND)],
                [volley(ENEMY, FRIEND), volley(OTHER, FRIEND)],
            ] {
                let mut accounting = CasualtyEvents::default();
                accounting.capture(&before, &after, &volleys);
                let batch = accounting.drain().next().unwrap();
                assert_eq!(slots(&batch), [(FRIEND, 4)]);
                let fall = falls(&batch).next().unwrap();
                assert_eq!(fall.impact_from, None);
                assert_eq!(fall.impact_velocity_change(), Vec3::ZERO);
            }
        }
    }

    #[test]
    fn interleaved_volleys_veto_origins_only_for_the_hand_hit_by_a_concealed_shooter() {
        let a = FRIEND;
        let b = SquadId(4);
        let b_first = SquadId(6);
        let b_last = SquadId(5);
        let shooter = |x, visible| HandSample {
            at: Pos3 {
                x: metres(x),
                ..Pos3::default()
            },
            ..hand(Seat::East, 5, visible)
        };
        let last = shooter(40, true);
        let step = |tick, living_a, living_b| {
            sample(
                tick,
                &[
                    (a, hand(Seat::West, living_a, true)),
                    (b, hand(Seat::West, living_b, true)),
                    (ENEMY, shooter(10, true)),
                    (OTHER, shooter(20, false)),
                    (b_first, shooter(30, true)),
                    (b_last, last),
                ],
            )
        };
        let before = step(10, 5, 4);
        let after = step(11, 3, 1);

        for (a_first, a_last) in [(ENEMY, OTHER), (OTHER, ENEMY)] {
            let mut accounting = CasualtyEvents::default();
            accounting.capture(
                &before,
                &after,
                &[
                    volley(b_first, b),
                    volley(a_first, a),
                    volley(b_last, b),
                    volley(a_last, a),
                ],
            );
            let batches: Vec<_> = accounting.drain().collect();
            assert_eq!(batches.len(), 1);
            let batch = &batches[0];
            assert_eq!(batch.tick, 10);
            assert_eq!(batch.changes.len(), 5);
            assert_eq!(
                falls(batch)
                    .map(|fall| (fall.squad, fall.slot, fall.impact_from))
                    .collect::<Vec<_>>(),
                [
                    (a, 4, None),
                    (a, 3, None),
                    (b, 3, Some(last.at)),
                    (b, 2, Some(last.at)),
                    (b, 1, Some(last.at)),
                ],
                "first shooter at A: {a_first:?}"
            );
            assert_eq!(accounting.drain().count(), 0);
        }
    }

    #[test]
    fn a_skipped_step_repeated_capture_or_tick_gap_spends_nothing() {
        let five = hand(Seat::West, 5, true);
        let before = sample(5, &[(FRIEND, five)]);
        let after = sample(6, &[(FRIEND, HandSample { living: 4, ..five })]);
        let later = sample(8, &[(FRIEND, HandSample { living: 2, ..five })]);
        let stale = [
            volley(ENEMY, FRIEND),
            loss(FRIEND, Seat::West, LossCause::Combat),
        ];
        let mut accounting = CasualtyEvents::default();
        accounting.capture(&before, &after, &[]);
        let batch = accounting.drain().next().unwrap();
        assert_eq!(slots(&batch), [(FRIEND, 4)]);
        let fall = falls(&batch).next().unwrap();
        assert_eq!(fall.cause, None);
        assert_eq!(fall.impact_velocity_change(), Vec3::ZERO);
        accounting.capture(&after, &after, &stale);
        accounting.capture(&before, &after, &stale);
        accounting.capture(&after, &later, &[]);
        assert_eq!(accounting.drain().count(), 0);
        accounting.capture(
            &later,
            &sample(9, &[(FRIEND, HandSample { living: 1, ..five })]),
            &[],
        );
        let batch = accounting.drain().next().unwrap();
        assert_eq!(batch.tick, 8);
        assert_eq!(slots(&batch), [(FRIEND, 1)]);
    }

    #[test]
    fn new_and_newly_seen_damaged_hands_begin_with_the_current_slots() {
        let enemy = hand(Seat::East, 5, false);
        let revealed = HandSample {
            living: 3,
            visible: true,
            ..enemy
        };
        let new = hand(Seat::West, 2, true);
        let before = sample(0, &[(ENEMY, enemy)]);
        let after = sample(1, &[(ENEMY, revealed), (FRIEND, new)]);
        let next = sample(
            2,
            &[
                (
                    ENEMY,
                    HandSample {
                        living: 2,
                        ..revealed
                    },
                ),
                (FRIEND, HandSample { living: 1, ..new }),
            ],
        );
        let mut accounting = CasualtyEvents::default();
        accounting.capture(&before, &after, &[volley(FRIEND, ENEMY)]);
        assert_eq!(accounting.drain().count(), 0);
        accounting.capture(&after, &next, &[]);
        let batch = accounting.drain().next().unwrap();
        assert_eq!(slots(&batch), [(FRIEND, 1), (ENEMY, 2)]);
    }

    #[test]
    fn a_layer_or_sight_hide_cancels_the_effect_even_if_revealed_before_draw() {
        for seat in Seat::BOTH {
            let visible = hand(seat, 5, true);
            let hit = HandSample {
                living: 4,
                ..visible
            };
            let hidden = HandSample {
                living: 2,
                visible: false,
                ..hit
            };
            let shown_again = HandSample {
                visible: true,
                ..hidden
            };
            let before = sample(10, &[(ENEMY, visible)]);
            let hurt = sample(11, &[(ENEMY, hit)]);
            let concealed = sample(12, &[(ENEMY, hidden)]);
            let reveal = sample(13, &[(ENEMY, shown_again)]);
            let mut accounting = CasualtyEvents::default();
            accounting.capture(&before, &hurt, &[]);
            accounting.capture(&hurt, &concealed, &[volley(FRIEND, ENEMY)]);
            accounting.capture(&concealed, &reveal, &[]);
            let batches: Vec<_> = accounting.drain().collect();
            assert_eq!(batches.len(), 1);
            assert_eq!(batches[0].tick, 11);
            assert_eq!(batches[0].changes, [Casualty::Concealed { squad: ENEMY }]);
        }
    }

    #[test]
    fn concealment_cancels_only_earlier_undrawn_falls_for_that_hand() {
        let friend = hand(Seat::West, 5, true);
        let enemy = hand(Seat::East, 5, true);
        let friend_hit = HandSample {
            living: 4,
            ..friend
        };
        let enemy_hit = HandSample { living: 4, ..enemy };
        let enemy_hit_again = HandSample { living: 3, ..enemy };
        let hidden = HandSample {
            visible: false,
            ..enemy_hit_again
        };
        let enemy_hit_after_reveal = HandSample { living: 2, ..enemy };
        let samples = [
            sample(20, &[(FRIEND, friend), (ENEMY, enemy)]),
            sample(21, &[(FRIEND, friend_hit), (ENEMY, enemy_hit)]),
            sample(22, &[(FRIEND, friend_hit), (ENEMY, enemy_hit_again)]),
            sample(23, &[(FRIEND, friend_hit), (ENEMY, hidden)]),
            sample(24, &[(FRIEND, friend_hit), (ENEMY, enemy_hit_again)]),
            sample(25, &[(FRIEND, friend_hit), (ENEMY, enemy_hit_after_reveal)]),
        ];
        let mut accounting = CasualtyEvents::default();
        for pair in samples.windows(2) {
            accounting.capture(&pair[0], &pair[1], &[]);
        }

        let batches: Vec<_> = accounting.drain().collect();
        assert_eq!(
            batches.iter().map(|batch| batch.tick).collect::<Vec<_>>(),
            [20, 22, 24]
        );
        assert_eq!(slots(&batches[0]), [(FRIEND, 4)]);
        assert_eq!(batches[1].changes, [Casualty::Concealed { squad: ENEMY }]);
        assert_eq!(slots(&batches[2]), [(ENEMY, 2)]);
    }

    #[test]
    fn a_hidden_loss_publishes_neither_falls_nor_retirement() {
        let hidden = hand(Seat::East, 5, false);
        let before = sample(1, &[(ENEMY, hidden)]);
        let damaged = sample(
            2,
            &[(
                ENEMY,
                HandSample {
                    living: 2,
                    ..hidden
                },
            )],
        );
        let mut accounting = CasualtyEvents::default();
        accounting.capture(&before, &damaged, &[volley(FRIEND, ENEMY)]);
        accounting.capture(
            &damaged,
            &sample(3, &[]),
            &[loss(ENEMY, Seat::East, LossCause::Fall)],
        );
        assert_eq!(accounting.drain().count(), 0);
    }

    #[test]
    fn losing_authorization_without_damage_still_cancels_detached_effects() {
        let visible = hand(Seat::East, 4, true);
        let hidden = HandSample {
            visible: false,
            ..visible
        };
        let mut accounting = CasualtyEvents::default();
        accounting.capture(
            &sample(60, &[(ENEMY, visible)]),
            &sample(61, &[(ENEMY, hidden)]),
            &[],
        );
        accounting.capture(
            &sample(61, &[(ENEMY, hidden)]),
            &sample(62, &[(ENEMY, hidden)]),
            &[],
        );
        let batches: Vec<_> = accounting.drain().collect();
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].changes, [Casualty::Concealed { squad: ENEMY }]);
    }

    #[test]
    fn direct_removals_spend_only_remaining_slots_before_retiring_the_hand() {
        for (cause, living) in [
            (LossCause::Flood, 2),
            (LossCause::Swallow, 5),
            (LossCause::Fall, 3),
            (LossCause::SpanLost, 4),
        ] {
            let before = hand(Seat::East, living, true);
            let before = if cause == LossCause::SpanLost {
                HandSample {
                    place: Place::Span {
                        bridge: af_sim::BridgeId(0),
                        along: 10,
                    },
                    section: None,
                    ..before
                }
            } else {
                before
            };
            let event = loss(ENEMY, Seat::East, cause);
            let mut accounting = CasualtyEvents::default();
            accounting.capture(
                &sample(9, &[(ENEMY, before)]),
                &sample(10, &[]),
                &[event, event],
            );
            let batch = accounting.drain().next().unwrap();
            assert_eq!(
                slots(&batch),
                (0..living)
                    .rev()
                    .map(|slot| (ENEMY, slot))
                    .collect::<Vec<_>>(),
                "{cause:?}"
            );
            for fall in falls(&batch) {
                assert_eq!(fall.before, before);
                assert_eq!(fall.after, None);
                assert_eq!(fall.cause, Some(cause));
                assert_eq!(fall.impact_from, None);
                assert_eq!(fall.impact_velocity_change(), Vec3::ZERO);
            }
            assert_eq!(batch.changes.len(), usize::from(living) + 1);
            assert_eq!(
                batch.changes.last(),
                Some(&Casualty::SquadLost {
                    squad: ENEMY,
                    seat: Seat::East,
                    cause
                })
            );
        }
    }

    #[test]
    fn section_detachment_spends_no_slots_and_removal_spends_them_once() {
        let hand = hand(Seat::West, 5, true);
        let section = hand.section.unwrap();
        let mut accounting = CasualtyEvents::default();
        let before = sample(3, &[(FRIEND, hand)]);
        let detached = sample(4, &[(FRIEND, hand)]);
        accounting.capture(&before, &detached, &[SimEvent::SectionDetached { section }]);
        assert_eq!(accounting.drain().count(), 0);
        let gone = sample(5, &[]);
        let lost = loss(FRIEND, Seat::West, LossCause::Fall);
        let events = [lost, SimEvent::SectionGone { section }, lost];
        accounting.capture(&detached, &gone, &events);
        accounting.capture(&detached, &gone, &events);
        let batches: Vec<_> = accounting.drain().collect();
        assert_eq!(batches.len(), 1);
        let batch = &batches[0];
        assert_eq!(
            slots(batch),
            [
                (FRIEND, 4),
                (FRIEND, 3),
                (FRIEND, 2),
                (FRIEND, 1),
                (FRIEND, 0)
            ]
        );
        assert_eq!(batch.changes.len(), 6);
        assert_eq!(
            batch.changes.last(),
            Some(&Casualty::SquadLost {
                squad: FRIEND,
                seat: Seat::West,
                cause: LossCause::Fall,
            })
        );
        accounting.capture(&detached, &gone, &events);
        assert_eq!(accounting.drain().count(), 0);
    }

    #[test]
    fn pooled_flood_damage_falls_at_zero_and_mixed_damage_has_no_kick() {
        let target = hand(Seat::West, 1, true);
        let shooter = HandSample {
            at: Pos3 {
                x: metres(20),
                ..Pos3::default()
            },
            ..hand(Seat::East, 5, true)
        };
        for (immune, fired, expected, directional) in [
            (false, false, Some(LossCause::Flood), false),
            (false, true, None, false),
            (true, true, Some(LossCause::Combat), true),
        ] {
            let target = HandSample {
                flood_immune: immune,
                ..target
            };
            let before = sample(0, &[(FRIEND, target), (ENEMY, shooter)]);
            let mut after = sample(
                1,
                &[
                    (
                        FRIEND,
                        HandSample {
                            living: 0,
                            ..target
                        },
                    ),
                    (ENEMY, shooter),
                ],
            );
            after.flooded_islands.insert(ISLAND);
            let volley = [volley(ENEMY, FRIEND)];
            let mut accounting = CasualtyEvents::default();
            accounting.capture(&before, &after, if fired { &volley } else { &[] });
            let batch = accounting.drain().next().unwrap();
            assert_eq!(slots(&batch), [(FRIEND, 0)]);
            let fall = falls(&batch).next().unwrap();
            assert_eq!(fall.cause, expected);
            assert_eq!(fall.impact_from, directional.then_some(shooter.at));
            if directional {
                assert!(fall.impact_velocity_change().x < 0.0);
            } else {
                assert_eq!(fall.impact_velocity_change(), Vec3::ZERO);
            }
            if !fired {
                accounting.capture(
                    &after,
                    &sample(2, &[(ENEMY, shooter)]),
                    &[loss(FRIEND, Seat::West, LossCause::Flood)],
                );
                let batch = accounting.drain().next().unwrap();
                assert_eq!(
                    batch.changes,
                    [Casualty::SquadLost {
                        squad: FRIEND,
                        seat: Seat::West,
                        cause: LossCause::Flood
                    }]
                );
            }
        }
    }

    #[test]
    fn match_teardown_discards_pending_losses_and_resets_the_tick_guard() {
        let mut accounting = CasualtyEvents::default();
        let five = hand(Seat::West, 5, true);
        let four = HandSample { living: 4, ..five };
        accounting.capture(
            &sample(200, &[(FRIEND, five)]),
            &sample(201, &[(FRIEND, four)]),
            &[],
        );
        drop(accounting);
        let mut next_match = CasualtyEvents::default();
        assert_eq!(next_match.drain().count(), 0);
        next_match.capture(
            &sample(0, &[(FRIEND, five)]),
            &sample(1, &[(FRIEND, four)]),
            &[],
        );
        let batch = next_match.drain().next().unwrap();
        assert_eq!(batch.tick, 0);
        assert_eq!(slots(&batch), [(FRIEND, 4)]);
    }
}
