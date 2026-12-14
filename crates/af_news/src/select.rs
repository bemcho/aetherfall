//! Choosing the digest's rows: the items worth showing today, one per field where it can be, two
//! rows a field at most, eight in all. A pure function of the cached items and the day (NEWS 5).

use crate::feeds::{SelectRules, Source};
use crate::parse::{NewsItem, is_plain_text};
use crate::tags::lowercase_words;
use af_cards::use_row::Field;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// The fields in the order the rule visits them; a tie between two rows is broken the same way.
const ALL_FIELDS: [Field; 6] = [
    Field::ENG,
    Field::MAT,
    Field::PHY,
    Field::COM,
    Field::BIO,
    Field::PLA,
];

/// The rows to show, newest first, and whether there were fewer than `min_rows` of them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Digest {
    pub rows: Vec<NewsItem>,
    pub quiet: bool,
}

/// The digest of `items` on `today`: each field's first pick, then the remaining items up to
/// `max_rows`, science before the fallback source and newest first, a field never past its cap
/// (NEWS 4, 5).
pub fn select(items: &[NewsItem], today: u32, rules: &SelectRules) -> Digest {
    let candidates = deduplicated(eligible(items, today, rules));
    let mut picked = first_picks(&candidates, rules);
    fill(&mut picked, &candidates, rules);
    let mut rows: Vec<NewsItem> = picked
        .iter()
        .map(|&index| candidates[index].clone())
        .collect();
    rows.sort_by(|left, right| row_key(left).cmp(&row_key(right)));
    let quiet = !rows.is_empty() && rows.len() < rules.min_rows as usize;
    Digest { rows, quiet }
}

/// A headline reduced to what makes two of them the same: ASCII lower case, letters and digits
/// only, words joined by one space (NEWS 5.1).
pub fn normalised(headline: &str) -> String {
    lowercase_words(headline).join(" ")
}

/// The order that gives a field its first row: the preferred source first, then the newest
/// (NEWS 5.5).
fn first_pick_key(item: &NewsItem) -> (u8, Reverse<u32>, &str) {
    (
        item.source.preference(),
        Reverse(item.day),
        item.link.as_str(),
    )
}

/// The rank that keeps one item of a duplicate group. The fields compare in declaration order:
/// the first-pick order (preference, newest, link), then every other field of the item, so two
/// distinct items with one link resolve the same way in any input order (NEWS 5.1).
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct GroupRank<'a> {
    preference: u8,
    newest: Reverse<u32>,
    link: &'a str,
    source: Source,
    field: Field,
    title: &'a str,
    feed: &'a str,
    first_sentence: Option<&'a str>,
}

fn best_of_group_key(item: &NewsItem) -> GroupRank<'_> {
    let (preference, newest, link) = first_pick_key(item);
    GroupRank {
        preference,
        newest,
        link,
        source: item.source,
        field: item.field,
        title: item.title.as_str(),
        feed: item.feed.as_str(),
        first_sentence: item.first_sentence.as_deref(),
    }
}

/// The order that fills the rows: every science item before any fallback item (NEWS 4), each
/// group newest first, then the preferred source. With the link bytes it is a total order over
/// the de-duplicated items, whose links differ.
fn fill_key(item: &NewsItem) -> (bool, Reverse<u32>, u8, &str) {
    (
        item.source.is_fallback(),
        Reverse(item.day),
        item.source.preference(),
        item.link.as_str(),
    )
}

/// The order the panel shows the rows in: newest first, then `Field` order, then the link bytes.
fn row_key(item: &NewsItem) -> (Reverse<u32>, Field, &str) {
    (Reverse(item.day), item.field, item.link.as_str())
}

/// The items that may appear: a headline that can be shown as it stands, and a day inside the
/// window, a day after `today` counted as `today` (NEWS 5.0, 5.1).
fn eligible(items: &[NewsItem], today: u32, rules: &SelectRules) -> Vec<NewsItem> {
    let first_day = window_first_day(today, rules.window_days);
    let showable = items.iter().filter(|item| is_plain_text(&item.title));
    showable
        .filter_map(|item| in_window(item, first_day, today))
        .collect()
}

/// The oldest day the window keeps: `window_days` days ending today, so 14 days start at T-13.
fn window_first_day(today: u32, window_days: u32) -> u32 {
    today.saturating_sub(window_days.saturating_sub(1))
}

