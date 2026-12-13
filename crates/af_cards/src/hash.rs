//! The hash H: a stateless fold of strings and integers into one `u64`.

use af_sim::hash::fnv1a;

/// SplitMix64's finaliser, copied from `gt_vfx::hash::mix` of the game template.
pub fn mix(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// One input of [`h`]. An enum value enters as its RON variant name through `Str`, never as a
/// discriminant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HashValue<'a> {
    Str(&'a str),
    Int(u64),
}

impl HashValue<'_> {
    fn word(self) -> u64 {
        match self {
            Self::Str(text) => fnv1a(text.as_bytes()),
            Self::Int(number) => number,
        }
    }
}

/// Folds the values from 0 with `h = mix(h ^ value)`, so an empty slice hashes to 0.
pub fn h(values: &[HashValue]) -> u64 {
    values
        .iter()
        .fold(0, |hash_so_far, value| mix(hash_so_far ^ value.word()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_is_the_templates_splitmix64_finaliser() {
        // The same constant as `gt_vfx::hash::mix_is_splitmix64`.
        assert_eq!(mix(0), 0xE220_A839_7B1D_CDAF);
        assert_ne!(mix(1), mix(0));
    }

    #[test]
    fn h_folds_each_value_through_mix() {
        assert_eq!(h(&[]), 0);
        assert_eq!(h(&[HashValue::Int(0)]), 0xE220_A839_7B1D_CDAF);
        assert_eq!(h(&[HashValue::Int(1)]), 0x910A_2DEC_8902_5CC1);
        // fnv1a("LEAD") = 0xBC35_83B5_5987_C32F
        assert_eq!(h(&[HashValue::Str("LEAD")]), 0x9E1E_CC64_83D3_F3AF);
    }

    #[test]
    fn the_first_lead_hash_of_seed_1_has_its_fixed_value() {
        use HashValue::*;
        assert_eq!(
            h(&[Int(1), Str("LEAD"), Str("PLA"), Int(2), Int(0), Int(0)]),
            0x4A7B_799C_5DEB_9138
        );
        assert_eq!(
            h(&[Int(1), Str("LEAD"), Str("PLA"), Int(2), Int(0), Int(1)]),
            0x5732_45C1_E8FF_F51E
        );
    }
}
