//! The garden wind shader compiled offline the way Bevy's shader cache compiles a `.wesl` asset:
//! WESL imports and conditional translation, the pipeline's shader defs as feature flags and a
//! virtual `constants` module, then validated by naga. A copy of `water.rs`'s check, itself a copy
//! of gt_terrain's `tests/ground_shader.rs` (the template has no shared harness). It proves that
//! the shader builds against Bevy's own modules for the forward pass, the prepass and the shadow
//! pass, each on a card with bindless resources and on one without, and that the depth-only prepass
//! has a fragment stage that dithers, not that it looks right or that the GPU accepts it.

use std::{
    borrow::Cow,
    env, fs,
    path::{Path, PathBuf},
};

use wesl::{
    CompileOptions, Resolver,
    error::ResolveError,
    syntax::{ModulePath, PathOrigin},
};

use sha2::{Digest, Sha256};

use super::wind::{BLENDED_SHADOW, SHADER_PATH, THINNED_SHADOW, WindUniform};
use crate::home::{
    art::sun_record::recorded_light::fixtures::full_size_index,
    preview_light::sun_penumbra::{self, PEOPLE_SUN, SUN_RECORDED},
};

/// The Bevy whose shaders are imported, as `water.rs`'s check holds it to the lock file.
const BEVY: &str = "0.20.1";

/// The vertex streams of a species mesh (POSITION, NORMAL, TEXCOORD_0, TEXCOORD_1), instanced.
const PLANT_MESH: &[&str] = &[
    "VERTEX_POSITIONS",
    "VERTEX_NORMALS",
    "VERTEX_UVS",
    "VERTEX_UVS_A",
    "VERTEX_UVS_B",
    "VERTEX_OUTPUT_INSTANCE_INDEX",
];

/// The forward main pass of a perspective camera.
const FORWARD: &[&str] = &[
    "VIEW_PROJECTION_PERSPECTIVE",
    "SHADOW_FILTER_METHOD_GAUSSIAN",
    "VISIBILITY_RANGE_DITHER",
];

/// Ultra's leaves, which let light through.
const LEAF: &str = "STANDARD_MATERIAL_DIFFUSE_TRANSMISSION";

/// The Rock City look's prepass (`home/art/look.rs`): depth and normals for the SSAO, with motion
/// vectors so the motion branch is checked too.
const PREPASS: &[&str] = &[
    "PREPASS_PIPELINE",
    "VIEW_PROJECTION_PERSPECTIVE",
    "DEPTH_PREPASS",
    "NORMAL_PREPASS",
    "NORMAL_PREPASS_OR_DEFERRED_PREPASS",
    "MOTION_VECTOR_PREPASS",
    "PREPASS_FRAGMENT",
    "VISIBILITY_RANGE_DITHER",
];

/// Live Home's prepass with its golden light off (`graphics/plan.rs`): depth and no normals. Under
/// TAA it writes motion vectors too, as `with_and_without_motion` adds them.
const DEPTH_ONLY: &[&str] = &[
    "PREPASS_PIPELINE",
    "VIEW_PROJECTION_PERSPECTIVE",
    "DEPTH_PREPASS",
    "VISIBILITY_RANGE_DITHER",
];

/// `DEPTH_ONLY` for a species surface with an alpha mask.
const MASKED_DEPTH_ONLY: &[&str] = &[
    "PREPASS_PIPELINE",
    "VIEW_PROJECTION_PERSPECTIVE",
    "DEPTH_PREPASS",
    "VISIBILITY_RANGE_DITHER",
    "MAY_DISCARD",
];

/// A directional light's shadow map: an orthographic depth-only prepass on a device that
/// emulates unclipped depth. Bevy never dithers a shadow map; the gardens do (`blended`).
const SHADOW: &[&str] = &[
    "PREPASS_PIPELINE",
    "VIEW_PROJECTION_ORTHOGRAPHIC",
    "DEPTH_CLAMP_ORTHO",
    "UNCLIPPED_DEPTH_ORTHO_EMULATION",
    "PREPASS_FRAGMENT",
];

/// The shadow maps of a plant whose shadow is on its way, on a card with unclipped depth: of an
/// opaque species surface and of one with an alpha mask.
const THINNED: [&[&str]; 2] = [
    &[
        "PREPASS_PIPELINE",
        "VIEW_PROJECTION_ORTHOGRAPHIC",
        "DEPTH_PREPASS",
        THINNED_SHADOW,
    ],
    &[
        "PREPASS_PIPELINE",
        "VIEW_PROJECTION_ORTHOGRAPHIC",
        "DEPTH_PREPASS",
        "MAY_DISCARD",
        THINNED_SHADOW,
    ],
];

