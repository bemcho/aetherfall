//! What the greenhouse's folder must hold, and its check.
//!
//! `house.json` names every other file with its size and SHA-256, and its own SHA-256 stands in the
//! code. The first fault found is the answer: the house is whole, or the grey box stands.

use std::{
    collections::BTreeSet,
    fmt, fs,
    path::{Component, Path},
};

use bevy::{gltf::gltf, math::Vec3};
use serde::Deserialize;

use super::{FAMILY, GREENHOUSE_STONE};
use crate::home::art::city::{
    CityProblem, check_folder, check_payload, installed_register_digest, read_json,
};

const LIST: &str = "house.json";
const PLANTS: &str = "plants.json";
/// Three times what a full house of eight bays holds; a longer list is a wrong delivery.
const MOST_PLANTS: usize = 10_000;
/// How a model names one of the city's shared maps.
const CITY_MAP: &str = "city://modules/maps/";
const CITY_MAPS_FOLDER: &str = "modules/maps";
/// How the node of a lamp's near form begins; its number follows.
const LAMP_NODE: &str = "greenhouse-lamp-near-";

/// How far what stands on a Plot reaches from the Plot's middle, and how high.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Extent {
    pub(crate) west_m: f32,
    pub(crate) north_m: f32,
    pub(crate) east_m: f32,
    pub(crate) south_m: f32,
    pub(crate) height_m: f32,
}

impl Extent {
    /// Whether `plant` has a size, leaves the soil inside the house and ends under its roof.
    fn holds(self, plant: &HousePlant) -> bool {
        (-self.west_m..=self.east_m).contains(&plant.east_m)
            && (-self.north_m..=self.south_m).contains(&plant.south_m)
            && (0.0..=self.height_m).contains(&plant.up_m)
            && plant.height_m > 0.0
            && plant.up_m + plant.height_m <= self.height_m
            && plant.yaw.is_finite()
    }

    /// A box of this width, depth and height round the middle of the Plot.
    pub(super) fn of_box([width_m, depth_m, height_m]: [i32; 3]) -> Self {
        let [half_width_m, half_depth_m] = [width_m, depth_m].map(|metres| metres as f32 * 0.5);
        Self {
            west_m: half_width_m,
            north_m: half_depth_m,
            east_m: half_width_m,
            south_m: half_depth_m,
            height_m: height_m as f32,
        }
    }

    /// Its size, X east, Y up and Z south.
    pub(in crate::home) fn size(self) -> Vec3 {
        Vec3::new(
            self.west_m + self.east_m,
            self.height_m,
            self.north_m + self.south_m,
        )
    }

    /// The middle of its foot, from the middle of the Plot.
    pub(in crate::home) fn foot(self) -> Vec3 {
        Vec3::new(
            (self.east_m - self.west_m) * 0.5,
            0.0,
            (self.south_m - self.north_m) * 0.5,
        )
    }

