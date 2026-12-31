//! Choose outdoor plants once, on the release worker. The R13 camera study selected the
//! small-card mesh lists by the views they improve per MiB including shared maps.
//! Every tier keeps the same original plants as all smaller tiers.

use std::collections::BTreeMap;

use super::{
    is_soil_sheet,
    layout::{Plant, Tier},
};
use crate::graphics::StartupGraphics;

const MINIMUM_DETAIL: [&str; 55] = [
    "bramble",
    "cliff-raceme",
    "cliff-raceme-gold",
    "cliff-raceme-ivory",
    "cliff-vine-00",
    "cliff-vine-01",
    "cliff-vine-02",
    "cliff-vine-10",
    "cliff-vine-11",
    "cliff-vine-12",
    "cliff-vine-20",
    "cliff-vine-21",
    "cliff-vine-22",
    "cliff-vine-30",
    "cliff-vine-31",
    "cliff-vine-32",
    "cliff-vine-40",
    "cliff-vine-41",
    "cliff-vine-42",
    "cypress",
    "dandelion-yellow",
    "dogrose",
    "dogrose-ivory",
    "dogrose-lilac-purple",
    "dogrose-violet",
    "elder",
    "glowweed",
    "herb-strip",
    "hogweed",
    "holm-oak",
    "holm-oak-wide",
    "ivory-shoot",
    "olive",
    "pillar-vine-10",
    "pillar-vine-13",
    "pillar-vine-22",
    "pillar-vine-26",
    "pillar-vine-27",
    "pond-cushion",
    "pond-grass",
    "pond-iris",
    "pond-lily",
    "pond-reed",
    "raceme",
    "ragweed",
    "roof-blue-grass",
    "roof-cypress-tub",
    "roof-olive",
    "shrub",
    "shrub-tall",
    "twin-trough",
    "vine-mat",
    "wisteria-mat",
    "wormwood",
    "wormwood-green",
];

const COMPACT_CLOSE: [&str; 29] = [
    "cliff-raceme-gold",
    "cliff-vine-00",
    "cliff-vine-01",
    "cliff-vine-02",
    "cliff-vine-10",
    "cliff-vine-11",
    "cliff-vine-12",
    "cliff-vine-20",
    "cliff-vine-21",
    "cliff-vine-22",
    "cliff-vine-30",
    "cliff-vine-31",
    "cliff-vine-32",
    "cliff-vine-40",
    "cliff-vine-41",
    "cliff-vine-42",
    "cypress",
    "elder",
    "holm-oak",
    "holm-oak-wide",
    "olive",
    "pond-cushion",
    "pond-grass",
    "pond-lily",
    "pond-reed",
    "shrub-tall",
    "vine-mat",
    "wisteria-mat",
    "wormwood",
];

/// R13 built simplified vegetation into its distance earth. That mesh would
/// reintroduce plants excluded by Auto. The fitted detail earth is also smaller.
pub(super) fn base_tiers(profile: StartupGraphics, name: &str) -> &'static [Tier] {
    if profile != StartupGraphics::Full && name.starts_with("bed-earth-") {
        &[Tier::Detail]
    } else if profile == StartupGraphics::Minimum && MINIMUM_DETAIL.binary_search(&name).is_err() {
        &[Tier::Distance]
    } else {
        &Tier::EVERY_PLANT
    }
}

pub(super) fn close(profile: StartupGraphics, name: &str) -> bool {
    match profile {
        StartupGraphics::Minimum => false,
        StartupGraphics::Compact => COMPACT_CLOSE.binary_search(&name).is_ok(),
        StartupGraphics::Balanced | StartupGraphics::High => !is_soil_sheet(name),
        StartupGraphics::Full => true,
    }
}

/// A stable draw for each ID, independent of file order, the camera and other settings.
/// The half step puts both ends strictly inside (0, 1) for the weighted draw.
fn draw(id: &str) -> f64 {
    let mut hash = crc32fast::Hasher::new();
    hash.update(b"af-r13:");
    hash.update(id.as_bytes());
    (f64::from(hash.finalize()) + 0.5) / 4_294_967_296.0
}

type Group = Vec<usize>;

/// The elevation matters on terraces with several gardens above one another.
#[derive(Default)]
struct Plots<'a> {
    cells: BTreeMap<[i32; 3], Group>,
    species: BTreeMap<&'a str, Group>,
    far: BTreeMap<usize, Group>,
    count: usize,
}

impl<'a> Plots<'a> {
    fn new(plants: &'a [Plant]) -> Self {
        let mut plots = Self::default();
        for (i, p) in plants.iter().enumerate() {
            if is_soil_sheet(&p.species) {
                continue;
            }
            let cell = [p.east, p.south, p.elevation.detail].map(|x| (x / 8.0).floor() as i32);
            plots.cells.entry(cell).or_default().push(i);
            plots.species.entry(&p.species).or_default().push(i);
            if let Some(far) = p.far {
                plots.far.entry(far).or_default().push(i);
            }
            plots.count += 1;
        }
        plots
    }

