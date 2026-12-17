//! The CPU view of a Tally: the icon's oblique render, the grey print preview and the
//! resampling the contact sheet needs (ADD 5.7, 5.8; M19 plan D12, D13, Task 9).
//!
//! Every raster column is drawn on its own screen column from the back row to the front, so a
//! nearer sample paints over a farther one. Floats appear only in the camera and the shading;
//! they come from `libm` and become whole rows and bytes at once. Renders are not pinned by hash.

use crate::data::{BandedSurface, MaterialRules, Rgb, StepA, Surface, ViewRules};
use crate::height::{HalfInfo, Tally};
use crate::outline;
use crate::raster::{Half, HeightField, Region};
use crate::spec::TallyKind;
use af_cards::use_row::Field;

pub(crate) const BYTES_PER_PIXEL: usize = 4;
pub(crate) const OPAQUE: u8 = u8::MAX;
const TRANSPARENT: Pixel = [0; BYTES_PER_PIXEL];
const PER_MILLE: f64 = 1_000.0;
const BYTE_MAX: f64 = 255.0;
const NO_GLOW: Rgb = (0, 0, 0);
/// A riser's wall faces the front, which is −y (plan D1).
const FRONT_WALL_NORMAL: Vec3 = [0.0, -1.0, 0.0];
const HALF_LISTED: &str = "a Tally lists the field of every half its crown shows";

type Vec3 = [f64; 3];
pub(crate) type Pixel = [u8; BYTES_PER_PIXEL];

/// Straight (not premultiplied) 8-bit RGBA, row by row from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// How a Tally is coloured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The materials of ADD 5.7.
    Screen,
    /// One matte grey and no glow (ADD L779): what a printer will give.
    PrintPreview,
}

impl Image {
    fn pixel(&self, col: usize, row: usize) -> Pixel {
        let at = (row * self.width as usize + col) * BYTES_PER_PIXEL;
        as_pixel(&self.rgba[at..at + BYTES_PER_PIXEL])
    }

    pub(crate) fn pixels(&self) -> impl Iterator<Item = Pixel> + '_ {
        self.rgba.as_chunks::<BYTES_PER_PIXEL>().0.iter().copied()
    }
}

fn as_pixel(bytes: &[u8]) -> Pixel {
    bytes.try_into().expect("a pixel is four bytes")
}

/// The Tally in the icon's view on a transparent background: the raster and a margin round it.
pub fn render(tally: &Tally, look: Look, data: &StepA) -> Image {
    Scene::new(tally, look, data).paint().into_image()
}

/// The image as `px` by `px` pixels, each the area average (box filter) of the source it covers.
/// Colour is averaged by alpha, so a pixel on the silhouette keeps the colour of what is there.
pub fn resample(image: &Image, px: u32) -> Image {
    assert!(px > 0, "a resampled image has at least one pixel");
    let across = coverage(image.width, px);
    let down = coverage(image.height, px);
    let mut rgba = Vec::with_capacity(px as usize * px as usize * BYTES_PER_PIXEL);
    for rows in &down {
        for columns in &across {
            rgba.extend(box_average(image, columns, rows));
        }
    }
    Image {
        width: px,
        height: px,
        rgba,
    }
}

/// The image laid over a solid colour: every pixel opaque.
pub fn over_background(image: &Image, rgb: Rgb) -> Image {
    let (red_behind, green_behind, blue_behind) = rgb;
    let rgba = image
        .pixels()
        .flat_map(|[red, green, blue, alpha]| {
            [
                blend(red, red_behind, alpha),
                blend(green, green_behind, alpha),
                blend(blue, blue_behind, alpha),
                OPAQUE,
            ]
        })
        .collect();
    Image {
        width: image.width,
        height: image.height,
        rgba,
    }
}

/// `over` at opacity `alpha` on `under`, rounded.
fn blend(over: u8, under: u8, alpha: u8) -> u8 {
    let (over, under, alpha) = (u32::from(over), u32::from(under), u32::from(alpha));
    let full = u32::from(OPAQUE);
    let mixed = (over * alpha + under * (full - alpha) + full / 2) / full;
    u8::try_from(mixed).expect("a rounded weighted mean of two bytes is a byte")
}

/// For each of `to` destination pixels along an axis of `from` source pixels: the source pixels
/// it overlaps and by how much. Lengths are in units of `1/to` of a source pixel, so a
/// destination pixel is `from` long and every overlap is a whole number.
fn coverage(from: u32, to: u32) -> Vec<Vec<(usize, u64)>> {
    let (from, to) = (u64::from(from), u64::from(to));
    (0..to)
        .map(|destination| {
            let start = destination * from;
            let end = start + from;
            (start / to..=(end - 1) / to)
                .map(|source| {
                    let overlap = end.min((source + 1) * to) - start.max(source * to);
                    (source as usize, overlap)
                })
                .collect()
        })
        .collect()
}

