//! The sky behind the cloud sea of Clouds Ultra (`assets/shaders/home_clear_sky.wesl`): the clear
//! gradient with the sun or the moon, the stars, the Scar and a breath of the highest cloud, and the
//! storm's overcast in its place.
//!
//! - **One card more.** The sky is a material of its own on a card of the storm backdrop's size and
//!   place, so the islands and the clouds lie before it. Every camera with a [`CloudSea`] has it, and
//!   no other does: Clouds Off, Low and High keep their nine cards.
//! - **Never a gap.** The painted sky stays where it is. The clear one waits hidden behind it, which
//!   lets its pipeline compile, and comes before it while [`SeaDrawn`] says that its sky stands: from
//!   the sea's first frame on, also while a new pipeline of the sea compiles. The two painted cloud
//!   planes hide for exactly that long.
//! - **One gradient.** Far cloud fades into [`PlainSkyUniform`], the very colours and the very
//!   function of the sky behind it.
//! - **No lightning.** The painted sky's flashes stay behind this one, so `--no-sky-flashes` and
//!   Reduce Motion have nothing to take away here.

use bevy::{
    asset::AssetEventSystems, camera::visibility::VisibilitySystems, light::NotShadowCaster,
    prelude::*, render::render_resource::ShaderType, transform::TransformSystems,
};

use super::{
    super::{CloudPlane, LayerKind, SkyMaterial, StormBackdrop},
    sea::{CloudSea, HeldSea, carry_the_sea},
    smoothstep,
};
use crate::{
    AppState,
    home::{
        art::storm::{SeaDrawn, Storm},
        table_light_consumers,
    },
};

pub(super) const CLEAR_SKY_SHADER: &str = "shaders/home_clear_sky.wesl";

/// How far the card stands behind the painted sky while it waits, and before it while it shows. The
/// backdrop is kilometres away, so neither place can be told from the backdrop's own.
const CARD_STEP_M: f32 = 10.0;

pub(super) fn add(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (hang_the_clear_sky, show_the_clear_sky)
            .chain()
            .in_set(table_light_consumers())
            .after(carry_the_sea)
            .before(AssetEventSystems)
            .before(TransformSystems::Propagate)
            .before(VisibilitySystems::VisibilityPropagate)
            .run_if(in_state(AppState::Home)),
    );
}

// ---- Colours ---------------------------------------------------------------------------------

/// One colour at noon, at dusk and at night, in linear light before tonemapping.
pub(super) struct ByHour([Vec3; 3]);

impl ByHour {
    /// The colour at `daylight`, from night (0) over dusk (0.5) to noon (1).
    pub(super) fn at(&self, daylight: f32) -> Vec3 {
        let HourShares { noon, dusk, night } = HourShares::at(daylight);
        let [at_noon, at_dusk, at_night] = self.0;
        at_noon * noon + at_dusk * dusk + at_night * night
    }
}

pub(super) const fn by_hour(noon: [f32; 3], dusk: [f32; 3], night: [f32; 3]) -> ByHour {
    ByHour([
        Vec3::from_array(noon),
        Vec3::from_array(dusk),
        Vec3::from_array(night),
    ])
}

/// How much of noon, dusk and night an hour has: 1 together.
struct HourShares {
    noon: f32,
    dusk: f32,
    night: f32,
}

impl HourShares {
    fn at(daylight: f32) -> Self {
        let noon = smoothstep(0.5, 1.0, daylight);
        // Held back near night, where a little of the bright dusk shows at once.
        let night = 1.0 - smoothstep(0.0, 0.5, daylight).powf(1.7);
        Self {
            noon,
            dusk: 1.0 - noon - night,
            night,
        }
    }
}

