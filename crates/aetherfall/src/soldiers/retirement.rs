//! Retirement decisions and timing for one visual fall.
//!
//! DF can compile and run the colocated tests independently of the app module
//! declaration. From the worktree root, with the pinned Rust toolchain:
//!
//! ```sh
//! rustc --edition 2024 --test crates/aetherfall/src/soldiers/retirement.rs \
//!     -o /tmp/aetherfall-b036-retirement-tests
//! /tmp/aetherfall-b036-retirement-tests
//! ```

use std::time::Duration;

const SUPPORTED_REST: Duration = Duration::from_millis(600);
const FROZEN_HOLD: Duration = Duration::from_secs(2);
const FADE: Duration = Duration::from_millis(350);
const MAX_ACTIVE_AGE: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Support {
    Stable,
    Descending,
    Absent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Signals {
    /// Match time since the previous update.
    pub(crate) elapsed: Duration,
    pub(crate) paused: bool,
    /// Continuous rest at the end of this interval from `RestWindow::elapsed()`.
    /// The caller starts a fresh window when stable contact is interrupted or changes support.
    /// Supply zero until `RestWindow::observe` admits a sample on the current stable support.
    pub(crate) supported_rest: Duration,
    /// For an active fall, the current contact. For frozen remains, the original anchor.
    pub(crate) support: Support,
    /// Whether the current rendered tide covers the fall.
    pub(crate) immersed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    Faded,
    Immersed,
    SupportLost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Active,
    Frozen,
    /// Fade the support-relative pose.
    Fading,
    /// Fade the last pose in world space after timeout.
    Expiring,
    Gone(Ending),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    None,
    /// Retain the final pose relative to its support, then tear down the physical fall.
    Freeze,
    /// Tear down the physical fall. While expiring, retain its last pose for the fade.
    Teardown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Decision {
    pub(crate) phase: Phase,
    pub(crate) opacity: f32,
    /// One-shot action. If the phase is already gone, release the fall without retaining a pose.
    pub(crate) action: Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Active(Duration),
    Frozen(Duration),
    Expiring(Duration),
    Gone(Ending),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Retirement {
    state: State,
}

impl Default for Retirement {
    fn default() -> Self {
        Self {
            state: State::Active(Duration::ZERO),
        }
    }
}

impl Retirement {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Immersion and lost anchors apply immediately. Pause holds the clocks.
    pub(crate) fn advance(&mut self, signals: Signals) -> Decision {
        let action = match self.state {
            State::Gone(_) => Action::None,
            state if signals.immersed => {
                self.state = State::Gone(Ending::Immersed);
                if matches!(state, State::Active(_)) {
                    Action::Teardown
                } else {
                    Action::None
                }
            }
            State::Frozen(_) if signals.support == Support::Absent => {
                self.state = State::Gone(Ending::SupportLost);
                Action::None
            }
            _ if signals.paused => Action::None,
            State::Active(age) => self.advance_active(age, signals),
            State::Frozen(age) => {
                self.set_frozen(age.saturating_add(signals.elapsed));
                Action::None
            }
            State::Expiring(age) => {
                self.set_expiring(age.saturating_add(signals.elapsed));
                Action::None
            }
        };
        let (phase, opacity) = match self.state {
            State::Active(_) => (Phase::Active, 1.0),
            State::Frozen(age) if age < FROZEN_HOLD => (Phase::Frozen, 1.0),
            State::Frozen(age) => (Phase::Fading, fade_opacity(age - FROZEN_HOLD)),
            State::Expiring(age) => (Phase::Expiring, fade_opacity(age)),
            State::Gone(ending) => (Phase::Gone(ending), 0.0),
        };
        Decision {
            phase,
            opacity,
            action,
        }
    }

    fn advance_active(&mut self, age: Duration, signals: Signals) -> Action {
        let until_expiry = MAX_ACTIVE_AGE - age;
        if signals.support == Support::Stable
            && let Some(since_ready) = signals.supported_rest.checked_sub(SUPPORTED_REST)
        {
            // The supplied window locates the freeze within this interval. At a tie, freeze.
            let until_freeze = signals.elapsed.saturating_sub(since_ready);
            if until_freeze <= until_expiry {
                self.set_frozen(signals.elapsed - until_freeze);
                return Action::Freeze;
            }
        }
        if signals.elapsed >= until_expiry {
            self.set_expiring(signals.elapsed - until_expiry);
            Action::Teardown
        } else {
            self.state = State::Active(age + signals.elapsed);
            Action::None
        }
    }

    fn set_frozen(&mut self, age: Duration) {
        self.state = if age >= FROZEN_HOLD + FADE {
            State::Gone(Ending::Faded)
        } else {
            State::Frozen(age)
        };
    }

    fn set_expiring(&mut self, age: Duration) {
        self.state = if age >= FADE {
            State::Gone(Ending::Faded)
        } else {
            State::Expiring(age)
        };
    }
}

fn fade_opacity(age: Duration) -> f32 {
    (FADE - age).as_secs_f32() / FADE.as_secs_f32()
}

#[cfg(test)]
mod soldiers_retirement {
    use super::*;

    const fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    fn falling(elapsed: Duration) -> Signals {
        Signals {
            elapsed,
            paused: false,
            supported_rest: Duration::ZERO,
            support: Support::Absent,
            immersed: false,
        }
    }

    fn supported(elapsed: Duration, rest: Duration) -> Signals {
        Signals {
            supported_rest: rest,
            support: Support::Stable,
            ..falling(elapsed)
        }
    }

    fn frozen() -> Retirement {
        let mut fall = Retirement::default();
        assert_eq!(
            fall.advance(supported(ms(600), ms(600))).action,
            Action::Freeze
        );
        fall
    }

    #[test]
    fn only_a_complete_uninterrupted_rest_window_freezes() {
        let mut fall = Retirement::default();
        assert_eq!(
            fall.advance(supported(ms(599), ms(599))).phase,
            Phase::Active
        );
        assert_eq!(fall.advance(falling(ms(1))).action, Action::None);
        assert_eq!(
            fall.advance(supported(ms(599), ms(599))).phase,
            Phase::Active
        );

        let decision = fall.advance(supported(ms(1), ms(600)));
        assert_eq!(decision.phase, Phase::Frozen);
        assert_eq!(decision.action, Action::Freeze);
        assert_eq!(fall.advance(supported(ms(1), ms(601))).action, Action::None);
    }

    #[test]
    fn descending_or_absent_support_blocks_freeze_even_with_a_ready_window() {
        for support in [Support::Descending, Support::Absent] {
            let mut fall = Retirement::default();
            let decision = fall.advance(Signals {
                support,
                ..supported(ms(1_000), ms(1_000))
            });
            assert_eq!(decision.phase, Phase::Active);
            assert_eq!(decision.action, Action::None);
            assert_eq!(
                fall.advance(supported(ms(599), ms(599))).phase,
                Phase::Active
            );
            assert_eq!(
                fall.advance(supported(ms(1), ms(600))).action,
                Action::Freeze
            );
        }
    }

    #[test]
    fn a_frozen_shell_holds_for_two_seconds_and_fades_for_350_ms() {
        let mut fall = frozen();
        let decision = fall.advance(supported(ms(1_999), Duration::ZERO));
        assert_eq!((decision.phase, decision.opacity), (Phase::Frozen, 1.0));

        let decision = fall.advance(Signals {
            support: Support::Descending,
            ..falling(ms(1))
        });
        assert_eq!((decision.phase, decision.opacity), (Phase::Fading, 1.0));
        let decision = fall.advance(supported(ms(175), Duration::ZERO));
        assert_eq!((decision.phase, decision.opacity), (Phase::Fading, 0.5));
        let decision = fall.advance(supported(ms(174), Duration::ZERO));
        assert_eq!(decision.phase, Phase::Fading);
        assert!(decision.opacity > 0.0);
        let decision = fall.advance(supported(ms(1), Duration::ZERO));
        assert_eq!(decision.phase, Phase::Gone(Ending::Faded));
        assert_eq!(decision.opacity, 0.0);
        assert_eq!(decision.action, Action::None);
    }

    #[test]
    fn immersion_removes_fresh_active_frozen_and_fading_poses_immediately() {
        let mut fading = frozen();
        fading.advance(supported(ms(2_001), Duration::ZERO));
        let mut expiring = Retirement::default();
        expiring.advance(falling(ms(12_001)));
        let mut active = Retirement::default();
        active.advance(falling(ms(1)));
        for (mut fall, action) in [
            (Retirement::default(), Action::Teardown),
            (active, Action::Teardown),
            (frozen(), Action::None),
            (fading, Action::None),
            (expiring, Action::None),
        ] {
            let submerged = Signals {
                immersed: true,
                paused: true,
                ..falling(Duration::ZERO)
            };
            let decision = fall.advance(submerged);
            assert_eq!(decision.phase, Phase::Gone(Ending::Immersed));
            assert_eq!(decision.opacity, 0.0);
            assert_eq!(decision.action, action);
            assert_eq!(fall.advance(submerged).action, Action::None);
        }
    }

    #[test]
    fn immersion_wins_when_rest_and_expiry_are_due_in_the_same_step() {
        let mut fall = Retirement::default();
        fall.advance(falling(ms(11_400)));
        let decision = fall.advance(Signals {
            immersed: true,
            ..supported(ms(600), ms(600))
        });
        assert_eq!(
            decision,
            Decision {
                phase: Phase::Gone(Ending::Immersed),
                opacity: 0.0,
                action: Action::Teardown,
            }
        );
    }

    #[test]
    fn disappearance_removes_anchored_poses_at_once() {
        for held in [Duration::ZERO, ms(2_100)] {
            let mut fall = frozen();
            fall.advance(supported(held, Duration::ZERO));
            let decision = fall.advance(Signals {
                paused: true,
                ..falling(Duration::ZERO)
            });
            assert_eq!(decision.phase, Phase::Gone(Ending::SupportLost));
            assert_eq!(decision.opacity, 0.0);
            assert_eq!(decision.action, Action::None);
        }
    }

    #[test]
    fn timeout_tears_down_at_twelve_seconds_then_fades_without_an_anchor() {
        let mut fall = Retirement::default();
        assert_eq!(fall.advance(falling(ms(11_999))).phase, Phase::Active);
        let decision = fall.advance(falling(ms(1)));
        assert_eq!((decision.phase, decision.opacity), (Phase::Expiring, 1.0));
        assert_eq!(decision.action, Action::Teardown);

        let decision = fall.advance(falling(ms(175)));
        assert_eq!((decision.phase, decision.opacity), (Phase::Expiring, 0.5));
        assert_eq!(decision.action, Action::None);
        let decision = fall.advance(falling(ms(175)));
        assert_eq!(decision.phase, Phase::Gone(Ending::Faded));
        assert_eq!(decision.opacity, 0.0);
        assert_eq!(decision.action, Action::None);
    }

    #[test]
    fn rest_beats_expiry_at_a_tie_but_later_rest_cannot_freeze() {
        for (rest, action) in [(ms(601), Action::Freeze), (ms(600), Action::Teardown)] {
            let mut fall = Retirement::default();
            fall.advance(falling(ms(11_401)));
            assert_eq!(fall.advance(supported(ms(600), rest)).action, action);
        }
    }

    #[test]
    fn pause_preserves_active_hold_and_fade_clocks() {
        let mut fading = frozen();
        fading.advance(supported(ms(2_100), Duration::ZERO));
        let mut expiring = Retirement::default();
        expiring.advance(falling(ms(12_100)));
        for mut fall in [Retirement::default(), frozen(), fading, expiring] {
            let before = fall;
            let decision = fall.advance(Signals {
                paused: true,
                ..supported(Duration::MAX, ms(600))
            });
            assert_eq!(fall, before);
            assert_eq!(decision.action, Action::None);
        }
    }

    #[test]
    fn reset_reuses_active_expiring_frozen_fading_and_gone_records() {
        let mut fall = Retirement::default();
        fall.advance(falling(ms(599)));
        let mut expiring = Retirement::default();
        expiring.advance(falling(ms(12_100)));
        let mut fading = frozen();
        fading.advance(supported(ms(2_100), Duration::ZERO));
        let mut gone = frozen();
        gone.advance(falling(Duration::ZERO));

        for mut used in [fall, expiring, frozen(), fading, gone] {
            used.reset();
            assert_eq!(used, Retirement::default());
            assert_eq!(used.advance(supported(ms(1), ms(1))).phase, Phase::Active);
        }
    }

    #[test]
    fn equivalent_elapsed_partitions_preserve_phase_opacity_and_one_shot_actions() {
        for rest_start in [ms(11_400), ms(11_401)] {
            for total in [ms(12_175), ms(12_350), ms(14_175), ms(14_350)] {
                let mut whole = Retirement::default();
                let expected = whole.advance(supported(total, total - rest_start));
                for hz in [30, 60, 120] {
                    let frame = Duration::from_nanos(1_000_000_000 / hz);
                    let mut split = Retirement::default();
                    let mut elapsed = Duration::ZERO;
                    let mut decision = split.advance(falling(Duration::ZERO));
                    let mut action = Action::None;
                    while elapsed < total {
                        let step = frame.min(total - elapsed);
                        elapsed += step;
                        decision =
                            split.advance(supported(step, elapsed.saturating_sub(rest_start)));
                        if decision.action != Action::None {
                            assert_eq!(action, Action::None);
                            action = decision.action;
                        }
                    }
                    assert_eq!(split, whole, "{hz} Hz, rest from {rest_start:?}");
                    assert_eq!(decision.phase, expected.phase);
                    assert_eq!(decision.opacity, expected.opacity);
                    assert_eq!(action, expected.action);
                }
            }
        }
    }
}
