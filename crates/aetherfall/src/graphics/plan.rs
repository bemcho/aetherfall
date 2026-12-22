//! What a 3D camera carries of the graphics components, decided from its view, the antialiasing
//! choice and what the Home modules need of it. No Bevy world: [`plan`] is a table.

use bevy::render::view::Msaa;

use super::antialiasing::Antialiasing;

/// The picture a camera draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    Battle,
    /// Live Home without the look.
    LiveHome,
    /// The look's own statement: the Home camera that carries it, in Rock City and in live Home.
    RockCity,
}

/// What the Home modules need of their camera, besides the look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Needs {
    /// The sky's soft cloud contact reads the depth prepass.
    pub(super) sky_depth: bool,
    /// The weather pass composites onto an HDR target and marches against the depth prepass.
    pub(super) weather_pass: bool,
}

/// Which graphics components a camera carries. The default is a camera as Bevy makes it: MSAA 4x
/// and nothing else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CameraPlan {
    pub(super) msaa: Msaa,
    pub(super) hdr: bool,
    pub(super) depth_prepass: bool,
    pub(super) normal_prepass: bool,
    pub(super) motion_prepass: bool,
    pub(super) bloom: bool,
    pub(super) ssao: bool,
    pub(super) smaa: bool,
    /// Temporal antialiasing, with the jitter and the texture mip bias it needs.
    pub(super) taa: bool,
}

/// The antialiasing choice counts only for a camera with the look.
pub(super) fn plan(view: View, antialiasing: Antialiasing, needs: Needs) -> CameraPlan {
    match view {
        View::Battle => CameraPlan::default(),
        View::LiveHome => live_home(needs),
        View::RockCity => rock_city(antialiasing),
    }
}

/// Live Home without the look draws as Bevy does, plus what the sky and the weather pass read.
fn live_home(needs: Needs) -> CameraPlan {
    CameraPlan {
        hdr: needs.weather_pass,
        depth_prepass: needs.sky_depth || needs.weather_pass,
        ..CameraPlan::default()
    }
}

/// The look's whole frame, which already holds what the sky and the weather pass need. SSAO does
/// not work with MSAA, so SMAA or TAA draws the edges.
fn rock_city(antialiasing: Antialiasing) -> CameraPlan {
    let look = CameraPlan {
        msaa: Msaa::Off,
        hdr: true,
        depth_prepass: true,
        normal_prepass: true,
        bloom: true,
        ssao: true,
        ..CameraPlan::default()
    };
    match antialiasing {
        Antialiasing::Smaa => CameraPlan { smaa: true, ..look },
        // TAA finds each pixel's place in the last frame from its motion vector.
        Antialiasing::Taa => CameraPlan {
            motion_prepass: true,
            taa: true,
            ..look
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTHING: Needs = Needs {
        sky_depth: false,
        weather_pass: false,
    };
    const SKY: Needs = Needs {
        sky_depth: true,
        weather_pass: false,
    };
    const WEATHER: Needs = Needs {
        sky_depth: false,
        weather_pass: true,
    };
    const SKY_AND_WEATHER: Needs = Needs {
        sky_depth: true,
        weather_pass: true,
    };

    #[test]
    fn every_view_and_antialiasing_with_every_combination_of_needs_gets_its_row() {
        let plain = CameraPlan {
            msaa: Msaa::Sample4,
            hdr: false,
            depth_prepass: false,
            normal_prepass: false,
            motion_prepass: false,
            bloom: false,
            ssao: false,
            smaa: false,
            taa: false,
        };
        let depth = CameraPlan {
            depth_prepass: true,
            ..plain
        };
        let hdr_and_depth = CameraPlan { hdr: true, ..depth };
        let city_with_smaa = CameraPlan {
            msaa: Msaa::Off,
            hdr: true,
            depth_prepass: true,
            normal_prepass: true,
            motion_prepass: false,
            bloom: true,
            ssao: true,
            smaa: true,
            taa: false,
        };
        let city_with_taa = CameraPlan {
            motion_prepass: true,
            smaa: false,
            taa: true,
            ..city_with_smaa
        };
        let table = [
            (View::Battle, NOTHING, plain, plain),
            (View::Battle, SKY, plain, plain),
            (View::Battle, WEATHER, plain, plain),
            (View::Battle, SKY_AND_WEATHER, plain, plain),
            (View::LiveHome, NOTHING, plain, plain),
            (View::LiveHome, SKY, depth, depth),
            (View::LiveHome, WEATHER, hdr_and_depth, hdr_and_depth),
            (
                View::LiveHome,
                SKY_AND_WEATHER,
                hdr_and_depth,
                hdr_and_depth,
            ),
            (View::RockCity, NOTHING, city_with_smaa, city_with_taa),
            (View::RockCity, SKY, city_with_smaa, city_with_taa),
            (View::RockCity, WEATHER, city_with_smaa, city_with_taa),
            (
                View::RockCity,
                SKY_AND_WEATHER,
                city_with_smaa,
                city_with_taa,
            ),
        ];

        for (view, needs, under_smaa, under_taa) in table {
            assert_eq!(
                plan(view, Antialiasing::Smaa, needs),
                under_smaa,
                "{view:?} with SMAA and {needs:?}"
            );
            assert_eq!(
                plan(view, Antialiasing::Taa, needs),
                under_taa,
                "{view:?} with TAA and {needs:?}"
            );
        }
    }
}
