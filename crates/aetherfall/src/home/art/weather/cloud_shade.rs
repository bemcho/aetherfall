//! The shade of drifting clouds over the city at Clouds Ultra (owner, 23/12/2026). `spells.rs` says
//! which weather a day has; this gives live Home's sun a tiled pattern that dims it under the clouds.
//!
//! - **Only the direct sun.** The fill light stays the fair hour's, in the shade too. Raised to keep a
//!   covered city bright it washed out every roof and tree (pictures of 23/12/2026).
//! - **The same clouds grow** from half to wide: one number lifts the threshold of the pattern.
//! - **The wind** is the cloud sea's ([`SeaMotion`]), which Pause, Settings and Reduce Motion hold.
//! - **By night** no shade drifts. The moon is dimmed evenly ([`Moonlight`]).
//! - **Cost.** The clouds' heights are computed once. The picture is written anew only while the
//!   weather or the evening changes, and a sunny day has none.

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    light::DirectionalLightTexture,
    math::DVec2,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use super::{smoothstep, spells::CityClouds};

/// Half the side of the pattern's tile on the ground, in metres: as Bevy scales a sun's pattern.
const HALF_TILE_M: f32 = 900.0;
/// The pattern's texels a side: one is 7 m, less than the soft edge of a cloud.
const TILE_PX: u32 = 256;
/// The share of the sun that the thickest cloud takes.
const DEEPEST: f32 = 0.85;
/// How far the threshold of wide clouds lies below that of half. For a city of 450 m radius, and over
/// the whole drift, half clouds then shade 50 percent of it and wide ones 80, and three times in four
/// a sunlit patch is left.
const WIDER: f32 = 0.25;
/// The heights between which a cloud's edge goes from clear to thick.
const EDGE: [f32; 2] = [-0.22, 0.24];
/// The share of the ground that half and wide clouds shade.
const SHADED: [f32; 2] = [0.5, 0.8];

/// The share of the moon's light that comes through the clouds, 1 by day and on a clear night.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(in crate::home) struct Moonlight(pub(in crate::home) f32);

impl Default for Moonlight {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Moonlight {
    /// What `clouds` leave of it at an hour of `daylight` (0 at night to 1 by day).
    pub(super) fn under(clouds: CityClouds, daylight: f32) -> Self {
        let shaded = SHADED[0] + (SHADED[1] - SHADED[0]) * clouds.width;
        Self(1.0 - DEEPEST * shaded * clouds.strength * (1.0 - daylight))
    }
}

/// The pattern at one moment, in the steps its picture can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shade {
    strength: u8,
    width: u8,
}

impl Shade {
    /// The drifting shade of `clouds`, or `None` where there is none to see.
    pub(super) fn of(clouds: CityClouds, daylight: f32) -> Option<Self> {
        let step = |share: f32| (share * f32::from(u8::MAX)).round() as u8;
        let strength = step(clouds.strength * daylight);
        (strength > 0).then_some(Self {
            strength,
            width: step(clouds.width),
        })
    }
}

/// The clouds' heights over the tile, from which every shade is cut.
#[derive(Resource)]
pub(super) struct CloudHeights(Vec<f32>);

impl FromWorld for CloudHeights {
    fn from_world(_: &mut World) -> Self {
        let place =
            |texel: u32| UVec2::new(texel % TILE_PX, texel / TILE_PX).as_vec2() / TILE_PX as f32;
        Self((0..TILE_PX * TILE_PX).map(place).map(height).collect())
    }
}

impl CloudHeights {
    /// What the clouds let through, a byte a texel: 255 in a gap.
    fn let_through(&self, shade: Shade) -> Vec<u8> {
        let share = |step: u8| f32::from(step) / f32::from(u8::MAX);
        let (depth, wider) = (DEEPEST * share(shade.strength), WIDER * share(shade.width));
        self.0
            .iter()
            .map(|height| {
                let cloud = smoothstep(EDGE[0], EDGE[1], height + wider);
                ((1.0 - depth * cloud) * 255.0).round() as u8
            })
            .collect()
    }

    pub(super) fn picture(&self, shade: Shade) -> Image {
        let mut picture = Image::new(
            Extent3d {
                width: TILE_PX,
                height: TILE_PX,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            self.let_through(shade),
            TextureFormat::R8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        picture.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            ..ImageSamplerDescriptor::linear()
        });
        picture
    }
}

/// The picture a sun wears, and what it shows.
#[derive(Component)]
pub(super) struct WornShade {
    shows: Shade,
    picture: Handle<Image>,
}

/// Puts `shade` on a sun that wears `worn`, or takes it off. The picture is made anew only for a
/// shade of another strength or width.
pub(super) fn dress(
    sun: &mut EntityCommands,
    worn: Option<&mut WornShade>,
    shade: Option<Shade>,
    heights: &CloudHeights,
    images: &mut Assets<Image>,
) {
    match (worn, shade) {
        (None, None) => {}
        (Some(_), None) => {
            sun.remove::<(WornShade, DirectionalLightTexture)>();
        }
        (Some(worn), Some(shade)) if worn.shows == shade => {}
        (Some(worn), Some(shade)) => {
            worn.shows = shade;
            images
                .insert(&worn.picture, heights.picture(shade))
                .expect("a picture that the sun holds is still there");
        }
        (None, Some(shows)) => {
            let picture = images.add(heights.picture(shows));
            sun.insert((
                DirectionalLightTexture {
                    image: picture.clone(),
                    tiled: true,
                },
                WornShade { shows, picture },
            ));
        }
    }
}

