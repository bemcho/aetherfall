//! Tally seeds, species, individual parameters, the maker's mark and the serial (ADD 5.4, L694).
//!
//! Everything here is an integer hash of keys the profile and the Age hold, so a Tally casts the
//! same on every machine.

use crate::GENERATOR_VERSION;
use crate::data::{SerialRules, StepA};
use af_cards::hash::HashValue::{Int, Str};
use af_cards::hash::h;
use af_sim::ids::Faction;
use std::collections::BTreeSet;

/// Individual parameters iota 0 to 6 of ADD L701, and the hue step as iota 7 (M19 D12).
pub const IOTA_COUNT: usize = 8;

/// `>> 61` keeps the top three bits of a hash: a parameter from 0 to 7 (ADD L668, L701).
const PARAMETER_SHIFT: u32 = 61;
/// The most a parameter, σ or ι, can be: those three bits all set (ADD L668).
pub(crate) const PARAMETER_MAX: u8 = (u64::MAX >> PARAMETER_SHIFT) as u8;
/// `>> 56` keeps the top byte of a hash (ADD L701).
const MARK_SHIFT: u32 = 56;

const INDIVIDUAL_DOMAIN: &str = "IND";
const MARK_DOMAIN: &str = "MARK";
const SPECIES_DOMAIN: &str = "SPECIES";

/// 128 random bits made when a player profile is first created (ADD L698).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileKey {
    pub high: u64,
    pub low: u64,
}

/// 64 random bits drawn when an Age is created (ADD L699).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LedgerId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub profile: ProfileKey,
    pub ledger: LedgerId,
    pub faction: Faction,
}

/// Two 64-bit lanes (ADD L700).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TallySeed {
    pub lanes: [u64; 2],
}

/// One Tally as cast: its seed and what the seed gives (ADD L701, L702).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Casting {
    pub seed: TallySeed,
    pub iota: [u8; IOTA_COUNT],
    pub mark: u8,
    pub serial: String,
    pub counter: u32,
}

impl Casting {
    /// A parent this player does not hold: its species and no individual layer (ADD L685).
    pub fn neutral() -> Self {
        Self {
            seed: TallySeed { lanes: [0, 0] },
            iota: [0; IOTA_COUNT],
            mark: 0,
            serial: String::new(),
            counter: 0,
        }
    }
}

pub fn tally_seed(
    owner: &Owner,
    card_id: &str,
    day_known: u16,
    counter: u32,
    generator: u32,
) -> TallySeed {
    let lanes = [0, 1].map(|lane| {
        h(&[
            Int(owner.profile.high),
            Int(owner.profile.low),
            Int(owner.ledger.0),
            Str(card_id),
            Str(faction_name(owner.faction)),
            Int(day_known.into()),
            Int(counter.into()),
            Int(generator.into()),
            Int(lane),
        ])
    });
    TallySeed { lanes }
}

/// The faction enters the hash as its RON variant name, never as a discriminant.
fn faction_name(faction: Faction) -> &'static str {
    match faction {
        Faction::Ironcrown => "Ironcrown",
        Faction::Tidewardens => "Tidewardens",
    }
}

pub fn iota(seed: &TallySeed) -> [u8; IOTA_COUNT] {
    std::array::from_fn(|index| parameter_of(individual_hash(seed, index as u64)))
}

fn individual_hash(seed: &TallySeed, index: u64) -> u64 {
    h(&[Int(seed.lanes[0]), Str(INDIVIDUAL_DOMAIN), Int(index)])
}

pub fn makers_mark(seed: &TallySeed) -> u8 {
    let hash = h(&[Int(seed.lanes[0]), Str(MARK_DOMAIN)]);
    mark_from_top_byte((hash >> MARK_SHIFT) as u8)
}

/// ADD L701: a top byte of 0 reads as 1.
pub(crate) fn mark_from_top_byte(byte: u8) -> u8 {
    byte.max(1)
}

/// The species parameter `index` of a card: the same for every player (ADD L668).
pub fn species(card_id: &str, index: u32) -> u8 {
    parameter_of(h(&[Str(card_id), Str(SPECIES_DOMAIN), Int(index.into())]))
}