/// `THINNED` on a card without unclipped depth, where the fragment also writes the depth.
const THINNED_WITH_ITS_OWN_DEPTH: [&[&str]; 2] = [
    &[
        "PREPASS_PIPELINE",
        "VIEW_PROJECTION_ORTHOGRAPHIC",
        "DEPTH_PREPASS",
        "UNCLIPPED_DEPTH_ORTHO_EMULATION",
        "PREPASS_FRAGMENT",
        THINNED_SHADOW,
    ],
    &[
        "PREPASS_PIPELINE",
        "VIEW_PROJECTION_ORTHOGRAPHIC",
        "DEPTH_PREPASS",
        "UNCLIPPED_DEPTH_ORTHO_EMULATION",
        "PREPASS_FRAGMENT",
        "MAY_DISCARD",
        THINNED_SHADOW,
    ],
];

/// The shadow maps of a plant whose meshes change slowly: `thinned` as wind.rs makes it for a plant
/// whose shadow is on its way as well, and for one whose shadow is whole.
fn blended(thinned: &[&'static str]) -> [Vec<&'static str>; 2] {
    let crossfade = ["VISIBILITY_RANGE_DITHER", BLENDED_SHADOW];
    let both = [thinned, &crossfade].concat();
    let whole = both
        .iter()
        .copied()
        .filter(|flag| *flag != THINNED_SHADOW)
        .collect();
    [both, whole]
}

/// Every pass the gardens are drawn in with their plain materials.
const PASSES: [&[&str]; 5] = [FORWARD, PREPASS, DEPTH_ONLY, MASKED_DEPTH_ONLY, SHADOW];

/// What Bevy adds to a pass on a card with bindless resources, where the plants' materials share
/// their arrays, and on one without, where each material binds its own.
const SHARED: &[&str] = &["BINDLESS"];
const ALONE: &[&str] = &[];
const FORMS: [&[&str]; 2] = [SHARED, ALONE];

/// The motion vector prepass, as the view's defs name it.
const MOTION: &[&str] = &[
    "MOTION_VECTOR_PREPASS",
    "MOTION_VECTOR_PREPASS_OR_DEFERRED_PREPASS",
];

/// `pass` under a view with a motion vector prepass and under one without. Bevy gives a prepass
/// pipeline with motion vectors a fragment stage (`PREPASS_FRAGMENT`).
fn with_and_without_motion(pass: &[&'static str]) -> [Vec<&'static str>; 2] {
    let without: Vec<&str> = pass
        .iter()
        .copied()
        .filter(|flag| !MOTION.contains(flag))
        .collect();
    let mut with = [without.as_slice(), MOTION].concat();
    if pass.contains(&"PREPASS_PIPELINE") {
        with.push("PREPASS_FRAGMENT");
    }
    [with, without]
}

/// As in `water.rs`: the flags Bevy derives from a desktop device's storage-buffer limit.
const DESKTOP_DEVICE: &[&str] = &[
    "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3",
    "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_6",
];

/// The shader defs that have a value, as in `water.rs`.
const VALUES: &[(&str, u32)] = &[
    ("AVAILABLE_STORAGE_BUFFER_BINDINGS", 8),
    ("MATERIAL_BIND_GROUP", 3),
    ("VIEW_BIND_GROUP", 0),
    ("MAX_DIRECTIONAL_LIGHTS", 10),
    ("MAX_CASCADES_PER_LIGHT", 4),
    ("MAX_RECT_LIGHTS", 4),
    ("TONEMAPPING_LUT_TEXTURE_BINDING_INDEX", 18),
    ("TONEMAPPING_LUT_SAMPLER_BINDING_INDEX", 19),
];

fn shader_source() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets")
        .join(SHADER_PATH);
    fs::read_to_string(path).expect("the garden shader")
}

/// What the game has made of Bevy's shadow shader when the plants' shader imports it.
#[derive(Clone, Copy, Debug)]
enum EngineShadows {
    /// `sun_penumbra.rs` knows the text.
    WithThePenumbra,
    /// It does, and the launch has a record of the sun's shadows.
    WithARecord,
    /// It does not, as after an update of Bevy.
    Unknown,
}

impl EngineShadows {
    fn as_the_game_has_it(self, engine: &str) -> Result<String, String> {
        let with_the_penumbra =
            || sun_penumbra::with_the_penumbra(engine).map_err(|error| error.to_string());
        match self {
            Self::WithThePenumbra => with_the_penumbra(),
            Self::WithARecord => {
                let live = with_the_penumbra()?;
                Ok(sun_penumbra::with_the_record(
                    &live,
                    &full_size_index(),
                    1600.0,
                ))
            }
            Self::Unknown => Ok(sun_penumbra::without_own_shade(engine)),
        }
    }

    /// The defs that all who import the shader get with it.
    fn defs(self) -> &'static [&'static str] {
        match self {
            Self::WithThePenumbra => &[PEOPLE_SUN],
            Self::WithARecord => &[PEOPLE_SUN, SUN_RECORDED],
            Self::Unknown => &[],
        }
    }
}

