//! Cover and squad combat rules.

use crate::{Layer, Place, Squad, data::GameData, grid::dist2_to_rect, metres, sim::MatchState};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Cover {
    None,
    Low,
    High,
}

pub(crate) fn cover_of(state: &MatchState, data: &GameData, squad: &Squad) -> Cover {
    let Place::Ground {
        island,
        layer: Layer::Deck,
        pos,
    } = squad.place
    else {
        return Cover::None;
    };
    let grid = &state.grids[usize::from(island.0)][Layer::Deck as usize];
    let reach = metres(i64::from(data.balance.combat.cover_reach_m));
    for rock in state.outcrops.iter().filter(|rock| rock.island == island) {
        let (min, max) = grid.rect_bounds(rock.cells);
        if dist2_to_rect(pos, min, max) <= reach * reach {
            return Cover::High;
        }
    }
    Cover::None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Seat, SquadId,
        testkit::{BELLWETHER, staged},
    };
    #[test]
    fn a_squad_within_three_metres_of_an_outcrop_has_high_cover() {
        let probe = staged(&[]).0;
        let outcrop = probe
            .outcrops()
            .iter()
            .filter(|o| o.island == BELLWETHER)
            .min_by_key(|o| (o.cells.min.col, o.cells.min.row))
            .unwrap()
            .cells;
        let (east, row) = (outcrop.min.col + outcrop.cols, outcrop.min.row + 2); // first column east of it, middle row
        let (sim, ids) = staged(&[
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Deck,
                east,
                row,
            ), // centre 1 m from the rock
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Deck,
                east + 1,
                row,
            ), // 3 m: still in cover
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Deck,
                east + 2,
                row,
            ), // 5 m
            (
                Seat::West,
                "Bulwark Squad",
                BELLWETHER,
                Layer::Underside,
                east,
                row,
            ), // below it
        ]);
        assert_eq!(
            ids.iter().map(|&id| sim.cover(id)).collect::<Vec<_>>(),
            [Cover::High, Cover::High, Cover::None, Cover::None]
        );
        assert_eq!(sim.cover(SquadId(999)), Cover::None);
    }
}
