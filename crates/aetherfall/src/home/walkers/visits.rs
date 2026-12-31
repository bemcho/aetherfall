//! The live movable door supplies clearance. Only the walker presentation consumes the pose.

use bevy::prelude::*;

use super::{GivesWay, OnFoot, ResidentRules, ShownParties, StreetLife, WalkClock};
use crate::home::{
    on_foot::city_doors::CityDoors,
    walkers::life::visits::{DoorPassage, PersonInTheWay},
};

pub(super) fn bring_the_streets_on(
    clock: Res<WalkClock>,
    parties: Res<ShownParties>,
    residents: Res<ResidentRules>,
    gives_way: Res<GivesWay>,
    walk: Option<Res<OnFoot>>,
    mut doors: Option<ResMut<CityDoors>>,
    mut streets: ResMut<StreetLife>,
) {
    let player = walk.map(|walk| PersonInTheWay {
        feet: walk.feet(),
        radius: residents.gives_way.player_m,
        height: residents.gives_way.storey_m,
    });
    streets.advance_with_house_visits(
        clock.0,
        &parties.shown,
        player,
        |walker, moment| gives_way.beside(walker, moment, residents.pace_m_s).at == moment.at,
        |id, hold| {
            let Some(doors) = doors.as_deref_mut().filter(|doors| doors.available(id)) else {
                return DoorPassage::Missing;
            };
            if hold {
                doors.request_open(id);
            }
            if doors.is_open(id) {
                DoorPassage::Clear
            } else {
                DoorPassage::Waiting
            }
        },
    );
}