    /// Whether the house has walls on every side and stays on a Plot of `plot_m`, east by south.
    fn fits(self, plot_m: [f32; 2]) -> bool {
        let [half_east_m, half_south_m] = plot_m.map(|metres| metres * 0.5);
        self.height_m > 0.0
            && self.west_m + self.east_m > 0.0
            && self.north_m + self.south_m > 0.0
            && self.west_m.max(self.east_m) <= half_east_m
            && self.north_m.max(self.south_m) <= half_south_m
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct House {
    /// The SHA-256 of the part register of the city it was made for.
    city: String,
    model: Payload,
    maps: Vec<Payload>,
    extent: Extent,
    lamps: usize,
    /// What grows in it, from the city's gardens. A house may stand without.
    plants: Option<Payload>,
}

/// A plant of a species of the city's gardens, at its place from the middle of the Plot.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(in crate::home::art) struct HousePlant {
    pub(in crate::home::art) species: String,
    pub(in crate::home::art) east_m: f32,
    /// Where it leaves the soil.
    pub(in crate::home::art) up_m: f32,
    pub(in crate::home::art) south_m: f32,
    pub(in crate::home::art) height_m: f32,
    /// Radians about +Y.
    pub(in crate::home::art) yaw: f32,
}

#[derive(Deserialize)]
struct PlantList {
    plants: Vec<HousePlant>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    file: String,
    bytes: u64,
    sha256: String,
}

/// A house whose files are all as they were delivered.
#[derive(Debug, PartialEq)]
pub(super) struct CheckedHouse {
    /// The model, relative to the house's folder.
    pub(super) model: String,
    /// The model and its own maps together.
    pub(super) bytes: u64,
    pub(super) extent: Extent,
    pub(super) plants: Vec<HousePlant>,
}

/// Why the greenhouse cannot be shown.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum HouseProblem {
    File(CityProblem),
    ForAnotherCity(String),
    LargerThanItsPlot,
    BrokenModel(String),
    UnknownMap(String),
    /// A material that the game keeps as a stone, with a map of the house's own.
    MixedMaterial(String),
    UnknownMesh(String),
    FormMissing(String),
    /// Its plants are in a file of this name, which the game does not read.
    PlantsElsewhere(String),
    TooManyPlants(usize),
    /// The plant of this row, from 0, has no place in the house or no size.
    MisplacedPlant(usize),
    LampsDiffer {
        listed: usize,
        found: usize,
    },
}

impl From<CityProblem> for HouseProblem {
    fn from(problem: CityProblem) -> Self {
        Self::File(problem)
    }
}

impl fmt::Display for HouseProblem {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(problem) => problem.fmt(out),
            Self::ForAnotherCity(city) => write!(out, "it was made for the city {city}"),
            Self::LargerThanItsPlot => out.write_str("it does not fit on its Plot"),
            Self::BrokenModel(reason) => write!(out, "its model cannot be read: {reason}"),
            Self::UnknownMap(map) => write!(out, "neither it nor the city has the map {map}"),
            Self::MixedMaterial(material) => write!(
                out,
                "its material {material} is a stone with maps of the house's own"
            ),
            Self::UnknownMesh(mesh) => write!(out, "the game does not know its mesh {mesh}"),
            Self::FormMissing(mesh) => write!(out, "it has no mesh {mesh}"),
            Self::PlantsElsewhere(file) => {
                write!(out, "its plants are in {file}, not in {PLANTS}")
            }
            Self::TooManyPlants(count) => {
                write!(out, "it lists {count} plants, more than {MOST_PLANTS}")
            }
            Self::MisplacedPlant(row) => {
                write!(out, "its plant {row} has no size or no place in it")
            }
            Self::LampsDiffer { listed, found } => {
                write!(out, "it lists {listed} lamps and has {found}")
            }
        }
    }
}

/// Checks the house in `folder`, whose list has the SHA-256 `list_pin`, for Plots of `plot_m`.
/// It reads every file, so it belongs off the main thread.
pub(super) fn check_house(
    folder: &Path,
    city: &Path,
    list_pin: &str,
    plot_m: [f32; 2],
) -> Result<CheckedHouse, HouseProblem> {
    check_folder(folder)?;
    let house: House = read_json(folder, LIST, Some(list_pin))?;
    if house.city != installed_register_digest() {
        return Err(HouseProblem::ForAnotherCity(house.city));
    }
    if !house.extent.fits(plot_m) {
        return Err(HouseProblem::LargerThanItsPlot);
    }
    let on_the_card = || house.maps.iter().chain([&house.model]);
    for payload in on_the_card().chain(&house.plants) {
        check_stays_inside(&payload.file)?;
        check_payload(folder, &payload.file, payload.bytes, &payload.sha256)?;
    }
    let model = read_model(&folder.join(&house.model.file))?;
    check_whole(&model)?;
    check_maps(&model, &house.maps, city)?;
    check_materials(&model)?;
    check_meshes(&model)?;
    check_lamps(&model, house.lamps)?;
    Ok(CheckedHouse {
        plants: read_plants(folder, &house)?,
        bytes: on_the_card().map(|payload| payload.bytes).sum(),
        model: house.model.file.clone(),
        extent: house.extent,
    })
}

