//! The clothes of the people close by: Bevy's standard surface of the figure's model, dyed under
//! its mask (`resident_cloth.wesl`, the fragment stage only, so depth and shadow passes stay
//! Bevy's). Which outfit a skin wears is its `MeshTag` (`walkers/clothes.rs`), so there is one
//! material a figure and nothing splits its draws.
//!
//! - **The mask** is data, not a picture: it is loaded linear.
//! - **A broken shader** leaves everybody their simple figure in their coat's colour, with one
//!   warning ([`ClothUnavailable`]).
//! - **`gt_*`.** None fits: the template has no character materials.

use bevy::{
    asset::LoadState,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin, PbrPlugin},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use gt_gpu::PipelineBacklog;

use super::water::{ShaderWatch, WatchedShader};
use crate::{
    AppState,
    home::walkers::clothes::{FigureClothes, Garment, Outfit},
};

pub(in crate::home) type ClothMaterial = ExtendedMaterial<StandardMaterial, Clothes>;

const SHADER_PATH: &str = "shaders/resident_cloth.wesl";
/// The dyes of the uniform: a channel each of the three outfits after the model's own.
const DYES: usize = (Outfit::ALL.len() - 1) * Garment::ALL.len();

/// The dyed cloth on Bevy's standard surface.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(in crate::home) struct Clothes {
    #[uniform(50)]
    table: ClothUniform,
    #[texture(51)]
    #[sampler(52)]
    mask: Handle<Image>,
}

impl Clothes {
    pub(in crate::home) fn mask(&self) -> &Handle<Image> {
        &self.mask
    }
}

impl MaterialExtension for Clothes {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }
}

/// What `resident_cloth.wesl` reads, in its field order.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
struct ClothUniform {
    cloth: Vec4,
    dyes: [Vec4; DYES],
}

impl ClothUniform {
    fn of(clothes: &FigureClothes) -> Self {
        let dyes = std::array::from_fn(|place| {
            let outfit = Outfit::ALL[1 + place / Garment::ALL.len()];
            let dye = clothes
                .dyes_of(outfit)
                .and_then(|dyes| dyes[place % Garment::ALL.len()]);
            dye.map_or(Vec4::ZERO, |dye| {
                dye.colour().to_linear().to_vec3().extend(1.0)
            })
        });
        Self {
            cloth: Vec4::from_array(clothes.cloth),
            dyes,
        }
    }
}

/// The one material of a figure: its own `plain` surface with the dyes of `clothes` under `mask`.
pub(in crate::home) fn cloth_material(
    plain: &StandardMaterial,
    clothes: &FigureClothes,
    mask: Handle<Image>,
) -> ClothMaterial {
    ExtendedMaterial {
        base: plain.clone(),
        extension: Clothes {
            table: ClothUniform::of(clothes),
            mask,
        },
    }
}

/// Starts loading the mask of the figure in `models/residents/<file>.glb`, on that model's UVs.
pub(in crate::home) fn load_mask(server: &AssetServer, file: &str) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.is_srgb = false;
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load(format!("models/residents/masks/{file}.ktx2"))
}

/// The cloth's shader, as far as its pipelines are watched.
struct Dyeing;

impl WatchedShader for Dyeing {
    const PATH: &'static str = SHADER_PATH;
}

#[derive(Resource)]
struct ClothShader(Handle<Shader>);

/// The shader cannot be built, so nobody is drawn as their figure in dyed cloth.
#[derive(Resource)]
pub(in crate::home) struct ClothUnavailable;

pub(in crate::home) fn add(app: &mut App) {
    if app.is_plugin_added::<PbrPlugin>() {
        app.add_plugins(MaterialPlugin::<ClothMaterial>::default());
        let shader = app.world().resource::<AssetServer>().load(SHADER_PATH);
        app.insert_resource(ClothShader(shader));
    } else {
        app.init_asset::<ClothMaterial>();
    }
    ShaderWatch::<Dyeing>::add_to(app);
    app.add_systems(
        Update,
        give_up_on_a_broken_shader
            .run_if(in_state(AppState::Home))
            .run_if(not(resource_exists::<ClothUnavailable>)),
    );
}

