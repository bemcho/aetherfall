//! The leads draw of V3 exploration 14 and frame 5.3: which two Real cards a question puts in
//! front of the player. Every random choice is one value of the hash [`h`].

use crate::card::Card;
use crate::hash::{HashValue, h};
use crate::use_row::Field;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, ops::RangeInclusive};

const LEADS_PER_DRAW: u64 = 2;

/// How much likelier a card is to lead, by where the line's tag stands among its tags.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawWeights {
    pub primary: u64,
    pub second: u64,
    pub other: u64,
}

/// Only a card's first two tags count (H50).
enum TagRank {
    Primary,
    Second,
}

fn rank_of(tags: &[String], line_tag: &str) -> Option<TagRank> {
    match tags {
        [primary, ..] if primary == line_tag => Some(TagRank::Primary),
        [_, second, ..] if second == line_tag => Some(TagRank::Second),
        _ => None,
    }
}

/// `primary` when the line's tag is the first tag, `second` when it is the second, else `other`.
pub fn weight(tags: &[String], line_tag: &str, w: &DrawWeights) -> u64 {
    match rank_of(tags, line_tag) {
        Some(TagRank::Primary) => w.primary,
        Some(TagRank::Second) => w.second,
        None => w.other,
    }
}

/// Whether the line's tag is the card's primary or second tag.
pub fn supplies(card: &Card, line_tag: &str) -> bool {
    card.game
        .as_ref()
        .is_some_and(|game| rank_of(&game.tags, line_tag).is_some())
}

/// The walk of V3 exploration 14: `hash % sum` falls in one weight's share of the range, and that
/// weight's index wins.
///
/// Panics when the weights are empty or all zero; `draw_leads` never passes such a list.
pub fn pick(weights: &[u64], hash: u64) -> usize {
    let mut remaining = hash % weights.iter().sum::<u64>();
    for (index, &share) in weights.iter().enumerate() {
        if remaining < share {
            return index;
        }
        remaining -= share;
    }
    unreachable!("the remainder is below the sum of the weights")
}

/// A pool card of the drawn field and tier, with the tags its weight reads.
struct Candidate<'a> {
    card: &'a Card,
    tags: &'a [String],
}

fn sorted_candidates<'a>(pool: &[&'a Card], field: Field, tier: u8) -> Vec<Candidate<'a>> {
    let mut found: Vec<Candidate<'a>> = pool
        .iter()
        .filter_map(|&card| {
            let game = card.game.as_ref()?;
            let drawn = game.field == field && game.tier == tier;
            drawn.then_some(Candidate {
                card,
                tags: &game.tags,
            })
        })
        .collect();
    found.sort_by_key(|candidate| &candidate.card.id);
    found
}

/// The field as the data files and RON write it, which is how the hash takes it.
fn field_name(field: Field) -> &'static str {
    match field {
        Field::ENG => "ENG",
        Field::MAT => "MAT",
        Field::PHY => "PHY",
        Field::COM => "COM",
        Field::BIO => "BIO",
        Field::PLA => "PLA",
    }
}

fn lead_hash(seed: u64, field: Field, tier: u8, n: u32, slot: u64) -> u64 {
    use HashValue::{Int, Str};
    h(&[
        Int(seed),
        Str("LEAD"),
        Str(field_name(field)),
        Int(u64::from(tier)),
        Int(u64::from(n)),
        Int(slot),
    ])
}

/// Up to two leads, as card ids: the pool's cards of `field` and `tier`, ordered by id, drawn by
/// weight one after the other without putting a card back. A single candidate gives one lead and
/// none gives none. `n` changes the draw for a second question on the same seed.
pub fn draw_leads(
    pool: &[&Card],
    seed: u64,
    field: Field,
    tier: u8,
    n: u32,
    line_tag: &str,
    w: &DrawWeights,
) -> Vec<String> {
    let mut remaining = sorted_candidates(pool, field, tier);
    let mut leads = Vec::new();
    for slot in 0..LEADS_PER_DRAW {
        if remaining.is_empty() {
            break;
        }
        let weights: Vec<u64> = remaining
            .iter()
            .map(|candidate| weight(candidate.tags, line_tag, w))
            .collect();
        let hash = lead_hash(seed, field, tier, n, slot);
        let lead = remaining.remove(pick(&weights, hash));
        leads.push(lead.card.id.clone());
    }
    leads
}

/// What the draws of many seeds show (V3 T11 (3)).
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct DrawStats {
    /// The seeds drawn.
    pub runs: u32,
    /// For each card, the seeds on which it was one of the leads.
    pub leads: BTreeMap<String, u32>,
    /// The seeds on which at least one lead supplies the line's tag.
    pub supplied: u32,
}

impl DrawStats {
    fn record(&mut self, pool: &[&Card], leads: Vec<String>, line_tag: &str) {
        self.runs += 1;
        if any_lead_supplies(pool, &leads, line_tag) {
            self.supplied += 1;
        }
        for lead in leads {
            *self.leads.entry(lead).or_default() += 1;
        }
    }
}

