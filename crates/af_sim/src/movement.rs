//! Cell routes and the movement phase.

use std::collections::VecDeque;

use crate::{Cell, SquadId, Tick, data::GameData, sim::MatchState, squad::Dest};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Route {
    pub(crate) cells: VecDeque<Cell>,
    pub(crate) revision: u32,
    pub(crate) needs_plan: bool,
    pub(crate) wait_until: Option<Tick>,
}

pub(crate) fn order_move(_state: &mut MatchState, _squad: SquadId, _to: Dest, _attack: bool) {}

pub(crate) fn order_stop(_state: &mut MatchState, _squad: SquadId) {}

pub(crate) fn move_squads(_state: &mut MatchState, _data: &GameData) {}