/// Moves a sun so that its pattern lies `drift_m` to the east and south. A sun lights everything alike
/// from any place, so nothing else changes.
pub(super) fn drift(sun: &mut Transform, drift_m: DVec2) {
    let on_the_tile = drift_m.rem_euclid(DVec2::splat(2.0 * f64::from(HALF_TILE_M)));
    let place = on_the_tile.as_vec2();
    sun.translation = Vec3::new(place.x, 0.0, place.y);
    sun.scale = Vec3::splat(HALF_TILE_M);
}

// ---- The clouds' shape -------------------------------------------------------------------------

/// How high the clouds stand at a place of the tile (0 to 1), about -0.9 to 0.9.
fn height(place: Vec2) -> f32 {
    // Bent a little, so that no cloud shows the lattice it comes from.
    let bend = Vec2::new(tiled_noise(place, 5, 11), tiled_noise(place, 5, 12));
    let place = (place + 0.05 * bend).rem_euclid(Vec2::ONE);
    [(1.0, 4), (0.5, 8), (0.28, 16), (0.15, 32)]
        .into_iter()
        .zip(1..)
        .map(|((share, cells), seed)| share * tiled_noise(place, cells, seed))
        .sum()
}

/// Gradient noise of `cells` lattice cells a side, about -0.7 to 0.7, which meets itself at the tile's
/// edges.
fn tiled_noise(place: Vec2, cells: u32, seed: u32) -> f32 {
    let scaled = place * cells as f32;
    let cell = scaled.floor();
    let way = scaled - cell;
    let eased = way * way * way * (way * (way * 6.0 - 15.0) + 10.0);
    let corner = |x: u32, y: u32| {
        let (column, row) = ((cell.x as u32 + x) % cells, (cell.y as u32 + y) % cells);
        slope(column + 57 * row + 1_013 * seed).dot(way - Vec2::new(x as f32, y as f32))
    };
    let near = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * eased.x;
    let far = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * eased.x;
    near + (far - near) * eased.y
}

/// A direction by chance, the same for the same corner.
fn slope(corner: u32) -> Vec2 {
    let mixed = corner.wrapping_mul(0x9E37_79B1);
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85EB_CA77);
    let turn = ((mixed ^ (mixed >> 13)) & 0xFFFF) as f32 / 65_536.0;
    Vec2::from_angle(turn * std::f32::consts::TAU)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: f32 = 1.0;
    const NIGHT: f32 = 0.0;
    const HALF: CityClouds = CityClouds {
        strength: 1.0,
        width: 0.0,
    };
    const WIDE: CityClouds = CityClouds {
        strength: 1.0,
        width: 1.0,
    };

    fn heights() -> CloudHeights {
        CloudHeights::from_world(&mut World::new())
    }

    fn let_through(clouds: CityClouds) -> Vec<u8> {
        heights().let_through(Shade::of(clouds, NOON).expect("a shade by day"))
    }

    /// The share of the ground that the clouds shade, a thin edge for as much as it takes.
    fn shaded(clouds: CityClouds) -> f32 {
        let texels = let_through(clouds);
        let taken = |light: &u8| (1.0 - f32::from(*light) / 255.0) / DEEPEST;
        texels.iter().map(taken).sum::<f32>() / texels.len() as f32
    }

    #[test]
    fn half_clouds_shade_half_the_ground_and_wide_ones_most_of_it() {
        for (clouds, share) in [HALF, WIDE].into_iter().zip(SHADED) {
            let shaded = shaded(clouds);
            assert!((shaded - share).abs() < 0.02, "{clouds:?} shade {shaded}");
        }
    }

    #[test]
    fn wide_clouds_are_the_half_ones_grown() {
        let (half, wide) = (let_through(HALF), let_through(WIDE));
        assert!(wide.iter().zip(&half).all(|(wide, half)| wide <= half));
    }

    #[test]
    fn a_gap_has_the_whole_sun_and_the_thickest_cloud_leaves_a_share() {
        for clouds in [HALF, WIDE] {
            let texels = let_through(clouds);
            assert_eq!(texels.iter().max(), Some(&255));
            let darkest = f32::from(*texels.iter().min().unwrap()) / 255.0;
            assert!((darkest - (1.0 - DEEPEST)).abs() < 0.01, "{darkest}");
        }
    }

    #[test]
    fn the_pattern_meets_itself_at_the_tiles_edges() {
        const JUST_INSIDE: f32 = 1.0 - 1.0e-4;
        for step in 0..64 {
            let along = step as f32 / 64.0;
            for (one, other) in [
                (Vec2::new(0.0, along), Vec2::new(JUST_INSIDE, along)),
                (Vec2::new(along, 0.0), Vec2::new(along, JUST_INSIDE)),
            ] {
                let step = (height(one) - height(other)).abs();
                assert!(step < 0.02, "{one} and {other}: {step}");
            }
        }
    }

    #[test]
    fn a_sunny_day_and_the_night_have_no_drifting_shade() {
        assert_eq!(Shade::of(CityClouds::NONE, NOON), None);
        assert_eq!(Shade::of(WIDE, NIGHT), None);
    }

    #[test]
    fn clouds_dim_the_moon_and_never_the_day() {
        assert_eq!(Moonlight::under(WIDE, NOON), Moonlight(1.0));
        assert_eq!(Moonlight::under(CityClouds::NONE, NIGHT), Moonlight(1.0));
        let [half, wide] = [HALF, WIDE].map(|clouds| Moonlight::under(clouds, NIGHT).0);
        assert!(0.0 < wide && wide < half && half < 1.0, "{wide}, {half}");
    }
}
