//! Pick a working set before the first upload. The frame-time governor only runs in battle,
//! too late to make room for a city that must stay resident throughout the game.

use bevy::{
    prelude::*,
    render::{
        Extract, ExtractSchedule, RenderApp,
        mesh::allocator::MeshAllocatorSettings,
        renderer::{RenderAdapterInfo, RenderDevice},
    },
};
use gt_gpu::{Adapter, DEFAULT_LADDER, DEFAULT_START, Kind};
use gt_settings::{GameChoice, GameRow, GameRows, Settings};
use gt_stream::{VramReading, read_vram};

use crate::home::text::HomeText;

const GIB: u64 = 1 << 30;
const MEMORY_SETTING: &str = "gfx_memory";
const AUTO: &str = "auto";

/// Smallest first. A saved preference may lower the working set, even on a different card.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum StartupGraphics {
    Minimum,
    Compact,
    Balanced,
    High,
    #[default]
    Full,
}

/// The card's tier before the current memory budget or the player's limit reduces it.
#[derive(Resource)]
pub(crate) struct DetectedPreset(pub(crate) StartupGraphics);

impl std::fmt::Display for StartupGraphics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} GB", self.setting())
    }
}

impl StartupGraphics {
    const ALL: [Self; 5] = [
        Self::Minimum,
        Self::Compact,
        Self::Balanced,
        Self::High,
        Self::Full,
    ];

    fn setting(self) -> &'static str {
        match self {
            Self::Minimum => "4",
            Self::Compact => "6",
            Self::Balanced => "8",
            Self::High => "12",
            Self::Full => "16",
        }
    }

    fn limited_to(self, requested: &str) -> Self {
        if requested == AUTO {
            return self;
        }
        match Self::ALL
            .into_iter()
            .find(|tier| tier.setting() == requested)
        {
            Some(limit) => self.min(limit),
            None => {
                warn!("Unknown GPU preset {requested:?}, using Auto");
                self
            }
        }
    }

    /// The installed city's shared maps take 2.3 GiB at full size, 1.1 GiB at 2048,
    /// 367 MiB at 1024 and 100 MiB at 512. Leave room for meshes, gardens, the display
    /// and the streamer's own safety margin. Shared system RAM isn't dedicated VRAM.
    fn select(kind: Kind, reading: Option<VramReading>) -> (Self, Self) {
        let Some(reading) = reading else {
            return (Self::Minimum, Self::Minimum);
        };
        if matches!(kind, Kind::Integrated | Kind::Cpu) {
            return (Self::Minimum, Self::Minimum);
        }
        let free = reading
            .card
            .min(reading.budget)
            .saturating_sub(reading.usage);
        (Self::tier(reading.card), Self::tier(free))
    }

    fn tier(bytes: u64) -> Self {
        match bytes / GIB {
            0..=4 => Self::Minimum,
            5..=6 => Self::Compact,
            7..=9 => Self::Balanced,
            10..=13 => Self::High,
            _ => Self::Full,
        }
    }

    pub(crate) fn city_map_edge(self) -> Option<u32> {
        match self {
            Self::Minimum => Some(512),
            Self::Compact => Some(1024),
            Self::Balanced => Some(2048),
            Self::High => Some(4096),
            Self::Full => None,
        }
    }

    /// Leave room for the extra close-up meshes that Ultra gardens bring in at 12 GB.
    pub(crate) fn garden_map_edge(self) -> Option<u32> {
        match self {
            Self::High => Some(2048),
            _ => self.city_map_edge(),
        }
    }

    pub(crate) fn auto_ceiling(self) -> usize {
        match self {
            Self::Minimum => 0,
            Self::Compact | Self::Balanced => DEFAULT_START,
            Self::High => DEFAULT_LADDER.len() - 2,
            Self::Full => DEFAULT_LADDER.len() - 1,
        }
    }
}

pub(crate) fn add_startup_graphics(app: &mut App) {
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(ExtractSchedule, limit_mesh_growth.run_if(run_once));
    }
    app.init_resource::<StartupGraphics>()
        .add_systems(PreStartup, detect)
        .add_systems(
            Startup,
            register_memory_row
                .after(super::antialiasing::register_antialiasing_row)
                .run_if(resource_exists::<GameRows>)
                .run_if(resource_exists::<HomeText>),
        );
}

/// Growing a shared mesh buffer keeps the old one alive during the copy. Limit
/// that overlap on small cards before Bevy allocates the first city meshes.
/// A single mesh larger than this still gets its own buffer.
fn limit_mesh_growth(
    tier: Extract<Res<StartupGraphics>>,
    settings: Option<ResMut<MeshAllocatorSettings>>,
) {
    if **tier <= StartupGraphics::Compact
        && let Some(mut settings) = settings
    {
        let slabs = &mut settings.slab_allocator_settings;
        // gt_gpu allows Vulkan suballocation blocks up to 128 MiB. Keep
        // full slabs just above that so they receive exact-sized blocks.
        // A 64 MiB cap increased High gardens by over 400 MiB on the RTX 2060.
        slabs.max_slab_size = slabs.max_slab_size.min(129 << 20);
        info!(
            "Mesh buffer limit: {} MiB per shared slab",
            slabs.max_slab_size >> 20
        );
    }
}

