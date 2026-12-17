#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
pub mod braid;
pub mod card;
pub mod draw;
pub mod hash;
pub mod pack;
pub mod pattern;
pub mod price;
pub mod tags;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;
pub mod text;
pub mod tree;
pub mod use_row;

fn parse_rows<T: serde::de::DeserializeOwned>(text: &str) -> Result<Vec<T>, String> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .map_err(|e| e.to_string())
}