/// Finds the garden shader, Bevy's modules and the `constants` module.
struct Modules<'a> {
    shadows: EngineShadows,
    root: ModulePath,
    shader: &'a str,
    constants: String,
}

impl Resolver for Modules<'_> {
    /// Bevy's rule: the package `bevy_pbr/bevy_render` is `bevy_render`.
    fn canonical_path(&self, path: &ModulePath) -> ModulePath {
        match &path.origin {
            PathOrigin::Package(name) if name.contains('/') => ModulePath {
                origin: PathOrigin::Package(name.rsplit('/').next().unwrap_or(name).into()),
                components: path.components.clone(),
            },
            _ => path.clone(),
        }
    }

    fn resolve_source(&self, path: &ModulePath) -> Result<Cow<'_, str>, ResolveError> {
        let path = &self.canonical_path(path);
        let missing = |why: String| ResolveError::ModuleNotFound(path.clone(), why);
        if *path == self.root {
            return Ok(Cow::Borrowed(self.shader));
        }
        let PathOrigin::Package(package) = &path.origin else {
            return Err(missing("not the garden shader nor a package".into()));
        };
        if package == "constants" {
            return Ok(Cow::Borrowed(&self.constants));
        }
        let mut file = registry_source(package).map_err(missing)?;
        file.extend(&path.components);
        file.set_extension("wesl");
        let source = fs::read_to_string(&file)
            .map_err(|error| missing(format!("{}: {error}", file.display())))?;
        if file.ends_with("render/shadows.wesl") {
            let changed = self.shadows.as_the_game_has_it(&source);
            return changed.map(Cow::Owned).map_err(missing);
        }
        Ok(Cow::Owned(source))
    }
}

/// The `src` folder of a Bevy crate in the cargo registry.
fn registry_source(package: &str) -> Result<PathBuf, String> {
    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
        .ok_or("no cargo home")?;
    let registries = cargo_home.join("registry/src");
    fs::read_dir(&registries)
        .map_err(|error| format!("{}: {error}", registries.display()))?
        .flatten()
        .map(|registry| registry.path().join(format!("{package}-{BEVY}/src")))
        .find(|source| source.is_dir())
        .ok_or_else(|| format!("{package} {BEVY} is not in {}", registries.display()))
}

/// The module path Bevy gives a `.wesl` asset: its asset path without the extension.
fn asset_module() -> ModulePath {
    let (stem, _) = SHADER_PATH.rsplit_once('.').expect("an extension");
    ModulePath {
        origin: PathOrigin::Absolute,
        components: stem.split('/').map(str::to_owned).collect(),
    }
}

/// Compiles `shader` for a species mesh under the pass `pass`, validates it and returns the WGSL.
fn check(shader: &str, pass: &[&str]) -> Result<String, String> {
    check_mesh(shader, PLANT_MESH, pass)
}

/// Compiles `shader` for a mesh with the vertex streams `mesh` under the pass `pass`.
fn check_mesh(shader: &str, mesh: &[&str], pass: &[&str]) -> Result<String, String> {
    check_with(shader, mesh, pass, EngineShadows::WithThePenumbra)
}

