//! Which condition turned a climb down, and the value it saw. The tests of the
//! private trial keep the notes; the game writes them to its debug log, and
//! measures no value while that is off.

/// One failed condition. Lengths are real metres; `side` is -1 for one hand
/// and 1 for the other; `found` is how far a surface lies from where it was
/// wanted, and how upright it is there.
#[cfg_attr(
    not(all(feature = "walk-ragdoll", not(target_arch = "wasm32"))),
    expect(dead_code, reason = "the grip and the high step are a private trial")
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in super::super) enum Refusal {
    // The ordinary Space climb.
    NothingStopsAhead,
    NoWayOver {
        aside_m: f32,
    },
    NoFront,
    NoCrest,
    TooLow {
        rise_m: f32,
    },
    TooHigh {
        rise_m: f32,
    },
    StartNotLevel {
        by_m: f32,
    },
    WaterBeyond,
    NoFloorAtExit,
    SteepExit {
        normal_y: f32,
    },
    DeepDrop {
        drop_m: f32,
    },
    ExitAboveTop {
        by_m: f32,
    },
    HalfShelf {
        below_top_m: f32,
    },
    NoHoldUnderTheClip {
        side_m: f32,
        along_m: f32,
        found: Option<(f32, f32)>,
    },
    NoRoomForRearBoot,
    NoRoom,
    ApproachNotWalkable,
    StartNotWalkable,
    NoDryFloorBelow,
    LandingTaken,
    PathObstructed {
        leg: &'static str,
    },
    BodyTooWide {
        offset_m: f32,
    },
    NoFallToTheFloor,
    // The handhold.
    NoFace {
        side: f32,
    },
    NoFaceDirection,
    Askew {
        dot: f32,
    },
    FaceOutOfReach {
        distance_m: f32,
    },
    ArmsShort {
        gap_m: f32,
    },
    NoTopWithinArms {
        hanging_m: f32,
        top_m: Option<f32>,
    },
    SlopedTop {
        normal_y: f32,
    },
    MovingAlong {
        m_s: f32,
    },
    NoPalmTop {
        side: f32,
    },
    NoFloorPastTheLip,
    TallerPastTheLip {
        by_m: f32,
    },
    NoBootSpot {
        side: f32,
    },
    ArmThroughStone {
        side: f32,
    },
    WayToGripBlocked {
        gap_m: f32,
        palms_m: [f32; 2],
        feet_m: [f32; 2],
    },
    NoFaceAbove,
    // Straight over what ends below the chest.
    NoFaceBelowTheChest,
    ReachesTheChest {
        top_m: f32,
    },
    FarFallAside {
        drop_m: f32,
    },
    JumpAlreadyReaches {
        gap_m: f32,
        height_m: f32,
    },
    NotTowardsIt {
        dot: f32,
    },
    NoRoomToRise,
    NoPull {
        part: &'static str,
    },
    // The high step.
    TallerThanAStep,
    NotStoppedByIt,
    NoStepOver,
    StepHeight {
        rise_m: f32,
    },
    UnevenStepTop {
        by_m: f32,
    },
    NotSquareToStep {
        dot: f32,
    },
    TreadHold {
        across_m: f32,
        along_m: f32,
        found: Option<(f32, f32)>,
    },
    TreadReach {
        reach_m: f32,
    },
}

#[cfg(all(test, feature = "walk-ragdoll", not(target_arch = "wasm32")))]
thread_local! {
    static NOTES: std::cell::RefCell<Vec<Refusal>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn note(why: impl FnOnce() -> Refusal) {
    #[cfg(all(test, feature = "walk-ragdoll", not(target_arch = "wasm32")))]
    {
        let why = why();
        NOTES.with_borrow_mut(|notes| notes.push(why));
    }
    #[cfg(not(all(test, feature = "walk-ragdoll", not(target_arch = "wasm32"))))]
    {
        if bevy::log::tracing::enabled!(bevy::log::Level::DEBUG) {
            let why = why();
            bevy::log::debug!("Climb refused: {why:?}");
        }
    }
}

/// Notes why, and gives nothing.
pub(super) fn refuse<T>(why: impl FnOnce() -> Refusal) -> Option<T> {
    note(why);
    None
}

/// Says `ok`, and notes why when it is not.
pub(super) fn require(ok: bool, why: impl FnOnce() -> Refusal) -> bool {
    if !ok {
        note(why);
    }
    ok
}

/// The notes of this thread since the last call.
#[cfg(all(test, feature = "walk-ragdoll", not(target_arch = "wasm32")))]
pub(in super::super) fn take() -> Vec<Refusal> {
    NOTES.take()
}