    /// The two small tiers sample evenly. With more room, favor larger silhouettes,
    /// while keeping the small tiers' picks. Do not let a crowded cell fill the budget
    /// before the next one has its share.
    fn fill(&self, plants: &[Plant], kept: &mut [bool], percent: usize) {
        let favor_size = percent > 20;
        let mut fixed = vec![false; plants.len()];
        let mut score = Vec::with_capacity(plants.len());
        let mut priority = Vec::with_capacity(plants.len());
        for (i, p) in plants.iter().enumerate() {
            let u = draw(&p.id);
            let size = (2.0 * f64::from(p.radius) * f64::from(p.height)).sqrt();
            priority.push((if favor_size { size } else { 0.0 }, u));
            let weight = if favor_size {
                size.max(0.05).sqrt()
            } else {
                1.0
            };
            score.push(-u.ln() / weight);
            if !is_soil_sheet(&p.species) {
                fixed[i] = p.height >= 4.0
                    || self.species[p.species.as_str()].len() <= 12
                    || matches!(
                        p.species.as_str(),
                        "cypress"
                            | "holm-oak"
                            | "holm-oak-wide"
                            | "olive"
                            | "roof-cypress-tub"
                            | "roof-olive"
                    )
                    || (!favor_size && p.radius >= 2.0);
            }
        }
        // Every plot and distant cluster retains a representative. Larger tiers
        // also protect the largest plant in each plot, even beside a tree.
        let best = |group: &Group| {
            *group
                .iter()
                .max_by(|&&i, &&j| priority[i].partial_cmp(&priority[j]).unwrap())
                .unwrap()
        };
        for group in self.cells.values() {
            if favor_size || !group.iter().any(|&i| fixed[i]) {
                fixed[best(group)] = true;
            }
        }
        for group in self.far.values() {
            if !group.iter().any(|&i| fixed[i]) {
                fixed[best(group)] = true;
            }
        }
        if !favor_size {
            for group in self.species.values() {
                if !group.iter().any(|&i| fixed[i]) {
                    fixed[best(group)] = true;
                }
            }
        }
        let mut slots = Vec::with_capacity(self.count);
        for group in self.cells.values() {
            let mut rest = Vec::with_capacity(group.len());
            for &i in group {
                if fixed[i] || plants[i].radius >= 2.0 {
                    kept[i] = true;
                } else {
                    rest.push(i);
                }
            }
            rest.sort_by(|&i, &j| score[i].total_cmp(&score[j]));
            let protected = group.len() - rest.len();
            for (j, i) in rest.into_iter().enumerate() {
                if !kept[i] {
                    let share = (protected + j) as f64 / group.len() as f64;
                    slots.push((share, score[i], i));
                }
            }
        }
        let have = kept.iter().filter(|&&b| b).count();
        let need = (self.count * percent / 100).saturating_sub(have);
        // Only the dividing line matters. The release's planting order stays intact.
        if need < slots.len() {
            slots.select_nth_unstable_by(need, |a, b| a.partial_cmp(b).unwrap());
        }
        for &(_, _, i) in slots.iter().take(need) {
            kept[i] = true;
        }
    }
}

