//! How far apart two icons look: the silhouette they do not share and the colour they show where
//! both stand (ADD L851's distinctness measure; M19 plan Task 10).
//!
//! Floats appear only in the sRGB to Oklab conversion. They come from `libm`, and each pixel's
//! difference is rounded to a whole number at once, so a distance is the same on every machine.

use crate::render::Image;

const BYTES_PER_PIXEL: usize = 4;
/// A pixel is part of the silhouette from half opacity on: the resampled edge of a token is a
/// blend of its colour and nothing.
const OPAQUE_FROM: u8 = 128;
const PER_MILLE: u64 = 1_000;
const BYTE_MAX: f64 = 255.0;
const MILLI: f64 = 1_000.0;

/// The sRGB transfer curve: a straight line below the knee, a power above it.
const SRGB_KNEE: f64 = 0.04045;
const SRGB_LINEAR_SLOPE: f64 = 12.92;
const SRGB_OFFSET: f64 = 0.055;
const SRGB_SCALE: f64 = 1.055;
const SRGB_EXPONENT: f64 = 2.4;

/// Oklab, as its author Björn Ottosson defines it: linear sRGB to cone responses, a cube root,
/// then the lightness and the two colour axes.
const LINEAR_TO_CONE: [[f64; 3]; 3] = [
    [0.412_221_470_8, 0.536_332_536_3, 0.051_445_992_9],
    [0.211_903_498_2, 0.680_699_545_1, 0.107_396_956_6],
    [0.088_302_461_9, 0.281_718_837_6, 0.629_978_700_5],
];
const CONE_TO_LAB: [[f64; 3]; 3] = [
    [0.210_454_255_3, 0.793_617_785_0, -0.004_072_046_8],
    [1.977_998_495_1, -2.428_592_205_0, 0.450_593_709_9],
    [0.025_904_037_1, 0.782_771_766_2, -0.808_675_766_0],
];

type Pixel = [u8; BYTES_PER_PIXEL];
type Lab = [f64; 3];

/// ADD L851: silhouette plus Oklab. Nothing is judged here; Task 11's protocol sets the
/// threshold from the judges' answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Distance {
    /// The share, per-mille, of pixels that are opaque in exactly one of the two images.
    pub silhouette_pm: u32,
    /// The mean Oklab ΔE, in thousandths, over the pixels opaque in both; 0 when there are none.
    pub colour_milli: u32,
    pub total_milli: u32,
}

/// The distance between two images of one size.
pub fn distance(a: &Image, b: &Image) -> Distance {
    assert!(
        (a.width, a.height) == (b.width, b.height) && a.width > 0 && a.height > 0,
        "distance compares two non-empty images of one size"
    );
    let (mut in_one, mut in_both, mut colour_sum) = (0_u64, 0_u64, 0_u64);
    for (pixel_a, pixel_b) in pixels(a).zip(pixels(b)) {
        match (is_opaque(pixel_a), is_opaque(pixel_b)) {
            (true, true) => {
                in_both += 1;
                colour_sum += delta_e_milli(pixel_a, pixel_b);
            }
            (false, false) => {}
            _ => in_one += 1,
        }
    }
    let pixel_count = u64::from(a.width) * u64::from(a.height);
    let silhouette_pm = narrow(in_one * PER_MILLE / pixel_count);
    // With no pixel in both there is nothing to compare, so no colour difference.
    let colour_milli = narrow(colour_sum.checked_div(in_both).unwrap_or(0));
    Distance {
        silhouette_pm,
        colour_milli,
        total_milli: silhouette_pm + colour_milli,
    }
}

fn narrow(value: u64) -> u32 {
    u32::try_from(value).expect("a per-mille share or a mean difference fits 32 bits")
}

fn pixels(image: &Image) -> impl Iterator<Item = Pixel> + '_ {
    image.rgba.as_chunks::<BYTES_PER_PIXEL>().0.iter().copied()
}

fn is_opaque([_, _, _, alpha]: Pixel) -> bool {
    alpha >= OPAQUE_FROM
}

/// The Euclidean distance of two colours in Oklab, in thousandths, rounded.
fn delta_e_milli(a: Pixel, b: Pixel) -> u64 {
    let (lab_a, lab_b) = (oklab(a), oklab(b));
    let apart: Lab = std::array::from_fn(|axis| lab_a[axis] - lab_b[axis]);
    let length = libm::sqrt(dot(apart, apart));
    libm::round(length * MILLI) as u64
}

fn oklab([red, green, blue, _]: Pixel) -> Lab {
    let linear_rgb = [linear(red), linear(green), linear(blue)];
    let cone = LINEAR_TO_CONE.map(|row| libm::cbrt(dot(row, linear_rgb)));
    CONE_TO_LAB.map(|row| dot(row, cone))
}

fn linear(byte: u8) -> f64 {
    let level = f64::from(byte) / BYTE_MAX;
    if level <= SRGB_KNEE {
        level / SRGB_LINEAR_SLOPE
    } else {
        libm::pow((level + SRGB_OFFSET) / SRGB_SCALE, SRGB_EXPONENT)
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Pixel = [255, 255, 255, 255];
    const BLACK: Pixel = [0, 0, 0, 255];
    const NOTHING: Pixel = [0, 0, 0, 0];

    fn solid(pixel: Pixel) -> Image {
        let (width, height) = (4, 4);
        Image {
            width,
            height,
            rgba: pixel.repeat((width * height) as usize),
        }
    }

    #[test]
    fn an_image_is_at_distance_zero_from_itself_and_a_blank_one_is_far() {
        let token = solid(WHITE);
        let none = Distance {
            silhouette_pm: 0,
            colour_milli: 0,
            total_milli: 0,
        };
        assert_eq!(distance(&token, &token), none);
        let blank = Distance {
            silhouette_pm: 1_000,
            colour_milli: 0,
            total_milli: 1_000,
        };
        assert_eq!(distance(&token, &solid(NOTHING)), blank);
    }

    #[test]
    fn black_against_white_is_one_oklab_unit() {
        let apart = distance(&solid(BLACK), &solid(WHITE));
        assert_eq!(apart.colour_milli, 1_000);
        assert_eq!(apart.silhouette_pm, 0);
    }

    #[test]
    #[should_panic(expected = "one size")]
    fn images_of_two_sizes_are_refused() {
        let small = Image {
            width: 1,
            height: 1,
            rgba: WHITE.to_vec(),
        };
        distance(&small, &solid(WHITE));
    }
}
