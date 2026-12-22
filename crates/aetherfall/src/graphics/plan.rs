//! What a 3D camera carries of the graphics components, decided from its view, the antialiasing
//! choice and what the Home modules need of it. No Bevy world: [`plan`] is a table.

use bevy::render::view::Msaa;

use super::antialiasing::Antialiasing;

/// The picture a camera draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    Battle,
    /// Live Home without the look, in today's light.
    LiveHome,
    /// The look's own statement: the Home camera that carries it, in Rock City and in live Home.
    RockCity,
}

/// What the Home modules need of their camera, besides the look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Needs {
    /// The weather's clouds composite onto an HDR target.
    pub(super) weather_hdr: bool,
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

/// The antialiasing choice counts for Home's camera. The battle draws as Bevy does.
pub(super) fn plan(view: View, antialiasing: Antialiasing, needs: Needs) -> CameraPlan {
    match view {
        View::Battle => CameraPlan::default(),
        View::LiveHome => live_home(antialiasing, needs),
        View::RockCity => rock_city(antialiasing),
    }
}

/// Whether the picture needs HDR without the weather, which then leaves it on.
pub(super) fn needs_hdr_without_weather(view: View, antialiasing: Antialiasing) -> bool {
    plan(view, antialiasing, Needs::default()).hdr
}

/// Live Home without the look keeps today's light: no bloom, SSAO or normal prepass, and HDR only
/// where the weather or the antialiasing needs it.
fn live_home(antialiasing: Antialiasing, needs: Needs) -> CameraPlan {
    let todays = CameraPlan {
        hdr: needs.weather_hdr,
        ..CameraPlan::default()
    };
    smoothed(todays, antialiasing)
}

/// The look's whole frame, which already holds what the weather needs.
fn rock_city(antialiasing: Antialiasing) -> CameraPlan {
    let look = CameraPlan {
        hdr: true,
        normal_prepass: true,
        bloom: true,
        ssao: true,
        ..CameraPlan::default()
    };
    smoothed(look, antialiasing)
}

/// `picture` with its edges smoothed by the player's choice instead of MSAA, which SSAO does not
/// work with. The depth prepass is there under both choices, so a switch leaves it in place.
fn smoothed(picture: CameraPlan, antialiasing: Antialiasing) -> CameraPlan {
    let picture = CameraPlan {
        msaa: Msaa::Off,
        depth_prepass: true,
        ..picture
    };
    match antialiasing {
        Antialiasing::Smaa => CameraPlan {
            smaa: true,
            ..picture
        },
        // TAA finds each pixel's place in the last frame from its motion vector. It keeps its
        // history in the picture's format: without HDR that has 8 bits, its confidence in alpha
        // is clamped, and a still picture never settles.
        Antialiasing::Taa => CameraPlan {
            hdr: true,
            motion_prepass: true,
            taa: true,
            ..picture
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTHING: Needs = Needs { weather_hdr: false };
    const CLOUDS: Needs = Needs { weather_hdr: true };

    #[test]
    fn every_view_and_antialiasing_with_every_need_gets_its_row() {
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
        let home_with_smaa = CameraPlan {
            msaa: Msaa::Off,
            depth_prepass: true,
            smaa: true,
            ..plain
        };
        let home_with_taa = CameraPlan {
            hdr: true,
            motion_prepass: true,
            smaa: false,
            taa: true,
            ..home_with_smaa
        };
        let clouds_with_smaa = CameraPlan {
            hdr: true,
            ..home_with_smaa
        };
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
            (View::Battle, CLOUDS, plain, plain),
            (View::LiveHome, NOTHING, home_with_smaa, home_with_taa),
            (View::LiveHome, CLOUDS, clouds_with_smaa, home_with_taa),
            (View::RockCity, NOTHING, city_with_smaa, city_with_taa),
            (View::RockCity, CLOUDS, city_with_smaa, city_with_taa),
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