/// `check_mesh` against the engine's `shadows`.
fn check_with(
    shader: &str,
    mesh: &[&str],
    pass: &[&str],
    shadows: EngineShadows,
) -> Result<String, String> {
    let mut options = CompileOptions {
        imports: true,
        condcomp: true,
        visibility: false,
        ..Default::default()
    };
    let names = VALUES.iter().map(|(name, _)| name);
    let flags = mesh.iter().chain(DESKTOP_DEVICE).chain(pass);
    for flag in flags.chain(shadows.defs()).chain(names) {
        options.features.flags.insert((*flag).into(), true.into());
    }
    let modules = Modules {
        shadows,
        root: asset_module(),
        shader,
        constants: VALUES
            .iter()
            .map(|(name, value)| format!("const {name} = {value};\n"))
            .collect(),
    };
    let wgsl = wesl::compile(&modules.root, &options, &modules)
        .map_err(|error| format!("WESL: {}", error.diagnostic().render_plain()))?
        .to_string();
    let module = naga::front::wgsl::parse_str(&wgsl)
        .map_err(|error| format!("WGSL: {}", error.emit_to_string(&wgsl)))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|error| format!("naga: {}", error.emit_to_string(&wgsl)))?;
    Ok(wgsl)
}

/// The compiled vertex stage moves the plant with the study's deformation. Unused declarations
/// are stripped, so a function that is in the output is called.
fn assert_swayed(pass: &[&str]) {
    for wgsl in compiled_in_both_forms(pass) {
        assert!(
            wgsl.contains("garden_position"),
            "the vertex stage skips the sway"
        );
        assert_eq!(
            wgsl.contains("get_visibility_range_dither_level"),
            pass.contains(&"VISIBILITY_RANGE_DITHER"),
            "the vertex stage and the crossfade disagree"
        );
    }
}

/// The shipped shader compiled for `pass` in one of the `FORMS`.
fn compiled(pass: &[&str], form: &[&str]) -> String {
    check(&shader_source(), &[pass, form].concat())
        .unwrap_or_else(|error| panic!("{form:?}: {error}"))
}

fn compiled_in_both_forms(pass: &[&str]) -> [String; 2] {
    FORMS.map(|form| compiled(pass, form))
}

fn has_a_fragment_stage(wgsl: &str) -> bool {
    naga::front::wgsl::parse_str(wgsl)
        .expect("checked WGSL")
        .entry_points
        .iter()
        .any(|entry| entry.stage == naga::ShaderStage::Fragment)
}

/// The field names of `struct name` in `source`, in order.
fn wgsl_fields(source: &str, name: &str) -> Vec<String> {
    let start = source
        .find(&format!("struct {name} {{"))
        .unwrap_or_else(|| panic!("no struct {name}"));
    let body = &source[start..];
    let body = &body[body.find('{').expect("a body") + 1..body.find('}').expect("an end")];
    body.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
        .filter_map(|line| {
            line.split_once(':')
                .map(|(field, _)| field.trim().to_owned())
        })
        .collect()
}

#[test]
fn the_garden_shader_is_a_wesl_asset() {
    assert!(
        SHADER_PATH.ends_with(".wesl"),
        "Bevy resolves imports only in a .wesl shader"
    );
}

#[test]
fn the_wind_uniform_matches_the_shader_struct() {
    let source = shader_source();
    assert_eq!(
        wgsl_fields(&source, "WindUniform"),
        [
            "breeze",
            "contact_gain",
            "model_height",
            "leaf_shadow_softness",
            "resident",
            "dog",
            "human_heading",
            "dog_heading",
            "crown_middle",
            "sun_to",
            "crown_radii",
            "shade_from",
        ]
    );
    // The Rust struct in the same order: a literal that names every field fails to build when
    // one is added, renamed or dropped.
    let WindUniform {
        breeze: _,
        contact_gain: _,
        model_height: _,
        leaf_shadow_softness: _,
        resident: _,
        dog: _,
        human_heading: _,
        dog_heading: _,
        crown_middle: _,
        sun_to: _,
        crown_radii: _,
        shade_from: _,
    } = WindUniform::new(1.0, 0.0);
}

/// The one global variable of `module` whose name contains `name`.
fn global<'a>(module: &'a naga::Module, name: &str) -> &'a naga::GlobalVariable {
    let mut named = module.global_variables.iter().filter(|(_, global)| {
        global
            .name
            .as_deref()
            .is_some_and(|global| global.contains(name))
    });
    let (Some((_, global)), None) = (named.next(), named.next()) else {
        panic!("not one global named {name}");
    };
    global
}