/// The mean of the pixels under one destination pixel, weighted by overlap and by alpha: the
/// colour is the mean of what is there, the alpha is how much of the pixel is covered.
fn box_average(image: &Image, columns: &[(usize, u64)], rows: &[(usize, u64)]) -> Pixel {
    let mut area = 0;
    let mut alpha_sum = 0;
    let mut colour_sums = [0_u64; 3];
    for &(row, row_weight) in rows {
        for &(col, col_weight) in columns {
            let weight = row_weight * col_weight;
            let [red, green, blue, alpha] = image.pixel(col, row);
            let covered = weight * u64::from(alpha);
            area += weight;
            alpha_sum += covered;
            for (sum, channel) in colour_sums.iter_mut().zip([red, green, blue]) {
                *sum += covered * u64::from(channel);
            }
        }
    }
    let [red, green, blue] = colour_sums.map(|sum| mean_byte(sum, alpha_sum));
    [red, green, blue, mean_byte(alpha_sum, area)]
}

/// `sum / count` to the nearest whole byte; 0 when there is nothing to average.
fn mean_byte(sum: u64, count: u64) -> u8 {
    if count == 0 {
        return 0;
    }
    u8::try_from((2 * sum + count) / (2 * count)).expect("a rounded mean of bytes is a byte")
}

/// One render: the terrain, the camera, the lights and the colours it is drawn with.
struct Scene<'a> {
    terrain: Terrain<'a>,
    projection: Projection,
    lights: Lights,
    palette: Palette<'a>,
}

impl<'a> Scene<'a> {
    fn new(tally: &'a Tally, look: Look, data: &'a StepA) -> Scene<'a> {
        let projection = Projection::new(&tally.raster, data);
        Scene {
            terrain: Terrain::new(&tally.raster, data),
            lights: Lights::new(&data.view, &projection),
            palette: Palette::new(tally, look, &data.materials),
            projection,
        }
    }

    fn paint(&self) -> Canvas {
        let field = self.terrain.field;
        let mut canvas = self.projection.blank_canvas();
        for row in 0..field.height {
            for col in 0..field.width {
                self.paint_sample(&mut canvas, col, row);
            }
        }
        canvas
    }

    /// One sample: its top shaded by the surface normal, then the wall below it down to the
    /// table, shaded as a front wall. The table itself is not drawn.
    fn paint_sample(&self, canvas: &mut Canvas, col: u32, row: u32) {
        let field = self.terrain.field;
        let region = field.region[field.index(col, row)];
        let Some(material) = self.palette.material(region) else {
            return;
        };
        let z_samples = self.terrain.height_in_samples(col, row);
        let (top, foot) = self.projection.span(row, z_samples);
        let screen_col = self.projection.screen_column(col);
        let top_normal = self.terrain.normal(col, row);
        let roof = self.fragment(region, top_normal, &material);
        canvas.put(screen_col, top, roof);
        let wall = self.fragment(region, FRONT_WALL_NORMAL, &material);
        for screen_row in top + 1..=foot {
            canvas.put(screen_col, screen_row, wall);
        }
    }

    fn fragment(&self, region: Region, normal: Vec3, material: &Material) -> Fragment {
        Fragment {
            region,
            normal,
            rgb: self.lights.shade(normal, material),
        }
    }
}

/// What one pixel shows: its colour, and what it is the colour of.
#[derive(Clone, Copy)]
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "the tests read what a pixel shows")
)]
struct Fragment {
    region: Region,
    normal: Vec3,
    rgb: Rgb,
}

/// The pixels of a render, each the nearest fragment painted there, or none.
struct Canvas {
    width: u32,
    height: u32,
    fragments: Vec<Option<Fragment>>,
}

impl Canvas {
    fn blank(width: u32, height: u32) -> Canvas {
        Canvas {
            width,
            height,
            fragments: vec![None; width as usize * height as usize],
        }
    }

    /// Paints over what is there; a pixel outside the canvas is not painted.
    fn put(&mut self, x: u32, y: i32, fragment: Fragment) {
        let inside = x < self.width && (0..self.height as i32).contains(&y);
        if inside {
            let at = y as usize * self.width as usize + x as usize;
            self.fragments[at] = Some(fragment);
        }
    }

    fn into_image(self) -> Image {
        let rgba = self
            .fragments
            .iter()
            .flat_map(|fragment| match fragment {
                Some(fragment) => opaque(fragment.rgb),
                None => TRANSPARENT,
            })
            .collect();
        Image {
            width: self.width,
            height: self.height,
            rgba,
        }
    }
}

fn opaque((red, green, blue): Rgb) -> Pixel {
    [red, green, blue, OPAQUE]
}

/// The raster as a surface: heights in samples, and the slope between neighbouring samples.
struct Terrain<'a> {
    field: &'a HeightField,
    samples_per_unit: f64,
}

