//! What the gardens take out of the city: the release's `subtractions.json` turned into a plan for
//! the city modules a launch has loaded. Pure: nothing here touches the city.
//!
//! Each module is kept, omitted, or replaced by a file of the gardens release. A subtraction was
//! fitted to one version of its module, so a loaded module whose SHA-256 differs refuses the whole
//! plan. The flowers stay: a module with a cover in `flowering.json` is never omitted, and when the
//! release replaces it the plan carries those covers, which the replacement must keep. A cover of a
//! module the city does not have (a misspelt name) refuses the plan too, or its flowers would be
//! lost without a word. The release check cannot do this: it does not know the city.

use std::{collections::BTreeMap, fmt};

use serde::Deserialize;

/// One entry of `subtractions.json` for one tier.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub(super) enum Subtraction {
    Omit {
        module: String,
        original_sha256: String,
    },
    Replace {
        module: String,
        original_sha256: String,
        /// Relative to the gardens folder.
        replacement: String,
        replacement_sha256: String,
    },
}

impl Subtraction {
    pub(super) fn module(&self) -> &str {
        match self {
            Self::Omit { module, .. } | Self::Replace { module, .. } => module,
        }
    }

    pub(super) fn original_sha256(&self) -> &str {
        match self {
            Self::Omit {
                original_sha256, ..
            }
            | Self::Replace {
                original_sha256, ..
            } => original_sha256,
        }
    }

    /// The replacement file and its SHA-256, for a replacement.
    pub(super) fn replacement(&self) -> Option<(&str, &str)> {
        match self {
            Self::Omit { .. } => None,
            Self::Replace {
                replacement,
                replacement_sha256,
                ..
            } => Some((replacement, replacement_sha256)),
        }
    }
}

/// A cover of a city module that must stay (`flowering.json`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(super) struct FloweringCover {
    pub(super) module: String,
    pub(super) cover: String,
}

/// A city module as the launch loaded it: its name in the placement and its file's SHA-256.
#[derive(Clone, Copy, Debug)]
pub(super) struct LoadedModule<'a> {
    pub(super) name: &'a str,
    pub(super) sha256: &'a str,
}

/// What the city does with one of its modules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ModuleAction {
    Keep,
    Omit,
    /// Draw this file of the gardens release instead, relative to its folder.
    Replace {
        file: String,
        /// Checked against the gardens release before this plan is made.
        sha256: String,
        /// The flowering covers the replacement must still show.
        keep_covers: Vec<String>,
    },
}

/// Why the plan cannot be made for the loaded city.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PlanError {
    /// The loaded module is not the one the subtraction was fitted to.
    HashMismatch {
        module: String,
        expected: String,
        found: String,
    },
    /// The release subtracts a module the city does not have.
    UnknownModule(String),
    /// `flowering.json` keeps a cover of a module the city does not have.
    UnknownFlowering(String),
}

impl fmt::Display for PlanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HashMismatch {
                module,
                expected,
                found,
            } => write!(
                formatter,
                "the city module {module} is not the one the gardens were fitted to \
                 (SHA-256 {found}, not {expected})"
            ),
            Self::UnknownModule(module) => write!(
                formatter,
                "the gardens change the module {module}, which the city does not have"
            ),
            Self::UnknownFlowering(module) => write!(
                formatter,
                "the gardens keep a flower of the module {module}, which the city does not have"
            ),
        }
    }
}