/// The item dated into the window, or `None` when it is older than the window.
fn in_window(item: &NewsItem, first_day: u32, today: u32) -> Option<NewsItem> {
    let day = item.day.min(today);
    let kept = NewsItem {
        day,
        ..item.clone()
    };
    (day >= first_day).then_some(kept)
}

/// The items with duplicates dropped: of the items that share a link or a normalised headline,
/// only the best one is kept (NEWS 5.1).
fn deduplicated(items: Vec<NewsItem>) -> Vec<NewsItem> {
    let representatives = representatives_of(&items);
    let keep = |(index, item): (usize, NewsItem)| representatives.contains(&index).then_some(item);
    items.into_iter().enumerate().filter_map(keep).collect()
}

/// The index of the best item of each group of items that share a link or a normalised headline.
fn representatives_of(items: &[NewsItem]) -> BTreeSet<usize> {
    let mut groups = Groups::over(items.len());
    {
        let mut first_by_link: BTreeMap<&str, usize> = BTreeMap::new();
        let mut first_by_title: BTreeMap<String, usize> = BTreeMap::new();
        for (index, item) in items.iter().enumerate() {
            join_first_holder(&mut groups, &mut first_by_link, item.link.as_str(), index);
            join_first_holder(
                &mut groups,
                &mut first_by_title,
                normalised(&item.title),
                index,
            );
        }
    }
    let mut best: BTreeMap<usize, usize> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        let group = groups.root(index);
        let better = best
            .get(&group)
            .is_none_or(|&current| best_of_group_key(item) < best_of_group_key(&items[current]));
        if better {
            best.insert(group, index);
        }
    }
    best.into_values().collect()
}

/// Joins the group of `index` with the item that first held `key`, or records `index` as the first.
fn join_first_holder<K: Ord>(
    groups: &mut Groups,
    first: &mut BTreeMap<K, usize>,
    key: K,
    index: usize,
) {
    if let Some(&earlier) = first.get(&key) {
        groups.join(index, earlier);
    } else {
        first.insert(key, index);
    }
}

/// The groups of items that share a link or a normalised headline, one parent index each.
struct Groups {
    parent: Vec<usize>,
}

impl Groups {
    fn over(len: usize) -> Self {
        Self {
            parent: (0..len).collect(),
        }
    }

    /// The lowest index of the group `index` is in, shortening the paths on the way.
    fn root(&mut self, index: usize) -> usize {
        let mut here = index;
        while self.parent[here] != here {
            let above = self.parent[here];
            self.parent[here] = self.parent[above];
            here = above;
        }
        here
    }

    /// Joins the two items' groups, the lower index being the root of the joined group.
    fn join(&mut self, left: usize, right: usize) {
        let (left, right) = (self.root(left), self.root(right));
        let (lower, higher) = if left < right {
            (left, right)
        } else {
            (right, left)
        };
        if lower != higher {
            self.parent[higher] = lower;
        }
    }
}

/// Each field's first pick, in `Field` order, up to `max_rows` rows (NEWS 5.2, 5.5).
fn first_picks(candidates: &[NewsItem], rules: &SelectRules) -> Vec<usize> {
    let mut picked = Vec::new();
    for field in ALL_FIELDS {
        if picked.len() >= rules.max_rows as usize {
            break;
        }
        let of_field = candidates.iter().enumerate();
        let best = of_field
            .filter(|(_, item)| item.field == field)
            .min_by(|(_, left), (_, right)| first_pick_key(left).cmp(&first_pick_key(right)));
        if let Some((index, _)) = best {
            picked.push(index);
        }
    }
    picked
}

/// Fills the rows to `max_rows` in fill order, a capped field skipped: a fallback item is offered
/// only after every science item (NEWS 4, 5.3).
fn fill(picked: &mut Vec<usize>, candidates: &[NewsItem], rules: &SelectRules) {
    let mut counts = field_counts(candidates, picked);
    for index in fill_order(candidates) {
        if picked.len() >= rules.max_rows as usize {
            break;
        }
        if picked.contains(&index) {
            continue;
        }
        let rows_of_field = counts.entry(candidates[index].field).or_insert(0);
        if *rows_of_field < rules.per_field_cap {
            *rows_of_field += 1;
            picked.push(index);
        }
    }
}

