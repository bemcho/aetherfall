//! Pick a working set before the first upload. The frame-time governor only runs in battle,
//! too late to make room for a city that must stay resident throughout the game.

use bevy::{
    prelude::*,
    render::{
        renderer::{RenderAdapterInfo, RenderDevice},
        settings::WgpuFeatures,
    },
};
use gt_gpu::{Adapter, DEFAULT_LADDER, DEFAULT_START, Kind};
use gt_settings::{GameChoice, GameRow, GameRows, Settings};
use gt_stream::{
    MetalWorkingSet, StreamedModels, VramReading, fallback_budget, read_metal_working_set,
    read_vram,
};
use sysinfo::{MemoryRefreshKind, System};

use crate::home::text::HomeText;

const GIB: u64 = 1 << 30;
const MEMORY_SETTING: &str = "gfx_memory";
const AUTO: &str = "auto";

/// Maximum number of untrimmed shared city images requested at once.
#[derive(Resource, Clone, Copy)]
pub(crate) struct CityMapBatch(pub(crate) usize);

#[derive(Clone, Copy)]
struct HostMemory {
    total: u64,
    available: u64,
}

impl HostMemory {
    fn read() -> Option<Self> {
        let mut system = System::new();
        system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        let mut total = system.total_memory();
        let mut available = system.available_memory();
        // On macOS sysinfo includes active pages in available memory. Leave the
        // applications using those pages room to continue running.
        if cfg!(target_os = "macos") {
            available = available.min(total.saturating_sub(system.used_memory()));
        }
        if let Some(limits) = system.cgroup_limits() {
            total = total.min(limits.total_memory);
            available = available.min(limits.free_memory);
        }
        (total > 0).then_some(Self {
            total,
            available: available.min(total),
        })
    }

    fn map_batch(self) -> CityMapBatch {
        CityMapBatch(match self.available / GIB {
            0..=7 => 8,
            8..=15 => 32,
            _ => usize::MAX,
        })
    }
}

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

    /// R19's 369 shared maps take 2,440 MiB at full size, 1,244 MiB at 2048,
    /// 407 MiB at 1024 and 163 MiB at 512. Leave room for meshes, gardens, the display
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

    /// Metal recommends a working set for this device. On a unified Mac, also
    /// protect CPU allocations, including the city data held on both sides.
    fn metal_tiers(kind: Kind, metal: MetalWorkingSet, ram: Option<HostMemory>) -> (Self, Self) {
        let minimum = (Self::Minimum, Self::Minimum);
        if kind == Kind::Cpu {
            return minimum;
        }
        if !metal.unified {
            return if kind == Kind::Discrete {
                (Self::tier(metal.recommended), Self::tier(metal.remaining()))
            } else {
                minimum
            };
        }
        let Some(ram) = ram else { return minimum };
        // Use at most half of shared RAM. Reserve Full for 32 GiB or more,
        // and leave another 4 GiB available for the game outside Metal.
        let mut ceiling = metal.recommended.min(ram.total / 2);
        if ram.total < 32 * GIB {
            ceiling = ceiling.min(12 * GIB);
        }
        let free = ceiling
            .min(metal.remaining())
            .min(ram.available.saturating_sub(4 * GIB));
        (Self::tier(ceiling), Self::tier(free))
    }

    fn minimum_gib(self) -> u64 {
        match self {
            Self::Minimum => 0,
            Self::Compact => 5,
            Self::Balanced => 7,
            Self::High => 10,
            Self::Full => 14,
        }
    }

    fn tier(bytes: u64) -> Self {
        Self::ALL
            .into_iter()
            .rev()
            .find(|tier| bytes >= tier.minimum_gib() * GIB)
            .unwrap_or(Self::Minimum)
    }

    /// On Metal no live Vulkan reading will ever replace the streamer's 6 GB
    /// fallback. Use only the active tier's lower bound, even on a large Mac.
    fn set_metal_model_budget(self, models: &mut StreamedModels) {
        let budget = fallback_budget(self.minimum_gib() as f32, 3.0, models.rules().margin_gb);
        if budget > models.budget() {
            models.set_budget(budget);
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
            Self::Minimum | Self::Compact => 0,
            Self::Balanced => DEFAULT_START,
            Self::High => DEFAULT_LADDER.len() - 2,
            Self::Full => DEFAULT_LADDER.len() - 1,
        }
    }
}

