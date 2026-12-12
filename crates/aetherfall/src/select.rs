//! Squad picking on a single deck.

use af_sim::SquadId;

pub const PICK_REACH_M: f32 = 3.0;

pub fn squad_at(
    local: [f32; 2],
    squads: impl IntoIterator<Item = (SquadId, [f32; 2], bool)>,
    reach_m: f32,
) -> Option<SquadId> {
    let reach_squared = reach_m * reach_m;
    squads
        .into_iter()
        .filter_map(|(id, [x, y], screen_hit)| {
            let dx = x - local[0];
            let dy = y - local[1];
            let distance_squared = dx * dx + dy * dy;
            (distance_squared <= reach_squared || screen_hit).then_some((id, distance_squared))
        })
        .min_by(|(a_id, a_distance), (b_id, b_distance)| {
            a_distance
                .total_cmp(b_distance)
                .then_with(|| a_id.cmp(b_id))
        })
        .map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_squad_within_reach_is_picked() {
        // Put the higher ID first to exercise the tie-break independently of input order.
        let squads = [
            (SquadId(2), [2.0, 0.0], false),
            (SquadId(1), [0.0, 0.0], false),
        ];
        assert_eq!(squad_at([1.4, 0.0], squads, PICK_REACH_M), Some(SquadId(2)));
        assert_eq!(squad_at([1.0, 0.0], squads, PICK_REACH_M), Some(SquadId(1)));
        assert_eq!(squad_at([5.0, 0.0], squads, PICK_REACH_M), Some(SquadId(2)));
        assert_eq!(squad_at([9.0, 9.0], squads, PICK_REACH_M), None);
    }

    #[test]
    fn screen_hits_outside_deck_reach_keep_the_distance_and_id_order() {
        let squads = [
            (SquadId(3), [0.0, -4.0], true),
            (SquadId(2), [4.0, 0.0], true),
            (SquadId(1), [4.0, 4.0], true),
        ];
        assert_eq!(squad_at([0.0, 0.0], squads, PICK_REACH_M), Some(SquadId(2)));
    }
}