impl<'a> Terrain<'a> {
    fn new(field: &'a HeightField, data: &StepA) -> Terrain<'a> {
        let unit_um = f64::from(data.filters.round_to_um);
        Terrain {
            field,
            samples_per_unit: unit_um / f64::from(data.size.raster_step_um),
        }
    }

    fn height_in_samples(&self, col: u32, row: u32) -> f64 {
        f64::from(self.field.z[self.field.index(col, row)]) * self.samples_per_unit
    }

    /// The unit normal from central differences of the height, one-sided at the border. Rows run
    /// from the back, so the row before `row` is the one behind it.
    fn normal(&self, col: u32, row: u32) -> Vec3 {
        let (west, east) = neighbours(col, self.field.width);
        let (back, front) = neighbours(row, self.field.height);
        let rise_east = self.height_in_samples(east, row) - self.height_in_samples(west, row);
        let rise_back = self.height_in_samples(col, back) - self.height_in_samples(col, front);
        let slope_east = rise_east / f64::from(east - west);
        let slope_back = rise_back / f64::from(front - back);
        normalised([-slope_east, -slope_back, 1.0])
    }
}

/// The samples either side of `at` in a line of `length`, or `at` itself at an end.
fn neighbours(at: u32, length: u32) -> (u32, u32) {
    (at.saturating_sub(1), (at + 1).min(length - 1))
}

/// The orthographic camera of plan D13: in front of the Tally, looking down at the elevation.
/// Screen x is the column plus the margin; screen height is `y sin e + z cos e` in samples.
struct Projection {
    sin_elevation: f64,
    cos_elevation: f64,
    margin: u32,
    raster_rows: u32,
    image_width: u32,
    image_height: u32,
}

impl Projection {
    fn new(field: &HeightField, data: &StepA) -> Projection {
        let elevation = outline::rad(data.view.elevation_mdeg);
        let margin = u32::try_from(data.view.margin_um / data.size.raster_step_um)
            .expect("the margin is not negative");
        Projection {
            sin_elevation: libm::sin(elevation),
            cos_elevation: libm::cos(elevation),
            margin,
            raster_rows: field.height,
            image_width: field.width + 2 * margin,
            image_height: field.height + 2 * margin,
        }
    }

    fn blank_canvas(&self) -> Canvas {
        Canvas::blank(self.image_width, self.image_height)
    }

    fn screen_column(&self, col: u32) -> u32 {
        col + self.margin
    }

    /// The direction from the table to the camera.
    fn towards_viewer(&self) -> Vec3 {
        [0.0, -self.cos_elevation, self.sin_elevation]
    }

    /// The screen rows of a sample's top and of its foot on the table, `z_samples` below the top.
    /// Row 0 of the raster is the back, so `y` is the distance from the middle toward the back
    /// (plan D1).
    fn span(&self, row: u32, z_samples: f64) -> (i32, i32) {
        let y_samples = f64::from(self.raster_rows - 1) / 2.0 - f64::from(row);
        let foot = y_samples * self.sin_elevation;
        let top = foot + z_samples * self.cos_elevation;
        (self.screen_row(top), self.screen_row(foot))
    }

    /// Screen height 0 is the middle row of the image; up the screen is up.
    fn screen_row(&self, height: f64) -> i32 {
        libm::round(f64::from(self.image_height) / 2.0 - height) as i32
    }
}

/// The key and fill lights and the shading weights of plan D13.
struct Lights {
    key: Vec3,
    fill: Vec3,
    /// Halfway between the key light and the camera, where the highlight peaks.
    halfway: Vec3,
    ambient: f64,
    key_weight: f64,
    fill_weight: f64,
    shininess: f64,
}

impl Lights {
    fn new(view: &ViewRules, projection: &Projection) -> Lights {
        let key = direction(view.key_azimuth_mdeg, view.key_elevation_mdeg);
        let fill = direction(view.fill_azimuth_mdeg, view.fill_elevation_mdeg);
        Lights {
            key,
            fill,
            halfway: normalised(added(key, projection.towards_viewer())),
            ambient: share(view.ambient_pm),
            key_weight: share(view.key_pm),
            fill_weight: share(view.fill_pm),
            shininess: f64::from(view.shininess),
        }
    }

    /// The base colour times the light, plus the highlight and what the material gives off.
    fn shade(&self, normal: Vec3, material: &Material) -> Rgb {
        let surface = &material.surface;
        let light = self.diffuse(normal);
        let highlight = BYTE_MAX * self.specular(normal, surface);
        let base = channels(surface.rgb);
        let tint = highlight_tint(surface);
        let glow = channels(material.emissive);
        to_rgb(std::array::from_fn(|channel| {
            base[channel] * light + highlight * tint[channel] + glow[channel]
        }))
    }

    /// Ambient light, and each light as far as the surface faces it.
    fn diffuse(&self, normal: Vec3) -> f64 {
        self.ambient
            + self.key_weight * dot(normal, self.key).max(0.0)
            + self.fill_weight * dot(normal, self.fill).max(0.0)
    }