/// The byte offsets of the members of the struct `ty`, and its whole size.
fn struct_layout(module: &naga::Module, ty: naga::Handle<naga::Type>) -> (Vec<u32>, u32) {
    let naga::TypeInner::Struct { members, span } = &module.types[ty].inner else {
        panic!("not a struct");
    };
    (members.iter().map(|member| member.offset).collect(), *span)
}

/// The element type and the stride of the array `ty`.
fn array_layout(
    module: &naga::Module,
    ty: naga::Handle<naga::Type>,
) -> (naga::Handle<naga::Type>, u32) {
    let naga::TypeInner::Array { base, stride, .. } = module.types[ty].inner else {
        panic!("not an array");
    };
    (base, stride)
}

fn binding_of(global: &naga::GlobalVariable) -> u32 {
    global.binding.as_ref().expect("a bound variable").binding
}

/// Where `WindUniform`'s fields lie in the bytes Bevy writes, and the bytes of the whole.
const WIND_OFFSETS: [u32; 12] = [0, 4, 8, 12, 16, 32, 48, 56, 64, 76, 80, 92];
const WIND_BYTES: u32 = 96;

/// The numbers here are those of `GardenWind`'s attributes.
#[test]
fn a_shared_materials_wind_is_found_through_its_slot_in_the_index_table() {
    let module = naga::front::wgsl::parse_str(&compiled(FORWARD, SHARED)).expect("checked WGSL");

    let indices = global(&module, "wind_indices");
    assert_eq!(binding_of(indices), 100);
    let (entry, stride) = array_layout(&module, indices.ty);
    assert_eq!(stride, 12, "one number for each of the slots 50 to 52");
    assert_eq!(struct_layout(&module, entry), (vec![0, 4, 8], 12));
    assert_eq!(
        wgsl_fields(&shader_source(), "WindIndices"),
        ["wind", "times", "times_sampler"]
    );

    let winds = global(&module, "wind_array");
    assert_eq!(binding_of(winds), 101);
    let (wind, stride) = array_layout(&module, winds.ty);
    assert_eq!(stride, WIND_BYTES);
    assert_eq!(
        struct_layout(&module, wind),
        (WIND_OFFSETS.to_vec(), WIND_BYTES)
    );
}

#[test]
fn a_material_alone_binds_its_wind_and_the_clocks_image_at_its_slots() {
    let module = naga::front::wgsl::parse_str(&compiled(FORWARD, ALONE)).expect("checked WGSL");

    let wind = global(&module, "wind_uniform");
    assert_eq!(binding_of(wind), 50);
    assert_eq!(wind.space, naga::AddressSpace::Uniform);
    assert_eq!(
        struct_layout(&module, wind.ty),
        (WIND_OFFSETS.to_vec(), WIND_BYTES)
    );
    assert_eq!(binding_of(global(&module, "wind_times")), 51);
}

/// `WindTimes` of wind.rs writes this frame's time first.
#[test]
fn the_shader_finds_this_frames_time_in_the_first_texel_and_the_one_before_in_the_second() {
    let source = shader_source();
    for texel in ["const WIND_NOW: i32 = 0;", "const WIND_BEFORE: i32 = 1;"] {
        assert!(source.contains(texel), "{texel}");
    }
}

#[test]
fn every_pass_compiles_with_and_without_motion_vectors() {
    for pass in PASSES {
        for flags in with_and_without_motion(pass) {
            for wgsl in compiled_in_both_forms(&flags) {
                assert!(wgsl.contains("WIND_NOW"), "{flags:?}: no present sway");
            }
        }
    }
}

/// Only a motion vector needs the time of the frame before.
#[test]
fn only_a_prepass_with_motion_vectors_sways_the_previous_position() {
    for pass in PASSES {
        let [with, without] = with_and_without_motion(pass);
        for wgsl in compiled_in_both_forms(&with) {
            assert_eq!(
                wgsl.contains("WIND_BEFORE"),
                pass.contains(&"PREPASS_PIPELINE"),
                "{with:?}"
            );
        }
        for wgsl in compiled_in_both_forms(&without) {
            assert!(!wgsl.contains("WIND_BEFORE"), "{without:?}");
        }
    }
}

#[test]
fn the_garden_shader_sways_the_forward_pass() {
    assert_swayed(FORWARD);
}

#[test]
fn the_garden_shader_sways_the_prepass_with_normals_and_motion() {
    assert_swayed(PREPASS);
}

#[test]
fn the_garden_shader_sways_the_shadow_pass() {
    assert_swayed(SHADOW);
}

