//! Events raised during the most recent simulation step.

use crate::{Seat, command::Refusal};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum SimEvent {
    Refused { seat: Seat, reason: Refusal },
}
