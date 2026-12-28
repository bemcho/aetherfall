//! Pick a working set before the first upload. The frame-time governor only runs in battle,
//! too late to make room for a city that must stay resident throughout the game.

use bevy::{
    prelude::*,
    render::renderer::{RenderAdapterInfo, RenderDevice},
};
use gt_gpu::{Adapter, DEFAULT_LADDER, DEFAULT_START, Kind};
use gt_stream::{VramReading, read_vram};

const GIB: u64 = 1 << 30;

/// One decision per launch. An app with no renderer (for example a rule test) keeps its defaults.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum StartupGraphics {
    Minimum,
    Compact,
    Balanced,
    #[default]
    Full,
}

impl StartupGraphics {
    /// The installed city's shared maps take 2.3 GiB at full size, 1.1 GiB at 2048,
    /// 367 MiB at 1024 and 100 MiB at 512. Leave room for meshes, gardens, the display
    /// and the streamer's own safety margin. Shared system RAM isn't dedicated VRAM.
    fn select(kind: Kind, reading: Option<VramReading>) -> Self {
        let Some(reading) = reading else {
            return Self::Minimum;
        };
        if matches!(kind, Kind::Integrated | Kind::Cpu) {
            return Self::Minimum;
        }
        let free = reading
            .card
            .min(reading.budget)
            .saturating_sub(reading.usage);
        match free / GIB {
            0..=4 => Self::Minimum,
            5..=6 => Self::Compact,
            7..=9 => Self::Balanced,
            _ => Self::Full,
        }
    }

    pub(crate) fn city_map_edge(self) -> Option<u32> {
        match self {
            Self::Minimum => Some(512),
            Self::Compact => Some(1024),
            Self::Balanced => Some(2048),
            Self::Full => None,
        }
    }

    pub(crate) fn auto_ceiling(self) -> usize {
        match self {
            Self::Minimum => 0,
            Self::Compact | Self::Balanced => DEFAULT_START,
            Self::Full => DEFAULT_LADDER.len() - 1,
        }
    }
}

pub(crate) fn add_startup_graphics(app: &mut App) {
    app.init_resource::<StartupGraphics>()
        .add_systems(PreStartup, detect.run_if(resource_exists::<RenderDevice>));
}

fn detect(
    device: Res<RenderDevice>,
    info: Res<RenderAdapterInfo>,
    mut graphics: ResMut<StartupGraphics>,
) {
    let adapter = Adapter::from(&*info);
    let reading = read_vram(&device);
    *graphics = StartupGraphics::select(adapter.kind, reading);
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
        "Startup graphics: adapter={} kind={:?} {memory} profile={:?} auto_shadows={}",
        adapter.name,
        adapter.kind,
        *graphics,
        DEFAULT_LADDER[graphics.auto_ceiling()].shadow_map_size,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_counts_only_memory_the_game_can_still_use() {
        use StartupGraphics::*;
        let card = 12 * GIB;
        for (budget, usage, expected) in [
            (12 * GIB, 2 * GIB, Full),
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
                expected
            );
        }
        let small = VramReading {
            card: 4 * GIB,
            budget: card,
            usage: 0,
        };
        assert_eq!(
            StartupGraphics::select(Kind::Discrete, Some(small)),
            Minimum
        );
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
                StartupGraphics::Minimum
            );
        }
        assert_eq!(
            StartupGraphics::select(Kind::Discrete, None),
            StartupGraphics::Minimum
        );
    }
}