    /// The share of the key light's highlight, `1 − roughness` at its peak.
    fn specular(&self, normal: Vec3, surface: &Surface) -> f64 {
        if dot(normal, self.key) <= 0.0 {
            return 0.0;
        }
        let aligned = dot(normal, self.halfway).max(0.0);
        let gloss = 1.0 - share(surface.roughness_pm);
        gloss * libm::pow(aligned, self.shininess)
    }
}

/// The unit vector toward a light: the azimuth counter-clockwise from the viewer's right, the
/// elevation above the table.
fn direction(azimuth_mdeg: i32, elevation_mdeg: i32) -> Vec3 {
    let (azimuth, elevation) = (outline::rad(azimuth_mdeg), outline::rad(elevation_mdeg));
    let level = libm::cos(elevation);
    [
        level * libm::cos(azimuth),
        level * libm::sin(azimuth),
        libm::sin(elevation),
    ]
}

fn added(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|axis| a[axis] + b[axis])
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalised(vector: Vec3) -> Vec3 {
    let length = libm::sqrt(dot(vector, vector));
    vector.map(|axis| axis / length)
}

fn share(per_mille: i32) -> f64 {
    f64::from(per_mille) / PER_MILLE
}

fn channels((red, green, blue): Rgb) -> [f64; 3] {
    [red, green, blue].map(f64::from)
}

/// Each channel rounded at once to a byte.
fn to_rgb([red, green, blue]: [f64; 3]) -> Rgb {
    let byte = |channel: f64| libm::round(channel.clamp(0.0, BYTE_MAX)) as u8;
    (byte(red), byte(green), byte(blue))
}

/// A metal's highlight takes its base colour; any other highlight is white.
fn highlight_tint(surface: &Surface) -> [f64; 3] {
    let metallic = share(surface.metallic_pm);
    let tinted = |base: f64| (1.0 - metallic) + metallic * base / BYTE_MAX;
    channels(surface.rgb).map(tinted)
}

/// The colour turned by `turn_mdeg` about the grey axis of RGB space, which leaves greys alone.
fn rotate_hue(rgb: Rgb, turn_mdeg: i32) -> Rgb {
    let angle = outline::rad(turn_mdeg);
    let (cos, sin) = (libm::cos(angle), libm::sin(angle));
    let third = (1.0 - cos) / 3.0;
    let skew = libm::sqrt(1.0 / 3.0) * sin;
    let [red, green, blue] = channels(rgb);
    to_rgb([
        red * (cos + third) + green * (third - skew) + blue * (third + skew),
        red * (third + skew) + green * (cos + third) + blue * (third - skew),
        red * (third - skew) + green * (third + skew) + blue * (cos + third),
    ])
}

/// The hue step ι7 turns the crown from −6° to +6° in eight steps (plan D12).
fn hue_shift_mdeg(hue_step: u8, rules: &MaterialRules) -> i32 {
    let last_step = rules.hue_steps.max(2) as i32 - 1;
    let max_mdeg = rules.hue_max_mdeg;
    i32::from(hue_step) * 2 * max_mdeg / last_step - max_mdeg
}

/// What a sample is made of: its surface, and the light it gives off itself.
struct Material {
    surface: Surface,
    emissive: Rgb,
}

impl Material {
    fn without_glow(surface: Surface) -> Material {
        Material {
            surface,
            emissive: NO_GLOW,
        }
    }
}

/// The colours of one Tally: by region and kind (ADD 5.7), or the one grey of the print preview.
struct Palette<'a> {
    look: Look,
    kind: TallyKind,
    halves: &'a [HalfInfo],
    hue_shift_mdeg: i32,
    materials: &'a MaterialRules,
}

