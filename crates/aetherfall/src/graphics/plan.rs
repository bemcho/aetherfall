//! What a 3D camera carries of the graphics components, decided from its view, the player's
//! choices and what the Home modules need of it. No Bevy world: [`plan`] is a table.

use bevy::render::view::Msaa;

use super::{antialiasing::Antialiasing, skip_hidden::SkipHidden};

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

/// What the player chose for Home's camera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Choices {
    pub(super) antialiasing: Antialiasing,
    pub(super) skip_hidden: SkipHidden,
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
    /// What stands wholly behind something nearer is left out. It works from the depth prepass.
    pub(super) occlusion_culling: bool,
}

/// The player's choices count for Home's camera. The battle draws as Bevy does.
pub(super) fn plan(view: View, choices: Choices, needs: Needs) -> CameraPlan {
    match view {
        View::Battle => CameraPlan::default(),
        View::LiveHome => as_chosen(live_home(needs), choices),
        View::RockCity => as_chosen(rock_city(), choices),
    }
}

/// `picture`, one of Home's, drawn as the player chose.
fn as_chosen(picture: CameraPlan, choices: Choices) -> CameraPlan {
    CameraPlan {
        occlusion_culling: choices.skip_hidden == SkipHidden::On,
        ..smoothed(picture, choices.antialiasing)
    }
}

/// Live Home without the look keeps today's light: no bloom, SSAO or normal prepass, and HDR only
/// where the weather needs it.
fn live_home(needs: Needs) -> CameraPlan {
    CameraPlan {
        hdr: needs.weather_hdr,
        ..CameraPlan::default()
    }
}

/// The look's whole frame, which already holds what the weather needs.
fn rock_city() -> CameraPlan {
    CameraPlan {
        hdr: true,
        normal_prepass: true,
        bloom: true,
        ssao: true,
        ..CameraPlan::default()
    }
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
        // TAA finds each pixel's place in the last frame from its motion vector.
        Antialiasing::Taa => CameraPlan {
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
    fn every_view_and_choice_with_every_need_gets_its_row() {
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
            occlusion_culling: false,
        };
        let home_with_smaa = CameraPlan {
            msaa: Msaa::Off,
            depth_prepass: true,
            smaa: true,
            ..plain
        };
        let home_with_taa = CameraPlan {
            motion_prepass: true,
            smaa: false,
            taa: true,
            ..home_with_smaa
        };
        let clouds_with_smaa = CameraPlan {
            hdr: true,
            ..home_with_smaa
        };
        let clouds_with_taa = CameraPlan {
            hdr: true,
            ..home_with_taa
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
            occlusion_culling: false,
        };
        let city_with_taa = CameraPlan {
            motion_prepass: true,
            smaa: false,
            taa: true,
            ..city_with_smaa
        };
        // The last column: whether the view leaves hidden things out when the player lets it.
        let table = [
            (View::Battle, NOTHING, plain, plain, false),
            (View::Battle, CLOUDS, plain, plain, false),
            (View::LiveHome, NOTHING, home_with_smaa, home_with_taa, true),
            (
                View::LiveHome,
                CLOUDS,
                clouds_with_smaa,
                clouds_with_taa,
                true,
            ),
            (View::RockCity, NOTHING, city_with_smaa, city_with_taa, true),
            (View::RockCity, CLOUDS, city_with_smaa, city_with_taa, true),
        ];

        for (view, needs, under_smaa, under_taa, may_skip) in table {
            for (antialiasing, drawing_all) in [
                (Antialiasing::Smaa, under_smaa),
                (Antialiasing::Taa, under_taa),
            ] {
                let skipping = CameraPlan {
                    occlusion_culling: may_skip,
                    ..drawing_all
                };
                for (skip_hidden, expected) in
                    [(SkipHidden::Off, drawing_all), (SkipHidden::On, skipping)]
                {
                    let choices = Choices {
                        antialiasing,
                        skip_hidden,
                    };
                    assert_eq!(
                        plan(view, choices, needs),
                        expected,
                        "{view:?} with {choices:?} and {needs:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_plan_that_leaves_hidden_things_out_always_has_the_depth_prepass() {
        for view in [View::Battle, View::LiveHome, View::RockCity] {
            for antialiasing in [Antialiasing::Smaa, Antialiasing::Taa] {
                for needs in [NOTHING, CLOUDS] {
                    let choices = Choices {
                        antialiasing,
                        skip_hidden: SkipHidden::On,
                    };
                    let planned = plan(view, choices, needs);

                    assert!(
                        planned.depth_prepass || !planned.occlusion_culling,
                        "{view:?} with {antialiasing:?} and {needs:?}"
                    );
                }
            }
        }
    }
}
