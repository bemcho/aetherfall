//! Retirement timing and retained root poses for one visual fall.

use std::time::Duration;

use af_sim::{
    SectionId,
    map::{Section, SectionState},
};
use bevy::{math::Vec3, prelude::Transform};

const SUPPORTED_REST: Duration = Duration::from_millis(600);
const FROZEN_HOLD: Duration = Duration::from_secs(2);
const FADE: Duration = Duration::from_millis(350);
const MAX_ACTIVE_AGE: Duration = Duration::from_secs(12);

pub(crate) struct PartVerticalBounds {
    pub(crate) min_y_m: f32,
    pub(crate) max_y_m: f32,
}

#[derive(Default)]
pub(crate) struct TideImmersion {
    /// Indices of parts to hide, in input order.
    pub(crate) submerged_parts: Vec<usize>,
    pub(crate) immersed: bool,
}

/// Use the current plane height from `sync_tide` and world-space bounds for every part.
/// A part is submerged when its top is strictly below the surface.
pub(crate) fn tide_immersion(surface_m: f32, parts: &[PartVerticalBounds]) -> TideImmersion {
    if !surface_m.is_finite() {
        return TideImmersion::default();
    }

    let mut submerged_parts = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        if part.min_y_m.is_finite()
            && part.max_y_m.is_finite()
            && part.min_y_m <= part.max_y_m
            && part.max_y_m < surface_m
        {
            submerged_parts.push(index);
        }
    }
    TideImmersion {
        immersed: !parts.is_empty() && submerged_parts.len() == parts.len(),
        submerged_parts,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Signals<'a> {
    /// Match time since the previous update.
    pub(crate) elapsed: Duration,
    pub(crate) paused: bool,
    /// Continuous rest at the end of this interval from `RestWindow::elapsed()`.
    /// The caller starts a fresh window when stable contact is interrupted or changes support.
    /// Supply zero until `RestWindow::observe` admits a sample on the current stable support.
    pub(crate) supported_rest: Duration,
    /// Section of the current finite top contact, used while the fall is active.
    pub(crate) contact: Option<SectionId>,
    /// Authoritative match sections, including those outside the collision sweep.
    pub(crate) sections: &'a [Section],
    /// Full immersion from `tide_immersion` for the current step.
    pub(crate) immersed: bool,
}

impl Signals<'_> {
    fn section(&self, id: SectionId) -> Option<&Section> {
        self.sections.iter().find(|section| section.id == id)
    }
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
    Freeze(SectionId),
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
    Frozen { anchor: SectionId, age: Duration },
    Expiring(Duration),
    Gone(Ending),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Retirement {
    state: State,
    /// Support-local while frozen or fading, world-space while expiring.
    retained_root: Option<Transform>,
}

impl Default for Retirement {
    fn default() -> Self {
        Self {
            state: State::Active(Duration::ZERO),
            retained_root: None,
        }
    }
}

impl Retirement {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Advance retirement and capture the final world root before physical teardown.
    /// Supply the identified, unscaled world root of the rendered support at capture.
    pub(crate) fn advance_with_root(
        &mut self,
        signals: Signals<'_>,
        world_root: Transform,
        support: Option<(SectionId, &Transform)>,
    ) -> Decision {
        let decision = self.advance(signals);
        match (decision.phase, decision.action) {
            (Phase::Frozen | Phase::Fading, Action::Freeze(anchor)) => {
                self.retained_root = support_root(anchor, support).map(|deck| {
                    let inverse = deck.rotation.inverse();
                    Transform {
                        translation: inverse * (world_root.translation - deck.translation),
                        rotation: inverse * world_root.rotation,
                        scale: world_root.scale,
                    }
                });
            }
            (Phase::Expiring, Action::Teardown) => self.retained_root = Some(world_root),
            _ => {}
        }
        decision
    }

    /// Project the stored root using the current rendered section root. A missing
    /// pose sample suppresses projection until the anchor is available again.
    pub(crate) fn root_pose(&self, support: Option<(SectionId, &Transform)>) -> Option<Transform> {
        let root = self.retained_root?;
        match self.state {
            State::Frozen { anchor, .. } => {
                Some(support_root(anchor, support)?.mul_transform(root))
            }
            State::Expiring(_) => Some(root),
            _ => None,
        }
    }