#[test]
fn the_depth_only_prepass_fragment_dithers_the_crossfade() {
    for pass in [DEPTH_ONLY, MASKED_DEPTH_ONLY] {
        for wgsl in compiled_in_both_forms(pass) {
            assert!(
                has_a_fragment_stage(&wgsl),
                "{pass:?}: nothing to discard with"
            );
            assert!(
                wgsl.contains("DITHER_THRESHOLD_MAP"),
                "{pass:?}: the fragment does not dither"
            );
        }
    }
}

#[test]
fn no_other_prepass_takes_a_fragment_stage_from_the_garden_shader() {
    for pass in [PREPASS, SHADOW] {
        for wgsl in compiled_in_both_forms(pass) {
            assert!(!has_a_fragment_stage(&wgsl), "{pass:?}");
        }
    }
}

#[test]
fn the_thinned_shadow_maps_compile_with_a_fragment_that_thins() {
    let by_depth = [(THINNED, false), (THINNED_WITH_ITS_OWN_DEPTH, true)];
    for (passes, writes_depth) in by_depth {
        for pass in passes {
            for wgsl in compiled_in_both_forms(pass) {
                assert!(
                    has_a_fragment_stage(&wgsl),
                    "{pass:?}: nothing to thin with"
                );
                assert!(
                    wgsl.contains("DITHER_THRESHOLD_MAP"),
                    "{pass:?}: the fragment does not thin"
                );
                assert_eq!(wgsl.contains("frag_depth"), writes_depth, "{pass:?}");
            }
        }
    }
}

#[test]
fn the_blended_shadow_maps_compile_with_a_fragment_that_crossfades() {
    let by_depth = [(THINNED, false), (THINNED_WITH_ITS_OWN_DEPTH, true)];
    for (passes, writes_depth) in by_depth {
        for pass in passes.into_iter().flat_map(blended) {
            for wgsl in compiled_in_both_forms(&pass) {
                assert!(
                    has_a_fragment_stage(&wgsl),
                    "{pass:?}: nothing to crossfade with"
                );
                assert!(
                    wgsl.contains("get_visibility_range_dither_level")
                        && wgsl.contains("DITHER_THRESHOLD_MAP"),
                    "{pass:?}: the shadow does not crossfade"
                );
                assert_eq!(wgsl.contains("frag_depth"), writes_depth, "{pass:?}");
            }
        }
    }
}

#[test]
fn packed_bed_directions_compile_in_the_garden_passes() {
    let mut mesh = PLANT_MESH.to_vec();
    mesh.extend([
        "VERTEX_NORMALS_COMPRESSED",
        "VERTEX_TANGENTS",
        "VERTEX_TANGENTS_COMPRESSED",
    ]);
    mesh.push("VERTEX_COLORS");
    for weighted in [true, false] {
        if !weighted {
            mesh.retain(|flag| *flag != "VERTEX_UVS_B");
        }
        for pass in [FORWARD, PREPASS, DEPTH_ONLY, SHADOW] {
            for form in FORMS {
                check_mesh(&shader_source(), &mesh, &[pass, form].concat())
                    .unwrap_or_else(|error| panic!("{pass:?} {form:?}: {error}"));
            }
        }
    }
}

#[test]
fn a_mesh_without_wind_weights_still_compiles() {
    let without_weights: Vec<&str> = PLANT_MESH
        .iter()
        .copied()
        .filter(|flag| *flag != "VERTEX_UVS_B")
        .collect();
    for pass in [FORWARD, PREPASS, DEPTH_ONLY, SHADOW] {
        for form in FORMS {
            check_mesh(&shader_source(), &without_weights, &[pass, form].concat())
                .unwrap_or_else(|error| panic!("{form:?}: {error}"));
        }
    }
}

#[test]
fn the_main_pass_shades_a_plant_with_its_own_crown_and_still_dithers() {
    for wgsl in compiled_in_both_forms(FORWARD) {
        assert!(has_a_fragment_stage(&wgsl));
        for step in [
            "way_through_crown",
            "plant_own_shade",
            "sample_soft_cascade",
            "DITHER_THRESHOLD_MAP",
        ] {
            assert!(wgsl.contains(step), "no {step}");
        }
    }
}