fn read_plants(folder: &Path, house: &House) -> Result<Vec<HousePlant>, HouseProblem> {
    let Some(listed) = &house.plants else {
        return Ok(Vec::new());
    };
    if listed.file != PLANTS {
        return Err(HouseProblem::PlantsElsewhere(listed.file.clone()));
    }
    let list: PlantList = read_json(folder, PLANTS, Some(&listed.sha256))?;
    if list.plants.len() > MOST_PLANTS {
        return Err(HouseProblem::TooManyPlants(list.plants.len()));
    }
    match list
        .plants
        .iter()
        .position(|plant| !house.extent.holds(plant))
    {
        Some(row) => Err(HouseProblem::MisplacedPlant(row)),
        None => Ok(list.plants),
    }
}

/// A listed file lies in the house's own folder: Bevy loads nothing from outside it.
fn check_stays_inside(file: &str) -> Result<(), CityProblem> {
    let mut steps = Path::new(file).components();
    if !file.is_empty() && steps.all(|step| matches!(step, Component::Normal(_))) {
        Ok(())
    } else {
        Err(CityProblem::UnsafePath(file.to_owned()))
    }
}

/// The model has a scene to show, and its shapes are inside the file whose sum was checked.
fn check_whole(model: &gltf::Document) -> Result<(), HouseProblem> {
    let broken = |reason: &str| Err(HouseProblem::BrokenModel(reason.to_owned()));
    if model.scenes().len() == 0 {
        return broken("it has no scene");
    }
    let is_inside = |buffer: gltf::Buffer| matches!(buffer.source(), gltf::buffer::Source::Bin);
    if !model.buffers().all(is_inside) {
        return broken("its shapes lie in another file");
    }
    Ok(())
}

fn read_model(file: &Path) -> Result<gltf::Document, HouseProblem> {
    let bytes = fs::read(file).map_err(|error| HouseProblem::BrokenModel(error.to_string()))?;
    gltf::Gltf::from_slice(&bytes)
        .map(|model| model.document)
        .map_err(|error| HouseProblem::BrokenModel(error.to_string()))
}

/// Every map is a file of its own, the house's or the city's: one inside the model has no size and
/// sum on the list.
fn check_maps(model: &gltf::Document, own: &[Payload], city: &Path) -> Result<(), HouseProblem> {
    for image in model.images() {
        let map = match image.source() {
            gltf::image::Source::Uri { uri, .. } => uri,
            gltf::image::Source::View { .. } => "inside the model",
        };
        let is_known = match map.strip_prefix(CITY_MAP) {
            Some(name) => !name.contains('/') && city.join(CITY_MAPS_FOLDER).join(name).is_file(),
            None => own.iter().any(|listed| listed.file == map),
        };
        if !is_known {
            return Err(HouseProblem::UnknownMap(map.to_owned()));
        }
    }
    Ok(())
}

/// The game keeps its own copy of the whole material of each stone it knows, by its colour map or by
/// its name, so a map of the house's own in it would stay on the card after the house is gone. The
/// stone feet are let through all the same: they share their maps with the metal above them.
fn check_materials(model: &gltf::Document) -> Result<(), HouseProblem> {
    match model.materials().find(is_a_stone_with_own_maps) {
        Some(material) => {
            let name = material.name().unwrap_or("without a name");
            Err(HouseProblem::MixedMaterial(name.to_owned()))
        }
        None => Ok(()),
    }
}