impl<'a> Palette<'a> {
    fn new(tally: &'a Tally, look: Look, materials: &'a MaterialRules) -> Palette<'a> {
        Palette {
            look,
            kind: tally.kind,
            halves: &tally.halves,
            hue_shift_mdeg: hue_shift_mdeg(tally.hue_step, materials),
            materials,
        }
    }

    /// `None` for the table, which is not drawn.
    fn material(&self, region: Region) -> Option<Material> {
        match self.look {
            Look::Screen => self.screen_material(region),
            Look::PrintPreview => match region {
                Region::Outside => None,
                _ => Some(Material::without_glow(self.materials.print.clone())),
            },
        }
    }

    fn screen_material(&self, region: Region) -> Option<Material> {
        let plinth = &self.materials.plinth;
        let drawn = |surface: Surface| Some(Material::without_glow(surface));
        match region {
            Region::Outside => None,
            Region::Step if self.kind == TallyKind::Story => drawn(plinth.story_step.clone()),
            Region::EdgeGlow if self.kind == TallyKind::Story => drawn(self.inlay_surface()),
            Region::Tread | Region::Step | Region::Seat => drawn(self.plinth_surface().clone()),
            Region::EdgeGlow => Some(Material {
                surface: self.plinth_surface().clone(),
                emissive: plinth.edge_glow,
            }),
            Region::Inlay => drawn(self.inlay_surface()),
            Region::Seam | Region::Key => drawn(plinth.braid_seam_key.clone()),
            Region::Crown { half, high } => Some(self.crown_material(half, high)),
        }
    }

    fn plinth_surface(&self) -> &Surface {
        let plinth = &self.materials.plinth;
        match self.kind {
            TallyKind::Real => &plinth.real,
            TallyKind::Relic => &plinth.relic,
            TallyKind::Story => &plinth.story,
            TallyKind::Braid => &plinth.braid,
        }
    }

    /// Inlays are paint, not metal: the inlay's colour on the plinth's roughness.
    fn inlay_surface(&self) -> Surface {
        let inlay = &self.materials.inlay;
        let rgb = match self.kind {
            TallyKind::Real | TallyKind::Braid => inlay.real_braid,
            TallyKind::Relic => inlay.relic,
            TallyKind::Story => inlay.story,
        };
        Surface {
            rgb,
            metallic_pm: 0,
            roughness_pm: self.plinth_surface().roughness_pm,
        }
    }

    /// The crown takes its field's material, turned in hue by the casting. A COM gap, where the
    /// pattern is low, glows lamp white.
    fn crown_material(&self, half: Half, high: bool) -> Material {
        let crown = &self.materials.crown;
        let (surface, emissive) = match self.field_of(half) {
            Field::ENG => (crown.eng.clone(), NO_GLOW),
            Field::MAT => (crown.mat.clone(), NO_GLOW),
            Field::PHY => (crown.phy.clone(), NO_GLOW),
            Field::COM => {
                let gap = if high {
                    NO_GLOW
                } else {
                    crown.com.gap_emissive
                };
                (crown.com.surface.clone(), gap)
            }
            Field::BIO => (crown.bio.clone(), NO_GLOW),
            Field::PLA => (banded_surface(&crown.pla, high), NO_GLOW),
        };
        Material {
            surface: self.turned(surface),
            emissive,
        }
    }

    /// A Braid's left half shows its stem's field and the right half its graft's (Task 8); any
    /// other Tally has one half.
    fn field_of(&self, half: Half) -> Field {
        let index = match half {
            Half::Whole | Half::Left => 0,
            Half::Right => 1,
        };
        self.halves.get(index).expect(HALF_LISTED).field
    }

    fn turned(&self, surface: Surface) -> Surface {
        Surface {
            rgb: rotate_hue(surface.rgb, self.hue_shift_mdeg),
            ..surface
        }
    }
}