fn parameter_of(hash: u64) -> u8 {
    (hash >> PARAMETER_SHIFT) as u8
}

/// Lane 0 without its low bits, written most significant group first (ADD L702).
pub fn serial(seed: &TallySeed, rules: &SerialRules) -> String {
    let symbols: Vec<char> = rules.alphabet.chars().collect();
    let value = seed.lanes[0] >> rules.shift;
    (0..rules.chars)
        .rev()
        .map(|place| symbol_at(value, place, rules.bits_per_symbol(), &symbols))
        .collect()
}

/// The symbol for the group of bits `place` groups above the lowest.
fn symbol_at(value: u64, place: u32, bits_per_symbol: u32, symbols: &[char]) -> char {
    let group = (value >> (place * bits_per_symbol)) & (symbols.len() as u64 - 1);
    symbols[group as usize]
}

/// Casts the card for this owner: counter 0, and the next counter while the serial is already in
/// the profile (ADD L708; owner call C15).
pub fn cast(
    owner: &Owner,
    card_id: &str,
    day_known: u16,
    taken: &BTreeSet<String>,
    data: &StepA,
) -> Casting {
    (0..)
        .map(|counter| casting_at(owner, card_id, day_known, counter, &data.serial))
        .find(|casting| !taken.contains(&casting.serial))
        .expect("the counter space outlasts any profile's list of Tallies")
}

fn casting_at(
    owner: &Owner,
    card_id: &str,
    day_known: u16,
    counter: u32,
    serial_rules: &SerialRules,
) -> Casting {
    let seed = tally_seed(owner, card_id, day_known, counter, GENERATOR_VERSION);
    Casting {
        seed,
        iota: iota(&seed),
        mark: makers_mark(&seed),
        serial: serial(&seed, serial_rules),
        counter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET_CARD: &str = "sheet:pla-2";

    fn owner() -> Owner {
        Owner {
            profile: ProfileKey {
                high: 0x0123_4567_89AB_CDEF,
                low: 0xFEDC_BA98_7654_3210,
            },
            ledger: LedgerId(42),
            faction: Faction::Tidewardens,
        }
    }

    fn sheet_seed() -> TallySeed {
        tally_seed(&owner(), SHEET_CARD, 10, 0, 1)
    }

    #[test]
    fn the_seed_of_the_sheet_card_has_its_fixed_lanes() {
        assert_eq!(
            sheet_seed().lanes,
            [0x4ED5_764C_B75F_3A0D, 0xD4F3_6235_FFC7_72DC]
        );
    }

    #[test]
    fn iota_mark_and_serial_follow_from_lane_0() {
        let seed = sheet_seed();
        assert_eq!(iota(&seed), [5, 4, 3, 1, 7, 4, 3, 4]);
        assert_eq!(makers_mark(&seed), 173); // beads at places 0, 2, 3, 5, 7
        assert_eq!(serial(&seed, &StepA::builtin().serial), "9VAQCK5Q");
    }

    #[test]
    fn species_depend_on_the_card_only() {
        let species_of_sheet_card = |index| species(SHEET_CARD, index);
        assert_eq!([0, 1, 2, 3].map(species_of_sheet_card), [7, 1, 2, 0]);
    }

    #[test]
    fn a_serial_already_in_the_profile_takes_the_next_counter() {
        let data = StepA::builtin();
        let taken = BTreeSet::from(["9VAQCK5Q".to_string()]);
        let casting = cast(&owner(), SHEET_CARD, 10, &taken, &data);
        assert_eq!(casting.counter, 1);
        assert_eq!(casting.serial, "MHYXYJK8");
    }

    #[test]
    fn another_faction_casts_another_serial_from_the_same_card() {
        let other = Owner {
            faction: Faction::Ironcrown,
            ..owner()
        };
        let data = StepA::builtin();
        let casting = cast(&other, SHEET_CARD, 10, &BTreeSet::new(), &data);
        assert_eq!(casting.serial, "DRREBGGT");
    }

    #[test]
    fn a_zero_mark_reads_as_one() {
        assert_eq!(mark_from_top_byte(0), 1);
        assert_eq!(mark_from_top_byte(173), 173);
    }
}
