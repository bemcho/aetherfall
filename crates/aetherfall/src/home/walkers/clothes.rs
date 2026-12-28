//! What the people of the city wear, from `data/home/clothes.ron`: each figure's own coat, the
//! three sets of dyes its mask takes, and which of the four each walker wears.
//!
//! - **The outfit** follows from the walker's number and party alone, so it is the same on every
//!   visit. No two of a party wear coats that look alike, the models' own cream ones included.
//!   Dogs keep their colours, and a Bench hall's crew the model's clothes.
//! - **`gt_*`.** None fits: the template has no character looks.

use std::{collections::BTreeMap, fmt};

use bevy::{color::color_difference::EuclideanDistance, prelude::*};
use serde::Deserialize;

use super::{
    figures::{Kind, ResidentRules},
    life::{self, StreetLife, WalkerId},
};

const CLOTHES_RON: &str = include_str!("../../../../../data/home/clothes.ron");

/// Coats nearer to each other than this in Oklab look alike on the street. It lies above the pairs
/// of the table that look like one: two teals (0.068), two navies (0.070), m04's olive beside sage
/// (0.058) and the models' cream coats (under 0.04). From 0.081 on, some party of the most people
/// could no longer be dressed apart.
const ALIKE_COATS_OKLAB: f32 = 0.08;

/// What a person wears: the model's own clothes, or one of the three sets of dyes.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Outfit(u8);

impl Outfit {
    pub const AS_MODELLED: Self = Self(0);
    pub const ALL: [Self; 4] = [Self::AS_MODELLED, Self(1), Self(2), Self(3)];

    /// The number the cloth's shader reads from the skin's `MeshTag`: 0 as modelled.
    pub fn tag(self) -> u32 {
        u32::from(self.0)
    }
}

/// What a channel of a figure's mask selects, in the order of the channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Garment {
    Coat,
    Trousers,
    Boots,
    Trim,
}

impl Garment {
    pub const ALL: [Self; 4] = [Self::Coat, Self::Trousers, Self::Boots, Self::Trim];
}

/// A dye's colour, in sRGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Dye(pub [u8; 3]);

impl Dye {
    /// Reads `#RRGGBB`.
    fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        if digits.len() != 6 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
        Some(Self([red, green, blue]))
    }

    pub fn colour(self) -> Color {
        let [red, green, blue] = self.0;
        Color::srgb_u8(red, green, blue)
    }
}

/// The colour of somebody's coat, which is all that is seen of their clothes from afar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CoatColour {
    /// That of the model of this figure.
    Own(usize),
    Dyed(Dye),
}

/// The clothes of one figure.
#[derive(Clone, Debug, PartialEq)]
pub struct FigureClothes {
    /// The mean colour of the model's own coat, linear.
    pub original_coat: [f32; 3],
    /// The mean linear luminance of the colour map under each garment's channel of the mask.
    pub cloth: [f32; 4],
    /// The dyes of the outfits after the model's own, by garment. None keeps the model's colour.
    pub dyes: [[Option<Dye>; 4]; 3],
}

impl FigureClothes {
    /// The dyes of `outfit`; none for the model's own clothes.
    pub fn dyes_of(&self, outfit: Outfit) -> Option<&[Option<Dye>; 4]> {
        self.dyes.get(usize::from(outfit.0).checked_sub(1)?)
    }
}

/// The clothes of every figure that is a person.
#[derive(Resource, Clone, Debug)]
pub struct ClothesRules {
    /// In the order of `ResidentRules::figures`. None for a dog.
    figures: Vec<Option<FigureClothes>>,
}

#[derive(Debug)]
pub enum ClothesError {
    Syntax(ron::error::SpannedError),
    MissingFigure { file: String },
    UnknownFigure { file: String },
    DyeSets { file: String, found: usize },
    Colour { file: String, text: String },
    OriginalCoat { file: String },
    Cloth { file: String, garment: Garment },
    DyeOverNoCloth { file: String, garment: Garment },
}