fn detect(
    mut commands: Commands,
    device: Option<Res<RenderDevice>>,
    info: Option<Res<RenderAdapterInfo>>,
    settings: Option<Res<Settings>>,
    mut graphics: ResMut<StartupGraphics>,
) {
    let requested = settings
        .as_deref()
        .and_then(|settings| settings.game_value(MEMORY_SETTING))
        .unwrap_or(AUTO);
    // A renderer-free app can supply its own card for the same settings path.
    let adapter = info.as_deref().map(Adapter::from);
    let reading = device.as_deref().and_then(read_vram);
    let (detected, available) = adapter.as_ref().map_or((*graphics, *graphics), |adapter| {
        StartupGraphics::select(adapter.kind, reading)
    });
    commands.insert_resource(DetectedPreset(detected));
    *graphics = available.limited_to(requested);
    let Some(adapter) = adapter else { return };
    let memory = reading.map_or_else(
        || "driver budget unavailable".to_owned(),
        |r| {
            format!(
                "card_mib={} budget_mib={} used_mib={}",
                r.card >> 20,
                r.budget >> 20,
                r.usage >> 20
            )
        },
    );
    info!(
        "Startup graphics: adapter={} kind={:?} {memory} profile={:?} auto_shadows={} requested={requested} detected_gb={} active_gb={}",
        adapter.name,
        adapter.kind,
        *graphics,
        DEFAULT_LADDER[graphics.auto_ceiling()].shadow_map_size,
        detected.setting(),
        graphics.setting(),
    );
}

fn register_memory_row(
    text: Res<HomeText>,
    graphics: Res<StartupGraphics>,
    mut rows: ResMut<GameRows>,
) {
    let mut choices = vec![GameChoice {
        value: AUTO.to_owned(),
        label: text.line("gpu_memory.auto").to_owned(),
    }];
    choices.extend(StartupGraphics::ALL.map(|tier| GameChoice {
        value: tier.setting().to_owned(),
        label: tier.to_string(),
    }));
    rows.register_graphics_row(GameRow {
        key: MEMORY_SETTING.to_owned(),
        label: format!("{} ({})", text.line("gpu_memory.label"), *graphics),
        choices,
        default: AUTO.to_owned(),
    })
    .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_presets_limit_mesh_growth_before_the_first_upload() {
        for tier in StartupGraphics::ALL {
            let mut app = App::new();
            super::super::renderer::attach(&mut app);
            app.sub_app_mut(RenderApp)
                .init_resource::<MeshAllocatorSettings>();
            app.insert_resource(tier);
            add_startup_graphics(&mut app);
            app.update();
            let settings = app
                .sub_app(RenderApp)
                .world()
                .resource::<MeshAllocatorSettings>();
            let expected = if tier <= StartupGraphics::Compact {
                129 << 20
            } else {
                MeshAllocatorSettings::default()
                    .slab_allocator_settings
                    .max_slab_size
            };
            assert_eq!(
                settings.slab_allocator_settings.max_slab_size, expected,
                "{tier}"
            );
        }
    }

    #[test]
    fn startup_counts_only_memory_the_game_can_still_use() {
        use StartupGraphics::*;
        let card = 16 * GIB;
        for (budget, usage, expected) in [
            (16 * GIB, 2 * GIB, Full),
            (14 * GIB, 1, High),
            (12 * GIB, 2 * GIB, High),
            (10 * GIB, 1, Balanced),
            (8 * GIB, GIB, Balanced),
            (8 * GIB, GIB + 1, Compact),
            (6 * GIB, GIB, Compact),
            (6 * GIB, GIB + 1, Minimum),
            (4 * GIB, 0, Minimum),
            (4 * GIB, 5 * GIB, Minimum),
        ] {
            let reading = VramReading {
                card,
                budget,
                usage,
            };
            assert_eq!(
                StartupGraphics::select(Kind::Discrete, Some(reading)),
                (Full, expected)
            );
        }
        let busy = VramReading {
            card: 6 * GIB,
            budget: 3849 << 20,
            usage: 64 << 20,
        };
        assert_eq!(
            StartupGraphics::select(Kind::Discrete, Some(busy)),
            (Compact, Minimum)
        );
        let small = VramReading {
            card: 4 * GIB,
            budget: card,
            usage: 0,
        };
        assert_eq!(
            StartupGraphics::select(Kind::Discrete, Some(small)),
            (Minimum, Minimum)
        );
    }

    #[test]
    fn saved_presets_limit_the_working_set_without_overriding_the_driver() {
        use StartupGraphics::*;
        for (profile, setting, city, gardens, shadow) in [
            (Minimum, "4", Some(512), Some(512), 1024),
            (Compact, "6", Some(1024), Some(1024), 2048),
            (Balanced, "8", Some(2048), Some(2048), 2048),
            (High, "12", Some(4096), Some(2048), 4096),
            (Full, "16", None, None, 4096),
        ] {
            assert_eq!(Full.limited_to(setting), profile);
            assert_eq!(profile.limited_to(AUTO), profile);
            assert_eq!(profile.limited_to("16"), profile);
            assert_eq!(profile.city_map_edge(), city);
            assert_eq!(profile.garden_map_edge(), gardens);
            assert_eq!(
                DEFAULT_LADDER[profile.auto_ceiling()].shadow_map_size,
                shadow
            );
        }
        assert_eq!(Compact.limited_to("12"), Compact);
        assert_eq!(Compact.limited_to("unknown"), Compact);
    }

    #[test]
    fn shared_memory_and_silent_drivers_get_a_small_working_set() {
        let shared = VramReading {
            card: 16 * GIB,
            budget: 14 * GIB,
            usage: 0,
        };
        for kind in [Kind::Cpu, Kind::Integrated] {
            assert_eq!(
                StartupGraphics::select(kind, Some(shared)),
                (StartupGraphics::Minimum, StartupGraphics::Minimum)
            );
        }
        assert_eq!(
            StartupGraphics::select(Kind::Discrete, None),
            (StartupGraphics::Minimum, StartupGraphics::Minimum)
        );
    }
}