/// How many rows each field already has.
fn field_counts(candidates: &[NewsItem], picked: &[usize]) -> BTreeMap<Field, u32> {
    let mut counts = BTreeMap::new();
    for &index in picked {
        *counts.entry(candidates[index].field).or_insert(0) += 1;
    }
    counts
}

/// The candidate indices in fill order: science newest first, then the fallback newest first.
fn fill_order(candidates: &[NewsItem]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by_key(|&index| fill_key(&candidates[index]));
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::{SourceSet, builtin_config};

    /// 2026-12-11, the day a digest is asked for.
    const T: u32 = 20_798;

    fn rules() -> SelectRules {
        builtin_config().unwrap().select
    }

    /// One cached item. The rule reads the field, the source, the day, the headline and the link;
    /// the feed id and the first sentence it leaves as they are.
    fn item(
        field: Field,
        source: Source,
        day: u32,
        title: impl Into<String>,
        link: impl Into<String>,
    ) -> NewsItem {
        NewsItem {
            feed: String::new(),
            source,
            field,
            title: title.into(),
            link: link.into(),
            day,
            first_sentence: None,
        }
    }

    fn physorg_link(number: u32) -> String {
        format!("https://phys.org/news/2026-12-fixture-{number}.html")
    }

    fn arxiv_link(number: u32) -> String {
        format!("https://arxiv.org/abs/2612.{number:06}")
    }

    fn nasa_link(number: u32) -> String {
        format!("https://science.nasa.gov/fixture-{number}/")
    }

    fn eso_link(number: u32) -> String {
        format!("https://www.eso.org/public/news/eso-fixture-{number}/")
    }

    fn hacker_news_link(number: u32) -> String {
        format!("https://news.ycombinator.com/item?id={number}")
    }

    /// Three phys.org items per field, on T, T-1 and T-2: eighteen items, no two alike.
    fn six_fields_of_three_days() -> Vec<NewsItem> {
        let mut items = Vec::new();
        let mut number: u32 = 1;
        for field in ALL_FIELDS {
            for day in [T, T - 1, T - 2] {
                let title = format!("{field:?} headline for {day}");
                items.push(item(
                    field,
                    Source::PhysOrg,
                    day,
                    title,
                    physorg_link(number),
                ));
                number += 1;
            }
        }
        items
    }

    fn count_of(digest: &Digest, field: Field) -> usize {
        digest.rows.iter().filter(|row| row.field == field).count()
    }

    /// The source the rule picks first for the field that `items` belong to, read by asking the
    /// rule for a single row.
    fn first_pick(items: &[NewsItem]) -> Source {
        let one_row = SelectRules {
            max_rows: 1,
            ..rules()
        };
        let digest = select(items, T, &one_row);
        assert_eq!(digest.rows.len(), 1, "one field asked for, one row back");
        digest.rows[0].source
    }

    #[test]
    fn one_item_per_field_first_then_fill_to_eight() {
        let digest = select(&six_fields_of_three_days(), T, &rules());
        assert_eq!(digest.rows.len(), 8);
        assert!(!digest.quiet);

        let first_six = &digest.rows[..6];
        assert!(first_six.iter().all(|row| row.day == T));
        let fields: BTreeSet<Field> = first_six.iter().map(|row| row.field).collect();
        assert_eq!(fields, ALL_FIELDS.into_iter().collect());

        for field in ALL_FIELDS {
            let count = count_of(&digest, field);
            assert!((1..=2).contains(&count), "{field:?} has {count} rows");
        }
    }

    #[test]
    fn no_field_has_more_than_two() {
        let mut items: Vec<NewsItem> = (1..=20)
            .map(|number| {
                let title = format!("Planetary headline {number}");
                item(Field::PLA, Source::PhysOrg, T, title, physorg_link(number))
            })
            .collect();
        let engineering = item(
            Field::ENG,
            Source::PhysOrg,
            T - 5,
            "Engineering headline",
            physorg_link(99),
        );
        items.push(engineering);

        let digest = select(&items, T, &rules());
        assert_eq!(digest.rows.len(), 3);
        assert_eq!(count_of(&digest, Field::PLA), 2);
        assert_eq!(count_of(&digest, Field::ENG), 1);
        assert!(digest.quiet);
    }

    #[test]
    fn physorg_is_preferred_for_a_fields_first_item() {
        let items = [
            item(
                Field::PHY,
                Source::Arxiv,
                T,
                "A newer physics preprint",
                arxiv_link(1),
            ),
            item(
                Field::PHY,
                Source::PhysOrg,
                T - 3,
                "An older phys.org physics story",
                physorg_link(1),
            ),
        ];
        assert_eq!(first_pick(&items), Source::PhysOrg);

        let digest = select(&items, T, &rules());
        assert_eq!(digest.rows.len(), 2, "the arXiv item may still fill");
        assert_eq!(digest.rows[0].day, T);
        assert_eq!(digest.rows[1].source, Source::PhysOrg);
    }

    #[test]
    fn arxiv_fills_fields_without_editorial_rows_in_every_set() {
        let sets = [
            (SourceSet::World, Source::PhysOrg, physorg_link(1)),
            (SourceSet::Europe, Source::Eso, eso_link(1)),
            (SourceSet::Both, Source::PhysOrg, physorg_link(2)),
        ];
        for (set, source, link) in sets {
            let rival = [
                item(
                    Field::PLA,
                    Source::Arxiv,
                    T,
                    "Newest planetary preprint",
                    arxiv_link(1),
                ),
                item(Field::PLA, source, T - 3, "Editorial planetary story", link),
            ];
            assert_eq!(first_pick(&rival), source, "{set:?}");

            let no_physics_editorial = [
                rival[0].clone(),
                rival[1].clone(),
                item(
                    Field::PHY,
                    Source::Arxiv,
                    T - 1,
                    "Physics with no editorial row",
                    arxiv_link(2),
                ),
            ];
            let digest = select(&no_physics_editorial, T, &rules());
            let physics_from_arxiv = digest
                .rows
                .iter()
                .any(|row| row.field == Field::PHY && row.source == Source::Arxiv);
            assert!(physics_from_arxiv, "{set:?}: arXiv supplies PHY alone");
        }

        let tied = [
            item(
                Field::PLA,
                Source::Eso,
                T - 1,
                "A European planetary story",
                eso_link(2),
            ),
            item(
                Field::PLA,
                Source::PhysOrg,
                T - 1,
                "A Phys.org planetary story",
                physorg_link(3),
            ),
        ];
        assert_eq!(first_pick(&tied), Source::PhysOrg, "Both");

        let nasa = [
            item(
                Field::PLA,
                Source::Arxiv,
                T,
                "An even newer planetary preprint",
                arxiv_link(3),
            ),
            item(
                Field::PLA,
                Source::Nasa,
                T - 4,
                "NASA science news",
                nasa_link(1),
            ),
        ];
        assert_eq!(first_pick(&nasa), Source::Nasa, "World");
    }

    #[test]
    fn hacker_news_fills_a_field_only_when_no_other_source_has_an_eligible_item() {
        let newest = item(
            Field::COM,
            Source::HackerNews,
            T,
            "A compiler story from today",
            hacker_news_link(1),
        );
        let rivals = [
            (Source::PhysOrg, physorg_link(5)),
            (Source::Nasa, nasa_link(5)),
            (Source::Eso, eso_link(5)),
            (Source::Arxiv, arxiv_link(5)),
        ];
        for (source, link) in rivals {
            let older = item(Field::COM, source, T - 13, "An older science story", link);
            assert_eq!(first_pick(&[newest.clone(), older]), source, "{source:?}");
        }
        let out_of_window = item(
            Field::COM,
            Source::Arxiv,
            T - 14,
            "A preprint older than the window",
            arxiv_link(6),
        );
        let only_stale_science = [newest.clone(), out_of_window];
        assert_eq!(first_pick(&only_stale_science), Source::HackerNews);

        let mut items = six_fields_of_three_days();
        items.retain(|row| row.field != Field::COM);
        items.push(newest);
        let digest = select(&items, T, &rules());
        assert_eq!(digest.rows.len(), 8);
        let hacker_news_rows: Vec<Field> = digest
            .rows
            .iter()
            .filter(|row| row.source == Source::HackerNews)
            .map(|row| row.field)
            .collect();
        assert_eq!(
            hacker_news_rows,
            [Field::COM],
            "only the field no science covers"
        );
    }

    /// The fields of the digest's Hacker News rows, in `Field` order.
    fn hacker_news_fields(digest: &Digest) -> Vec<Field> {
        let rows = digest.rows.iter();
        let fallback = rows.filter(|row| row.source == Source::HackerNews);
        let mut fields: Vec<Field> = fallback.map(|row| row.field).collect();
        fields.sort();
        fields
    }

    #[test]
    fn a_newer_hacker_news_item_takes_no_row_while_a_science_item_is_unpicked() {
        let items = [
            item(
                Field::ENG,
                Source::Arxiv,
                T - 2,
                "An engineering preprint",
                arxiv_link(11),
            ),
            item(
                Field::ENG,
                Source::HackerNews,
                T,
                "An engineering story from today",
                hacker_news_link(11),
            ),
            item(
                Field::MAT,
                Source::Arxiv,
                T - 3,
                "A materials preprint",
                arxiv_link(12),
            ),
            item(
                Field::MAT,
                Source::Arxiv,
                T - 4,
                "An older materials preprint",
                arxiv_link(13),
            ),
        ];
        let three_rows = SelectRules {
            max_rows: 3,
            ..rules()
        };
        let digest = select(&items, T, &three_rows);
        let titles: Vec<&str> = digest.rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "An engineering preprint",
                "A materials preprint",
                "An older materials preprint"
            ],
            "the last row goes to the older science item"
        );

        let older_engineering = item(
            Field::ENG,
            Source::Arxiv,
            T - 4,
            "An older engineering preprint",
            arxiv_link(14),
        );
        let same_field = [items[0].clone(), items[1].clone(), older_engineering];
        let digest = select(&same_field, T, &rules());
        assert!(hacker_news_fields(&digest).is_empty(), "{digest:?}");
        assert_eq!(count_of(&digest, Field::ENG), 2);
    }

    #[test]
    fn hacker_news_fills_the_rows_science_items_leave_empty() {
        let items = [
            item(
                Field::ENG,
                Source::Arxiv,
                T - 2,
                "An engineering preprint",
                arxiv_link(21),
            ),
            item(
                Field::MAT,
                Source::Arxiv,
                T - 3,
                "A materials preprint",
                arxiv_link(22),
            ),
            item(
                Field::ENG,
                Source::HackerNews,
                T,
                "An engineering story from today",
                hacker_news_link(21),
            ),
            item(
                Field::MAT,
                Source::HackerNews,
                T,
                "A materials story from today",
                hacker_news_link(22),
            ),
            item(
                Field::COM,
                Source::HackerNews,
                T - 1,
                "A compiler story from yesterday",
                hacker_news_link(23),
            ),
        ];
        let digest = select(&items, T, &rules());
        assert_eq!(digest.rows.len(), 5);
        assert!(!digest.quiet);
        assert_eq!(
            hacker_news_fields(&digest),
            [Field::ENG, Field::MAT, Field::COM]
        );
    }

    #[test]
    fn duplicates_by_link_or_normalised_headline_are_dropped() {
        assert_eq!(normalised("  Quantum  Dots, Again! "), "quantum dots again");

        let same_link = [
            item(
                Field::PHY,
                Source::PhysOrg,
                T,
                "Spin and charge in one wire",
                physorg_link(1),
            ),
            item(
                Field::MAT,
                Source::Arxiv,
                T - 1,
                "A different headline",
                physorg_link(1),
            ),
        ];
        assert_eq!(select(&same_link, T, &rules()).rows.len(), 1);

        let same_headline = [
            item(
                Field::PHY,
                Source::Arxiv,
                T,
                "Quantum dots, again",
                arxiv_link(1),
            ),
            item(
                Field::MAT,
                Source::PhysOrg,
                T - 1,
                "QUANTUM DOTS AGAIN",
                physorg_link(2),
            ),
        ];
        let digest = select(&same_headline, T, &rules());
        assert_eq!(digest.rows.len(), 1);
        assert_eq!(digest.rows[0].source, Source::PhysOrg);
    }

    #[test]
    fn the_window_is_fourteen_days() {
        let items = [
            item(
                Field::PHY,
                Source::PhysOrg,
                T - 13,
                "On the window's first day",
                physorg_link(1),
            ),
            item(
                Field::MAT,
                Source::PhysOrg,
                T - 14,
                "One day too old",
                physorg_link(2),
            ),
            item(
                Field::BIO,
                Source::PhysOrg,
                T + 1,
                "Dated tomorrow",
                physorg_link(3),
            ),
        ];
        let digest = select(&items, T, &rules());
        let titles: Vec<&str> = digest.rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["Dated tomorrow", "On the window's first day"]);
        assert_eq!(digest.rows[0].day, T);
    }

    #[test]
    fn fewer_than_five_is_a_quiet_week_and_none_is_empty() {
        let items = [
            item(
                Field::ENG,
                Source::PhysOrg,
                T,
                "An engineering headline",
                physorg_link(1),
            ),
            item(
                Field::MAT,
                Source::PhysOrg,
                T - 1,
                "A materials headline",
                physorg_link(2),
            ),
            item(
                Field::PHY,
                Source::PhysOrg,
                T - 2,
                "A physics headline",
                physorg_link(3),
            ),
            item(
                Field::COM,
                Source::PhysOrg,
                T - 3,
                "A computation headline",
                physorg_link(4),
            ),
        ];
        let digest = select(&items, T, &rules());
        assert_eq!(digest.rows.len(), 4);
        assert!(digest.quiet);

        let none = select(&[], T, &rules());
        assert!(none.rows.is_empty());
        assert!(!none.quiet);
    }

    #[test]
    fn english_headlines_with_typographic_punctuation_stay_unchanged() {
        let items = [item(
            Field::PLA,
            Source::Eso,
            T,
            "Ice on Europa\u{2019}s crust",
            eso_link(1),
        )];
        let digest = select(&items, T, &rules());
        assert_eq!(digest.rows.len(), 1);
        assert_eq!(digest.rows[0].title, "Ice on Europa\u{2019}s crust");
    }

    #[test]
    fn malformed_cached_headlines_are_dropped() {
        let items = [
            item(
                Field::PHY,
                Source::PhysOrg,
                T,
                "A headline that may show",
                physorg_link(1),
            ),
            item(Field::PHY, Source::PhysOrg, T - 1, "", physorg_link(2)),
            item(
                Field::MAT,
                Source::PhysOrg,
                T - 2,
                "<b>Markup</b> headline",
                physorg_link(3),
            ),
            item(
                Field::COM,
                Source::PhysOrg,
                T - 3,
                "Greater > than",
                physorg_link(4),
            ),
            item(
                Field::BIO,
                Source::PhysOrg,
                T - 4,
                "Bell\u{7} rings",
                physorg_link(5),
            ),
            item(
                Field::PLA,
                Source::PhysOrg,
                T - 5,
                "Flip \u{202e}this",
                physorg_link(6),
            ),
        ];
        let digest = select(&items, T, &rules());
        let titles: Vec<&str> = digest.rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["A headline that may show"]);
    }

    #[test]
    fn rows_are_newest_first() {
        let digest = select(&six_fields_of_three_days(), T, &rules());
        assert_eq!(digest.rows.len(), 8);
        let days: Vec<u32> = digest.rows.iter().map(|row| row.day).collect();
        assert!(days.windows(2).all(|pair| pair[0] >= pair[1]), "{days:?}");
    }

    #[test]
    fn one_link_in_two_feeds_resolves_the_same_in_either_order() {
        let link = "https://phys.org/news/2026-12-shared-1.html";
        let engineering = item(
            Field::ENG,
            Source::PhysOrg,
            T,
            "Bridge sensors listen",
            link,
        );
        let materials = item(
            Field::MAT,
            Source::PhysOrg,
            T,
            "A lattice that listens",
            link,
        );
        let forwards = select(&[engineering.clone(), materials.clone()], T, &rules());
        let backwards = select(&[materials, engineering], T, &rules());
        assert_eq!(forwards.rows.len(), 1);
        assert_eq!(forwards, backwards);
    }

    #[test]
    fn the_order_of_the_input_does_not_matter() {
        let items = six_fields_of_three_days();
        let forwards = select(&items, T, &rules());
        let mut shuffled = items.clone();
        shuffled.reverse();
        shuffled.rotate_left(5);
        assert_eq!(select(&shuffled, T, &rules()), forwards);
    }
}