fn any_lead_supplies(pool: &[&Card], leads: &[String], line_tag: &str) -> bool {
    pool.iter()
        .any(|card| leads.contains(&card.id) && supplies(card, line_tag))
}

/// Draws once per seed with `n = 0` and counts.
pub fn draw_stats(
    pool: &[&Card],
    field: Field,
    tier: u8,
    line_tag: &str,
    seeds: RangeInclusive<u64>,
    w: &DrawWeights,
) -> DrawStats {
    let mut stats = DrawStats::default();
    for seed in seeds {
        let leads = draw_leads(pool, seed, field, tier, 0, line_tag, w);
        stats.record(pool, leads, line_tag);
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        pack::{SlicePack, builtin_slice},
        testkit,
    };

    // The spec's numbers (V3 L1403, frame 5.3 L583), repeated here on purpose.
    const W: DrawWeights = DrawWeights {
        primary: 8,
        second: 4,
        other: 1,
    };

    fn tags(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn weights_are_8_for_the_primary_tag_4_for_the_second_and_1_otherwise() {
        assert_eq!(weight(&tags(&["weather", "climate"]), "weather", &W), 8);
        assert_eq!(weight(&tags(&["climate", "weather"]), "weather", &W), 4);
        assert_eq!(weight(&tags(&["giant-planets"]), "weather", &W), 1);
    }

    #[test]
    fn pick_walks_the_list_subtracting_weights() {
        let weights = [8, 1, 4]; // sum 13
        assert_eq!(
            [0, 7, 8, 9, 12, 13].map(|hash| pick(&weights, hash)),
            [0, 0, 1, 2, 2, 0]
        );
    }

    #[test]
    fn the_same_seed_and_tag_give_the_same_two_leads() {
        let pack = testkit::test_pack();
        let pool = pack.pool();
        let draw = |seed, tag, n| draw_leads(&pool, seed, Field::PLA, 2, n, tag, &W);
        assert_eq!(draw(1, "weather", 0), ["test:w2", "test:c1"]);
        assert_eq!(draw(42, "weather", 0), ["test:w2", "test:w1"]);
        assert_eq!(draw(1, "giant-planets", 0), ["test:g1", "test:g2"]);
        // `n` changes the draw (V3 L1419).
        assert_eq!(draw(1, "weather", 1), ["test:w1", "test:c2"]);
        assert_eq!(draw(1, "weather", 0), draw(1, "weather", 0));
    }

    #[test]
    fn the_pool_order_does_not_matter_and_other_tiers_are_left_out() {
        let pack = testkit::test_pack();
        let mut pool = pack.pool();
        pool.reverse();
        let leads = draw_leads(&pool, 1, Field::PLA, 2, 0, "weather", &W);
        assert_eq!(leads, ["test:w2", "test:c1"]);
        assert!(!leads.contains(&"test:x3".to_string()));
    }

    #[test]
    fn one_candidate_gives_one_lead_and_none_gives_none() {
        let pack = testkit::test_pack();
        let one: Vec<&Card> = pack
            .pool()
            .into_iter()
            .filter(|card| card.id == "test:w1")
            .collect();
        let leads_of_one = draw_leads(&one, 1, Field::PLA, 2, 0, "weather", &W);
        assert_eq!(leads_of_one, ["test:w1"]);
        let leads_of_none = draw_leads(&[], 1, Field::PLA, 2, 0, "weather", &W);
        assert!(leads_of_none.is_empty());
    }

    /// V3 T11 (3): over seeds 0 to 999 each of the pack's six cards leads, and the line's tag
    /// supplies a lead on 95% of them.
    fn assert_every_card_leads_and_the_tag_supplies(pack: &SlicePack) {
        let pool = pack.pool();
        for tag in ["weather", "climate", "giant-planets"] {
            let stats = draw_stats(&pool, Field::PLA, 2, tag, 0..=999, &W);
            assert_eq!(stats.runs, 1000);
            assert_eq!(stats.leads.len(), 6, "{tag}: a card never led");
            assert!(
                stats.supplied * 100 >= 95 * stats.runs,
                "{tag}: {} of {}",
                stats.supplied,
                stats.runs
            );
        }
    }

    #[test]
    fn over_seeds_0_to_999_every_card_leads_and_the_tag_supplies_95_percent() {
        assert_every_card_leads_and_the_tag_supplies(&testkit::test_pack());
    }

    #[test]
    #[ignore = "needs the shipped slice pack: M15 Task 16"]
    fn over_seeds_0_to_999_every_card_leads_and_the_tag_supplies_95_percent_on_the_shipped_pack() {
        let pack = builtin_slice().unwrap();
        assert_eq!(pack.pool().len(), 6);
        assert_eq!(pack.primers().len(), 5);
        assert_every_card_leads_and_the_tag_supplies(&pack);
    }

    #[test]
    fn draw_stats_on_the_test_pack_have_their_fixed_counts() {
        let pack = testkit::test_pack();
        let stats = draw_stats(&pack.pool(), Field::PLA, 2, "weather", 0..=999, &W);
        assert_eq!(stats.leads["test:w1"], 583);
        assert_eq!(stats.leads["test:c1"], 94);
        assert_eq!(stats.supplied, 996);
    }
}