/// The action for every module in `modules`: keep, unless one of `subtractions` (one tier's)
/// omits or replaces it.
pub(super) fn plan_subtractions(
    subtractions: &[Subtraction],
    flowering: &[FloweringCover],
    modules: &[LoadedModule<'_>],
) -> Result<BTreeMap<String, ModuleAction>, PlanError> {
    check_flowering_modules(flowering, modules)?;
    let mut plan: BTreeMap<String, ModuleAction> = modules
        .iter()
        .map(|module| (module.name.to_owned(), ModuleAction::Keep))
        .collect();
    for subtraction in subtractions {
        let module = loaded(subtraction, modules)?;
        let covers = covers_of(flowering, module.name);
        plan.insert(module.name.to_owned(), action(subtraction, covers));
    }
    Ok(plan)
}

fn check_flowering_modules(
    flowering: &[FloweringCover],
    modules: &[LoadedModule<'_>],
) -> Result<(), PlanError> {
    let unknown = flowering
        .iter()
        .find(|cover| modules.iter().all(|module| module.name != cover.module));
    match unknown {
        Some(cover) => Err(PlanError::UnknownFlowering(cover.module.clone())),
        None => Ok(()),
    }
}

/// The loaded module `subtraction` names, if it is the version the subtraction was fitted to.
fn loaded<'a>(
    subtraction: &Subtraction,
    modules: &[LoadedModule<'a>],
) -> Result<LoadedModule<'a>, PlanError> {
    let name = subtraction.module();
    let module = modules
        .iter()
        .find(|module| module.name == name)
        .ok_or_else(|| PlanError::UnknownModule(name.to_owned()))?;
    if module.sha256 == subtraction.original_sha256() {
        Ok(*module)
    } else {
        Err(PlanError::HashMismatch {
            module: name.to_owned(),
            expected: subtraction.original_sha256().to_owned(),
            found: module.sha256.to_owned(),
        })
    }
}

fn covers_of(flowering: &[FloweringCover], module: &str) -> Vec<String> {
    flowering
        .iter()
        .filter(|cover| cover.module == module)
        .map(|cover| cover.cover.clone())
        .collect()
}

/// A flowering module is never omitted: it stays whole, or its replacement keeps the covers.
fn action(subtraction: &Subtraction, keep_covers: Vec<String>) -> ModuleAction {
    match subtraction.replacement() {
        None if keep_covers.is_empty() => ModuleAction::Omit,
        None => ModuleAction::Keep,
        Some((file, sha256)) => ModuleAction::Replace {
            file: file.to_owned(),
            sha256: sha256.to_owned(),
            keep_covers,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GARDEN: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    const PLANTING: &str = "2222222222222222222222222222222222222222222222222222222222222222";
    const GROVE: &str = "3333333333333333333333333333333333333333333333333333333333333333";
    const INFILL: &str = "4444444444444444444444444444444444444444444444444444444444444444";
    const ISLAND: &str = "5555555555555555555555555555555555555555555555555555555555555555";
    const NEW_GROVE: &str = "6666666666666666666666666666666666666666666666666666666666666666";
    const NEW_INFILL: &str = "7777777777777777777777777777777777777777777777777777777777777777";

    fn omit(module: &str, original: &str) -> Subtraction {
        Subtraction::Omit {
            module: module.to_owned(),
            original_sha256: original.to_owned(),
        }
    }

    fn replace(module: &str, original: &str, replacement_sha256: &str) -> Subtraction {
        Subtraction::Replace {
            module: module.to_owned(),
            original_sha256: original.to_owned(),
            replacement: format!("replacements/detail/{module}.glb"),
            replacement_sha256: replacement_sha256.to_owned(),
        }
    }

    fn cover(module: &str, cover: &str) -> FloweringCover {
        FloweringCover {
            module: module.to_owned(),
            cover: cover.to_owned(),
        }
    }

    fn city() -> Vec<LoadedModule<'static>> {
        [
            ("garden-09-cypress", GARDEN),
            ("planting", PLANTING),
            ("grove-0-0", GROVE),
            ("infill", INFILL),
            ("island", ISLAND),
        ]
        .map(|(name, sha256)| LoadedModule { name, sha256 })
        .to_vec()
    }

    fn release() -> Vec<Subtraction> {
        vec![
            omit("garden-09-cypress", GARDEN),
            omit("planting", PLANTING),
            replace("grove-0-0", GROVE, NEW_GROVE),
            replace("infill", INFILL, NEW_INFILL),
        ]
    }

    #[test]
    fn the_plan_omits_and_replaces_exactly_and_keeps_the_rest() {
        let plan = plan_subtractions(&release(), &[], &city()).expect("a plan");
        assert_eq!(plan["garden-09-cypress"], ModuleAction::Omit);
        assert_eq!(plan["planting"], ModuleAction::Omit);
        assert_eq!(
            plan["grove-0-0"],
            ModuleAction::Replace {
                file: "replacements/detail/grove-0-0.glb".to_owned(),
                sha256: NEW_GROVE.to_owned(),
                keep_covers: Vec::new(),
            }
        );
        assert_eq!(plan["island"], ModuleAction::Keep);
        assert_eq!(plan.len(), city().len(), "one action per loaded module");
    }

    #[test]
    fn a_module_that_differs_from_its_fitted_hash_refuses_the_plan() {
        let mut changed = city();
        changed[2].sha256 = ISLAND;
        assert_eq!(
            plan_subtractions(&release(), &[], &changed),
            Err(PlanError::HashMismatch {
                module: "grove-0-0".to_owned(),
                expected: GROVE.to_owned(),
                found: ISLAND.to_owned(),
            })
        );
    }

    #[test]
    fn a_module_the_city_lacks_refuses_the_plan() {
        let without_infill: Vec<_> = city()
            .into_iter()
            .filter(|module| module.name != "infill")
            .collect();
        assert_eq!(
            plan_subtractions(&release(), &[], &without_infill),
            Err(PlanError::UnknownModule("infill".to_owned()))
        );
    }

    #[test]
    fn a_flowering_module_the_city_lacks_refuses_the_plan() {
        let misspelt = [cover("plantng", "Houses | Wisteria")];
        assert_eq!(
            plan_subtractions(&release(), &misspelt, &city()),
            Err(PlanError::UnknownFlowering("plantng".to_owned()))
        );
    }

    #[test]
    fn a_flowering_module_is_never_omitted() {
        let flowering = [cover("planting", "Houses | Wisteria")];
        let plan = plan_subtractions(&release(), &flowering, &city()).expect("a plan");
        assert_eq!(plan["planting"], ModuleAction::Keep);
        assert_eq!(plan["garden-09-cypress"], ModuleAction::Omit);
    }

    #[test]
    fn a_replaced_flowering_module_keeps_its_covers_in_the_replacement() {
        let flowering = [
            cover("infill", "east gallery hanging flowers"),
            cover("infill", "Houses | Ivory flower"),
        ];
        let plan = plan_subtractions(&release(), &flowering, &city()).expect("a plan");
        assert_eq!(
            plan["infill"],
            ModuleAction::Replace {
                file: "replacements/detail/infill.glb".to_owned(),
                sha256: NEW_INFILL.to_owned(),
                keep_covers: vec![
                    "east gallery hanging flowers".to_owned(),
                    "Houses | Ivory flower".to_owned(),
                ],
            }
        );
    }
}
