//! What a 3D camera carries of the graphics components, decided from its view and from what the
//! Home modules need of it. No Bevy world: [`plan`] is a table.

use bevy::render::view::Msaa;

/// The picture a camera draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    Battle,
    LiveHome,
    /// The look's own statement: the Home camera that carries it.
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
    pub(super) bloom: bool,
    pub(super) ssao: bool,
    pub(super) smaa: bool,
}

pub(super) fn plan(view: View, needs: Needs) -> CameraPlan {
    match view {
        View::Battle => CameraPlan::default(),
        View::LiveHome => live_home(needs),
        View::RockCity => rock_city(),
    }
}

/// Live Home draws as Bevy does, plus what the sky and the weather pass read.
fn live_home(needs: Needs) -> CameraPlan {
    CameraPlan {
        hdr: needs.weather_pass,
        depth_prepass: needs.sky_depth || needs.weather_pass,
        ..CameraPlan::default()
    }
}

/// The look's whole frame, which already holds what the sky and the weather pass need. SSAO does
/// not work with MSAA, so SMAA draws the edges.
fn rock_city() -> CameraPlan {
    CameraPlan {
        msaa: Msaa::Off,
        hdr: true,
        depth_prepass: true,
        normal_prepass: true,
        bloom: true,
        ssao: true,
        smaa: true,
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
    fn every_view_with_every_combination_of_needs_gets_its_row() {
        let plain = CameraPlan {
            msaa: Msaa::Sample4,
            hdr: false,
            depth_prepass: false,
            normal_prepass: false,
            bloom: false,
            ssao: false,
            smaa: false,
        };
        let depth = CameraPlan {
            depth_prepass: true,
            ..plain
        };
        let hdr_and_depth = CameraPlan { hdr: true, ..depth };
        let city = CameraPlan {
            msaa: Msaa::Off,
            hdr: true,
            depth_prepass: true,
            normal_prepass: true,
            bloom: true,
            ssao: true,
            smaa: true,
        };
        let table = [
            (View::Battle, NOTHING, plain),
            (View::Battle, SKY, plain),
            (View::Battle, WEATHER, plain),
            (View::Battle, SKY_AND_WEATHER, plain),
            (View::LiveHome, NOTHING, plain),
            (View::LiveHome, SKY, depth),
            (View::LiveHome, WEATHER, hdr_and_depth),
            (View::LiveHome, SKY_AND_WEATHER, hdr_and_depth),
            (View::RockCity, NOTHING, city),
            (View::RockCity, SKY, city),
            (View::RockCity, WEATHER, city),
            (View::RockCity, SKY_AND_WEATHER, city),
        ];

        for (view, needs, expected) in table {
            assert_eq!(plan(view, needs), expected, "{view:?} with {needs:?}");
        }
    }
}