#[test]
fn a_leaf_that_lets_light_through_compiles_for_the_main_pass() {
    for form in FORMS {
        let wgsl = check(&shader_source(), &[FORWARD, form, &[LEAF]].concat())
            .unwrap_or_else(|error| panic!("{form:?}: {error}"));
        for part in [
            "plant_own_shade",
            "LEAF_ENGINE_EDGE_M",
            "is_turned_from_the_sun",
            "sun_on_either_side",
            "set_plant_normals",
            "set_leaf_shadow_softness",
        ] {
            assert!(wgsl.contains(part), "no {part}");
        }
    }
}

/// Without the call every leaf asks twice, and with its normals exchanged a bumpy leaf asks for the
/// wrong side.
#[test]
fn a_plant_says_how_it_is_turned_before_it_is_lit() {
    let shader = shader_source();
    let said = shader.find("set_plant_normals(pbr_input.N, pbr_input.world_normal);");
    let edge = shader.find("set_leaf_shadow_softness(plant.leaf_shadow_softness);");
    let handed_on = "out.leaf_shadow_softness = wind.leaf_shadow_softness;";
    assert!(shader.contains(handed_on), "the fragment gets no edge");
    let lit = shader.find("apply_pbr_lighting(pbr_input);");
    for told in [said, edge] {
        assert!(
            told.is_some() && told < lit,
            "said at {told:?}, lit at {lit:?}"
        );
    }
}

#[test]
fn packed_close_plants_compile_with_and_without_tangents() {
    let source = shader_source();
    for tangents in [false, true] {
        let mut mesh = PLANT_MESH.to_vec();
        mesh.extend(["VERTEX_COLORS", "VERTEX_NORMALS_COMPRESSED"]);
        if tangents {
            mesh.extend(["VERTEX_TANGENTS", "VERTEX_TANGENTS_COMPRESSED"]);
        }
        for pass in [FORWARD, PREPASS, DEPTH_ONLY, SHADOW] {
            for form in FORMS {
                let flags = [pass, form, &[LEAF]].concat();
                check_mesh(&source, &mesh, &flags)
                    .unwrap_or_else(|error| panic!("{mesh:?} {flags:?}: {error}"));
            }
        }
    }
}

/// A far shape has colours and no texture places.
#[test]
fn a_mesh_with_colours_alone_compiles_for_every_pass() {
    let coloured = [
        "VERTEX_POSITIONS",
        "VERTEX_NORMALS",
        "VERTEX_COLORS",
        "VERTEX_OUTPUT_INSTANCE_INDEX",
    ];
    let source = shader_source();
    let packed = ["VERTEX_POSITIONS_COMPRESSED", "VERTEX_NORMALS_COMPRESSED"];
    for extra in [&[][..], &packed[..]] {
        let mesh = [&coloured[..], extra].concat();
        for pass in PASSES.into_iter().chain([&[FORWARD, &[LEAF]].concat()[..]]) {
            for form in FORMS {
                let flags = [pass, form].concat();
                check_mesh(&source, &mesh, &flags)
                    .unwrap_or_else(|error| panic!("{mesh:?} {flags:?}: {error}"));
            }
        }
    }
}

/// An update of Bevy costs the plants their own shade, not their picture.
#[test]
fn the_plants_compile_against_a_shadow_shader_we_do_not_know() {
    for pass in PASSES {
        for form in FORMS {
            let flags = [pass, form].concat();
            check_with(&shader_source(), PLANT_MESH, &flags, EngineShadows::Unknown)
                .unwrap_or_else(|error| panic!("{flags:?}: {error}"));
        }
    }
}

/// Bevy's defs where a decal can be read, without and with the pattern that the clouds hang before
/// the sun, and where none can.
const DECALS: [&[&str]; 3] = [
    &[],
    &["CLUSTERED_DECALS_ARE_USABLE"],
    &["CLUSTERED_DECALS_ARE_USABLE", "LIGHT_TEXTURES"],
];

#[test]
fn the_plants_compile_where_the_sun_is_recorded() {
    let leaf = [FORWARD, &[LEAF]].concat();
    for pass in PASSES.into_iter().chain([leaf.as_slice()]) {
        for (form, decals) in FORMS
            .into_iter()
            .flat_map(|form| DECALS.map(|had| (form, had)))
        {
            let flags = [pass, form, decals].concat();
            let wgsl = check_with(
                &shader_source(),
                PLANT_MESH,
                &flags,
                EngineShadows::WithARecord,
            )
            .unwrap_or_else(|error| panic!("{flags:?}: {error}"));
            assert_eq!(
                wgsl.contains("in_the_mean_pose"),
                !pass.contains(&"PREPASS_PIPELINE"),
                "{flags:?}: only the light asks for the mean pose"
            );
            assert_eq!(
                wgsl.contains("set_leaf_in_the_mean_pose"),
                pass.contains(&LEAF),
                "{flags:?}: soil and moss are ground to the record, not leaves"
            );
        }
    }
}