pub(crate) fn add_startup_graphics(app: &mut App) {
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

fn detect(
    mut commands: Commands,
    device: Option<Res<RenderDevice>>,
    info: Option<Res<RenderAdapterInfo>>,
    settings: Option<Res<Settings>>,
    mut graphics: ResMut<StartupGraphics>,
    models: Option<ResMut<StreamedModels>>,
) {
    let requested = settings
        .as_deref()
        .and_then(|settings| settings.game_value(MEMORY_SETTING))
        .unwrap_or(AUTO);
    // A renderer-free app can supply its own card for the same settings path.
    let Some(adapter) = info.as_deref().map(Adapter::from) else {
        commands.insert_resource(DetectedPreset(*graphics));
        *graphics = graphics.limited_to(requested);
        return;
    };
    let ram = HostMemory::read();
    let batch = ram.map_or(CityMapBatch(8), HostMemory::map_batch);
    commands.insert_resource(batch);
    let metal = device.as_deref().and_then(read_metal_working_set);
    let reading = device.as_deref().and_then(read_vram);
    let (detected, available) = if let Some(metal) = metal {
        StartupGraphics::metal_tiers(adapter.kind, metal, ram)
    } else {
        StartupGraphics::select(adapter.kind, reading)
    };
    commands.insert_resource(DetectedPreset(detected));
    *graphics = available.limited_to(requested);
    if let Some(device) = device {
        log_hardware(&device, ram, batch);
    }
    let memory = if let Some(metal) = metal {
        if let Some(mut models) = models {
            graphics.set_metal_model_budget(&mut models);
        }
        format!(
            "metal_recommended_mib={} metal_allocated_mib={} unified={}",
            metal.recommended >> 20,
            metal.allocated >> 20,
            metal.unified
        )
    } else if let Some(r) = reading {
        format!(
            "card_mib={} budget_mib={} used_mib={}",
            r.card >> 20,
            r.budget >> 20,
            r.usage >> 20
        )
    } else {
        "driver budget unavailable".to_owned()
    };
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

fn log_hardware(device: &RenderDevice, ram: Option<HostMemory>, batch: CityMapBatch) {
    let memory = ram.map_or_else(
        || "RAM unavailable".to_owned(),
        |ram| {
            format!(
                "ram_mib={} available_mib={}",
                ram.total >> 20,
                ram.available >> 20
            )
        },
    );
    let maps = if batch.0 == usize::MAX {
        "all".to_owned()
    } else {
        batch.0.to_string()
    };
    let features = device.features();
    info!(
        "Startup hardware: arch={} cpu_threads={} {memory} city_map_batch={maps} max_texture_2d={} bc={} timestamp_queries={}",
        std::env::consts::ARCH,
        bevy::tasks::available_parallelism(),
        device.limits().max_texture_dimension_2d,
        features.contains(WgpuFeatures::TEXTURE_COMPRESSION_BC),
        features.contains(WgpuFeatures::TIMESTAMP_QUERY),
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
    fn unified_macs_use_the_metal_recommendation_and_leave_cpu_headroom() {
        use StartupGraphics::*;
        let metal = MetalWorkingSet {
            unified: true,
            recommended: 64 * GIB,
            allocated: GIB,
        };
        for (total, available, detected, active) in [
            (8, 7, Minimum, Minimum),
            (16, 13, Balanced, Balanced),
            (24, 21, High, High),
            (31, 25, High, High),
            (32, 18, Full, Full),
            (128, 100, Full, Full),
            (128, 17, Full, High),
            (128, 10, Full, Compact),
            (128, 2, Full, Minimum),
        ] {
            let ram = HostMemory {
                total: total * GIB,
                available: available * GIB,
            };
            assert_eq!(
                StartupGraphics::metal_tiers(Kind::Integrated, metal, Some(ram)),
                (detected, active),
                "{total} GiB, {available} available"
            );
        }
        assert_eq!(
            StartupGraphics::metal_tiers(Kind::Integrated, metal, None),
            (Minimum, Minimum)
        );
    }

    #[test]
    fn metal_usage_and_the_players_ceiling_both_limit_the_active_preset() {
        use StartupGraphics::*;
        let ram = Some(HostMemory {
            total: 128 * GIB,
            available: 96 * GIB,
        });
        for (allocated, expected) in [
            (2 * GIB, Full),
            (2 * GIB + 1, High),
            (10 * GIB, Compact),
            (17 * GIB, Minimum),
        ] {
            let reading = MetalWorkingSet {
                recommended: 16 * GIB,
                allocated,
                unified: true,
            };
            let (detected, active) = StartupGraphics::metal_tiers(Kind::Integrated, reading, ram);
            assert_eq!((detected, active), (Full, expected));
            assert_eq!(active.limited_to("6"), expected.min(Compact));
            assert_eq!(active.limited_to("16"), expected);
            assert_eq!(
                StartupGraphics::metal_tiers(Kind::Cpu, reading, ram),
                (Minimum, Minimum)
            );
        }
        let discrete = MetalWorkingSet {
            recommended: 8 * GIB,
            allocated: 2 * GIB,
            unified: false,
        };
        assert_eq!(
            StartupGraphics::metal_tiers(Kind::Discrete, discrete, None),
            (Balanced, Compact)
        );
        assert_eq!(
            StartupGraphics::metal_tiers(Kind::Integrated, discrete, ram),
            (Minimum, Minimum)
        );
    }

    #[test]
    fn metal_streaming_uses_the_active_tiers_floor_and_keeps_the_small_card_fallback() {
        use StartupGraphics::*;
        for (tier, expected_mib) in [
            (Minimum, 2560),
            (Compact, 2560),
            (Balanced, 3584),
            (High, 6656),
            (Full, 10752),
        ] {
            let mut models = StreamedModels::new(2560 << 20);
            tier.set_metal_model_budget(&mut models);
            assert_eq!(models.budget(), expected_mib << 20);
        }
    }

    #[test]
    fn less_available_ram_stages_fewer_city_textures_at_a_time() {
        let limit = |available| {
            HostMemory {
                total: 32 * GIB,
                available,
            }
            .map_batch()
            .0
        };
        assert_eq!(limit(0), 8);
        assert_eq!(limit(8 * GIB - 1), 8);
        assert_eq!(limit(8 * GIB), 32);
        assert_eq!(limit(16 * GIB - 1), 32);
        assert!(limit(16 * GIB) >= 300);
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
            (Compact, "6", Some(1024), Some(1024), 1024),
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
