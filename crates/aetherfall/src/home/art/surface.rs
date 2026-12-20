//! Preload the shared Table art atlases and track picture readiness.

use bevy::{
    image::{
        CompressedImageFormatSupport, CompressedImageFormats, ImageLoaderSettings, ImageSampler,
        ImageSamplerDescriptor,
    },
    prelude::*,
    render::render_resource::TextureFormat,
};

use crate::AppState;

const ATLAS_SIZE: u32 = 2048;

pub(in crate::home) fn add(app: &mut App) {
    app.init_resource::<Atlases>()
        .add_systems(Update, preload_atlases.run_if(in_state(AppState::Home)));
}

#[derive(Resource, Default)]
struct Atlases(Option<[Atlas; 2]>);

pub(in crate::home) fn pending(world: &World) -> bool {
    let Some(atlases) = &world.resource::<Atlases>().0 else {
        return false;
    };
    let server = world.resource::<AssetServer>();
    let images = world.resource::<Assets<Image>>();
    atlases.iter().any(|atlas| atlas.pending(server, images))
}

struct Atlas {
    name: &'static str,
    maps: [Handle<Image>; 3],
    ready: bool,
}

impl Atlas {
    fn load(server: &AssetServer, name: &'static str) -> Self {
        let maps = [("base", true), ("normal", false), ("orm", false)].map(|(map, is_srgb)| {
            server
                .load_builder()
                .with_settings(move |settings: &mut ImageLoaderSettings| {
                    settings.is_srgb = is_srgb;
                    settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                        // The 16 px gutters still cover half a texel at mip 5.
                        lod_max_clamp: 5.0,
                        ..ImageSamplerDescriptor::linear()
                    });
                })
                .load(format!("models/table/textures/{name}_{map}.ktx2"))
        });
        Self {
            name,
            maps,
            ready: false,
        }
    }

    fn pending(&self, server: &AssetServer, images: &Assets<Image>) -> bool {
        !self.ready
            && !self
                .maps
                .iter()
                .any(|map| server.load_state(map.id()).is_failed())
            && self.maps.iter().any(|map| !images.contains(map.id()))
    }

    fn check_ready(&mut self, images: &Assets<Image>) {
        if self.ready {
            return;
        }
        let formats = [
            TextureFormat::Bc7RgbaUnormSrgb,
            TextureFormat::Bc5RgUnorm,
            TextureFormat::Bc7RgbaUnorm,
        ];
        for (handle, format) in self.maps.iter().zip(formats) {
            let Some(image) = images.get(handle) else {
                return;
            };
            let texture = &image.texture_descriptor;
            if texture.format != format
                || texture.size.width != ATLAS_SIZE
                || texture.size.height != ATLAS_SIZE
                || texture.size.depth_or_array_layers != 1
            {
                return;
            }
        }
        self.ready = true;
        info!("Rock City {} surface ready", self.name);
    }
}

fn preload_atlases(
    support: Option<Res<CompressedImageFormatSupport>>,
    server: Res<AssetServer>,
    images: Res<Assets<Image>>,
    mut atlases: ResMut<Atlases>,
) {
    let Some(support) = support else {
        return;
    };
    if !support.0.contains(CompressedImageFormats::BC) {
        return;
    }
    let [masonry, metal] = atlases.0.get_or_insert_with(|| {
        [
            Atlas::load(&server, "masonry"),
            Atlas::load(&server, "metal"),
        ]
    });
    masonry.check_ready(&images);
    metal.check_ready(&images);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_surface_waits_for_missing_maps_unless_the_finish_failed() {
        use crate::tests::{Scratch, base_app};

        let scratch = Scratch::new("home-surface-fallback");
        let mut app = base_app(&scratch, &[]);
        let server = app.world().resource::<AssetServer>().clone();
        let failed =
            server.add_async(async { Err::<Image, _>(std::io::Error::other("missing base")) });
        let maps = || {
            let images = app.world().resource::<Assets<Image>>();
            [
                failed.clone(),
                images.reserve_handle(),
                images.reserve_handle(),
            ]
        };
        let atlases = ["masonry", "metal"].map(|name| Atlas {
            name,
            maps: maps(),
            ready: false,
        });
        app.insert_resource(Atlases(Some(atlases)));
        assert!(pending(app.world()));
        crate::home::wait_for_failure(&mut app, failed.id());
        assert!(!pending(app.world()));
    }
}
