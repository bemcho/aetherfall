//! The science news digest without Bevy or a network: the feed list, its numbers and its rules.
#![deny(clippy::float_arithmetic)]
pub mod cache;
pub mod check;
pub mod date;
pub mod feeds;
pub mod parse;
pub mod select;
pub mod sources;
pub mod tab_items;
pub mod tags;

pub use check::{FeedError, FeedResponse, check_address, check_feed, normalised_address};
pub use feeds::{
    Credit, Feed, FetchRules, ItemFilter, KeywordRules, NewsConfig, SelectRules, Source, SourceSet,
    builtin_config, parse_config,
};
pub use sources::{NewsSources, PlayerSource, player_feed, read_sources, write_sources};
pub use tab_items::{TabItem, plain_extract, read_tab_items};
pub use tags::tag;