impl fmt::Display for ClothesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "{error}"),
            Self::MissingFigure { file } => write!(f, "{file} has no clothes"),
            Self::UnknownFigure { file } => {
                write!(f, "{file} is no person's figure in residents.ron")
            }
            Self::DyeSets { file, found } => write!(f, "{file} needs 3 sets of dyes, not {found}"),
            Self::Colour { file, text } => write!(f, "{file}: {text:?} is no colour #RRGGBB"),
            Self::OriginalCoat { file } => {
                write!(f, "{file}: original_coat must be from 0 to 1")
            }
            Self::Cloth { file, garment } => {
                write!(
                    f,
                    "{file}: the cloth of the {garment:?} must be from 0 to 1"
                )
            }
            Self::DyeOverNoCloth { file, garment } => {
                write!(f, "{file}: a dye over the {garment:?}, which has no cloth")
            }
        }
    }
}

impl std::error::Error for ClothesError {}

/// A figure's row as the file writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    original_coat: [f32; 3],
    cloth: ClothRow,
    dyes: Vec<DyeRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClothRow {
    coat: f32,
    trousers: f32,
    boots: f32,
    trim: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DyeRow {
    coat: String,
    trousers: Option<String>,
    boots: Option<String>,
    trim: Option<String>,
}

fn is_a_share(value: &f32) -> bool {
    (0.0..=1.0).contains(value)
}

impl Row {
    fn into_clothes(self, file: &str) -> Result<FigureClothes, ClothesError> {
        if !self.original_coat.iter().all(is_a_share) {
            return Err(ClothesError::OriginalCoat {
                file: file.to_owned(),
            });
        }
        let cloth = self.cloth.into_shares(file)?;
        Ok(FigureClothes {
            original_coat: self.original_coat,
            cloth,
            dyes: into_dye_sets(self.dyes, &cloth, file)?,
        })
    }
}

impl ClothRow {
    /// The shares in the order of `Garment::ALL`.
    fn into_shares(self, file: &str) -> Result<[f32; 4], ClothesError> {
        let Self {
            coat,
            trousers,
            boots,
            trim,
        } = self;
        let shares = [coat, trousers, boots, trim];
        match Garment::ALL
            .into_iter()
            .zip(&shares)
            .find(|(_, share)| !is_a_share(share))
        {
            Some((garment, _)) => Err(ClothesError::Cloth {
                file: file.to_owned(),
                garment,
            }),
            None => Ok(shares),
        }
    }
}

fn into_dye_sets(
    rows: Vec<DyeRow>,
    cloth: &[f32; 4],
    file: &str,
) -> Result<[[Option<Dye>; 4]; 3], ClothesError> {
    let found = rows.len();
    let rows: [DyeRow; 3] = rows.try_into().map_err(|_| ClothesError::DyeSets {
        file: file.to_owned(),
        found,
    })?;
    let mut sets = [[None; 4]; 3];
    for (set, row) in sets.iter_mut().zip(rows) {
        *set = row.into_dyes(cloth, file)?;
    }
    Ok(sets)
}

impl DyeRow {
    /// The dyes by garment, none of them over a garment that has no `cloth`.
    fn into_dyes(self, cloth: &[f32; 4], file: &str) -> Result<[Option<Dye>; 4], ClothesError> {
        let written = [Some(self.coat), self.trousers, self.boots, self.trim];
        let mut dyes = [None; 4];
        for ((dye, text), (garment, &share)) in dyes
            .iter_mut()
            .zip(written)
            .zip(Garment::ALL.into_iter().zip(cloth))
        {
            let Some(text) = text else {
                continue;
            };
            if share == 0.0 {
                return Err(ClothesError::DyeOverNoCloth {
                    file: file.to_owned(),
                    garment,
                });
            }
            *dye = Some(Dye::parse(&text).ok_or_else(|| ClothesError::Colour {
                file: file.to_owned(),
                text,
            })?);
        }
        Ok(dyes)
    }
}

impl ClothesRules {
    /// Reads the clothes of every person's figure of `residents`.
    pub fn parse(text: &str, residents: &ResidentRules) -> Result<Self, ClothesError> {
        let mut rows: BTreeMap<String, Row> = ron::from_str(text).map_err(ClothesError::Syntax)?;
        let figures = residents
            .figures
            .iter()
            .map(|figure| {
                if figure.kind == Kind::Dog {
                    return Ok(None);
                }
                let file = &figure.file;
                let row = rows
                    .remove(file)
                    .ok_or_else(|| ClothesError::MissingFigure { file: file.clone() })?;
                row.into_clothes(file).map(Some)
            })
            .collect::<Result<_, _>>()?;
        match rows.into_keys().next() {
            Some(file) => Err(ClothesError::UnknownFigure { file }),
            None => Ok(Self { figures }),
        }
    }

    /// The clothes the game is built with. Their test reads them, so a fault never ships.
    pub fn as_written() -> Self {
        Self::parse(CLOTHES_RON, &ResidentRules::as_written())
            .unwrap_or_else(|error| panic!("clothes.ron: {error}"))
    }

    /// The clothes of the figure numbered `figure` in `ResidentRules::figures`; none for a dog.
    pub fn of(&self, figure: usize) -> Option<&FigureClothes> {
        self.figures.get(figure)?.as_ref()
    }

    /// The coat of `figure` in `outfit`; none for a dog.
    pub fn coat(&self, figure: usize, outfit: Outfit) -> Option<CoatColour> {
        let clothes = self.of(figure)?;
        let dye = clothes
            .dyes_of(outfit)
            .and_then(|dyes| dyes[Garment::Coat as usize]);
        Some(dye.map_or(CoatColour::Own(figure), CoatColour::Dyed))
    }

    pub fn colour(&self, coat: CoatColour) -> Color {
        match coat {
            CoatColour::Own(figure) => {
                let [red, green, blue] = self
                    .of(figure)
                    .map_or([1.0; 3], |clothes| clothes.original_coat);
                Color::linear_rgb(red, green, blue)
            }
            CoatColour::Dyed(dye) => dye.colour(),
        }
    }

    /// What everybody on the streets wears, by their number.
    pub fn dress(&self, streets: &StreetLife) -> BTreeMap<WalkerId, Outfit> {
        let mut parties: BTreeMap<usize, Vec<(WalkerId, usize)>> = BTreeMap::new();
        for walker in streets.walkers() {
            let party = parties.entry(streets.party_of(walker.id)).or_default();
            party.push((walker.id, walker.figure));
        }
        parties
            .values()
            .flat_map(|party| {
                let ids = party.iter().map(|&(id, _)| id);
                ids.zip(self.dress_party(party))
            })
            .collect()
    }

    /// What each member of one party wears, given their numbers and figures, in the order given.
    fn dress_party(&self, party: &[(WalkerId, usize)]) -> Vec<Outfit> {
        let mut worn = Vec::with_capacity(party.len());
        self.dress_the_rest(party, &mut worn)
            .then_some(worn)
            .expect("the built-in clothes dress every party of unlike figures apart, as tested")
    }

    /// Dresses the members of `party` after those in `worn`, going back where a later one finds
    /// nothing to wear. False when there is no way.
    fn dress_the_rest(&self, party: &[(WalkerId, usize)], worn: &mut Vec<Outfit>) -> bool {
        let Some(&(id, figure)) = party.get(worn.len()) else {
            return true;
        };
        for outfit in preferred_by(id) {
            if !self.stands_out(figure, outfit, party, worn) {
                continue;
            }
            worn.push(outfit);
            if self.dress_the_rest(party, worn) {
                return true;
            }
            worn.pop();
        }
        false
    }

    /// Whether `outfit` on `figure` is unlike what the members of `party` in `worn` wear.
    fn stands_out(
        &self,
        figure: usize,
        outfit: Outfit,
        party: &[(WalkerId, usize)],
        worn: &[Outfit],
    ) -> bool {
        let Some(coat) = self.coat(figure, outfit) else {
            // A dog keeps its own colours whatever the others wear.
            return outfit == Outfit::AS_MODELLED;
        };
        party.iter().zip(worn).all(|(&(_, other), &theirs)| {
            self.coat(other, theirs)
                .is_none_or(|their_coat| !self.look_alike(coat, their_coat))
        })
    }

    fn look_alike(&self, one: CoatColour, other: CoatColour) -> bool {
        let in_oklab = |coat| Oklaba::from(self.colour(coat));
        in_oklab(one).distance(&in_oklab(other)) < ALIKE_COATS_OKLAB
    }
}

/// The outfits in the order in which the walker numbered `id` likes them.
fn preferred_by(id: WalkerId) -> impl Iterator<Item = Outfit> {
    let first = life::first_choice_of(id, Outfit::ALL.len());
    Outfit::ALL
        .into_iter()
        .cycle()
        .skip(first)
        .take(Outfit::ALL.len())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        super::life::{MAX_GROUP, planner_residents},
        *,
    };
    use crate::home::layout::{TableLayout, builtin_table};

    fn figure_of_file(file: &str) -> usize {
        ResidentRules::as_written()
            .figures
            .iter()
            .position(|figure| figure.file == file)
            .unwrap_or_else(|| panic!("no figure {file}"))
    }

    #[test]
    fn every_person_has_clothes_and_no_dog_has() {
        let clothes = ClothesRules::as_written();
        for (index, figure) in ResidentRules::as_written().figures.iter().enumerate() {
            let is_person = figure.kind != Kind::Dog;
            assert_eq!(clothes.of(index).is_some(), is_person, "{}", figure.file);
        }
    }

    #[test]
    fn one_cloth_down_to_the_boots_takes_no_trouser_dye() {
        let clothes = ClothesRules::as_written();
        for file in ["f02", "f06"] {
            let figure = clothes.of(figure_of_file(file)).unwrap();
            assert_eq!(figure.cloth[Garment::Trousers as usize], 0.0, "{file}");
            for dyes in figure.dyes {
                assert_eq!(dyes[Garment::Trousers as usize], None, "{file}");
            }
        }
    }

    #[test]
    fn faulty_clothes_are_refused_with_their_fault() {
        let residents = ResidentRules::as_written();
        let refused = |from: &str, to: &str| {
            assert!(CLOTHES_RON.contains(from), "{from}");
            ClothesRules::parse(&CLOTHES_RON.replacen(from, to, 1), &residents).expect_err(to)
        };
        let missing = refused("\"child01\"", "\"child09\"");
        assert!(
            matches!(&missing, ClothesError::MissingFigure { file } if file == "child01"),
            "{missing}"
        );
        let stray = refused(
            "  \"child01\"",
            "  \"dog01\": (original_coat: (0, 0, 0), \
             cloth: (coat: 0, trousers: 0, boots: 0, trim: 0), dyes: []),\n  \"child01\"",
        );
        assert!(
            matches!(&stray, ClothesError::UnknownFigure { file } if file == "dog01"),
            "{stray}"
        );
        let colour = refused("#286767", "#28676Z");
        assert!(colour.to_string().contains("#28676Z"), "{colour}");
        let signed = refused("#286767", "#+86767");
        assert!(matches!(signed, ClothesError::Colour { .. }), "{signed}");
        let no_cloth = refused("trousers: 0.4781925", "trousers: 0.0");
        assert!(
            matches!(
                &no_cloth,
                ClothesError::DyeOverNoCloth { file, garment: Garment::Trousers } if file == "f01"
            ),
            "{no_cloth}"
        );
        let share = refused("coat: 0.5551822", "coat: 1.5");
        assert!(matches!(share, ClothesError::Cloth { .. }), "{share}");
        let original = refused("0.6336029", "-0.1");
        assert!(
            matches!(original, ClothesError::OriginalCoat { .. }),
            "{original}"
        );
        let sets = refused(
            "    (coat: \"#495780\", trousers: \"#968775\", boots: None, trim: \"#C19A55\"),\n",
            "",
        );
        assert!(
            matches!(sets, ClothesError::DyeSets { found: 2, .. }),
            "{sets}"
        );
    }

    /// The old Table, and the city's too where one is installed.
    fn tables() -> Vec<TableLayout> {
        let city = std::env::var_os("AETHERFALL_CITY_DIR")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                let data = std::env::home_dir()?.join(".local/share/aetherfall");
                Some(data.join(crate::home::art::city::INSTALLED.folder_in_data))
            })
            .filter(|city| city.is_dir());
        let mut tables = vec![builtin_table()];
        match city {
            Some(city) => tables
                .push(TableLayout::of_installed_city(&city).expect("the installed city's table")),
            None => eprintln!("skipped: no city is installed"),
        }
        tables
    }

    /// Everybody in the streets of `table` with what they wear.
    fn dressed(
        table: &TableLayout,
        residents: &ResidentRules,
    ) -> (StreetLife, BTreeMap<WalkerId, Outfit>) {
        let streets = StreetLife::of(table, residents);
        let outfits = ClothesRules::as_written().dress(&streets);
        (streets, outfits)
    }

    #[test]
    fn everybody_wears_the_same_on_every_visit_and_all_four_outfits_are_worn() {
        for table in tables() {
            let residents = ResidentRules::as_written();
            let (streets, outfits) = dressed(&table, &residents);
            assert_eq!(dressed(&table, &residents).1, outfits);
            assert_eq!(outfits.len(), streets.walkers().count());
            let people = streets.walkers().filter(|walker| walker.body.is_some());
            let worn: BTreeSet<Outfit> = people.map(|walker| outfits[&walker.id]).collect();
            assert_eq!(worn, BTreeSet::from(Outfit::ALL));
        }
    }

    #[test]
    fn coats_that_were_seen_as_one_are_alike_and_the_nearest_pairs_over_them_are_not() {
        let clothes = ClothesRules::as_written();
        let dyed = |text| CoatColour::Dyed(Dye::parse(text).unwrap());
        let own = |file| CoatColour::Own(figure_of_file(file));
        for (one, other) in [
            (dyed("#286767"), dyed("#487977")),
            (dyed("#344764"), dyed("#495780")),
            (own("m04"), dyed("#839075")),
            (own("f01"), own("m01")),
            (own("m02"), own("m04")),
        ] {
            assert!(clothes.look_alike(one, other), "{one:?} {other:?}");
        }
        for (one, other) in [
            (own("f04"), own("f06")),
            (dyed("#286767"), dyed("#495780")),
            (own("f01"), own("m05")),
        ] {
            assert!(!clothes.look_alike(one, other), "{one:?} {other:?}");
        }
    }

    #[test]
    fn no_two_of_a_party_wear_coats_that_look_alike() {
        let clothes = ClothesRules::as_written();
        for table in tables() {
            // The city's 60, and a planner's 200 for more parties.
            for residents in [ResidentRules::as_written(), planner_residents()] {
                let (streets, outfits) = dressed(&table, &residents);
                let mut coats: BTreeMap<usize, Vec<CoatColour>> = BTreeMap::new();
                for walker in streets.walkers() {
                    let party = streets.party_of(walker.id);
                    let outfit = outfits[&walker.id];
                    let Some(coat) = clothes.coat(walker.figure, outfit) else {
                        assert_eq!(outfit, Outfit::AS_MODELLED, "a dyed dog");
                        continue;
                    };
                    let beside = coats.entry(party).or_default();
                    for &other in beside.iter() {
                        let alike = clothes.look_alike(coat, other);
                        assert!(!alike, "party {party}: {coat:?} beside {other:?}");
                    }
                    beside.push(coat);
                }
            }
        }
    }

    /// Every choice of `size` of `figures`, each in their order.
    fn choices(figures: &[usize], size: usize) -> Vec<Vec<usize>> {
        if size == 0 {
            return vec![Vec::new()];
        }
        figures
            .iter()
            .enumerate()
            .flat_map(|(place, &first)| {
                let others = choices(&figures[place + 1..], size - 1).into_iter();
                others.map(move |mut chosen| {
                    chosen.insert(0, first);
                    chosen
                })
            })
            .collect()
    }

    #[test]
    fn every_party_of_figures_can_be_dressed_apart() {
        let clothes = ClothesRules::as_written();
        let people: Vec<usize> = (0..ResidentRules::as_written().figures.len())
            .filter(|&figure| clothes.of(figure).is_some())
            .collect();
        // Every party of the largest size; a smaller one is a part of one of these.
        let parties = choices(&people, MAX_GROUP);
        let how_many = (0..MAX_GROUP).fold(1_usize, |count, taken| {
            count * (people.len() - taken) / (taken + 1)
        });
        assert_eq!(parties.len(), how_many);
        for (number, figures) in parties.iter().enumerate() {
            // Numbers that differ, so that the members like the outfits in different orders.
            let party: Vec<(WalkerId, usize)> = (0..)
                .zip(figures)
                .map(|(place, &figure)| (WalkerId(number as u16 ^ place), figure))
                .collect();
            let mut worn = Vec::new();
            assert!(clothes.dress_the_rest(&party, &mut worn), "{party:?}");
        }
    }
}
