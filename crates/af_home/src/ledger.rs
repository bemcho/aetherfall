use crate::{
    command::Prompt,
    time::{Day, HomeTick},
};
use serde::{Deserialize, Serialize};
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct HomeState {
    pub tick: HomeTick,
    pub ledger: Ledger,
}
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Ledger {
    pub day: Day,
    pub fast_unlocked: bool,
    pub prompts: Vec<Prompt>,
}