/// The approved sky at the horizon, in the middle and overhead, away from the sun and on its side.
const HORIZON_AWAY: ByHour = by_hour(
    [0.6352, 1.0543, 1.4219],
    [0.6940, 0.3439, 0.3166],
    [0.0311, 0.0519, 0.1115],
);
const HORIZON_SUNWARD: ByHour = by_hour(
    [1.2314, 1.6046, 1.7680],
    [2.0481, 0.7890, 0.2331],
    [0.0545, 0.0856, 0.1611],
);
const MIDDLE_AWAY: ByHour = by_hour(
    [0.1383, 0.3921, 0.7382],
    [0.2042, 0.1861, 0.3930],
    [0.0093, 0.0168, 0.0489],
);
const MIDDLE_SUNWARD: ByHour = by_hour(
    [0.2196, 0.5335, 0.8915],
    [0.6618, 0.2600, 0.2476],
    [0.0146, 0.0273, 0.0719],
);
const ZENITH_AWAY: ByHour = by_hour(
    [0.0346, 0.1438, 0.3603],
    [0.0266, 0.0443, 0.1305],
    [0.0026, 0.0045, 0.0143],
);
const ZENITH_SUNWARD: ByHour = by_hour(
    [0.0417, 0.1656, 0.4027],
    [0.0553, 0.0733, 0.1942],
    [0.0032, 0.0057, 0.0175],
);
/// The storm's overcast at the horizon, on both sides, and overhead.
const STORM_AWAY: ByHour = by_hour(
    [0.3664, 0.4510, 0.5367],
    [0.1108, 0.1214, 0.1604],
    [0.0081, 0.0137, 0.0291],
);
const STORM_SUNWARD: ByHour = by_hour(
    [0.4374, 0.5179, 0.5955],
    [0.3123, 0.1728, 0.1306],
    [0.0098, 0.0168, 0.0350],
);
const STORM_ABOVE: ByHour = by_hour(
    [0.0537, 0.0758, 0.1047],
    [0.0194, 0.0251, 0.0418],
    [0.0020, 0.0032, 0.0071],
);

/// The dark below the horizon, which shows through the gaps of the sea, in fair weather and storm.
const DEEP: ByHour = by_hour(
    [0.012, 0.026, 0.060],
    [0.008, 0.012, 0.022],
    [0.0016, 0.0028, 0.0070],
);
const STORM_DEEP: ByHour = by_hour(
    [0.0050, 0.0110, 0.0270],
    [0.0030, 0.0056, 0.0130],
    [0.0012, 0.0024, 0.0062],
);

/// The light round the sun, or the moon by night, and its disc.
const HALO: ByHour = by_hour([0.5, 0.48, 0.40], [1.3, 0.62, 0.22], [0.030, 0.042, 0.070]);
const DISC: ByHour = by_hour([9.0, 8.5, 7.5], [7.0, 3.9, 1.6], [0.9, 1.0, 1.15]);
/// The sines of the heights at which the sun is gone and at which it stands whole.
const SUNK: f32 = -0.06;
const RISEN: f32 = 0.02;

/// The light in the highest cloud.
const VEIL: ByHour = by_hour([2.3, 2.5, 2.7], [1.5, 0.80, 0.50], [0.045, 0.060, 0.095]);
/// How bright the stars and the Scar are at night.
const STARS: f32 = 0.75;
const SCAR: f32 = 0.8;

/// How much of the storm's overcast stands in the clear sky's place.
pub(super) fn overcast_share(storm: Storm) -> f32 {
    smoothstep(0.05, 0.85, storm.share())
}

/// The strength of the light in the sky: the sun's fades out between dusk and night, and the moon's
/// comes only then, since one light stands for both.
fn sun_or_moon_share(daylight: f32) -> f32 {
    if daylight >= 0.25 {
        smoothstep(0.25, 0.5, daylight).powi(2)
    } else {
        1.0 - smoothstep(0.0, 0.25, daylight)
    }
}

// ---- The uniform -----------------------------------------------------------------------------

/// Keep in step with `struct PlainSky` in `home_clear_sky.wesl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PlainSkyUniform {
    horizon_away: Vec4,
    horizon_sunward: Vec4,
    middle_away: Vec4,
    middle_sunward: Vec4,
    zenith_away: Vec4,
    zenith_sunward: Vec4,
    storm_away: Vec4,
    storm_sunward: Vec4,
    storm_above: Vec4,
}