fn is_a_stone_with_own_maps(material: &gltf::Material) -> bool {
    let surface = material.pbr_metallic_roughness();
    let colour = surface.base_color_texture().map(|map| map.texture());
    let is_kept =
        material.name() == Some(GREENHOUSE_STONE) || colour.as_ref().is_some_and(is_the_citys);
    let maps = [
        colour,
        surface
            .metallic_roughness_texture()
            .map(|map| map.texture()),
        material.normal_texture().map(|map| map.texture()),
        material.occlusion_texture().map(|map| map.texture()),
        material.emissive_texture().map(|map| map.texture()),
    ];
    is_kept && !maps.iter().flatten().all(is_the_citys)
}

fn is_the_citys(texture: &gltf::Texture) -> bool {
    matches!(
        texture.source().source(),
        gltf::image::Source::Uri { uri, .. } if uri.starts_with(CITY_MAP)
    )
}

/// Every placed mesh is one the game draws at a known distance, and none lacks its other forms.
fn check_meshes(model: &gltf::Document) -> Result<(), HouseProblem> {
    let drawn = model
        .nodes()
        .filter_map(|node| node.mesh())
        .map(|mesh| {
            let name = mesh.name().unwrap_or("without a name");
            FAMILY
                .mesh_called(name)
                .ok_or_else(|| HouseProblem::UnknownMesh(name.to_owned()))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let pieces: BTreeSet<_> = drawn.iter().map(|mesh| piece_of(mesh)).collect();
    let missing = FAMILY
        .meshes
        .iter()
        .map(|(mesh, _)| *mesh)
        .find(|mesh| pieces.contains(piece_of(mesh)) && !drawn.contains(mesh));
    match missing {
        Some(mesh) => Err(HouseProblem::FormMissing(mesh.to_owned())),
        None => Ok(()),
    }
}

/// The piece a mesh is a form of: `column` of `column-near`.
fn piece_of(mesh: &str) -> &str {
    mesh.rsplit_once('-').map_or(mesh, |(piece, _)| piece)
}

fn check_lamps(model: &gltf::Document, listed: usize) -> Result<(), HouseProblem> {
    let numbers: BTreeSet<u32> = model
        .nodes()
        .filter_map(|node| node.name()?.strip_prefix(LAMP_NODE)?.parse().ok())
        .collect();
    if numbers.len() == listed {
        Ok(())
    } else {
        Err(HouseProblem::LampsDiffer {
            listed,
            found: numbers.len(),
        })
    }
}

/// A small made-up house on disk.
#[cfg(test)]
pub(super) mod fixtures {
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    use super::*;

    pub(in crate::home::art::greenhouse) const PLOT_M: [f32; 2] = [56.0, 40.0];
    const MODEL: &str = "level-1.glb";
    const OWN_MAP: &str = "maps/column-colour.ktx2";
    const SHARED_MAP: &str = "ashlar-colour.ktx2";

    /// A house of one column and two lamps, and the city whose stone it wears.
    pub(in crate::home::art::greenhouse) struct MadeHouse {
        scratch: crate::tests::Scratch,
        pub(super) list: Value,
        pub(super) model: Value,
        pub(super) plants: Value,
    }

    impl MadeHouse {
        pub(in crate::home::art::greenhouse) fn new(name: &str) -> Self {
            let scratch = crate::tests::Scratch::new(name);
            let forms = ["column-near", "column-middle", "column-far", "glass-all"];
            let made = Self {
                scratch,
                list: json!({
                    "city": installed_register_digest(),
                    "lamps": 2,
                    "extent": {"west_m": 19.9, "north_m": 4.0, "east_m": 19.9, "south_m": 16.0,
                               "height_m": 8.8},
                }),
                model: json!({
                    "asset": {"version": "2.0"},
                    "images": [{"uri": OWN_MAP}, {"uri": format!("{CITY_MAP}{SHARED_MAP}")}],
                    "meshes": forms.map(|form| {
                        json!({"name": format!("greenhouse-{form}"), "primitives": []})
                    }),
                    "nodes": [{"name": "greenhouse-lamp-near-1", "mesh": 0},
                              {"name": "greenhouse-lamp-near-2", "mesh": 1},
                              {"mesh": 2},
                              {"mesh": 3}],
                    "scenes": [{"nodes": [0, 1, 2, 3]}],
                }),
                plants: json!([{"species": "cypress", "east_m": 3.0, "up_m": 0.5, "south_m": -2.0,
                                "height_m": 2.0, "yaw": 1.5, "bed": "front"}]),
            };
            fs::create_dir_all(made.folder().join("maps")).unwrap();
            fs::create_dir_all(made.city().join(CITY_MAPS_FOLDER)).unwrap();
            fs::write(made.folder().join(OWN_MAP), b"bronze").unwrap();
            let shared = made.city().join(CITY_MAPS_FOLDER).join(SHARED_MAP);
            fs::write(shared, b"stone").unwrap();
            made
        }

        pub(in crate::home::art::greenhouse) fn folder(&self) -> std::path::PathBuf {
            self.scratch.0.join("greenhouse")
        }

        pub(in crate::home::art::greenhouse) fn city(&self) -> std::path::PathBuf {
            self.scratch.0.join("city")
        }

        /// Writes the model and a list that fits it, and says that list's SHA-256.
        pub(in crate::home::art::greenhouse) fn deliver(&self) -> String {
            let folder = self.folder();
            fs::write(folder.join(MODEL), self.model.to_string()).unwrap();
            let mut list = self.list.clone();
            list["model"] = self.payload(MODEL);
            list["maps"] = json!([self.payload(OWN_MAP)]);
            let plants = json!({"plants": self.plants}).to_string();
            fs::write(folder.join(PLANTS), plants).unwrap();
            list["plants"] = self.payload(PLANTS);
            let list = list.to_string();
            fs::write(folder.join(LIST), &list).unwrap();
            digest(list.as_bytes())
        }

        fn payload(&self, file: &str) -> Value {
            let bytes = fs::read(self.folder().join(file)).unwrap();
            json!({"file": file, "bytes": bytes.len(), "sha256": digest(&bytes)})
        }

        pub(super) fn check(&self, pin: &str) -> Result<CheckedHouse, HouseProblem> {
            check_house(&self.folder(), &self.city(), pin, PLOT_M)
        }
    }

    pub(super) fn digest(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{fixtures::MadeHouse, *};
    use crate::home::art::greenhouse::STONE_FOOT;

    #[test]
    fn a_house_as_it_was_delivered_passes() {
        let house = MadeHouse::new("greenhouse-good");
        let checked = house.check(&house.deliver()).unwrap();
        assert_eq!(checked.model, "level-1.glb");
        assert_eq!(checked.extent.south_m, 16.0);
        let [plant] = checked.plants.as_slice() else {
            panic!("one plant is listed");
        };
        assert_eq!(plant.species, "cypress");
        assert_eq!([plant.east_m, plant.up_m, plant.south_m], [3.0, 0.5, -2.0]);
    }

    /// Checks `house` with its list changed after the delivery.
    fn check_with_list(
        house: &MadeHouse,
        change: impl FnOnce(&mut serde_json::Value),
    ) -> Result<CheckedHouse, HouseProblem> {
        house.deliver();
        let path = house.folder().join(LIST);
        let mut list = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(&mut list);
        fs::write(&path, list.to_string()).unwrap();
        house.check(&fixtures::digest(list.to_string().as_bytes()))
    }

    #[test]
    fn a_house_that_lists_no_plants_stands_without() {
        let house = MadeHouse::new("greenhouse-no-plants");
        let checked = check_with_list(&house, |list| {
            list.as_object_mut().unwrap().remove("plants");
        });
        assert!(checked.unwrap().plants.is_empty());
    }

    #[test]
    fn plants_in_a_file_of_another_name_are_refused_with_that_name() {
        let house = MadeHouse::new("greenhouse-plants-elsewhere");
        let checked = check_with_list(&house, |list| {
            let beds = house.folder().join("beds.json");
            fs::copy(house.folder().join(PLANTS), beds).unwrap();
            list["plants"]["file"] = json!("beds.json");
        });
        assert_eq!(
            checked,
            Err(HouseProblem::PlantsElsewhere("beds.json".into()))
        );
    }

    #[test]
    fn a_plant_without_a_size_or_outside_the_house_is_refused() {
        let faults = [
            ("height_m", 0.0),
            ("height_m", 8.4),
            ("height_m", 1e38),
            ("east_m", 20.0),
            ("up_m", -0.1),
        ];
        for (field, value) in faults {
            let mut house = MadeHouse::new("greenhouse-plant");
            house.plants[0][field] = json!(value);
            assert_eq!(
                house.check(&house.deliver()),
                Err(HouseProblem::MisplacedPlant(0)),
                "{field} {value}"
            );
        }
    }

    #[test]
    fn a_list_of_more_plants_than_any_house_holds_is_refused() {
        let mut house = MadeHouse::new("greenhouse-many-plants");
        let plant = house.plants[0].clone();
        house.plants = vec![plant; MOST_PLANTS + 1].into();
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::TooManyPlants(MOST_PLANTS + 1))
        );
    }

    #[test]
    fn a_house_that_is_not_there_or_lacks_a_file_is_refused() {
        let house = MadeHouse::new("greenhouse-missing");
        let pin = house.deliver();
        fs::remove_file(house.folder().join("maps/column-colour.ktx2")).unwrap();
        assert_eq!(
            house.check(&pin),
            Err(CityProblem::MissingFile("maps/column-colour.ktx2".into()).into())
        );
        let nowhere = house.folder().join("nowhere");
        assert_eq!(
            check_house(&nowhere, &house.city(), &pin, fixtures::PLOT_M),
            Err(CityProblem::MissingFolder(nowhere).into())
        );
    }

    #[test]
    fn a_changed_file_or_list_is_refused() {
        let house = MadeHouse::new("greenhouse-changed");
        let pin = house.deliver();
        assert!(matches!(
            house.check("another pin"),
            Err(HouseProblem::File(CityProblem::ChangedFile { path, .. })) if path == LIST
        ));
        // As long as before, so only the checksum tells.
        fs::write(house.folder().join("maps/column-colour.ktx2"), b"copper").unwrap();
        assert!(matches!(
            house.check(&pin),
            Err(HouseProblem::File(CityProblem::ChangedFile {
                what: "checksum",
                ..
            }))
        ));
    }

    #[test]
    fn a_house_made_for_another_city_is_refused() {
        let mut house = MadeHouse::new("greenhouse-other-city");
        house.list["city"] = json!("another");
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::ForAnotherCity("another".into()))
        );
    }

    #[test]
    fn a_house_larger_than_its_plot_is_refused() {
        let mut house = MadeHouse::new("greenhouse-large");
        house.list["extent"]["south_m"] = json!(20.5);
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::LargerThanItsPlot)
        );
    }

    #[test]
    fn a_map_that_neither_the_house_nor_the_city_has_is_refused() {
        for map in ["maps/unlisted.ktx2", "city://modules/maps/unknown.ktx2"] {
            let mut house = MadeHouse::new("greenhouse-map");
            house.model["images"][0]["uri"] = json!(map);
            assert_eq!(
                house.check(&house.deliver()),
                Err(HouseProblem::UnknownMap(map.into()))
            );
        }
    }

    #[test]
    fn the_greenhouses_stone_with_only_maps_of_the_houses_own_is_refused() {
        let mut house = MadeHouse::new("greenhouse-own-stone");
        house.model["textures"] = json!([{"source": 0}]);
        house.model["materials"] = json!([{
            "name": GREENHOUSE_STONE,
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}
        }]);
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::MixedMaterial(GREENHOUSE_STONE.into()))
        );
    }

    #[test]
    fn the_stone_feet_may_wear_the_maps_of_their_columns() {
        let mut house = MadeHouse::new("greenhouse-stone-foot");
        house.model["textures"] = json!([{"source": 0}]);
        house.model["materials"] = json!([{
            "name": STONE_FOOT,
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}
        }]);
        assert!(house.check(&house.deliver()).is_ok());
    }

    #[test]
    fn a_city_stone_with_a_map_of_the_houses_own_is_refused() {
        let [own, citys] = [0, 1];
        let stone = |colour: usize, normal: usize| {
            json!([{"name": "Wall",
                    "pbrMetallicRoughness": {"baseColorTexture": {"index": colour}},
                    "normalTexture": {"index": normal}}])
        };
        let mut house = MadeHouse::new("greenhouse-mixed");
        house.model["textures"] = json!([{"source": own}, {"source": citys}]);
        house.model["materials"] = stone(citys, own);
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::MixedMaterial("Wall".into()))
        );
        for whole in [stone(citys, citys), stone(own, own)] {
            house.model["materials"] = whole;
            assert!(house.check(&house.deliver()).is_ok());
        }
    }

    #[test]
    fn a_missing_form_or_an_unknown_mesh_is_refused() {
        let mut house = MadeHouse::new("greenhouse-forms");
        house.model["meshes"][1]["name"] = json!("greenhouse-column-near-2");
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::FormMissing("column-middle".into()))
        );
        house.model["meshes"][1]["name"] = json!("greenhouse-chimney-near");
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::UnknownMesh("greenhouse-chimney-near".into()))
        );
    }

    #[test]
    fn a_form_that_stands_nowhere_is_missing() {
        let mut house = MadeHouse::new("greenhouse-unplaced");
        house.model["nodes"][2] = json!({});
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::FormMissing("column-far".into()))
        );
    }

    #[test]
    fn a_model_without_a_scene_or_with_shapes_elsewhere_is_refused() {
        let mut house = MadeHouse::new("greenhouse-whole");
        house.model["buffers"] = json!([{"uri": "shapes.bin", "byteLength": 4}]);
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::BrokenModel(
                "its shapes lie in another file".into()
            ))
        );
        house.model["scenes"] = json!([]);
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::BrokenModel("it has no scene".into()))
        );
    }

    #[test]
    fn a_listed_file_outside_the_folder_is_refused() {
        for file in ["../city/parts.json", "/etc/hostname", ""] {
            assert_eq!(
                check_stays_inside(file),
                Err(CityProblem::UnsafePath(file.into()))
            );
        }
        assert_eq!(check_stays_inside("maps/column-colour.ktx2"), Ok(()));
    }

    #[test]
    fn a_house_that_lists_a_file_outside_its_folder_is_refused() {
        let house = MadeHouse::new("greenhouse-outside");
        house.deliver();
        let path = house.folder().join(LIST);
        let outside = "../city/modules/maps/ashlar-colour.ktx2";
        let list = fs::read_to_string(&path).unwrap();
        let list = list.replace("maps/column-colour.ktx2", outside);
        fs::write(&path, &list).unwrap();
        assert_eq!(
            house.check(&fixtures::digest(list.as_bytes())),
            Err(CityProblem::UnsafePath(outside.into()).into())
        );
    }

    #[test]
    fn a_house_with_another_number_of_lamps_is_refused() {
        let mut house = MadeHouse::new("greenhouse-lamps");
        house.list["lamps"] = json!(3);
        assert_eq!(
            house.check(&house.deliver()),
            Err(HouseProblem::LampsDiffer {
                listed: 3,
                found: 2
            })
        );
    }
}
