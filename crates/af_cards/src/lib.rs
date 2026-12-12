#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
pub mod card;
pub mod pattern;
pub mod tags;
pub mod tree;
pub mod use_row;

fn parse_rows<T: serde::de::DeserializeOwned>(text: &str) -> Result<Vec<T>, String> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .map_err(|e| e.to_string())
}