/// A mesh without wind weights bends whole, for the recorder too.
#[test]
fn a_mesh_without_wind_weights_compiles_where_the_sun_is_recorded() {
    let bare = [
        "VERTEX_POSITIONS",
        "VERTEX_NORMALS",
        "VERTEX_OUTPUT_INSTANCE_INDEX",
    ];
    let flags = [FORWARD, &[LEAF], DECALS[1]].concat();

    check_with(&shader_source(), &bare, &flags, EngineShadows::WithARecord)
        .unwrap_or_else(|error| panic!("{error}"));
}

/// A launch without a record draws the plants with the shader it always had.
#[test]
fn without_a_record_nothing_of_it_is_in_the_plants_shader() {
    for decals in DECALS {
        let flags = [FORWARD, &[LEAF], decals].concat();
        for wgsl in compiled_in_both_forms(&flags) {
            for part in ["mean_pos", "MEAN_GUST", "recorded", "sample_live_cascade"] {
                assert!(!wgsl.contains(part), "{flags:?}: {part}");
            }
        }
    }
}

/// The main pass of `garden_motion.wesl` takes the steps of Bevy's `pbr.wesl` and hands on the
/// fields of its `VertexOutput`. When this fails, compare them and then take the new checksum.
#[test]
fn the_main_pass_was_written_after_these_texts_of_bevys() {
    let render = registry_source("bevy_pbr")
        .expect("Bevy's source")
        .join("render");
    for (file, sha256) in [
        (
            "pbr.wesl",
            "b55b4ce87cddba2fa2ba899490d54e4c21eaea7b85659f57937ca8b2a071525c",
        ),
        (
            "forward_io.wesl",
            "34102f71b5a4e5b171490d992565eac737864dd088eb53edf31971027c59bdb1",
        ),
    ] {
        assert_text_of_bevys(&render.join(file), sha256);
    }
}

/// `sun_penumbra.wesl` gives a leaf's turned side the other side's shadow, as these texts multiply it
/// by 0: `directional_light` ends on `NdotL`, without a clear coat, and the light through a leaf takes
/// the normal turned round. When this fails, look whether both still hold and then take the new
/// checksum.
#[test]
fn both_sides_of_a_leaf_were_given_one_shadow_after_these_texts_of_bevys() {
    let render = registry_source("bevy_pbr")
        .expect("Bevy's source")
        .join("render");
    for (file, sha256) in [
        (
            "pbr_lighting.wesl",
            "f24fdf85625e2463ec89d5a0a868aa96b5cd8af1a721b0e4dc941722a61bee55",
        ),
        (
            "pbr_functions.wesl",
            "a38760a16001ac6379a38c134f9a2127d0f86fb8f114b40021951655ecff2757",
        ),
    ] {
        assert_text_of_bevys(&render.join(file), sha256);
    }
}

fn assert_text_of_bevys(path: &Path, sha256: &str) {
    let text = fs::read_to_string(path).expect("Bevy's shader");
    let found = format!("{:x}", Sha256::digest(text));
    assert_eq!(found, sha256, "{}", path.display());
}

#[test]
fn a_broken_garden_shader_fails_the_check() {
    let shader = shader_source();
    let broken = shader.replace("get_world_from_local", "get_no_world_from_local");
    assert_ne!(broken, shader, "the call to rename is gone");

    let error = check(&broken, FORWARD).expect_err("a renamed import");

    assert!(error.contains("get_no_world_from_local"), "{error}");
}

/// What stands behind `@if(PEOPLE_SUN)` is built only where the game defines it.
#[test]
fn a_wrong_name_behind_the_peoples_sun_fails_the_check() {
    let shader = shader_source();
    let broken = shader.replace("is_the_sun", "is_the_son");
    assert_ne!(broken, shader, "the name to break is gone");
    check_with(&broken, PLANT_MESH, FORWARD, EngineShadows::Unknown)
        .unwrap_or_else(|error| panic!("without the def: {error}"));

    let error = check(&broken, FORWARD).expect_err("a wrong name");

    assert!(error.contains("is_the_son"), "{error}");
}