fn give_up_on_a_broken_shader(
    mut commands: Commands,
    shader: Option<Res<ClothShader>>,
    server: Option<Res<AssetServer>>,
    watch: Res<ShaderWatch<Dyeing>>,
    time: Res<Time<Real>>,
    mut retried_s: Local<f32>,
    backlog: Option<Res<PipelineBacklog>>,
) {
    let report = watch.report();
    *retried_s = report.retried_s(*retried_s, time.delta_secs());
    let load: Option<LoadState> = shader
        .zip(server)
        .map(|(shader, server)| server.load_state(shader.0.id()));
    let Some(reason) =
        report.give_up_if_broken(load, *retried_s, backlog.as_deref(), &mut commands)
    else {
        return;
    };
    warn!("Home clothes: the shader cannot be built, people keep their simple figures: {reason}");
    commands.insert_resource(ClothUnavailable);
}

#[cfg(test)]
mod tests {
    use bevy::{
        asset::AssetPlugin,
        image::{CompressedImageFormats, ImageLoader},
        reflect::{TypeInfo, Typed},
        render::render_resource::TextureFormat,
    };

    use super::{
        super::water::{ShaderReport, shader_build},
        *,
    };
    use crate::home::walkers::{
        clothes::{ClothesRules, CoatColour},
        figures::ResidentRules,
    };

    const SHADER: &str = include_str!("../../../../../assets/shaders/resident_cloth.wesl");

    /// Each person's figure with its number and clothes.
    fn people() -> Vec<(usize, String, FigureClothes)> {
        let clothes = ClothesRules::as_written();
        let figures = ResidentRules::as_written().figures.into_iter().enumerate();
        figures
            .filter_map(|(index, figure)| Some((index, figure.file, clothes.of(index)?.clone())))
            .collect()
    }

    #[test]
    fn choice_nought_dyes_nothing_and_every_other_takes_its_figures_dyes() {
        let choose = "if outfit != 0u {";
        assert_eq!(SHADER.matches(choose).count(), 1);
        assert_eq!(SHADER.matches("dyed(base.rgb").count(), 1);
        let (_, after) = SHADER.split_once(choose).unwrap();
        assert!(after.trim_start().starts_with("let base ="), "{after}");

        for (_, file, clothes) in people() {
            let uniform = ClothUniform::of(&clothes);
            assert_eq!(uniform.cloth.to_array(), clothes.cloth, "{file}");
            for (place, dye) in uniform.dyes.into_iter().enumerate() {
                let row = clothes.dyes[place / 4][place % 4];
                assert_eq!(dye.w == 1.0, row.is_some(), "{file} {place}");
                if row.is_some() {
                    assert!(clothes.cloth[place % 4] > 0.0, "{file} {place}");
                }
            }
        }
    }

    /// The far figure wears `ClothesRules::colour`, the near one the uniform's dye.
    #[test]
    fn the_dye_of_a_coat_close_by_is_the_colour_of_it_from_afar() {
        let rules = ClothesRules::as_written();
        for (figure, file, clothes) in people() {
            for outfit in Outfit::ALL {
                let coat = rules.coat(figure, outfit).unwrap();
                if outfit == Outfit::AS_MODELLED {
                    assert_eq!(coat, CoatColour::Own(figure), "{file}");
                    continue;
                }
                let place = (outfit.tag() as usize - 1) * Garment::ALL.len();
                let near = ClothUniform::of(&clothes).dyes[place];
                let far = rules.colour(coat).to_linear().to_vec3();
                assert_eq!(near, far.extend(1.0), "{file} {outfit:?}");
            }
        }
    }

