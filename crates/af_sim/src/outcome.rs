//! Match end reasons shared with Home reports.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum EndReason {
    CommandCore,
    Surrender,
    Timeout,
}

#[cfg(test)]
mod tests {
    use super::EndReason;

    #[test]
    fn end_reasons_round_trip_with_exact_ron_names() {
        for (reason, name) in [
            (EndReason::CommandCore, "CommandCore"),
            (EndReason::Surrender, "Surrender"),
            (EndReason::Timeout, "Timeout"),
        ] {
            let encoded = ron::to_string(&reason).unwrap();
            assert_eq!(encoded, name);
            assert_eq!(ron::from_str::<EndReason>(&encoded).unwrap(), reason);
        }
    }
}