pub(super) fn select(plants: &[Plant], profile: StartupGraphics) -> Vec<bool> {
    let percent = match profile {
        StartupGraphics::Minimum => 15,
        StartupGraphics::Compact => 20,
        StartupGraphics::Balanced => 50,
        StartupGraphics::High => 80,
        StartupGraphics::Full => return vec![true; plants.len()],
    };
    let plots = Plots::new(plants);
    let mut kept = vec![false; plants.len()];
    plots.fill(plants, &mut kept, percent.min(20));
    if percent > 20 {
        plots.fill(plants, &mut kept, percent);
    }
    for (keep, plant) in kept.iter_mut().zip(plants) {
        *keep |= is_soil_sheet(&plant.species);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::super::layout::{fixtures, read_release};
    use super::*;
    use crate::{home::art::city::INSTALLED, tests::Scratch};
    use StartupGraphics::*;
    use sha2::{Digest, Sha256};
    use std::{collections::BTreeSet, path::PathBuf};

    #[test]
    fn budgets_preserve_terraces_rare_plants_trees_and_beds_in_source_order() {
        let scratch = Scratch::new("garden-budgets");
        fixtures::write_far_release(&scratch.0);
        let mut release = read_release(&scratch.0).unwrap();
        let mut flower = release.plants[1].clone();
        flower.far = Some(0);
        release.plants = (0..100)
            .map(|i| {
                let mut plant = flower.clone();
                plant.id = format!("flower-{i}");
                plant.elevation.detail = if i < 50 { 1.0 } else { 9.0 };
                plant
            })
            .collect();
        release.plants[0].species = "cypress".into();
        release.plants[0].far = Some(1);
        release.plants[1].species = "rare".into();
        release.plants[2].radius = 2.0;
        release.plants[3].height = 4.0;
        flower.species = "bed-moss".into();
        flower.far = None;
        release.plants.push(flower);

        let mut previous = BTreeSet::new();
        for (profile, count) in [
            (Minimum, 15),
            (Compact, 20),
            (Balanced, 50),
            (High, 80),
            (Full, 100),
        ] {
            let reduced = release.clone().for_profile(profile);
            let plants = &reduced.plants;
            assert_eq!(plants.len(), count + 1);
            assert!(is_soil_sheet(&plants.last().unwrap().species));
            assert!(plants.iter().any(|plant| plant.elevation.detail > 8.0));
            for (p, original) in plants.iter().zip(&release.plants).take(4) {
                assert_eq!(p.id, original.id);
            }
            let ids: BTreeSet<_> = plants.iter().map(|p| p.id.clone()).collect();
            assert!(previous.is_subset(&ids));
            previous = ids;

            match profile {
                Minimum => assert!(reduced.far_shapes().is_empty()),
                Full => assert_eq!(plants, &release.plants),
                _ => {
                    assert_eq!(reduced.far_shapes().len(), 1);
                    assert_eq!(reduced.far_shape_of(&plants[0]).unwrap().mesh, 1);
                    assert!(plants[1..].iter().all(|p| p.far.is_none()));
                }
            }
        }
    }

    /// Compare SHA-256 of sorted plant IDs, one per line, to a separate draw on the
    /// installed layout. The R22 orchard pot adds seven plants. The olive is
    /// visible in every profile, and no existing far group has changed.
    #[test]
    #[ignore = "reads the installed garden release"]
    fn installed_gardens_match_the_five_measured_plant_selections() {
        let folder = PathBuf::from(std::env::var_os("HOME").unwrap())
            .join(".local/share/aetherfall")
            .join(INSTALLED.folder_in_data)
            .with_file_name("gardens");
        let release = read_release(&folder).unwrap();
        // R25 moved 29 plants to clear the new entrances. Changing their
        // eight-unit plots changes the sample, even with the same IDs.
        for (profile, count, details, close, far, expected) in [
            (
                Minimum,
                19557,
                101,
                0,
                0,
                "e9ebb513bd83c32409101591130084fbfb7d255bbce77622552f756ffae37dae",
            ),
            (
                Compact,
                26077,
                212,
                29,
                342,
                "e95a38177f1e4d6bba8f60725afa26e039b76cdc348a163d7f1f3b91923f386a",
            ),
            (
                Balanced,
                65192,
                212,
                120,
                554,
                "1efe5ded1b6c5d8be9552462c9c0cb0c45366e06b2220c8d8929be9deb506283",
            ),
            (
                High,
                104308,
                212,
                120,
                927,
                "679832650621ee1be4af9e14c33651f9a3e2153a3095e158b21ea23798db331b",
            ),
            (
                Full,
                130385,
                212,
                212,
                2560,
                "787a80b2672da580c5a02d008fe96e933f56a7c9fd9350fca40b8a6181fd461d",
            ),
        ] {
            let reduced = release.clone().for_profile(profile);
            let mut ids: Vec<_> = reduced
                .plants
                .iter()
                .filter(|p| !is_soil_sheet(&p.species))
                .map(|p| p.id.as_str())
                .collect();
            assert_eq!(ids.len(), count, "{profile}");
            assert_eq!(reduced.plants.len() - ids.len(), 92, "{profile}");
            ids.sort_unstable();
            let mut hash = Sha256::new();
            for id in ids {
                hash.update(id);
                hash.update(b"\n");
            }
            assert_eq!(format!("{:x}", hash.finalize()), expected, "{profile}");
            assert_eq!(
                reduced
                    .species
                    .keys()
                    .filter(|name| reduced.base_tiers(name).contains(&Tier::Detail))
                    .count(),
                details,
                "{profile}"
            );
            assert_eq!(
                reduced
                    .species
                    .keys()
                    .filter(|name| reduced.has_usable_close(name))
                    .count(),
                close,
                "{profile}"
            );
            let distance = reduced
                .species
                .keys()
                .filter(|name| reduced.base_tiers(name).contains(&Tier::Distance))
                .count();
            assert_eq!(
                distance,
                if profile == Full { 212 } else { 166 },
                "{profile}"
            );
            assert_eq!(reduced.far_shapes().len(), far, "{profile}");
        }
    }
}