    /// Immersion and lost anchors apply immediately. Pause holds the clocks.
    pub(crate) fn advance(&mut self, signals: Signals<'_>) -> Decision {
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
            State::Frozen { anchor, .. }
                if signals
                    .section(anchor)
                    .is_none_or(|section| section.state == SectionState::Gone) =>
            {
                self.state = State::Gone(Ending::SupportLost);
                Action::None
            }
            _ if signals.paused => Action::None,
            State::Active(age) => self.advance_active(age, signals),
            State::Frozen { anchor, age } => {
                self.set_frozen(anchor, age.saturating_add(signals.elapsed));
                Action::None
            }
            State::Expiring(age) => {
                self.set_expiring(age.saturating_add(signals.elapsed));
                Action::None
            }
        };
        let (phase, opacity) = match self.state {
            State::Active(_) => (Phase::Active, 1.0),
            State::Frozen { age, .. } if age < FROZEN_HOLD => (Phase::Frozen, 1.0),
            State::Frozen { age, .. } => (Phase::Fading, fade_opacity(age - FROZEN_HOLD)),
            State::Expiring(age) => (Phase::Expiring, fade_opacity(age)),
            State::Gone(ending) => {
                self.retained_root = None;
                (Phase::Gone(ending), 0.0)
            }
        };
        Decision {
            phase,
            opacity,
            action,
        }
    }

    fn advance_active(&mut self, age: Duration, signals: Signals<'_>) -> Action {
        let until_expiry = MAX_ACTIVE_AGE - age;
        if let Some(since_ready) = signals.supported_rest.checked_sub(SUPPORTED_REST)
            && let Some(anchor) = signals.contact
            && signals.section(anchor).is_some_and(Section::attached)
        {
            // The supplied window locates the freeze within this interval. At a tie, freeze.
            let until_freeze = signals.elapsed.saturating_sub(since_ready);
            if until_freeze <= until_expiry {
                self.set_frozen(anchor, signals.elapsed - until_freeze);
                return Action::Freeze(anchor);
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

    fn set_frozen(&mut self, anchor: SectionId, age: Duration) {
        self.state = if age >= FROZEN_HOLD + FADE {
            State::Gone(Ending::Faded)
        } else {
            State::Frozen { anchor, age }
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

fn support_root(anchor: SectionId, support: Option<(SectionId, &Transform)>) -> Option<&Transform> {
    let (section, root) = support?;
    (section == anchor
        && root.translation.is_finite()
        && root.rotation.is_normalized()
        && root.scale == Vec3::ONE)
        .then_some(root)
}

fn fade_opacity(age: Duration) -> f32 {
    (FADE - age).as_secs_f32() / FADE.as_secs_f32()
}

#[cfg(test)]
mod soldiers_retirement {
    use std::f32::consts::FRAC_PI_2;

    use af_sim::{Cell, CellRect, Half, IslandId, SectionRole};
    use bevy::math::Quat;

    use super::*;

    const ANCHOR: Section = Section {
        id: SectionId(1),
        island: IslandId(0),
        half: Half::South,
        role: SectionRole::Plain,
        cells: CellRect {
            min: Cell { col: 0, row: 0 },
            cols: 1,
            rows: 1,
        },
        state: SectionState::Stable,
        fall_refused: false,
        countdown_by: None,
    };
    const DESCENDING: Section = Section {
        state: SectionState::Falling { alt: 1, speed: 1 },
        ..ANCHOR
    };
    const NEIGHBOUR: Section = Section {
        id: SectionId(2),
        ..ANCHOR
    };

    const fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    fn falling(elapsed: Duration) -> Signals<'static> {
        Signals {
            elapsed,
            paused: false,
            supported_rest: Duration::ZERO,
            contact: None,
            sections: &[ANCHOR],
            immersed: false,
        }
    }

    fn supported(elapsed: Duration, rest: Duration) -> Signals<'static> {
        Signals {
            supported_rest: rest,
            contact: Some(ANCHOR.id),
            ..falling(elapsed)
        }
    }

    fn frozen() -> Retirement {
        let mut fall = Retirement::default();
        assert_eq!(
            fall.advance(supported(ms(600), ms(600))).action,
            Action::Freeze(ANCHOR.id)
        );
        fall
    }

    const fn bounds(min_y_m: f32, max_y_m: f32) -> PartVerticalBounds {
        PartVerticalBounds { min_y_m, max_y_m }
    }

    #[test]
    fn dry_and_mixed_poses_only_hide_parts_entirely_below_the_tide() {
        let parts = [
            bounds(120.5, 121.5),
            bounds(120.0, 120.5),
            bounds(121.5, 122.0),
            bounds(120.25, 120.75),
        ];
        let dry = tide_immersion(119.0, &parts);
        assert!(dry.submerged_parts.is_empty());
        assert!(!dry.immersed);

        let mixed = tide_immersion(121.0, &parts);
        assert_eq!(mixed.submerged_parts, [1, 3]);
        assert!(!mixed.immersed);
    }

    #[test]
    fn a_part_whose_top_touches_the_tide_stays_visible() {
        let parts = [bounds(120.0, 120.5), bounds(120.5, 121.0)];
        let touching = tide_immersion(121.0, &parts);
        assert_eq!(touching.submerged_parts, [0]);
        assert!(!touching.immersed);
    }

    #[test]
    fn rising_rendered_tide_retires_the_fall_when_the_last_part_submerges() {
        let parts = [bounds(120.0, 120.5), bounds(120.5, 121.0)];
        let mut fall = Retirement::default();
        for (surface_m, hidden) in [(119.0, &[][..]), (120.75, &[0][..]), (121.0, &[0][..])] {
            let tide = tide_immersion(surface_m, &parts);
            assert_eq!(tide.submerged_parts.as_slice(), hidden);
            let decision = fall.advance(Signals {
                immersed: tide.immersed,
                ..falling(ms(50))
            });
            assert_eq!(
                (decision.phase, decision.action),
                (Phase::Active, Action::None)
            );
        }

        let tide = tide_immersion(121.25, &parts);
        assert_eq!(tide.submerged_parts, [0, 1]);
        let signals = Signals {
            immersed: tide.immersed,
            ..falling(ms(50))
        };
        let decision = fall.advance(signals);
        assert_eq!(decision.phase, Phase::Gone(Ending::Immersed));
        assert_eq!(decision.action, Action::Teardown);
        assert_eq!(fall.advance(signals).action, Action::None);
    }

    #[test]
    fn empty_or_invalid_samples_cannot_retire_a_fall_by_immersion() {
        let mut fall = Retirement::default();
        let valid = [bounds(120.0, 120.5)];
        let invalid_samples: [(f32, &[PartVerticalBounds], &[usize]); 7] = [
            (121.0, &[], &[]),
            (f32::NAN, &valid, &[]),
            (f32::INFINITY, &valid, &[]),
            (
                121.0,
                &[bounds(f32::NAN, 120.5), bounds(120.0, 120.5)],
                &[1],
            ),
            (121.0, &[bounds(f32::NEG_INFINITY, 120.5)], &[]),
            (121.0, &[bounds(120.0, f32::INFINITY)], &[]),
            (121.0, &[bounds(120.5, 120.0)], &[]),
        ];
        for (surface_m, parts, hidden) in invalid_samples {
            let tide = tide_immersion(surface_m, parts);
            assert_eq!(tide.submerged_parts.as_slice(), hidden);
            assert!(!tide.immersed);
            let decision = fall.advance(Signals {
                immersed: tide.immersed,
                ..falling(ms(50))
            });
            assert_eq!(
                (decision.phase, decision.action),
                (Phase::Active, Action::None)
            );
        }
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
        assert_eq!(decision.action, Action::Freeze(ANCHOR.id));
        assert_eq!(fall.advance(supported(ms(1), ms(601))).action, Action::None);
    }

    #[test]
    fn descending_or_absent_support_blocks_freeze_even_with_a_ready_window() {
        for (contact, sections) in [(Some(ANCHOR.id), &[DESCENDING][..]), (None, &[ANCHOR][..])] {
            let mut fall = Retirement::default();
            let decision = fall.advance(Signals {
                contact,
                sections,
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
                Action::Freeze(ANCHOR.id)
            );
        }
    }

    #[test]
    fn a_frozen_shell_holds_for_two_seconds_and_fades_for_350_ms() {
        let mut fall = frozen();
        let decision = fall.advance(supported(ms(1_999), Duration::ZERO));
        assert_eq!((decision.phase, decision.opacity), (Phase::Frozen, 1.0));

        let decision = fall.advance(Signals {
            sections: &[DESCENDING],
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
    fn freeze_preserves_the_world_root_and_follows_the_same_support_through_fade() {
        let mut fall = Retirement::default();
        let deck =
            Transform::from_xyz(7.0, 11.0, 20.0).with_rotation(Quat::from_rotation_y(FRAC_PI_2));
        let local_rotation = Quat::from_rotation_x(0.35);
        let scale = Vec3::splat(1.25);
        let world_root = Transform::from_xyz(10.0, 12.0, 18.0)
            .with_rotation(deck.rotation * local_rotation)
            .with_scale(scale);
        let anchor = Some((ANCHOR.id, &deck));
        let decision = fall.advance_with_root(supported(ms(600), ms(600)), world_root, anchor);
        assert_eq!(
            (decision.phase, decision.action),
            (Phase::Frozen, Action::Freeze(ANCHOR.id))
        );
        assert_root(fall.root_pose(anchor), world_root);

        let moved =
            Transform::from_xyz(15.0, 8.0, 7.0).with_rotation(Quat::from_rotation_z(FRAC_PI_2));
        let descending = Signals {
            contact: Some(NEIGHBOUR.id),
            sections: &[DESCENDING, NEIGHBOUR],
            ..falling(ms(1_000))
        };
        let anchor = Some((ANCHOR.id, &moved));
        let decision = fall.advance_with_root(descending, Transform::IDENTITY, anchor);
        assert_eq!(
            (decision.phase, decision.action),
            (Phase::Frozen, Action::None)
        );
        assert_root(
            fall.root_pose(anchor),
            Transform::from_xyz(14.0, 10.0, 10.0)
                .with_rotation(moved.rotation * local_rotation)
                .with_scale(scale),
        );

        let moved =
            Transform::from_xyz(9.0, 5.0, 4.0).with_rotation(Quat::from_rotation_x(-FRAC_PI_2));
        let anchor = Some((ANCHOR.id, &moved));
        let decision = fall.advance(Signals {
            elapsed: ms(1_175),
            ..descending
        });
        assert_eq!(
            (decision.phase, decision.opacity, decision.action),
            (Phase::Fading, 0.5, Action::None)
        );
        let expected = Transform::from_xyz(11.0, 8.0, 3.0)
            .with_rotation(moved.rotation * local_rotation)
            .with_scale(scale);
        assert_root(fall.root_pose(anchor), expected);
        assert_root(fall.root_pose(anchor), expected);

        let decision = fall.advance(Signals {
            elapsed: ms(175),
            ..descending
        });
        assert_eq!(decision.phase, Phase::Gone(Ending::Faded));
        assert_eq!(fall.root_pose(anchor), None);
        assert_eq!(fall.retained_root, None);
    }

    fn assert_root(actual: Option<Transform>, expected: Transform) {
        let actual = actual.unwrap();
        assert!(
            actual.translation.abs_diff_eq(expected.translation, 1e-5),
            "{actual:?} != {expected:?}"
        );
        assert!(actual.rotation.dot(expected.rotation).abs() > 0.999_999);
        assert_eq!(actual.scale, expected.scale);
    }

    #[test]
    fn invalid_support_samples_cannot_capture_or_reconstruct_a_root() {
        let deck = Transform::IDENTITY;
        let anchor = Some((ANCHOR.id, &deck));
        let neighbour = Some((NEIGHBOUR.id, &deck));
        let scaled_deck = deck.with_scale(Vec3::splat(2.0));
        let scaled_anchor = Some((ANCHOR.id, &scaled_deck));
        let world_root = Transform::from_xyz(1.0, 2.0, 3.0);
        for invalid in [None, neighbour, scaled_anchor] {
            let mut fall = Retirement::default();
            let decision = fall.advance_with_root(supported(ms(600), ms(600)), world_root, invalid);
            assert_eq!(decision.action, Action::Freeze(ANCHOR.id));
            assert_eq!(fall.root_pose(anchor), None);

            let decision = fall.advance_with_root(falling(ms(1)), world_root, anchor);
            assert_eq!(decision.action, Action::None);
            assert_eq!(fall.root_pose(anchor), None);
        }

        let mut fall = Retirement::default();
        fall.advance_with_root(supported(ms(600), ms(600)), world_root, anchor);
        for invalid in [None, neighbour, scaled_anchor] {
            assert_eq!(fall.root_pose(invalid), None);
        }
        assert_eq!(fall.root_pose(anchor), Some(world_root));
    }

    #[test]
    fn support_removal_and_reset_release_the_captured_root() {
        let deck = Transform::IDENTITY;
        let anchor = Some((ANCHOR.id, &deck));
        let world_root = Transform::from_xyz(1.0, 2.0, 3.0);
        let mut fall = Retirement::default();
        fall.advance_with_root(supported(ms(600), ms(600)), world_root, anchor);
        assert_eq!(fall.root_pose(anchor), Some(world_root));
        let mut reset = fall;
        reset.reset();
        assert_eq!(reset, Retirement::default());
        assert_eq!(reset.root_pose(anchor), None);

        let gone = Section {
            state: SectionState::Gone,
            ..ANCHOR
        };
        let decision = fall.advance(Signals {
            paused: true,
            sections: &[gone, NEIGHBOUR],
            ..falling(Duration::ZERO)
        });
        assert_eq!(decision.phase, Phase::Gone(Ending::SupportLost));
        assert_eq!(fall.root_pose(anchor), None);
        assert_eq!(fall.retained_root, None);
    }

    #[test]
    fn timeout_retains_the_last_world_root_through_fade() {
        let mut fall = Retirement::default();
        let world_root = Transform::from_xyz(1.0, 2.0, 3.0)
            .with_rotation(Quat::from_rotation_y(0.7))
            .with_scale(Vec3::splat(1.25));
        let deck = Transform::from_xyz(4.0, 5.0, 6.0);
        let anchor = Some((ANCHOR.id, &deck));
        let decision = fall.advance_with_root(falling(ms(12_000)), world_root, anchor);
        assert_eq!(
            (decision.phase, decision.action),
            (Phase::Expiring, Action::Teardown)
        );
        assert_eq!(fall.root_pose(anchor), Some(world_root));

        let moved = Transform::from_xyz(15.0, 8.0, 7.0).with_rotation(Quat::from_rotation_z(0.5));
        let decision = fall.advance_with_root(
            Signals {
                sections: &[],
                ..falling(ms(175))
            },
            Transform::IDENTITY,
            None,
        );
        assert_eq!(
            (decision.phase, decision.opacity, decision.action),
            (Phase::Expiring, 0.5, Action::None)
        );
        assert_eq!(fall.root_pose(Some((ANCHOR.id, &moved))), Some(world_root));
        assert_eq!(fall.root_pose(None), Some(world_root));

        let decision = fall.advance(falling(ms(175)));
        assert_eq!(decision.phase, Phase::Gone(Ending::Faded));
        assert_eq!(fall.root_pose(None), None);
        assert_eq!(fall.retained_root, None);
    }

    #[test]
    fn immersion_removes_fresh_active_frozen_and_fading_poses_immediately() {
        let tide = tide_immersion(122.0, &[bounds(120.0, 120.5), bounds(120.5, 121.0)]);
        assert_eq!(tide.submerged_parts, [0, 1]);
        assert!(tide.immersed);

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
                immersed: tide.immersed,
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
                sections: &[],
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
        for (rest, action) in [
            (ms(601), Action::Freeze(ANCHOR.id)),
            (ms(600), Action::Teardown),
        ] {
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
        gone.advance(Signals {
            sections: &[],
            ..falling(Duration::ZERO)
        });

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