/// Banded stone: the darker tone where the pattern is low, the lighter where it is high.
fn banded_surface(pla: &BandedSurface, high: bool) -> Surface {
    Surface {
        rgb: pla.tones[usize::from(high)],
        metallic_pm: 0,
        roughness_pm: pla.roughness_pm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Glyphs;
    use crate::height::build_tally;
    use crate::spec::TallySpec;
    use crate::testkit::{cast_for, owner};
    use af_cards::use_row::Area;
    use std::f64::consts::FRAC_1_SQRT_2;

    const CARD: &str = "test:render-card";
    /// "facing up (normal z > 0.99)".
    const FACING_UP: f64 = 0.99;
    /// "each channel within 15%".
    const TONE_TOLERANCE: f64 = 0.15;
    /// "sharp brightness drops (> 20%)".
    const SHARP_DROP_PERCENT: u32 = 20;
    /// "within 2, per channel".
    const MEAN_TOLERANCE: f64 = 2.0;
    /// The plinth colour of each kind, as the plan's test states it.
    const PLINTH_TONES: [(TallyKind, Rgb); 3] = [
        (TallyKind::Real, (230, 225, 214)),
        (TallyKind::Relic, (46, 52, 64)),
        (TallyKind::Braid, (156, 122, 60)),
    ];

    fn tally_of(field: Field, tier: u8, kind: TallyKind) -> Tally {
        let spec = TallySpec {
            card_id: CARD.to_string(),
            kind,
            field,
            tier,
            primary_k: 3,
            second_k: Some(2),
            areas: Some([Area::War, Area::Science, Area::Planet]),
            braid: None,
        };
        build_tally(
            &spec,
            &cast_for(CARD),
            &owner(),
            &StepA::builtin(),
            &Glyphs::builtin(),
        )
    }

    /// A PHY tier 2 Tally of the kind. A Braid is built in Task 8; its plinth tone needs only the
    /// kind and a tread, so it is a Real Tally's raster under the Braid's kind.
    fn plinth_tally_of(kind: TallyKind) -> Tally {
        match kind {
            TallyKind::Braid => Tally {
                kind,
                ..tally_of(Field::PHY, 2, TallyKind::Real)
            },
            _ => tally_of(Field::PHY, 2, kind),
        }
    }

    /// A Tally with no raster to speak of, for what only the palette reads.
    fn bare_tally(kind: TallyKind, fields: &[Field]) -> Tally {
        let halves = fields.iter().map(|&field| HalfInfo {
            field,
            count_shown: true,
        });
        Tally {
            raster: HeightField::new(1, 1),
            kind,
            halves: halves.collect(),
            hue_step: 5,
            serial: String::new(),
        }
    }

    fn crown(half: Half, high: bool) -> Region {
        Region::Crown { half, high }
    }

    fn render_of(tally: &Tally, look: Look) -> Image {
        render(tally, look, &StepA::builtin())
    }

    /// The light on a surface that faces straight up: ambient plus each light at its elevation.
    fn light_on_a_flat_top(view: &ViewRules) -> f64 {
        let at_elevation = |elevation_mdeg: i32| libm::sin(outline::rad(elevation_mdeg));
        share(view.ambient_pm)
            + share(view.key_pm) * at_elevation(view.key_elevation_mdeg)
            + share(view.fill_pm) * at_elevation(view.fill_elevation_mdeg)
    }

    /// The mean colour of the tread pixels that face up.
    fn mean_up_facing_tread(tally: &Tally) -> [f64; 3] {
        let canvas = Scene::new(tally, Look::Screen, &StepA::builtin()).paint();
        let tread: Vec<Rgb> = canvas
            .fragments
            .iter()
            .flatten()
            .filter(|fragment| fragment.region == Region::Tread && fragment.normal[2] > FACING_UP)
            .map(|fragment| fragment.rgb)
            .collect();
        assert!(!tread.is_empty(), "no tread pixel faces up");
        let mean = |pick: fn(&Rgb) -> u8| {
            let sum: f64 = tread.iter().map(|rgb| f64::from(pick(rgb))).sum();
            sum / tread.len() as f64
        };
        [mean(|rgb| rgb.0), mean(|rgb| rgb.1), mean(|rgb| rgb.2)]
    }

    /// How many times the brightness falls by more than 20% from one opaque pixel to the next
    /// going up the screen column through the centre, from the front edge.
    fn drops_up_the_centre_column(image: &Image) -> usize {
        let column = image.width as usize / 2;
        let brightness = |pixel: Pixel| pixel[..3].iter().map(|&c| u32::from(c)).sum::<u32>();
        let lit: Vec<u32> = (0..image.height as usize)
            .rev()
            .map(|row| image.pixel(column, row))
            .filter(|pixel| pixel[3] == OPAQUE)
            .map(brightness)
            .collect();
        let falls = |pair: &[u32]| pair[1] * 100 < pair[0] * (100 - SHARP_DROP_PERCENT);
        lit.windows(2).filter(|&pair| falls(pair)).count()
    }

    /// The mean colour of an image, each pixel weighted by its alpha.
    fn mean_colour(image: &Image) -> [f64; 3] {
        let mut weighted = [0.0; 3];
        let mut covered = 0.0;
        for [red, green, blue, alpha] in image.pixels() {
            let alpha = f64::from(alpha);
            covered += alpha;
            for (sum, channel) in weighted.iter_mut().zip([red, green, blue]) {
                *sum += alpha * f64::from(channel);
            }
        }
        weighted.map(|sum| sum / covered)
    }

    fn image_of(width: u32, height: u32, pixels: &[Pixel]) -> Image {
        Image {
            width,
            height,
            rgba: pixels.concat(),
        }
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    fn opaque_pixels(image: &Image) -> impl Iterator<Item = Pixel> + '_ {
        image.pixels().filter(|pixel| pixel[3] == OPAQUE)
    }

    fn is_grey([red, green, blue, _]: Pixel) -> bool {
        red == green && green == blue
    }

    fn colour_of(palette: &Palette, region: Region) -> Rgb {
        palette.material(region).unwrap().surface.rgb
    }

    #[test]
    fn the_render_is_520_square_with_a_transparent_background() {
        let image = render_of(&tally_of(Field::PHY, 2, TallyKind::Real), Look::Screen);
        assert_eq!((image.width, image.height), (520, 520));
        assert_eq!(image.rgba.len(), 520 * 520 * BYTES_PER_PIXEL);
        assert_eq!(image.pixel(0, 0)[3], 0);
        assert_eq!(image.pixel(260, 260)[3], 255);
    }

    #[test]
    fn plinth_tones_follow_the_kind() {
        let light = light_on_a_flat_top(&StepA::builtin().view);
        for (kind, tone) in PLINTH_TONES {
            let mean = mean_up_facing_tread(&plinth_tally_of(kind));
            for (found, material) in mean.into_iter().zip(channels(tone)) {
                let expected = material * light;
                let off = (found - expected).abs() / expected;
                assert!(off <= TONE_TOLERANCE, "{kind:?}: {found} vs {expected}");
            }
        }
    }

    #[test]
    fn the_print_preview_is_one_grey_and_keeps_the_shape() {
        let tally = tally_of(Field::COM, 3, TallyKind::Real);
        let screen = render_of(&tally, Look::Screen);
        let print = render_of(&tally, Look::PrintPreview);
        let alphas = |image: &Image| image.pixels().map(|pixel| pixel[3]).collect::<Vec<_>>();
        assert_eq!(alphas(&print), alphas(&screen));
        assert!(opaque_pixels(&print).all(is_grey));
        // The grey is a finding only if the screen render has colour to lose.
        assert!(opaque_pixels(&screen).any(|pixel| !is_grey(pixel)));
    }

    #[test]
    fn a_higher_tier_shows_more_step_edges_on_the_centre_column() {
        for tier in [2, 3, 4] {
            let tally = tally_of(Field::PHY, tier, TallyKind::Real);
            let drops = drops_up_the_centre_column(&render_of(&tally, Look::Screen));
            assert!(drops >= usize::from(tier), "tier {tier}: {drops} drops");
        }
    }

    #[test]
    fn resampling_keeps_the_mean_colour() {
        let full = render_of(&tally_of(Field::PHY, 2, TallyKind::Real), Look::Screen);
        let small = resample(&full, 64);
        assert_eq!((small.width, small.height), (64, 64));
        let (full_mean, small_mean) = (mean_colour(&full), mean_colour(&small));
        for (kept, original) in small_mean.into_iter().zip(full_mean) {
            let off = (kept - original).abs();
            assert!(off <= MEAN_TOLERANCE, "{kept} against {original}");
        }
    }

    #[test]
    fn a_resampled_pixel_averages_its_sources_by_alpha() {
        let pixels = [
            [200, 0, 0, 255],
            [0, 0, 0, 0],
            [100, 0, 0, 255],
            [100, 0, 0, 255],
        ];
        let image = image_of(2, 2, &pixels);
        // Alpha 765 / 4 = 191.25; red 102,000 / 765 = 133.3, the empty pixel not counting.
        assert_eq!(resample(&image, 1).rgba, [133, 0, 0, 191]);
    }

    #[test]
    fn resampling_to_the_same_size_changes_nothing() {
        let pixels = [
            [9, 8, 7, 255],
            [1, 2, 3, 128],
            [250, 0, 50, 255],
            [0, 99, 0, 200],
        ];
        let image = image_of(2, 2, &pixels);
        assert_eq!(resample(&image, 2), image);
    }

    #[test]
    fn the_background_fills_the_gaps_and_shows_through_a_faint_pixel() {
        let pixels = [[200, 100, 0, 255], [0, 0, 0, 0], [200, 100, 0, 128]];
        let image = image_of(3, 1, &pixels);
        let flat = over_background(&image, (10, 20, 30));
        // Alpha 128 mixes 128/255 of the colour: red (25,600 + 1,270) / 255 = 105.4.
        let expected = [200, 100, 0, 255, 10, 20, 30, 255, 105, 60, 15, 255];
        assert_eq!(flat.rgba, expected);
    }

    #[test]
    fn the_view_keeps_the_plan_weights_margin_and_elevation() {
        let view = StepA::builtin().view;
        let weights = (view.ambient_pm, view.key_pm, view.fill_pm);
        assert_eq!(weights, (200, 800, 300));
        assert_eq!((view.margin_um, view.elevation_mdeg), (1_000, 55_000));
    }

    #[test]
    fn the_camera_lifts_a_sample_by_cos_55_per_sample_of_height_and_a_row_by_sin_55() {
        let projection = Projection::new(&HeightField::new(500, 500), &StepA::builtin());
        let image_size = (projection.image_width, projection.image_height);
        assert_eq!(image_size, (520, 520));
        assert_eq!(projection.screen_column(0), 10);
        // The back row stands 249.5 · sin 55° = 204.4 samples above the middle, the front below.
        assert_eq!(projection.span(0, 0.0), (56, 56));
        assert_eq!(projection.span(499, 0.0), (464, 464));
        // 100 samples of height rise 100 · cos 55° = 57.4 rows.
        let (top, foot) = projection.span(499, 100.0);
        assert_eq!(foot - top, 57);
    }

    fn slope_normal(height_at: fn(u32, u32) -> i32) -> Vec3 {
        let mut field = HeightField::new(3, 3);
        for row in 0..3 {
            for col in 0..3 {
                let at = field.index(col, row);
                field.z[at] = height_at(col, row);
            }
        }
        Terrain::new(&field, &StepA::builtin()).normal(1, 1)
    }

    #[test]
    fn a_slope_rising_to_the_east_faces_west_and_one_rising_to_the_back_faces_the_front() {
        // 10 units of 10 µm are one sample of height per sample of run: 45°.
        let east = slope_normal(|col, _| col as i32 * 10);
        let facing_west = [-FRAC_1_SQRT_2, 0.0, FRAC_1_SQRT_2];
        assert!(close(east, facing_west), "{east:?}");
        let back = slope_normal(|_, row| (2 - row as i32) * 10);
        let facing_front = [0.0, -FRAC_1_SQRT_2, FRAC_1_SQRT_2];
        assert!(close(back, facing_front), "{back:?}");
    }

    #[test]
    fn a_riser_wall_gets_the_ambient_light_alone() {
        let data = StepA::builtin();
        let projection = Projection::new(&HeightField::new(500, 500), &data);
        let lights = Lights::new(&data.view, &projection);
        let light = lights.diffuse(FRONT_WALL_NORMAL);
        assert!((light - lights.ambient).abs() < 1e-9, "{light}");
    }

    #[test]
    fn the_hue_step_turns_the_crown_from_minus_6_to_plus_6_degrees() {
        let rules = StepA::builtin().materials;
        assert_eq!(hue_shift_mdeg(0, &rules), -6_000);
        assert_eq!(hue_shift_mdeg(7, &rules), 6_000);
    }

    #[test]
    fn turning_the_hue_leaves_a_grey_grey_and_a_zero_turn_alone() {
        assert_eq!(rotate_hue((154, 154, 154), 6_000), (154, 154, 154));
        assert_eq!(rotate_hue((201, 138, 43), 0), (201, 138, 43));
        assert_ne!(rotate_hue((201, 138, 43), 6_000), (201, 138, 43));
    }

    #[test]
    fn a_real_tally_is_stone_with_a_steel_half_and_a_com_half_that_glows_in_its_gaps() {
        let data = StepA::builtin();
        let materials = &data.materials;
        let tally = bare_tally(TallyKind::Real, &[Field::ENG, Field::COM]);
        let palette = Palette::new(&tally, Look::Screen, materials);
        let surface_of = |region| palette.material(region).unwrap().surface;
        assert_eq!(surface_of(Region::Tread), materials.plinth.real);
        let inlay = colour_of(&palette, Region::Inlay);
        assert_eq!(inlay, materials.inlay.real_braid);
        assert_eq!(surface_of(Region::Seam), materials.plinth.braid_seam_key);
        let steel = rotate_hue(materials.crown.eng.rgb, palette.hue_shift_mdeg);
        assert_eq!(colour_of(&palette, crown(Half::Left, true)), steel);
        let gap = palette.material(crown(Half::Right, false)).unwrap();
        let cell = palette.material(crown(Half::Right, true)).unwrap();
        assert_eq!(gap.emissive, materials.crown.com.gap_emissive);
        assert_eq!(cell.emissive, NO_GLOW);
        assert!(palette.material(Region::Outside).is_none());
    }

    #[test]
    fn a_relic_glows_blue_at_its_edge_and_banded_stone_has_two_tones() {
        let data = StepA::builtin();
        let materials = &data.materials;
        let tally = bare_tally(TallyKind::Relic, &[Field::PLA]);
        let palette = Palette::new(&tally, Look::Screen, materials);
        let edge = palette.material(Region::EdgeGlow).unwrap();
        assert_eq!(edge.surface, materials.plinth.relic);
        assert_eq!(edge.emissive, materials.plinth.edge_glow);
        let inlay = colour_of(&palette, Region::Inlay);
        assert_eq!(inlay, materials.inlay.relic);
        let [low, high] = materials.crown.pla.tones;
        let low_tone = colour_of(&palette, crown(Half::Whole, false));
        let high_tone = colour_of(&palette, crown(Half::Whole, true));
        assert_eq!(low_tone, rotate_hue(low, palette.hue_shift_mdeg));
        assert_eq!(high_tone, rotate_hue(high, palette.hue_shift_mdeg));
    }

    #[test]
    fn story_has_a_yellow_tread_grey_steps_and_black_edge_and_inlay() {
        let data = StepA::builtin();
        let story = bare_tally(TallyKind::Story, &[Field::PLA]);
        let relic = bare_tally(TallyKind::Relic, &[Field::PLA]);
        let story = Palette::new(&story, Look::Screen, &data.materials);
        let relic = Palette::new(&relic, Look::Screen, &data.materials);
        for (region, rgb) in [
            (Region::Tread, (255, 208, 32)),
            (Region::Step, (70, 72, 78)),
            (Region::EdgeGlow, (22, 22, 26)),
            (Region::Inlay, (22, 22, 26)),
        ] {
            let material = story.material(region).unwrap();
            assert_eq!(material.surface.rgb, rgb);
            assert_eq!(material.surface.metallic_pm, 0);
            assert_eq!(material.emissive, NO_GLOW);
            assert_ne!(material.surface, relic.material(region).unwrap().surface);
        }
        assert_eq!(
            story.material(Region::Seat).unwrap().surface,
            story.material(Region::Tread).unwrap().surface
        );
    }

    #[test]
    fn the_print_preview_gives_every_drawn_region_the_one_grey_and_no_glow() {
        let data = StepA::builtin();
        let materials = &data.materials;
        let tally = bare_tally(TallyKind::Braid, &[Field::COM, Field::BIO]);
        let palette = Palette::new(&tally, Look::PrintPreview, materials);
        let regions = [
            Region::Tread,
            Region::Seat,
            Region::Inlay,
            Region::Key,
            Region::EdgeGlow,
            crown(Half::Right, false),
        ];
        for region in regions {
            let material = palette.material(region).unwrap();
            assert_eq!(material.surface, materials.print, "{region:?}");
            assert_eq!(material.emissive, NO_GLOW, "{region:?}");
        }
        assert!(palette.material(Region::Outside).is_none());
    }
}
