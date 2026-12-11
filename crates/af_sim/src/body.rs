//! Hit points of structures. Capped bodies lose them through a pending pool (Task 6).

use crate::{MilliHp, Seat};

/// Not `Copy`: a body is mutable match state, so a copy would be a stale snapshot.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Body {
    pub hp: MilliHp,
    pub max_hp: MilliHp,
    pub pending: MilliHp,
    pub capped: bool,
    pub last_hit_by: Option<Seat>,
}

impl Body {
    pub fn new(max_hp: MilliHp, capped: bool) -> Body {
        Body {
            hp: max_hp,
            max_hp,
            pending: 0,
            capped,
            last_hit_by: None,
        }
    }

    pub fn alive(&self) -> bool {
        self.hp > 0
    }
}
