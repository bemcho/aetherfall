//! The size of the sun's shadow maps, and the governor that leaves it to this module. The governor
//! measures in battle only, so its level in Home would stay at its start whatever preset the player
//! chose: in Home the size follows the preset, elsewhere the measured level.

use bevy::{
    light::{DirectionalLightShadowMap, SimulationLightSystems},
    prelude::*,
};
use gt_gpu::{DEFAULT_LADDER, GpuGovernorPlugin, GpuQuality, QualityCeiling, QualityPin};

use crate::AppState;

/// The governor, without its own sizing of the shadow maps, and the system that sizes them before
/// Bevy builds the cascades from the size.
pub(crate) fn add_governor(app: &mut App, args: Vec<String>) {
    app.add_plugins(GpuGovernorPlugin {
        size_shadow_maps: false,
        ..GpuGovernorPlugin::from_args(args, AppState::Match)
    })
    .add_systems(
        PostUpdate,
        size_the_shadow_maps.before(SimulationLightSystems::UpdateDirectionalLightCascades),
    );
}

/// The width and height of each shadow cascade's map, in texels. A pinned level counts everywhere.
fn shadow_map_size(
    state: AppState,
    quality: &GpuQuality,
    pin: QualityPin,
    ceiling: QualityCeiling,
) -> usize {
    let level = match state {
        AppState::Home if pin.0.is_none() => ceiling.0,
        _ => quality.level,
    };
    // As for the governor, a level past the ladder means its top rung.
    DEFAULT_LADDER[level.min(DEFAULT_LADDER.len() - 1)].shadow_map_size
}

