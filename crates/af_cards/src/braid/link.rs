//! Step 1 of ADD 4.4: which cards may be combined, and the link that lets a pair meet.

use super::tables::BraidTables;
use super::{LinkClass, real_tag, real_tags};
use crate::card::{Card, CardKind, GameHalf};
use crate::tags::TagRow;
use crate::use_row::Field;
use std::ops::RangeInclusive;

const PARENT_TIERS: RangeInclusive<u8> = 2..=4; // ADD L178

/// Whether a card may be a parent at all: a Real or pool Relic card of tier 2 to 4, and never a
/// Primer or a card fixed into every deck (ADD L178, L179).
pub fn eligible(card: &Card) -> bool {
    matches!(card.kind, CardKind::Real | CardKind::Relic)
        && !card.fixed
        && card
            .game
            .as_ref()
            .is_some_and(|game| PARENT_TIERS.contains(&game.tier) && game.primer_of.is_none())
}

/// Whether two fields stand side by side on the ring, which closes on itself (ADD L187).
pub fn neighbours(f: Field, g: Field, ring: &[Field; 6]) -> bool {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .any(|(&left, &right)| (left, right) == (f, g) || (left, right) == (g, f))
}

/// The first link of L1 to L4 that holds, and what the bench says of it. The line names `a`, the
/// left socket, first. Changing the places of the cards never changes the class.
pub fn link(
    a: &Card,
    b: &Card,
    tags: &[TagRow],
    tables: &BraidTables,
) -> Option<(LinkClass, String)> {
    let (left, right) = (a.game.as_ref()?, b.game.as_ref()?);
    let found = |class| move |line| (class, line);
    shared_tag(a, b, tags, tables)
        .map(found(LinkClass::SharedTag))
        .or_else(|| cross_reference(left, right, tags, tables).map(found(LinkClass::CrossRef)))
        .or_else(|| same_field(left, right, tables).map(found(LinkClass::SameField)))
        .or_else(|| neighbouring_fields(left, right, tables).map(found(LinkClass::Neighbours)))
}

/// L1 (ADD L191).
fn shared_tag(a: &Card, b: &Card, tags: &[TagRow], tables: &BraidTables) -> Option<String> {
    let others = real_tags(b, tags);
    let shared = real_tags(a, tags)
        .into_iter()
        .find(|row| others.contains(row))?;
    let line = &tables.link_lines.shared;
    Some(
        line.replace("{tag}", &shared.id)
            .replace("{covers}", &lower_first(&shared.covers)),
    )
}

/// L2 (ADD L192). It reads `a`'s second tag and `needs`, then `b`'s.
///
/// The second tag of a card whose primary is a relic tag still links. That is a reading of ADD
/// L182 and L192, taken before rule version 1 is shipped: L182 bars the relic tag itself, and the
/// real tag behind it stays the card's second.
fn cross_reference(
    a: &GameHalf,
    b: &GameHalf,
    tags: &[TagRow],
    tables: &BraidTables,
) -> Option<String> {
    if shared_field(a, b).is_some() {
        return None;
    }
    let (user, used) = used_tag(a, b, tags)
        .map(|row| (a, row))
        .or_else(|| used_tag(b, a, tags).map(|row| (b, row)))?;
    let line = &tables.link_lines.crossref;
    Some(
        line.replace("{tag}", &used.id)
            .replace("{field}", tables.field_name(used.field))
            .replace("{name}", &user.name),
    )
}

/// The first of a card's second tag and `needs` tags that lies in the other card's field.
fn used_tag<'t>(user: &GameHalf, other: &GameHalf, tags: &'t [TagRow]) -> Option<&'t TagRow> {
    let second = user.tags.iter().skip(1);
    let needs = user.needs.iter().map(|(id, _grade)| id);
    second
        .chain(needs)
        .filter_map(|id| real_tag(tags, id))
        .find(|row| fields_of(other).contains(&row.field))
}

/// L3 (ADD L193).
fn same_field(a: &GameHalf, b: &GameHalf, tables: &BraidTables) -> Option<String> {
    let field = tables.field_name(shared_field(a, b)?);
    Some(tables.link_lines.same.replace("{field}", field))
}

