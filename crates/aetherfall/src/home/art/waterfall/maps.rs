//! The five maps of the real waterfall. They travel with the city's release, under [`FOLDER`] of its
//! folder, and never lie in the repository. A city without them shows its own fall, and the Game tab
//! has no row for the real one.

use std::{
    fmt,
    path::{Path, PathBuf},
};

use bevy::{
    asset::{AssetPath, LoadState, RenderAssetUsages},
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::{render_asset::RenderAssets, texture::GpuImage},
};

use crate::home::art::city::{CityProblem, folder_of_this_launch};

const FOLDER: &str = "water/fall";
/// The asset source of the city's folder.
const SOURCE: &str = "city";
const PLUMES: &str = "plumes";
const SHREDS: &str = "shreds";
const WEB: &str = "web";
const STONE_DISTANCE: &str = "stone-distance";
const LAMP_REACH: &str = "lamp-reach";
const NAMES: [&str; 5] = [PLUMES, SHREDS, WEB, STONE_DISTANCE, LAMP_REACH];

/// Why the real waterfall has no maps.
#[derive(Debug)]
pub(super) enum FallMapsError {
    NoCity(CityProblem),
    Missing(PathBuf),
    Unreadable(String),
}

impl fmt::Display for FallMapsError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoCity(problem) => write!(formatter, "{problem}"),
            Self::Missing(file) => write!(formatter, "{} is not there", file.display()),
            Self::Unreadable(reason) => write!(formatter, "a map cannot be read: {reason}"),
        }
    }
}

impl std::error::Error for FallMapsError {}

/// As visible as `HeldFall`, whose variant shows it.
#[derive(Clone, Debug)]
pub(in super::super) struct FallMaps {
    /// Falling plumes at three stages of tearing, a channel each.
    pub(super) plumes: Handle<Image>,
    pub(super) shreds: Handle<Image>,
    /// Signed distances to torn sheets and ropes of water.
    pub(super) web: Handle<Image>,
    /// Metres to the nearest stone about the lip.
    pub(super) stone_distance: Handle<Image>,
    /// What the stone lets through of each quay lamp's light.
    pub(super) lamp_reach: Handle<Image>,
}

/// Whether the city of this launch has every map of the real waterfall.
pub(super) fn all_in_this_city() -> Result<(), FallMapsError> {
    let city = folder_of_this_launch().map_err(FallMapsError::NoCity)?;
    all_in(&city)
}

fn all_in(city: &Path) -> Result<(), FallMapsError> {
    let missing = NAMES
        .into_iter()
        .map(|name| city.join(file_of(name)))
        .find(|file| !file.is_file());
    missing.map_or(Ok(()), |file| Err(FallMapsError::Missing(file)))
}

impl FallMaps {
    /// The maps of this launch's city, which start to load.
    pub(super) fn load(server: &AssetServer) -> Self {
        let map = |name, edge| load_map(server, name, edge);
        Self {
            plumes: map(PLUMES, ImageAddressMode::Repeat),
            shreds: map(SHREDS, ImageAddressMode::Repeat),
            web: map(WEB, ImageAddressMode::Repeat),
            stone_distance: map(STONE_DISTANCE, ImageAddressMode::ClampToEdge),
            lamp_reach: map(LAMP_REACH, ImageAddressMode::ClampToEdge),
        }
    }

    fn all(&self) -> [&Handle<Image>; NAMES.len()] {
        [
            &self.plumes,
            &self.shreds,
            &self.web,
            &self.stone_distance,
            &self.lamp_reach,
        ]
    }

    /// Why a map will never come, if one will not.
    pub(super) fn failure(&self, server: &AssetServer) -> Option<FallMapsError> {
        self.all()
            .into_iter()
            .find_map(|map| match server.load_state(map) {
                LoadState::Failed(error) => Some(FallMapsError::Unreadable(error.to_string())),
                _ => None,
            })
    }

    pub(super) fn are_on_the_gpu(&self, images: &RenderAssets<GpuImage>) -> bool {
        self.all().into_iter().all(|map| images.get(map).is_some())
    }

    #[cfg(test)]
    pub(super) fn blank() -> Self {
        Self {
            plumes: Handle::default(),
            shreds: Handle::default(),
            web: Handle::default(),
            stone_distance: Handle::default(),
            lamp_reach: Handle::default(),
        }
    }
}

fn file_of(name: &str) -> String {
    format!("{FOLDER}/{name}.ktx2")
}

/// A map of linear values with its mips blended, which stays on the GPU alone.
fn load_map(server: &AssetServer, name: &str, edge: ImageAddressMode) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(move |settings: &mut ImageLoaderSettings| {
            settings.is_srgb = false;
            settings.asset_usage = RenderAssetUsages::RENDER_WORLD;
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: edge,
                address_mode_v: edge,
                address_mode_w: edge,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load(AssetPath::from(file_of(name)).with_source(SOURCE))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::tests::Scratch;

    #[test]
    fn a_city_has_the_maps_only_when_every_one_of_them_is_there() {
        let scratch = Scratch::new("fall-maps");
        let city = scratch.0.join("city");
        fs::create_dir_all(city.join(FOLDER)).expect("a city folder");
        for name in NAMES {
            let file = city.join(file_of(name));
            match all_in(&city) {
                Err(FallMapsError::Missing(missing)) => assert_eq!(missing, file),
                other => panic!("{name} is not there yet: {other:?}"),
            }
            fs::write(file, []).expect("a map");
        }
        assert!(all_in(&city).is_ok());
    }

    #[test]
    fn a_missing_map_is_named_with_its_place() {
        let reason = all_in(Path::new("/no/city"))
            .expect_err("no maps")
            .to_string();
        assert_eq!(reason, "/no/city/water/fall/plumes.ktx2 is not there");
    }
}