fn size_the_shadow_maps(
    state: Res<State<AppState>>,
    quality: Res<GpuQuality>,
    pin: Res<QualityPin>,
    ceiling: Res<QualityCeiling>,
    map: Option<ResMut<DirectionalLightShadowMap>>,
) {
    let size = shadow_map_size(*state.get(), &quality, *pin, *ceiling);
    // Writing only a new size keeps the resource unchanged for Bevy's extraction.
    if let Some(mut map) = map
        && map.size != size
    {
        map.size = size;
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::schedule::Schedules;
    use gt_gpu::GovernorSystems;
    use gt_settings::SetPreset;

    use super::*;
    use crate::{
        apply_preset,
        tests::{Scratch, base_app},
    };

    const LOW: usize = 0;
    const REDUCED: usize = 1;
    const BALANCED: usize = 2;
    const HIGH: usize = 3;
    const EXTENDED: usize = 4;
    /// The preset list's index of Low: Auto stands before the ladder's rungs.
    const LOW_PRESET: usize = 1;

    fn rule_size(state: AppState, level: usize, pin: Option<usize>, ceiling: usize) -> usize {
        let quality = GpuQuality {
            level,
            name: DEFAULT_LADDER[level].name,
        };
        shadow_map_size(state, &quality, QualityPin(pin), QualityCeiling(ceiling))
    }

    #[test]
    fn shadow_map_size_follows_the_preset_in_home_and_the_measured_level_elsewhere() {
        let sizes = [
            (LOW, 1024),
            (REDUCED, 2048),
            (BALANCED, 2048),
            (HIGH, 4096),
            (EXTENDED, 4096),
        ];
        for (rung, size) in sizes {
            // Home: the preset's rung, whatever level the governor stands at.
            assert_eq!(rule_size(AppState::Home, BALANCED, None, rung), size);
            // Elsewhere: the measured level, under a preset that allows everything.
            for state in [
                AppState::Loading,
                AppState::Menu,
                AppState::Match,
                AppState::Results,
            ] {
                assert_eq!(rule_size(state, rung, None, EXTENDED), size, "{state:?}");
            }
        }
    }

    #[test]
    fn a_pinned_level_counts_in_home_too() {
        // (pin, preset rung, the governor's level: the lower of the two, size)
        let table = [
            (LOW, EXTENDED, LOW, 1024),
            (EXTENDED, BALANCED, BALANCED, 2048),
            (HIGH, EXTENDED, HIGH, 4096),
            (EXTENDED, LOW, LOW, 1024),
        ];
        for (pin, preset, level, size) in table {
            for state in [AppState::Home, AppState::Match] {
                assert_eq!(
                    rule_size(state, level, Some(pin), preset),
                    size,
                    "{state:?} pinned at {pin} under {preset}"
                );
            }
        }
    }

    /// The governor and the preset's ceiling, as the plugin wires them, over a real settings file.
    fn app_with_settings(scratch: &Scratch, settings: &str, args: &[&str]) -> App {
        std::fs::write(scratch.0.join("settings.txt"), settings).expect("a settings file");
        let mut app = base_app(scratch, &[]);
        crate::graphics::add_startup_graphics(&mut app);
        app.init_state::<AppState>()
            .init_resource::<DirectionalLightShadowMap>()
            .add_systems(Update, apply_preset.before(GovernorSystems));
        add_governor(&mut app, args.iter().map(|&arg| arg.to_owned()).collect());
        app
    }

    fn enter(app: &mut App, state: AppState) {
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(state);
        app.update();
    }

    fn map_size(app: &App) -> usize {
        app.world().resource::<DirectionalLightShadowMap>().size
    }

    fn size_in_home_with(test: &str, settings: &str, args: &[&str]) -> usize {
        let scratch = Scratch::new(test);
        let mut app = app_with_settings(&scratch, settings, args);
        app.update();
        enter(&mut app, AppState::Home);
        map_size(&app)
    }

    #[test]
    fn only_auto_lowers_the_ceiling_on_a_small_card() {
        use crate::graphics::StartupGraphics;
        for (profile, preset, expected) in [
            (StartupGraphics::Minimum, "Auto", 1024),
            (StartupGraphics::Compact, "Auto", 1024),
            (StartupGraphics::Balanced, "Auto", 2048),
            (StartupGraphics::High, "Auto", 4096),
            (StartupGraphics::Full, "Auto", 4096),
            (StartupGraphics::Minimum, "High", 4096),
            (StartupGraphics::Compact, "Low", 1024),
        ] {
            let scratch = Scratch::new("shadow-startup");
            let mut app =
                app_with_settings(&scratch, &format!("graphics.preset = {preset}\n"), &[]);
            app.insert_resource(profile);
            app.update();
            enter(&mut app, AppState::Home);
            assert_eq!(map_size(&app), expected, "{profile:?} {preset}");
        }
    }

    #[test]
    fn the_size_is_set_before_bevy_builds_the_cascades() {
        /// The map size as a system of Bevy's cascade set read it.
        #[derive(Resource, Default)]
        struct SeenByTheCascades(usize);

        let scratch = Scratch::new("shadow-before-cascades");
        let mut app = app_with_settings(&scratch, "", &[]);
        app.init_resource::<SeenByTheCascades>().add_systems(
            PostUpdate,
            (|map: Res<DirectionalLightShadowMap>, mut seen: ResMut<SeenByTheCascades>| {
                seen.0 = map.size;
            })
            .in_set(SimulationLightSystems::UpdateDirectionalLightCascades),
        );
        app.update();
        enter(&mut app, AppState::Home);

        let world = app.world();
        let map_id = world
            .component_id::<DirectionalLightShadowMap>()
            .expect("the map is registered");
        let post_update = world.resource::<Schedules>().get(PostUpdate);
        let unordered = post_update
            .expect("the schedule")
            .graph()
            .conflicting_systems()
            .iter()
            .any(|(.., over)| over.contains(&map_id));
        assert!(!unordered, "nothing orders the sizing and the cascade set");
        assert_eq!(world.resource::<SeenByTheCascades>().0, 4096);
    }

    #[test]
    fn a_stored_extended_preset_gives_home_4096_texels() {
        let settings = "graphics.preset = Extended\n";
        assert_eq!(size_in_home_with("shadow-extended", settings, &[]), 4096);
    }

    #[test]
    fn without_a_stored_preset_auto_gives_home_4096_texels() {
        assert_eq!(size_in_home_with("shadow-auto", "", &[]), 4096);
    }

    #[test]
    fn a_stored_lower_preset_gives_home_its_own_size() {
        for (test, preset, size) in [
            ("shadow-low", "Low", 1024),
            ("shadow-balanced", "Balanced", 2048),
        ] {
            let settings = format!("graphics.preset = {preset}\n");
            assert_eq!(size_in_home_with(test, &settings, &[]), size, "{preset}");
        }
    }

    #[test]
    fn a_quality_pin_from_the_command_line_counts_in_home() {
        let size = size_in_home_with("shadow-pinned", "", &["--gpu-quality", "0"]);
        assert_eq!(size, 1024);
    }

    #[test]
    fn a_preset_chosen_in_a_running_home_resizes_the_maps() {
        let scratch = Scratch::new("shadow-preset-change");
        let mut app = app_with_settings(&scratch, "", &[]);
        app.update();
        enter(&mut app, AppState::Home);

        app.world_mut().write_message(SetPreset(LOW_PRESET));
        app.update();

        assert_eq!(map_size(&app), 1024);
    }

    #[test]
    fn home_has_its_size_again_after_a_battle() {
        let scratch = Scratch::new("shadow-f9");
        let mut app = app_with_settings(&scratch, "", &[]);
        app.update();
        enter(&mut app, AppState::Home);
        assert_eq!(map_size(&app), 4096);

        // The battle follows the measured level, which starts at Balanced.
        enter(&mut app, AppState::Match);
        assert_eq!(map_size(&app), 2048);

        enter(&mut app, AppState::Home);
        assert_eq!(map_size(&app), 4096);
    }

    #[test]
    fn an_unchanged_size_is_not_written_again() {
        #[derive(Resource, Default)]
        struct Writes(u32);

        let scratch = Scratch::new("shadow-one-write");
        let mut app = app_with_settings(&scratch, "", &[]);
        app.init_resource::<Writes>().add_systems(
            Last,
            |map: Res<DirectionalLightShadowMap>, mut writes: ResMut<Writes>| {
                if map.is_changed() {
                    writes.0 += 1;
                }
            },
        );
        app.update();
        enter(&mut app, AppState::Home);
        let written = app.world().resource::<Writes>().0;

        for _ in 0..3 {
            app.update();
        }

        assert_eq!(app.world().resource::<Writes>().0, written);
    }
}