    #[test]
    fn every_person_has_a_mask_that_loads_as_data_down_to_128_px() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin {
                file_path: concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets").to_owned(),
                ..default()
            },
        ))
        .init_asset::<Image>()
        .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC));
        let server = app.world().resource::<AssetServer>().clone();
        let masks: Vec<(String, Handle<Image>)> = people()
            .into_iter()
            .map(|(_, file, _)| {
                let mask = load_mask(&server, &file);
                (file, mask)
            })
            .collect();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !masks.iter().all(|(_, mask)| server.is_loaded(mask.id())) {
            app.update();
            assert!(std::time::Instant::now() < deadline, "masks never loaded");
            std::thread::yield_now();
        }
        for (file, mask) in masks {
            let image = app.world().resource::<Assets<Image>>().get(&mask).unwrap();
            let descriptor = &image.texture_descriptor;
            assert_eq!(descriptor.format, TextureFormat::Bc7RgbaUnorm, "{file}");
            assert_eq!(descriptor.mip_level_count, 3, "{file}");
            assert_eq!(image.size(), UVec2::splat(512), "{file}");
        }
    }

    #[test]
    fn the_shader_reads_the_uniform_in_order_at_slots_clear_of_the_standard_ones() {
        let TypeInfo::Struct(uniform) = ClothUniform::type_info() else {
            panic!("a struct");
        };
        assert_eq!(
            shader_build::wgsl_fields(SHADER, "ClothUniform"),
            uniform.field_names()
        );
        assert!(SHADER.contains(&format!("array<vec4<f32>, {DYES}>")));
        // `StandardMaterial` holds the slots below 31.
        let slots: Vec<&str> = SHADER
            .split("@binding(")
            .skip(1)
            .map(|rest| rest.split_once(')').unwrap().0)
            .collect();
        assert_eq!(slots, ["50", "51", "52"]);
    }

    #[test]
    fn the_shader_builds_for_a_skin_in_every_view_of_home() {
        const SKIN: &[&str] = &[
            "VERTEX_POSITIONS",
            "VERTEX_NORMALS",
            "VERTEX_UVS",
            "VERTEX_UVS_A",
            "VERTEX_OUTPUT_INSTANCE_INDEX",
            "SKINNED",
            "STANDARD_MATERIAL_NORMAL_MAP",
        ];
        const CAMERA: &[&str] = &[
            "VIEW_PROJECTION_PERSPECTIVE",
            "SHADOW_FILTER_METHOD_GAUSSIAN",
        ];
        let views = [shader_build::PLAIN_VIEW, shader_build::CITY_LOOK];
        let variants: [&[&str]; 4] = [
            &[],
            &["VERTEX_TANGENTS"],
            &["VISIBILITY_RANGE_DITHER"],
            &["VERTEX_COLORS"],
        ];
        let shadows = shader_build::shadows_with_the_penumbra();
        for view in views {
            for variant in variants {
                let flags = [SKIN, CAMERA, view, variant];
                shader_build::compile(SHADER_PATH, SHADER, &flags, &[])
                    .unwrap_or_else(|error| panic!("{view:?} {variant:?}: {error}"));
                // With Home's soft sun shadows in Bevy's shadow shader.
                let library = [(shader_build::SHADOWS_IMPORT, shadows.as_str())];
                let penumbra: &[&str] = &["PEOPLE_SUN"];
                let flags = [SKIN, CAMERA, view, variant, penumbra];
                shader_build::compile(SHADER_PATH, SHADER, &flags, &library)
                    .unwrap_or_else(|error| panic!("penumbra {view:?} {variant:?}: {error}"));
            }
        }
    }

    #[test]
    fn a_broken_shader_fails_the_check() {
        let broken = SHADER.replace("get_tag", "get_no_tag");
        assert_ne!(broken, SHADER);
        let flags = [shader_build::PLAIN_VIEW];
        let error =
            shader_build::compile(SHADER_PATH, &broken, &flags, &[]).expect_err("a renamed import");
        assert!(error.contains("get_no_tag"), "{error}");
    }

    /// The fragment stage takes the steps of Bevy's `pbr.wesl`, so that choice 0 draws as the
    /// standard surface does. When this fails, compare them and then take the new checksum.
    #[test]
    fn the_shader_was_written_after_bevys_pbr_fragment() {
        shader_build::assert_text_of_bevys(
            "bevy_pbr",
            "render/pbr.wesl",
            "b55b4ce87cddba2fa2ba899490d54e4c21eaea7b85659f57937ca8b2a071525c",
        );
    }

    #[test]
    fn a_shader_that_cannot_be_built_is_given_up() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::state::app::StatesPlugin,
        ))
        .insert_state(AppState::Home);
        add(&mut app);
        app.update();
        assert!(!app.world().contains_resource::<ClothUnavailable>());

        app.world()
            .resource::<ShaderWatch<Dyeing>>()
            .publish(ShaderReport::Failed("broken".to_owned()));
        app.update();

        assert!(app.world().contains_resource::<ClothUnavailable>());
    }
}
