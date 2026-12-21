//! What the gardens take out of the city: the release's `subtractions.json` turned into a plan for
//! the city modules a launch has loaded. Pure: nothing here touches the city.
//!
//! Each module is kept, omitted, or replaced by a file of the gardens release. A subtraction was
//! fitted to one version of its module, so a loaded module whose SHA-256 differs refuses the whole
//! plan. The flowers stay: a module with a cover in `flowering.json` is never omitted, and when the
//! release replaces it the plan carries those covers, which the replacement must keep.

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

    fn city() -> Vec<CityModule<'static>> {
        [
            ("garden-09-cypress", GARDEN),
            ("planting", PLANTING),
            ("grove-0-0", GROVE),
            ("infill", INFILL),
            ("island", ISLAND),
        ]
        .map(|(name, sha256)| CityModule { name, sha256 })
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
                file: "gardens/replacements/detail/grove-0-0.glb".to_owned(),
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
                file: "gardens/replacements/detail/infill.glb".to_owned(),
                sha256: NEW_INFILL.to_owned(),
                keep_covers: vec![
                    "east gallery hanging flowers".to_owned(),
                    "Houses | Ivory flower".to_owned(),
                ],
            }
        );
    }
}