/// L4 (ADD L194).
fn neighbouring_fields(a: &GameHalf, b: &GameHalf, tables: &BraidTables) -> Option<String> {
    let others = fields_of(b);
    let (left, right) = fields_of(a)
        .into_iter()
        .flat_map(|f| others.iter().map(move |&g| (f, g)))
        .find(|&(f, g)| neighbours(f, g, &tables.ring))?;
    let line = &tables.link_lines.neighbours;
    Some(
        line.replace("{field_a}", tables.field_name(left))
            .replace("{field_b}", tables.field_name(right)),
    )
}

fn shared_field(a: &GameHalf, b: &GameHalf) -> Option<Field> {
    let others = fields_of(b);
    fields_of(a)
        .into_iter()
        .find(|field| others.contains(field))
}

/// A Join card belongs to both its fields (ADD L187).
fn fields_of(game: &GameHalf) -> Vec<Field> {
    match game.join {
        Some((first, second)) => vec![first, second],
        None => vec![game.field],
    }
}

fn lower_first(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_lowercase().chain(letters).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::braid::fixtures::{cards, fx, fx_with, tables, tags};
    use std::collections::BTreeSet;

    fn link_of(a: &Card, b: &Card) -> Option<(LinkClass, String)> {
        link(a, b, &tags(), &tables())
    }

    fn class_of(a: &Card, b: &Card) -> Option<LinkClass> {
        link_of(a, b).map(|(class, _line)| class)
    }

    #[test]
    fn storm_and_twist_are_neighbours_and_loose() {
        // ADD L194
        let (class, line) =
            link_of(&fx("A Shrinking Storm"), &fx("Twist Before Breaking")).unwrap();
        assert_eq!(class, LinkClass::Neighbours);
        assert_eq!(
            line,
            "Neighbours on Hearthkeel's ring of fields: Planetary science and Engineering. \
             Paired by the game's rule; no real work links these findings."
        );
    }

    #[test]
    fn a_shared_weather_tag_is_l1_with_its_covers() {
        // ADD L191. The fields are neighbours too: the first link that holds wins.
        let (class, line) = link_of(&fx("A Shrinking Storm"), &fx("Weather damper")).unwrap();
        assert_eq!(class, LinkClass::SharedTag);
        assert_eq!(
            line,
            "Both work on weather: storms, atmospheric dynamics, forecasting"
        );
    }

    #[test]
    fn a_second_tag_in_the_other_field_is_l2() {
        // ADD L192. The line names the card that carries the tag, in either socket.
        let (damper, climate) = (fx("Weather damper"), fx("A climate card"));
        let expected = Some((
            LinkClass::CrossRef,
            "Weather damper uses weather (Planetary science)".to_string(),
        ));
        assert_eq!(link_of(&damper, &climate), expected);
        assert_eq!(link_of(&climate, &damper), expected);
    }

    #[test]
    fn a_needs_tag_in_the_other_field_is_l2() {
        // ADD L192. Physics and Planetary science are no neighbours.
        let needs_weather = fx_with("A fields card", |game| {
            game.needs = vec![("weather".into(), 1)];
        });
        assert_eq!(
            link_of(&needs_weather, &fx("A climate card")),
            Some((
                LinkClass::CrossRef,
                "A fields card uses weather (Planetary science)".into()
            ))
        );
    }

    #[test]
    fn mortar_and_water_are_the_same_field() {
        // ADD L466, L193
        assert_eq!(
            link_of(&fx("Self-healing Mortar"), &fx("Water From Air")),
            Some((
                LinkClass::SameField,
                "Same field: Materials. Paired by the game's rule; \
                 no real work links these findings."
                    .into()
            ))
        );
    }

    #[test]
    fn physics_and_planetary_science_with_no_shared_tag_do_not_link() {
        // ADD L939
        assert_eq!(
            link_of(&fx("A fields card"), &fx("A Shrinking Storm")),
            None
        );
    }

    #[test]
    fn a_join_card_belongs_to_both_its_fields() {
        // ADD L187. Biology and Planetary science are neighbours, Physics and it are not.
        let storm = fx("A Shrinking Storm");
        let with_biology = fx_with("A fields card", |game| {
            game.join = Some((Field::PHY, Field::BIO));
        });
        let (class, line) = link_of(&with_biology, &storm).unwrap();
        assert_eq!(class, LinkClass::Neighbours);
        assert!(line.contains(": Biology and Planetary science."), "{line}");
        let with_planetary = fx_with("A fields card", |game| {
            game.join = Some((Field::PHY, Field::PLA));
        });
        let (class, line) = link_of(&with_planetary, &storm).unwrap();
        assert_eq!(class, LinkClass::SameField);
        assert!(line.starts_with("Same field: Planetary science."), "{line}");
    }

    #[test]
    fn a_relic_tag_makes_no_link() {
        // ADD L182. The Tide is a Planetary relic tag, so it would make L1 and L2 here.
        let storm = fx_with("A Shrinking Storm", |game| {
            game.tags = vec!["giant-planets".into(), "the-tide".into()];
        });
        let shares_the_tide = fx_with("A fields card", |game| {
            game.tags = vec!["fields".into(), "the-tide".into()];
        });
        let needs_the_tide = fx_with("A fields card", |game| {
            game.needs = vec![("the-tide".into(), 1)];
        });
        assert_eq!(link_of(&shares_the_tide, &storm), None);
        assert_eq!(link_of(&needs_the_tide, &storm), None);
    }

    #[test]
    fn the_second_tag_behind_a_relic_primary_is_l2() {
        // ADD L182, L192. Planetary science and Materials are no neighbours and the cards share no
        // tag, so without the second tag nothing links them.
        let storm_tagged = |tags: &[&str]| {
            fx_with("A Shrinking Storm", |game| {
                game.tags = tags.iter().map(|&id| id.into()).collect();
            })
        };
        let water = fx("Water From Air");
        assert_eq!(link_of(&storm_tagged(&["the-tide"]), &water), None);

        let relic_first = storm_tagged(&["the-tide", "self-repair"]);
        let expected = Some((
            LinkClass::CrossRef,
            "A Shrinking Storm uses self-repair (Materials)".to_string(),
        ));
        assert_eq!(link_of(&relic_first, &water), expected);
        assert_eq!(link_of(&water, &relic_first), expected);
    }

    #[test]
    fn fields_are_neighbours_around_the_whole_ring() {
        // ADD L187
        use Field::*;
        let ring = tables().ring;
        for (f, g) in [
            (ENG, MAT),
            (MAT, PHY),
            (PHY, COM),
            (COM, BIO),
            (BIO, PLA),
            (PLA, ENG),
        ] {
            assert!(
                neighbours(f, g, &ring) && neighbours(g, f, &ring),
                "{f:?} {g:?}"
            );
        }
        for (f, g) in [(ENG, PHY), (PHY, PLA), (MAT, BIO), (ENG, ENG)] {
            assert!(!neighbours(f, g, &ring), "{f:?} {g:?}");
        }
    }

    #[test]
    fn changing_places_keeps_the_class_for_every_pair() {
        let cards = cards();
        for a in &cards {
            for b in &cards {
                assert_eq!(class_of(a, b), class_of(b, a), "{} and {}", a.id, b.id);
            }
        }
    }

    #[test]
    fn the_fixture_cards_reach_all_four_links() {
        let cards = cards();
        let mut seen = BTreeSet::new();
        for a in &cards {
            for b in cards.iter().filter(|b| b.id > a.id) {
                seen.extend(class_of(a, b));
            }
        }
        assert_eq!(seen.len(), 4);
    }

    #[test]
    fn primers_are_never_parents() {
        // ADD L179
        assert!(!eligible(&fx("A Primer")));
        let tier_2_primer = fx_with("A Shrinking Storm", |game| {
            game.primer_of = Some("PLA-2a".into());
        });
        assert!(!eligible(&tier_2_primer));
    }

    #[test]
    fn real_and_relic_cards_of_tiers_2_to_4_are_parents() {
        // ADD L178
        let at_tier = |tier| fx_with("A Shrinking Storm", |game| game.tier = tier);
        let eligible_tiers: Vec<u8> = (1..=5).filter(|&tier| eligible(&at_tier(tier))).collect();
        assert_eq!(eligible_tiers, [2, 3, 4]);
        let of_kind = |kind| Card {
            kind,
            ..fx("A Shrinking Storm")
        };
        assert!(eligible(&of_kind(CardKind::Relic)));
        assert!(!eligible(&of_kind(CardKind::Story)));
    }

    #[test]
    fn a_fixed_card_or_one_without_a_game_half_is_no_parent() {
        // ADD L179
        let storm = || fx("A Shrinking Storm");
        assert!(!eligible(&Card {
            fixed: true,
            ..storm()
        }));
        let without_game = Card {
            game: None,
            ..storm()
        };
        assert!(!eligible(&without_game));
        assert_eq!(link_of(&without_game, &storm()), None);
    }
}
