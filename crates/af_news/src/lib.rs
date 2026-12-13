//! The science news digest without Bevy or a network: the feed list, its numbers and its rules.
#![deny(clippy::float_arithmetic)]
pub mod feeds;

pub use feeds::{
    Credit, Feed, FetchRules, ItemFilter, KeywordRules, NewsConfig, SelectRules, Source, SourceSet,
    builtin_config, parse_config,
};
