//! Tender filing and the Call.

use crate::{
    covenant::{SliceEffect, slice_effect},
    data::HomeData,
    ledger::{DiscoveryState, HomeState},
    measures::BuildFrom,
};
use af_cards::use_row::Area;

/// The areas the Tender card offers, in column order (R62).
const TENDER_AREAS: [Area; 3] = [Area::People, Area::Planet, Area::Science];

/// One column of the Tender card: the use the finder would name and what it moves at the Say.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TenderOption {
    pub area: Area,
    pub use_id: String,
    pub effect: SliceEffect,
    pub mark: Option<String>,
}

/// The Tender card's three columns, offered only once Long Count is Proved.
pub fn options(state: &HomeState, data: &HomeData) -> Vec<TenderOption> {
    let discovery = &data.jobs.long_count.discovery;
    if state.ledger.discoveries.get(discovery) != Some(&DiscoveryState::Proved) {
        return Vec::new();
    }
    TENDER_AREAS
        .iter()
        .filter_map(|&area| option(data, discovery, area))
        .collect()
}

fn option(data: &HomeData, discovery: &str, area: Area) -> Option<TenderOption> {
    let use_id = format!("{discovery}.{area:?}");
    let row = data.use_row(&use_id)?;
    Some(TenderOption {
        area,
        effect: slice_effect(row, BuildFrom::Say, &data.free_use),
        mark: row
            .mark
            .clone()
            .filter(|mark| data.mark.slice_marks.contains(mark)),
        use_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        testkit::{home, run_to_tick, start_day1, state_of},
        time::dusk_of,
    };

    #[test]
    fn the_tender_offers_people_planet_and_science_with_only_open_almanac_as_a_mark() {
        let mut s = home();
        start_day1(&mut s);
        run_to_tick(&mut s, dusk_of(10) + 1); // Long Count Proved
        let o = options(&state_of(&s), s.data());
        assert_eq!(
            o.iter().map(|x| x.area).collect::<Vec<_>>(),
            [Area::People, Area::Planet, Area::Science]
        );
        assert_eq!(
            o.iter().map(|x| x.use_id.as_str()).collect::<Vec<_>>(),
            ["PLA-2c.People", "PLA-2c.Planet", "PLA-2c.Science"]
        );
        assert_eq!(
            o.iter().map(|x| x.mark.as_deref()).collect::<Vec<_>>(),
            [Some("Open Almanac"), None, None]
        );
    }

    #[test]
    fn nothing_is_offered_before_long_count_is_proved() {
        let s = home();
        assert!(options(&state_of(&s), s.data()).is_empty());
    }
}
