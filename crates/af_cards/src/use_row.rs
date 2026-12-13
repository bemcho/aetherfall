use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Area {
    War,
    Science,
    Planet,
    People,
    Horizon,
    Common,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Measure {
    Hearth,
    Guard,
    Accord,
    Learning,
    Share,
    Ground,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Duration {
    Perm,
    Days(u16),
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[allow(
    clippy::upper_case_acronyms,
    reason = "field ids as V2 and the data files write them"
)]
pub enum Field {
    ENG,
    MAT,
    PHY,
    COM,
    BIO,
    PLA,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Object {
    Pattern(PatternRef),
    Method(String),
    Work(String),
    Service(String),
    Venture(String),
    Common,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum PatternRef {
    Named(String),
    Field,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Prop {
    Terrace,
    Works,
    Hall,
    Mast,
    Yard,
    Station,
    Scaffold,
    Shell,
    Core,
    KeelPart,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Effect {
    CityLoad(i32),
    CityLift(i32),
    LiftLossPerMonth(i32),
    RemainingOnce(i32),
    RemainingPerMending(i32),
    RelightRatio(u8, u8),
    AnchorsPerGround(u8),
    GleanPerDay {
        aether: i32,
        days: Option<u16>,
    },
    Headroom(i32),
    Bench(u8),
    BenchesPerJob(u8),
    BenchDayDiscount {
        fields: Vec<Field>,
        tiers: Vec<u8>,
        percent: u8,
    },
    AetherDiscount {
        target: DiscountTarget,
        amount: Discount,
        days: Option<u16>,
    },
    HoldDiscount {
        target: HoldTarget,
        lp: i32,
    },
    Pattern(PatternRef),
    Text,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum DiscountTarget {
    Research { fields: Vec<Field>, tiers: Vec<u8> },
    Studies,
    Builds(Area),
    KeelParts,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Discount {
    Percent(u8),
    Flat(i32),
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum HoldTarget {
    Buildings,
    Builds(Area),
    KeelParts,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Use {
    pub id: String,
    pub discovery: String,
    pub area: Area,
    pub object: Object,
    pub first_use: String,
    pub effects: Vec<Effect>,
    pub measures: Vec<(Measure, i32, Duration)>,
    pub gains: String,
    pub prop: Option<Prop>,
    pub mark: Option<String>,
    pub sounding: bool,
    pub keel_part: Option<Field>,
}

impl Effect {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::GleanPerDay { .. } => "GleanPerDay",
            Self::BenchDayDiscount { .. } => "BenchDayDiscount",
            Self::AetherDiscount { .. } => "AetherDiscount",
            Self::HoldDiscount { .. } => "HoldDiscount",
            Self::CityLoad(..) => "CityLoad",
            Self::CityLift(..) => "CityLift",
            Self::LiftLossPerMonth(..) => "LiftLossPerMonth",
            Self::RemainingOnce(..) => "RemainingOnce",
            Self::RemainingPerMending(..) => "RemainingPerMending",
            Self::RelightRatio(..) => "RelightRatio",
            Self::AnchorsPerGround(..) => "AnchorsPerGround",
            Self::Headroom(..) => "Headroom",
            Self::Bench(..) => "Bench",
            Self::BenchesPerJob(..) => "BenchesPerJob",
            Self::Pattern(..) => "Pattern",
            Self::Text => "Text",
        }
    }
}
