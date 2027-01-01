//! A cell may suggest a crossing. Only the complete, held corridor can authorise it.

use bevy::prelude::*;
use gt_collision::{BodySize, Over, OverLimits};

use super::{super::stone::ClimbCheck, Cell, Ground, Tile};

impl Ground {
    /// Near a seam the first mesh may stop before the far landing. Try the mesh on the
    /// other side too. The walker checks the proposed route again on the actual tiles.
    pub(in super::super) fn over(
        &self,
        feet: Vec3,
        ahead: Vec2,
        body: BodySize,
        limits: OverLimits,
    ) -> Option<Over> {
        let reach = Vec3::new(ahead.x, 0., ahead.y);
        let places = [feet, feet + reach * 0.5, feet + reach];
        self.tiles_at(&places)
            .find_map(|tile| self.held.get(&tile)?.mesh.over(feet, ahead, body, limits))
    }

    /// The border supplies nearby triangles, never permission to enter an unloaded cell.
    /// Nobody climbs into the house. Before its front the rooms' file holds the street's stone too.
    pub(in super::super) fn covers_climb(
        &self,
        low: Vec2,
        high: Vec2,
        from: Vec3,
        to: Vec3,
        body: BodySize,
        check: ClimbCheck,
    ) -> bool {
        if self.water.is_none() || body.radius_m > self.border_units {
            return false;
        }
        // A failed refresh leaves the old mesh intact, as does a
        // house finishing too close to the walker to replace it.
        let is_ready = |tile| match check {
            ClimbCheck::Launch => {
                !self.failed.contains(&tile) && self.is_held_with(tile, &self.shown_houses)
            }
            ClimbCheck::Crossing | ClimbCheck::AfterCrowdWait => self.held.contains_key(&tile),
        };
        if let Some(rooms) = &self.rooms {
            let is_unknown = rooms.are_asked_on(from, to, body) && !is_ready(Tile::Rooms);
            if is_unknown || rooms.are_entered_on(from, to, body) {
                return false;
            }
        }
        let cell = |p: Vec2| self.cell_of(Vec3::new(p.x, 0., p.y));
        let (Some(first), Some(last)) = (cell(low), cell(high)) else {
            return false;
        };
        // A movement cannot outrun the ring of neighbours read around the player.
        if first.rings_from(last) > 1 {
            return false;
        }
        (first.south..=last.south).all(|south| {
            (first.east..=last.east).all(|east| is_ready(Tile::Cell(Cell { east, south })))
        })
    }
}