impl PlainSkyUniform {
    pub(super) fn at(daylight: f32) -> Self {
        let colour = |by_hour: &ByHour| by_hour.at(daylight).extend(0.0);
        Self {
            horizon_away: colour(&HORIZON_AWAY),
            horizon_sunward: colour(&HORIZON_SUNWARD),
            middle_away: colour(&MIDDLE_AWAY),
            middle_sunward: colour(&MIDDLE_SUNWARD),
            zenith_away: colour(&ZENITH_AWAY),
            zenith_sunward: colour(&ZENITH_SUNWARD),
            storm_away: colour(&STORM_AWAY),
            storm_sunward: colour(&STORM_SUNWARD),
            storm_above: colour(&STORM_ABOVE),
        }
    }
}

/// Keep in step with `struct ClearSky` in `home_clear_sky.wesl`, which says what each field holds.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub(in super::super) struct ClearSkyUniform {
    sun: Vec4,
    plain: PlainSkyUniform,
    halo_rgb: Vec4,
    disc_rgb: Vec4,
    veil_rgb: Vec4,
    deep_rgb: Vec4,
    night: Vec4,
    land_rgb: Vec4,
    air: Vec4,
}

/// Metres of air too clear to take anything of a colour.
const CLEAR_AIR_M: f32 = 1.0e30;

impl ClearSkyUniform {
    /// The sky of an hour in a storm, with its one light toward `to_sun`, over land as it is painted.
    pub(super) fn at(to_sun: Vec3, daylight: f32, storm: Storm) -> Self {
        let up = sun_or_moon_share(daylight) * smoothstep(SUNK, RISEN, to_sun.y);
        let deep = DEEP
            .at(daylight)
            .lerp(STORM_DEEP.at(daylight), smoothstep(0.0, 0.9, storm.share()));
        let stars = STARS * HourShares::at(daylight).night.powi(2);
        let scar = SCAR * (1.0 - daylight);
        Self {
            sun: to_sun.extend(overcast_share(storm)),
            plain: PlainSkyUniform::at(daylight),
            halo_rgb: (HALO.at(daylight) * up).extend(0.0),
            disc_rgb: (DISC.at(daylight) * up).extend(0.0),
            veil_rgb: VEIL.at(daylight).extend(0.0),
            deep_rgb: deep.extend(0.0),
            night: Vec4::new(stars, scar, 0.0, 0.0),
            ..Self::default()
        }
        .over_painted_land()
    }

    /// This sky over land that gets `light` times a fair noon's, seen through air that takes 63
    /// percent of a colour in `haze_m` metres. `closed` is how closed the upper cloud is.
    pub(super) fn over_land(self, light: Vec3, haze_m: f32, closed: f32) -> Self {
        Self {
            land_rgb: light.extend(0.0),
            air: Vec4::new(haze_m, closed, 0.0, 0.0),
            ..self
        }
    }

    /// This sky over land that stays as it is painted.
    pub(super) fn over_painted_land(self) -> Self {
        self.over_land(Vec3::ONE, CLEAR_AIR_M, 0.0)
    }
}

// ---- The card --------------------------------------------------------------------------------

/// Where the clear sky's card stands.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ClearSkyCard {
    #[default]
    BehindThePaintedSky,
    BeforeThePaintedSky,
}

impl ClearSkyCard {
    /// The place on the backdrop, whose own z axis points at the camera.
    fn place(self) -> Transform {
        Transform::from_xyz(
            0.0,
            0.0,
            match self {
                Self::BehindThePaintedSky => -CARD_STEP_M,
                Self::BeforeThePaintedSky => CARD_STEP_M,
            },
        )
    }
}

fn clear_material(sky: ClearSkyUniform, shader: Option<Handle<Shader>>) -> SkyMaterial {
    SkyMaterial {
        clear_sky: sky,
        clear_sky_shader: shader,
        ..SkyMaterial::new(LayerKind::Clear)
    }
}

