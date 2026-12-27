//! How a row of a party goes over one stage of a trip: from standing it gets to its pace, and from
//! its pace back to standing. Those abreast are as far along the route at every moment, so they stay
//! side by side whatever the length of their legs: the longest stride of the row says how long it
//! takes and over how much of the route.

// The steps as the people's `GoL/R` and `StopL/R` clips are drawn, in cycles of the walk: how long
// each takes, as that many cycles' time at the pace of its seam, and the way it covers.
pub const SET_OFF_LASTS: f32 = 0.85;
pub const HALT_LASTS: f32 = 0.80;
pub(super) const SET_OFF_COVERS: f32 = 0.436;
pub(super) const HALT_COVERS: f32 = 0.30;

/// The cycles covered once `done` of setting off has passed.
pub(super) fn set_off_way(done: f32) -> f32 {
    done * done * (0.458 - 0.022 * done)
}

/// The cycles still to cover while `left` of halting is to come.
pub(super) fn halt_way(left: f32) -> f32 {
    left * left * (0.1 + 0.2 * left)
}

/// The share of a step at which `way`, which only grows, has come to `cycles`. Found by halving.
pub(super) fn share_at(way: fn(f32) -> f32, cycles: f32) -> f32 {
    const HALVINGS: u8 = 24;
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..HALVINGS {
        let middle = low.midpoint(high);
        if way(middle) < cycles {
            low = middle;
        } else {
            high = middle;
        }
    }
    high
}

#[derive(Clone, Copy, Debug)]
pub(super) struct RowWalk {
    /// Where along the route it begins and ends.
    pub along_m: [f32; 2],
    /// Along the route.
    pub pace_m_s: f32,
    /// How far along the route one cycle of the row's longest stride goes, where it sets off and
    /// where it halts. 0 for a row that is at its pace at once.
    pub strides_m: [f32; 2],
    pub leaves_s: f32,
    pub stands_s: f32,
}

impl RowWalk {
    /// The walk over `along_m`, timed as if it were at full pace at 0. `strides_m` is None for a
    /// row that takes no steps, and a walk too short for both steps is walked without them.
    pub fn over(along_m: [f32; 2], pace_m_s: f32, strides_m: Option<[f32; 2]>) -> Self {
        let length_m = along_m[1] - along_m[0];
        let [sets_off_m, halts_m] = strides_m
            .filter(|[sets_off_m, halts_m]| {
                SET_OFF_COVERS * sets_off_m + HALT_COVERS * halts_m <= length_m
            })
            .unwrap_or_default();
        Self {
            along_m,
            pace_m_s,
            strides_m: [sets_off_m, halts_m],
            leaves_s: (SET_OFF_COVERS - SET_OFF_LASTS) * sets_off_m / pace_m_s,
            stands_s: (length_m + (HALT_LASTS - HALT_COVERS) * halts_m) / pace_m_s,
        }
    }

    pub fn delayed(self, by_s: f32) -> Self {
        Self {
            leaves_s: self.leaves_s + by_s,
            stands_s: self.stands_s + by_s,
            ..self
        }
    }

    pub fn has_steps(&self) -> bool {
        self.strides_m[0] > 0.0
    }

    pub fn set_off_s(&self) -> f32 {
        SET_OFF_LASTS * self.strides_m[0] / self.pace_m_s
    }

    pub fn halt_s(&self) -> f32 {
        HALT_LASTS * self.strides_m[1] / self.pace_m_s
    }

    /// How far along the route it is at `at_s`.
    pub fn along_at(&self, at_s: f32) -> f32 {
        let [from_m, to_m] = self.along_m;
        let [sets_off_m, halts_m] = self.strides_m;
        let (gone_s, left_s) = (at_s - self.leaves_s, self.stands_s - at_s);
        let along_m = if gone_s <= 0.0 {
            from_m
        } else if left_s <= 0.0 {
            to_m
        } else if gone_s < self.set_off_s() {
            from_m + sets_off_m * set_off_way(gone_s / self.set_off_s())
        } else if left_s < self.halt_s() {
            to_m - halts_m * halt_way(left_s / self.halt_s())
        } else {
            let paced_m = self.pace_m_s * (gone_s - self.set_off_s());
            from_m + SET_OFF_COVERS * sets_off_m + paced_m
        };
        along_m.clamp(from_m, to_m)
    }

    /// When it is `along_m` along the route.
    #[cfg(test)]
    pub fn reaches_s(&self, along_m: f32) -> f32 {
        let [from_m, to_m] = self.along_m;
        let [sets_off_m, halts_m] = self.strides_m;
        let (gone_m, left_m) = (along_m - from_m, to_m - along_m);
        if gone_m < SET_OFF_COVERS * sets_off_m {
            self.leaves_s + self.set_off_s() * share_at(set_off_way, gone_m / sets_off_m)
        } else if left_m < HALT_COVERS * halts_m {
            self.stands_s - self.halt_s() * share_at(halt_way, left_m / halts_m)
        } else {
            let paced_m = gone_m - SET_OFF_COVERS * sets_off_m;
            self.leaves_s + self.set_off_s() + paced_m / self.pace_m_s
        }
    }
}
