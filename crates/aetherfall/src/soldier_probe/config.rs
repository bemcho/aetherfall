use std::ffi::OsString;
use std::path::{Path, PathBuf};

use bevy::asset::io::AssetSourceBuilder;
use bevy::prelude::{App, AssetApp, Resource};

const ASSETS_ENV: &str = "AETHERFALL_SOLDIER_PROBE_ASSETS";
const TRACE_ENV: &str = "AETHERFALL_SOLDIER_PROBE_TRACE";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Capsule,
    Animated,
    Fall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tier {
    High,
    Medium,
    Stock,
}

impl Tier {
    pub(super) fn model(self) -> &'static str {
        match self {
            Self::High => "soldier-probe://probe-80000.glb",
            Self::Medium => "soldier-probe://probe-6000.glb",
            Self::Stock => "soldier-probe://soldier_rigged.glb",
        }
    }

    pub(super) fn scale(self) -> f32 {
        match self {
            Self::Stock => 1.84,
            _ => 1.65 / 0.977_325,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Surface {
    Flat,
    Lean,
    Moving,
    Rim,
    Seam,
    Disappearing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    Idle,
    Stride,
    Front,
    Rear,
    OffCentre,
}

#[derive(Clone, Debug, PartialEq, Eq, Resource)]
pub(crate) struct Config {
    pub(super) assets: String,
    pub(super) trace: PathBuf,
    pub(super) trial: Trial,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Trial {
    pub(super) label: String,
    pub(super) mode: Mode,
    pub(super) tier: Tier,
    pub(super) wide: bool,
    pub(super) isolated: bool,
    pub(super) capacity: usize,
    pub(super) surface: Surface,
    pub(super) hit: Hit,
}

impl Config {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        Self::parse_with(
            text,
            std::env::var(ASSETS_ENV).ok(),
            std::env::var_os(TRACE_ENV),
        )
    }

    fn parse_with(
        text: &str,
        assets: Option<String>,
        trace: Option<OsString>,
    ) -> Result<Self, String> {
        let trial = Trial::parse(text)?;
        let assets = assets.ok_or_else(|| format!("--soldier-probe: set {ASSETS_ENV}"))?;
        let trace =
            PathBuf::from(trace.ok_or_else(|| format!("--soldier-probe: set {TRACE_ENV}"))?);
        if !Path::new(&assets).is_absolute() || !trace.is_absolute() {
            return Err("--soldier-probe: asset and trace paths must be absolute".into());
        }
        Ok(Self {
            assets,
            trace,
            trial,
        })
    }

    pub(crate) fn register_source(&self, app: &mut App) {
        app.register_asset_source(
            "soldier-probe",
            AssetSourceBuilder::platform_default(&self.assets, None),
        );
    }
}

impl Trial {
    pub(super) fn parse(text: &str) -> Result<Self, String> {
        let fields: Vec<_> = text.split(',').collect();
        let bad = || {
            format!(
                "--soldier-probe: invalid trial {text:?}, expected mode,tier,view,count,surface,hit"
            )
        };
        let &[mode, tier, view, count, surface, hit] = fields.as_slice() else {
            return Err(bad());
        };
        let mode = match mode {
            "capsule" => Mode::Capsule,
            "animated" => Mode::Animated,
            "fall" => Mode::Fall,
            _ => return Err(bad()),
        };
        let tier = match tier {
            "high" => Tier::High,
            "medium" => Tier::Medium,
            "stock" => Tier::Stock,
            _ => return Err(bad()),
        };
        let capacity = count
            .parse::<usize>()
            .ok()
            .filter(|n| [1, 5, 10, 20, 40].contains(n))
            .ok_or_else(bad)?;
        if tier == Tier::Stock && (view != "fixture" || capacity != 1) {
            return Err("--soldier-probe: stock is a single-rig reference".into());
        }
        if view == "fixture" && capacity != 1 {
            return Err("--soldier-probe: a fixture uses one rig".into());
        }
        Ok(Self {
            label: fields.join("/"),
            mode,
            tier,
            wide: match view {
                "wide" => true,
                "close" | "fixture" => false,
                _ => return Err(bad()),
            },
            isolated: view == "fixture",
            capacity,
            surface: match surface {
                "flat" => Surface::Flat,
                "lean" => Surface::Lean,
                "moving" => Surface::Moving,
                "rim" => Surface::Rim,
                "seam" => Surface::Seam,
                "disappearing" => Surface::Disappearing,
                _ => return Err(bad()),
            },
            hit: match hit {
                "idle" => Hit::Idle,
                "stride" => Hit::Stride,
                "front" => Hit::Front,
                "rear" => Hit::Rear,
                "offcentre" => Hit::OffCentre,
                _ => return Err(bad()),
            },
        })
    }
}

#[cfg(test)]
mod soldiers_probe_tests {
    use super::*;
    use bevy::asset::io::AssetSourceBuilders;

    #[cfg(not(windows))]
    const PATHS: (&str, &str) = ("/probe/assets", "/probe/probe.csv");
    #[cfg(windows)]
    const PATHS: (&str, &str) = (r"C:\probe\assets", r"C:\probe\probe.csv");
    const MEDIUM: &str = "capsule,medium,close,20,moving,rear";
    const NEED_ABSOLUTE: &str = "--soldier-probe: asset and trace paths must be absolute";

    fn config(assets: Option<&str>, trace: Option<&str>) -> Result<Config, String> {
        Config::parse_with(MEDIUM, assets.map(String::from), trace.map(OsString::from))
    }

    fn invalid(text: &str) -> String {
        format!(
            "--soldier-probe: invalid trial {text:?}, expected mode,tier,view,count,surface,hit"
        )
    }

    #[test]
    fn config_reports_an_absent_environment_value_assets_first() {
        const NEED_ASSETS: &str = "--soldier-probe: set AETHERFALL_SOLDIER_PROBE_ASSETS";
        const NEED_TRACE: &str = "--soldier-probe: set AETHERFALL_SOLDIER_PROBE_TRACE";
        let (assets, trace) = PATHS;
        assert_eq!(config(None, None).unwrap_err(), NEED_ASSETS);
        assert_eq!(config(None, Some(trace)).unwrap_err(), NEED_ASSETS);
        assert_eq!(config(Some(assets), None).unwrap_err(), NEED_TRACE);
    }

    #[test]
    fn config_rejects_relative_paths() {
        let (assets, trace) = PATHS;
        assert_eq!(
            config(Some("assets"), Some(trace)).unwrap_err(),
            NEED_ABSOLUTE
        );
        assert_eq!(
            config(Some(assets), Some("probe.csv")).unwrap_err(),
            NEED_ABSOLUTE
        );
    }

    #[test]
    fn config_reports_empty_paths_as_non_absolute() {
        let (assets, trace) = PATHS;
        assert_eq!(config(Some(""), Some(trace)).unwrap_err(), NEED_ABSOLUTE);
        assert_eq!(config(Some(assets), Some("")).unwrap_err(), NEED_ABSOLUTE);
    }

    #[test]
    fn config_accepts_absolute_paths_and_keeps_the_trial() {
        let (assets, trace) = PATHS;
        assert_eq!(
            config(Some(assets), Some(trace)),
            Ok(Config {
                assets: assets.to_string(),
                trace: PathBuf::from(trace),
                trial: Trial::parse(MEDIUM).unwrap(),
            })
        );
    }

    #[cfg(unix)]
    #[test]
    fn config_preserves_non_utf8_trace_paths() {
        use std::os::unix::ffi::OsStringExt;

        let trace = OsString::from_vec(b"/probe/\xff.csv".to_vec());
        let config =
            Config::parse_with(MEDIUM, Some(PATHS.0.to_string()), Some(trace.clone())).unwrap();
        assert_eq!(config.trace, PathBuf::from(trace));
    }

    #[test]
    fn config_checks_the_trial_before_requiring_paths() {
        assert_eq!(Config::parse("capsule").unwrap_err(), invalid("capsule"));
        assert_eq!(
            Config::parse_with("capsule", None, None).unwrap_err(),
            invalid("capsule")
        );
    }

    #[test]
    fn config_registers_the_probe_asset_source() {
        let (assets, trace) = PATHS;
        let config = config(Some(assets), Some(trace)).unwrap();
        let mut app = App::new();

        config.register_source(&mut app);

        let mut sources = app.world_mut().resource_mut::<AssetSourceBuilders>();
        assert!(sources.get_mut("soldier-probe").is_some());
    }

    #[test]
    fn tiers_keep_their_models_and_scales() {
        assert_eq!(Tier::Stock.model(), "soldier-probe://soldier_rigged.glb");
        assert!((Tier::Stock.scale() - 1.84).abs() <= f32::EPSILON);
        for (tier, model) in [
            (Tier::High, "soldier-probe://probe-80000.glb"),
            (Tier::Medium, "soldier-probe://probe-6000.glb"),
        ] {
            assert_eq!(tier.model(), model);
            assert!((tier.scale() * 0.977_325 - 1.65).abs() <= f32::EPSILON);
        }
    }

    #[test]
    fn trial_parses_stock_high_and_medium_controls() {
        assert_eq!(
            Trial::parse("animated,stock,fixture,1,flat,idle"),
            Ok(Trial {
                label: "animated/stock/fixture/1/flat/idle".to_string(),
                mode: Mode::Animated,
                tier: Tier::Stock,
                wide: false,
                isolated: true,
                capacity: 1,
                surface: Surface::Flat,
                hit: Hit::Idle,
            })
        );
        assert_eq!(
            Trial::parse("fall,high,wide,40,seam,front"),
            Ok(Trial {
                label: "fall/high/wide/40/seam/front".to_string(),
                mode: Mode::Fall,
                tier: Tier::High,
                wide: true,
                isolated: false,
                capacity: 40,
                surface: Surface::Seam,
                hit: Hit::Front,
            })
        );
        assert_eq!(
            Trial::parse(MEDIUM),
            Ok(Trial {
                label: "capsule/medium/close/20/moving/rear".to_string(),
                mode: Mode::Capsule,
                tier: Tier::Medium,
                wide: false,
                isolated: false,
                capacity: 20,
                surface: Surface::Moving,
                hit: Hit::Rear,
            })
        );
    }

    #[test]
    fn trial_accepts_the_other_counts_and_surface_controls() {
        for (text, capacity, surface, hit) in [
            (
                "fall,high,wide,5,lean,stride",
                5,
                Surface::Lean,
                Hit::Stride,
            ),
            (
                "fall,medium,close,10,rim,offcentre",
                10,
                Surface::Rim,
                Hit::OffCentre,
            ),
            (
                "fall,high,fixture,1,disappearing,idle",
                1,
                Surface::Disappearing,
                Hit::Idle,
            ),
        ] {
            let trial = Trial::parse(text).unwrap();
            assert_eq!(
                (trial.capacity, trial.surface, trial.hit),
                (capacity, surface, hit)
            );
        }
    }

    #[test]
    fn trial_rejects_the_wrong_number_of_fields() {
        for text in [
            "",
            "capsule",
            "capsule,high,wide,10,flat",
            "capsule,high,wide,10,flat,idle,extra",
            "capsule,high,wide,10,flat,idle,",
        ] {
            assert_eq!(Trial::parse(text), Err(invalid(text)));
        }
    }

    #[test]
    fn trial_rejects_each_malformed_field() {
        for text in [
            "walk,high,wide,10,flat,idle",
            "Capsule,high,wide,10,flat,idle",
            " capsule,high,wide,10,flat,idle",
            "capsule,low,wide,10,flat,idle",
            "capsule,HIGH,wide,10,flat,idle",
            "capsule,high,far,10,flat,idle",
            "capsule,high,,10,flat,idle",
            "capsule,high,wide,,flat,idle",
            "capsule,high,wide,ten,flat,idle",
            "capsule,high,wide,-1,flat,idle",
            "capsule,high,wide,0,flat,idle",
            "capsule,high,wide,2,flat,idle",
            "capsule,high,wide,41,flat,idle",
            "capsule,high,wide, 10,flat,idle",
            "capsule,high,wide,10,floor,idle",
            "capsule,high,wide,10,Flat,idle",
            "capsule,high,wide,10,flat,typo",
            "capsule,high,wide,10,flat,off-centre",
            "capsule,high,wide,10,flat,",
        ] {
            assert_eq!(Trial::parse(text), Err(invalid(text)));
        }
    }

    #[test]
    fn trial_keeps_the_stock_and_fixture_rig_rules() {
        for text in [
            "fall,stock,close,1,flat,idle",
            "fall,stock,fixture,5,flat,idle",
        ] {
            assert_eq!(
                Trial::parse(text).unwrap_err(),
                "--soldier-probe: stock is a single-rig reference"
            );
        }
        assert_eq!(
            Trial::parse("capsule,high,fixture,5,flat,idle").unwrap_err(),
            "--soldier-probe: a fixture uses one rig"
        );
    }
}