/// Whether the picture has still to wait for the clear sky: a camera carries a cloud sea that can be
/// drawn, and the painted sky stands in for it. A sea that has failed is not waited for.
pub(in super::super) fn clear_sky_pending(world: &mut World) -> bool {
    let shows = |card: &ClearSkyCard| *card == ClearSkyCard::BeforeThePaintedSky;
    if world.query::<&ClearSkyCard>().iter(world).any(shows) {
        return false;
    }
    let mut seas = world.query::<&CloudSea>();
    let server = world.resource::<AssetServer>();
    seas.iter(world)
        .any(|sea| sea.can_be_drawn(server) && !world.resource::<HeldSea>().has_failed())
}

type ClearSkyCards<'w, 's> =
    Query<'w, 's, (Entity, &'static MeshMaterial3d<SkyMaterial>), With<ClearSkyCard>>;

/// Keeps one card with the hour's sky on the backdrop while a camera carries the cloud sea, and
/// takes it off when none does.
fn hang_the_clear_sky(
    mut commands: Commands,
    seas: Query<&CloudSea>,
    backdrops: Query<(Entity, &Mesh3d), With<StormBackdrop>>,
    cards: ClearSkyCards,
    server: Res<AssetServer>,
    shaders: Option<Res<Assets<Shader>>>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    let Some(sky) = seas.iter().next().map(CloudSea::clear_sky) else {
        for (card, _) in &cards {
            commands.entity(card).despawn();
        }
        return;
    };
    if let Some((_, handle)) = cards.iter().next() {
        if let Some(mut material) = materials.get_mut(&handle.0)
            && material.clear_sky != sky
        {
            material.clear_sky = sky;
        }
        return;
    }
    for (backdrop, card) in &backdrops {
        // A headless app has no shaders to load.
        let shader = shaders.as_ref().map(|_| server.load(CLEAR_SKY_SHADER));
        commands.spawn((
            Name::new("Clear sky"),
            ClearSkyCard::default(),
            ClearSkyCard::default().place(),
            card.clone(),
            MeshMaterial3d(materials.add(clear_material(sky, shader))),
            NotShadowCaster,
            ChildOf(backdrop),
            Pickable::IGNORE,
        ));
    }
}

/// Brings the clear sky before the painted one while the sea is drawn, and hides the painted cloud
/// planes for as long.
pub(super) fn show_the_clear_sky(
    drawn: Res<SeaDrawn>,
    mut cards: Query<(&mut ClearSkyCard, &mut Transform)>,
    mut planes: Query<&mut Visibility, With<CloudPlane>>,
) {
    let (wanted_card, wanted_planes) = if drawn.0 && !cards.is_empty() {
        (ClearSkyCard::BeforeThePaintedSky, Visibility::Hidden)
    } else {
        (ClearSkyCard::BehindThePaintedSky, Visibility::Inherited)
    };
    for (mut card, mut place) in &mut cards {
        if card.set_if_neq(wanted_card) {
            *place = wanted_card.place();
        }
    }
    for mut plane in &mut planes {
        plane.set_if_neq(wanted_planes);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::sea::tests::{asset, rust_fields, shader_fields},
        *,
    };

    const HOURS: [f32; 7] = [0.0, 0.1, 0.25, 0.4, 0.5, 0.75, 1.0];
    const STORMS: [f32; 3] = [0.0, 0.5, 1.0];
    const HIGH_SUN: Vec3 = Vec3::new(0.6, 0.7, 0.38);

    fn shader() -> String {
        std::fs::read_to_string(asset(CLEAR_SKY_SHADER)).expect("the shader file")
    }

    fn at(daylight: f32, storm: f32) -> ClearSkyUniform {
        ClearSkyUniform::at(HIGH_SUN, daylight, Storm::at(storm))
    }

    fn assert_rgb(found: Vec4, expected: [f32; 3], what: &str) {
        let expected = Vec3::from_array(expected);
        assert!(
            found.truncate().abs_diff_eq(expected, 2.0e-5),
            "{what}: {found} is not {expected}"
        );
    }

    #[test]
    fn the_uniform_has_the_shaders_fields_in_the_shaders_order() {
        let sky = at(1.0, 0.0);
        assert_eq!(rust_fields(&sky), shader_fields(&shader(), "ClearSky"));
        assert_eq!(
            rust_fields(&sky.plain),
            shader_fields(&shader(), "PlainSky")
        );
    }

    #[test]
    fn the_dark_below_is_that_of_the_approved_pictures() {
        // Printed by the study's own code at noon, in half a storm at dusk and in a full one at night.
        for (daylight, storm, deep) in [
            (1.0, 0.0, [0.012, 0.026, 0.06]),
            (0.5, 0.5, [0.00509, 0.00827, 0.01675]),
            (0.0, 1.0, [0.0012, 0.0024, 0.0062]),
        ] {
            assert_rgb(at(daylight, storm).deep_rgb, deep, "deep");
        }
    }

    #[test]
    fn the_sun_the_moon_and_the_stars_keep_their_hours() {
        let [night, dusk, noon] = [0.0, 0.5, 1.0].map(|daylight| at(daylight, 0.0));
        assert_rgb(noon.disc_rgb, [9.0, 8.5, 7.5], "the sun at noon");
        assert_rgb(dusk.disc_rgb, [7.0, 3.9, 1.6], "the sun at dusk");
        assert_rgb(night.disc_rgb, [0.9, 1.0, 1.15], "the moon");
        assert_eq!([noon.night, dusk.night].map(|stars| stars.x), [0.0, 0.0]);
        assert_eq!(night.night, Vec4::new(STARS, SCAR, 0.0, 0.0));
        // One light stands for both, so the sun is gone before the moon comes.
        assert_rgb(at(0.25, 0.0).disc_rgb, [0.0; 3], "between the two");
    }

    #[test]
    fn nothing_shines_from_below_the_horizon() {
        for daylight in HOURS {
            let to_sun = Vec3::new(0.8, SUNK, 0.6);
            let sky = ClearSkyUniform::at(to_sun, daylight, Storm::default());
            assert_eq!([sky.disc_rgb, sky.halo_rgb], [Vec4::ZERO; 2], "{daylight}");
        }
    }

    #[test]
    fn the_haze_is_never_black() {
        for daylight in HOURS {
            let plain = PlainSkyUniform::at(daylight);
            for colour in [
                plain.horizon_away,
                plain.horizon_sunward,
                plain.storm_away,
                plain.storm_sunward,
                plain.storm_above,
            ] {
                let least = colour.truncate().min_element();
                assert!(least > 0.0015, "{colour} at daylight {daylight}");
            }
        }
    }

    /// `tools/test_bake_cloud_sea.py` runs both shaders and compares the colours.
    #[test]
    fn the_sea_fades_into_the_skys_own_gradient() {
        let sea = std::fs::read_to_string(asset(super::super::SEA_SHADER)).expect("the sea");
        assert!(sea.contains("plain_sky(ray.direction, sea.sun, sea.plain)"));
        assert!(!sea.contains("struct PlainSky"), "a second copy");
    }

    #[test]
    fn nothing_jumps_through_the_day_and_into_the_storm() {
        const STEPS: u16 = 400;
        let share = |step: u16| f32::from(step) / f32::from(STEPS);
        let colours = |sky: ClearSkyUniform| {
            [
                sky.plain.horizon_sunward,
                sky.plain.zenith_away,
                sky.halo_rgb,
                sky.veil_rgb,
                sky.deep_rgb,
                sky.night,
            ]
        };
        let assert_near = |before: ClearSkyUniform, after: ClearSkyUniform| {
            for (before, after) in colours(before).into_iter().zip(colours(after)) {
                let moved = (after - before).abs().max_element();
                assert!(moved < 0.03, "{before} jumps to {after}");
            }
            assert!((after.sun.w - before.sun.w).abs() < 0.01);
        };
        for step in 1..=STEPS {
            for storm in STORMS {
                assert_near(at(share(step - 1), storm), at(share(step), storm));
            }
            for daylight in HOURS {
                assert_near(at(daylight, share(step - 1)), at(daylight, share(step)));
            }
        }
    }
}
