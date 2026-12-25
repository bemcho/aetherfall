//! The place names over the new Rock City (step 2c of the Rock City plan). L shows and hides them
//! (owner decision 2026-12-18: "yes and some toggle key").
//!
//! Each name points at one spot of its building, from `data/home/city_names.ron`: the middle of a
//! module's roof, the middle of the one roof the table gives a Place (for a module that holds more
//! than its building), the middle of a free court, or a spot of the Tally Wall the table measures
//! (its slab's top, the Library marker over it, a line of its plaque). The modules' roofs come
//! from `bounds` of each module in the city's `threshold/placement.json`, which the city's own check
//! has read into `NewCity`, the others and the Tally Wall from the city's table; this module reads
//! no file. The points are worked out once, when the names first stand. A row whose module the city
//! does not have is one clear message in the log, and no name stands.
//!
//! Both previews spawn read-only names. Live Home keeps its interactive labels, the Library button
//! among them, and moves only their anchors onto the same points. Every one of these is `Fanned`:
//! `label_fan.rs` keeps the chips off each other and off the HUD windows, with a line to the point.
//! L and F3 stash the live anchors in `hide.rs` and restore the same points.
//!
//! The preview names exist only in a visible preview with the choice `Shown`. Hiding them takes
//! their entities away and showing them spawns the labels anew, so a hidden name takes no label
//! space from the others. A new label stays hidden until its first layout. The choice lives in a
//! resource shared with the interactive live labels across F3 and the F9 trip.

use std::fmt;

use bevy::prelude::*;
use gt_settings::{Dialog, SettingsSystems, settings_closed};
use serde::Deserialize;

use super::{NewCity, shows};
use crate::{
    AppState,
    home::{
        HomeMode, HomeScene,
        driver::HomeLook,
        layout::{Place, TableLayout},
        library::LibraryMarker,
        scene::{PlaceLabel, label_at},
    },
    pause::pause_closed,
    scene::TIDEWARDEN_PYLON,
    ui_theme::UiTheme,
    widgets::{Fanned, WorldAnchor},
};

const NAMES_RON: &str = include_str!("../../../../../../data/home/city_names.ron");

/// What the last L press asked for.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum NameLabels {
    #[default]
    Shown,
    Hidden,
}

impl NameLabels {
    fn toggled(self) -> Self {
        match self {
            Self::Shown => Self::Hidden,
            Self::Hidden => Self::Shown,
        }
    }
}

/// One place name standing over the city.
#[derive(Component)]
struct CityName;

/// The rows of `city_names.ron`.
#[derive(Resource, Deserialize)]
struct NameRows {
    names: Vec<NameRow>,
}

#[derive(Deserialize)]
struct NameRow {
    /// The key of the words in `text.ron`.
    text: String,
    anchor: Anchor,
}

#[derive(Deserialize)]
enum Anchor {
    /// The middle of the module's roof.
    Roof(String),
    /// The middle of the one roof the table gives this Place. For a Place whose module holds more
    /// than the building, as the Covenant Lamp's holds the pond about its tower, or less, as the
    /// second Bench hall's, whose copper roof is in the part of all the barrel roofs.
    PlaceRoof(Place),
    /// The middle of a free court, `ground_m` above the city root.
    Court {
        east: f32,
        south: f32,
        ground_m: f32,
    },
    /// The middle of the top of the Tally Wall's box in the table: the measured slab.
    TallyWall,
    /// The table's Library marker over the Tally Wall, where the live Library button stands.
    LibraryMarker,
    /// The line of the Tally Wall's plaque the table gives this one of the nine names.
    TallyName(usize),
}

impl NameRows {
    /// The rows the game ships. They are checked by the tests, so a bad file stops the game at its
    /// start, as `builtin_table` does.
    fn builtin() -> Self {
        ron::from_str(NAMES_RON).unwrap_or_else(|error| panic!("data/home/city_names.ron: {error}"))
    }

    /// Where every name stands, `east, up, south` in metres, over the city of `table`.
    fn place(&self, city: &NewCity, table: &TableLayout) -> Result<Vec<NamePlace>, MissingModule> {
        self.names
            .iter()
            .map(|row| row.place(city, table))
            .collect()
    }
}

impl NameRow {
    fn place(&self, city: &NewCity, table: &TableLayout) -> Result<NamePlace, MissingModule> {
        let root_m = table.root_height_m();
        let point = match &self.anchor {
            Anchor::Roof(id) => {
                let module = city.bounds_of(id).ok_or_else(|| self.missing(id))?;
                Vec3::new(
                    module.middle_east(),
                    root_m + module.top(),
                    module.middle_south(),
                )
            }
            Anchor::PlaceRoof(place) => middle_of_the_one_roof(table, *place).ok_or_else(|| {
                self.missing(&format!("a single roof of {} in the table", place.key()))
            })?,
            Anchor::Court {
                east,
                south,
                ground_m,
            } => Vec3::new(*east, root_m + ground_m, *south),
            Anchor::TallyWall => {
                let slab = table.place_box(Place::TallyWall);
                let [east, south] = slab.centre_m.map(|metres| metres as f32);
                Vec3::new(east, table.roof_alt_m(slab), south)
            }
            Anchor::LibraryMarker => table_point(table.tally_wall.library_marker),
            Anchor::TallyName(line) => table
                .tally_wall
                .name_points
                .get(*line)
                .copied()
                .map(table_point)
                .ok_or_else(|| self.missing(&format!("tally_wall.name_points[{line}]")))?,
        };
        Ok(NamePlace {
            text: self.text.clone(),
            point,
        })
    }

    fn missing(&self, module: &str) -> MissingModule {
        MissingModule {
            module: module.to_owned(),
            text: self.text.clone(),
        }
    }
}

/// The middle of the top of the roof the table gives `place`; `None` unless it has exactly one.
fn middle_of_the_one_roof(table: &TableLayout, place: Place) -> Option<Vec3> {
    let mut roofs = table.roofs().filter(|roof| roof.place == Some(place));
    let roof = roofs.next()?;
    if roofs.next().is_some() {
        return None;
    }
    let bounds = roof.bounds();
    let middle = (bounds.min + bounds.max) / 2.0;
    Some(Vec3::new(middle.x, bounds.max.y, middle.z))
}

/// A table point `[east, south, altitude]` in whole metres, the altitude above sea level.
fn table_point([east, south, altitude]: [i32; 3]) -> Vec3 {
    Vec3::new(east as f32, altitude as f32, south as f32)
}

/// A name and the point it stands on.
#[derive(Clone, Debug, PartialEq)]
struct NamePlace {
    text: String,
    point: Vec3,
}

/// A row of `city_names.ron` whose module the city does not have. One line of the log says it,
/// once.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MissingModule {
    module: String,
    text: String,
}

impl fmt::Display for MissingModule {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "city_names.ron puts {} over {}, which the city does not have",
            self.text, self.module
        )
    }
}

/// Where the names stand: not worked out yet, worked out, or refused for one reason. Worked out
/// once, so a refusal is logged once and L does not work the points out again.
#[derive(Resource, Debug, Default, PartialEq)]
enum NamePlaces {
    #[default]
    Unplaced,
    Ready(Vec<NamePlace>),
    Refused(MissingModule),
}

impl NamePlaces {
    fn work_out(rows: &NameRows, city: &NewCity, table: &TableLayout) -> Self {
        match rows.place(city, table) {
            Ok(places) => Self::Ready(places),
            Err(problem) => {
                warn!("City names not shown: {problem}");
                Self::Refused(problem)
            }
        }
    }
}

pub(super) fn add(app: &mut App) {
    app.init_resource::<NameLabels>()
        .init_resource::<NamePlaces>()
        .insert_resource(NameRows::builtin())
        .add_systems(
            PreUpdate,
            // L controls whichever set of labels is currently in use.
            toggle_on_l
                .run_if(shows)
                .run_if(pause_closed)
                .run_if(settings_closed())
                .run_if(not(any_with_component::<Dialog>))
                .after(SettingsSystems::Actions)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(
            Update,
            (
                anchor_live_names
                    .run_if(shows)
                    .run_if(resource_equals(HomeMode::Live)),
                stand_names
                    .run_if(names_wanted)
                    .run_if(not(any_with_component::<CityName>)),
                take_names_away
                    .run_if(not(names_wanted))
                    .run_if(any_with_component::<CityName>),
            )
                .after(super::CityUpdate)
                .run_if(in_state(AppState::Home)),
        );
}

type LiveNames<'w, 's> = Query<
    'w,
    's,
    (Option<&'static PlaceLabel>, &'static mut WorldAnchor),
    Or<(With<PlaceLabel>, With<LibraryMarker>)>,
>;

/// Points live Home's place labels and the Library button at the same spots as the preview names,
/// without spawning chips of their own. A place without a row keeps its Table point.
fn anchor_live_names(
    rows: Res<NameRows>,
    city: Res<NewCity>,
    look: Res<HomeLook>,
    mut labels: LiveNames,
) {
    for (label, mut anchor) in &mut labels {
        if !anchor.is_added() && !city.is_changed() && !look.is_changed() {
            continue;
        }
        let key = label.map_or_else(
            || "library.title".to_owned(),
            |label| format!("places.{}", label.0.key()),
        );
        let Some(row) = rows.names.iter().find(|row| row.text == key) else {
            continue;
        };
        if let Ok(name) = row.place(&city, &look.table) {
            anchor.0 = name.point;
        }
    }
}

/// Live Home keeps its interactive labels; the previews spawn the names.
fn names_wanted(
    choice: Res<NameLabels>,
    city: Option<Res<NewCity>>,
    mode: Option<Res<HomeMode>>,
) -> bool {
    *choice == NameLabels::Shown && mode.as_deref() != Some(&HomeMode::Live) && shows(city, mode)
}

fn toggle_on_l(keys: Res<ButtonInput<KeyCode>>, mut choice: ResMut<NameLabels>) {
    if keys.just_pressed(KeyCode::KeyL) {
        *choice = choice.toggled();
        info!("City names: {:?}", *choice);
    }
}

fn stand_names(
    mut commands: Commands,
    rows: Res<NameRows>,
    mut places: ResMut<NamePlaces>,
    city: Res<NewCity>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    if *places == NamePlaces::Unplaced {
        *places = NamePlaces::work_out(&rows, &city, &look.table);
    }
    let NamePlaces::Ready(places) = &*places else {
        return;
    };
    for place in places {
        commands.spawn((
            CityName,
            HomeScene,
            Fanned,
            label_at(
                place.point,
                &theme,
                look.text.line(&place.text),
                TIDEWARDEN_PYLON,
            ),
        ));
    }
}

fn take_names_away(mut commands: Commands, standing: Query<Entity, With<CityName>>) {
    for name in &standing {
        commands.entity(name).despawn();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use af_home::ids::BenchId;
    use bevy::{ecs::change_detection::Tick, ui_widgets::Button};
    use gt_gpu::PipelineBacklog;
    use gt_settings::OpenSettings;
    use gt_stream::StreamedModels;

    use super::*;
    use crate::{
        home::{
            HomeHint, LIVE_TO_BATTLE, PREVIEW_TO_HOME, TO_BATTLE,
            art::city::{Part, Phase, files::Bounds, hide::LiveLabel},
            layout::{Place, TableLayout, builtin_table},
            library::LibraryMarker,
            live_home_app, live_home_playtest_app,
            scene::{PlaceLabel, SilhouetteLabel, SilhouetteView},
            tests::{
                add_headless_visibility, assert_no_legacy_effects, run, set_camera_viewport,
                settled, shut_gates,
            },
            text::HomeText,
        },
        pause::MatchPhase,
        scene::HomeCover,
        tests::{Scratch, launch_app_with, tap},
        ui_feedback::Interactive,
        widgets::{LeaderDot, LeaderLine, WorldAnchorExclusion},
    };

    const ROOT_M: f32 = 1_600.0;
    const THIRTEEN: usize = 13;
    /// Every name has its own point: the Tally Wall, its Library and Ember Shelf no longer share
    /// the retired west plaza wall's roof.
    const POINTS: usize = 13;

    /// The modules the shipped rows stand over, in the order of the made-up city.
    const MODULES: [&str; 8] = [
        "weigh-house",
        "south-works",
        "rc-10-compass-vault",
        "rc-39-southwest-house",
        "rc-33-west-long-hall",
        "garden-15-copper-conservatory",
        "rc-50-west-stair-lantern",
        "rc-52-northeast-dome",
    ];

    /// A made-up box for the module with this index: nothing like the real city's, and each of
    /// them different from the others.
    fn made_up(index: usize) -> Bounds {
        let step = index as f32;
        Bounds {
            min: [10.0 * step, 5.0, 20.0 * step],
            max: [10.0 * step + 8.0, 40.0 + step, 20.0 * step + 12.0],
        }
    }

    fn made_up_module(id: &str) -> Bounds {
        made_up(MODULES.iter().position(|module| *module == id).unwrap())
    }

    /// The made-up city, without the module `leaving_out`, with the phase `Shown`.
    fn shown_city(leaving_out: &str) -> NewCity {
        let parts = MODULES
            .into_iter()
            .enumerate()
            .filter(|(_, id)| *id != leaving_out)
            .map(|(index, id)| Part {
                id: id.to_owned(),
                path: id,
                translation: Vec3::ZERO,
                bounds: made_up(index),
            })
            .collect();
        NewCity {
            phase: Phase::Shown,
            parts,
            ..NewCity::awaiting()
        }
    }

    fn places_over_the_made_up_city() -> Vec<NamePlace> {
        NameRows::builtin()
            .place(&shown_city(""), &builtin_table())
            .unwrap()
    }

    fn point_of(places: &[NamePlace], text: &str) -> Vec3 {
        places
            .iter()
            .find(|place| place.text == text)
            .unwrap_or_else(|| panic!("no name {text}"))
            .point
    }

    fn middle_of_the_roof_of(module: &str) -> Vec3 {
        let module = made_up_module(module);
        Vec3::new(
            module.middle_east(),
            ROOT_M + module.top(),
            module.middle_south(),
        )
    }

    #[test]
    fn each_name_stands_on_the_middle_of_its_own_roof() {
        let places = places_over_the_made_up_city();
        for (text, module) in [
            ("places.weigh_house", "weigh-house"),
            ("places.cradle", "south-works"),
            ("places.vault", "rc-10-compass-vault"),
            ("places.bench_hall_1", "rc-39-southwest-house"),
            ("places.tree_wall", "garden-15-copper-conservatory"),
        ] {
            assert_eq!(
                point_of(&places, text),
                middle_of_the_roof_of(module),
                "{text} over {module}: without the placement's bounds and the root height it \
                 would stand at the old base's height"
            );
        }
    }

    #[test]
    fn a_name_whose_module_is_not_its_building_stands_on_the_roof_the_table_gives() {
        let table = builtin_table();
        let names = places_over_the_made_up_city();
        for (text, place, module) in [
            (
                "places.covenant_lamp",
                Place::CovenantLamp,
                "holds the pond too, whose middle is not the tower",
            ),
            (
                "places.bench_hall_2",
                Place::BenchHall(BenchId(1)),
                "has no roof, which is in the part of the barrel roofs",
            ),
            (
                "places.watch_stair",
                Place::WatchStair,
                "has no dome, which is in the part of the domes",
            ),
        ] {
            let building = table.place_box(place);
            let [east, south] = building.centre_m.map(|metres| metres as f32);
            assert_eq!(
                point_of(&names, text),
                Vec3::new(east, table.roof_alt_m(building), south),
                "the module of {text} {module}"
            );
        }
    }

    #[test]
    fn the_covenant_lamps_name_follows_its_roof_and_no_other_name_moves() {
        let mut table = builtin_table();
        let city = shown_city("");
        let before = NameRows::builtin().place(&city, &table).unwrap();
        let lamp = table
            .places
            .iter_mut()
            .find(|part| part.place == Place::CovenantLamp)
            .unwrap();
        lamp.centre_m[0] += 6;
        lamp.foot_cm += 200;
        let after = NameRows::builtin().place(&city, &table).unwrap();
        for (old, new) in before.iter().zip(&after) {
            let moved = if old.text == "places.covenant_lamp" {
                Vec3::new(6.0, 2.0, 0.0)
            } else {
                Vec3::ZERO
            };
            assert_eq!(new.point - old.point, moved, "{}", old.text);
        }
    }

    #[test]
    fn a_place_without_exactly_one_roof_is_one_clear_message() {
        let mut none = builtin_table();
        none.places.retain(|part| part.place != Place::CovenantLamp);
        let mut two = builtin_table();
        let lamps = builtin_table().places.into_iter();
        two.places
            .extend(lamps.filter(|part| part.place == Place::CovenantLamp));
        for table in [none, two] {
            let problem = NameRows::builtin()
                .place(&shown_city(""), &table)
                .expect_err("the lamp has no roof of its own to stand on");
            assert_eq!(
                problem.to_string(),
                "city_names.ron puts places.covenant_lamp over a single roof of covenant_lamp in the \
                 table, which the city does not have"
            );
        }
    }

    /// The measured west arcade slab, the Library marker over it and the plaque's ninth name, all
    /// from the table, so the three names follow the release's own layout.
    #[test]
    fn the_wall_names_point_at_the_measured_slab_its_library_marker_and_its_plaque() {
        let table = builtin_table();
        let places = places_over_the_made_up_city();
        let slab = table.place_box(Place::TallyWall);
        let [east, south] = slab.centre_m.map(|metres| metres as f32);
        assert_eq!(
            point_of(&places, "places.tally_wall"),
            Vec3::new(east, table.roof_alt_m(slab), south),
            "the middle of the slab's top"
        );
        let point = |[east, south, altitude]: [i32; 3]| {
            Vec3::new(east as f32, altitude as f32, south as f32)
        };
        assert_eq!(
            point_of(&places, "library.title"),
            point(table.tally_wall.library_marker),
            "the Library marker over the slab, where the live Library button stands"
        );
        assert_eq!(
            point_of(&places, "nine_falls.8"),
            point(table.tally_wall.name_points[8]),
            "Ember Shelf's own line on the plaque, where live Home writes it"
        );
    }

    #[test]
    fn the_wall_names_follow_a_moved_slab_marker_and_plaque() {
        let mut table = builtin_table();
        let city = shown_city("");
        let before = NameRows::builtin().place(&city, &table).unwrap();
        let slab = table
            .places
            .iter_mut()
            .find(|part| part.place == Place::TallyWall)
            .unwrap();
        slab.centre_m[0] += 10;
        slab.foot_cm += 300;
        table.tally_wall.library_marker[1] -= 4;
        table.tally_wall.name_points[8][2] += 2;
        let after = NameRows::builtin().place(&city, &table).unwrap();
        for (text, moved) in [
            ("places.tally_wall", Vec3::new(10.0, 3.0, 0.0)),
            ("library.title", Vec3::new(0.0, 0.0, -4.0)),
            ("nine_falls.8", Vec3::new(0.0, 2.0, 0.0)),
        ] {
            assert_eq!(
                point_of(&after, text) - point_of(&before, text),
                moved,
                "{text}"
            );
        }
        assert_eq!(
            point_of(&after, "places.vault"),
            point_of(&before, "places.vault")
        );
    }

    #[test]
    fn no_row_stands_over_the_retired_west_plaza_wall() {
        for row in &NameRows::builtin().names {
            if let Anchor::Roof(id) = &row.anchor {
                assert_ne!(id, "rc-11-west-plaza-wall", "{}", row.text);
            }
        }
    }

    #[test]
    fn each_plot_name_stands_on_the_middle_of_its_court() {
        let places = places_over_the_made_up_city();
        // The courts of tools/test_city_plot_rows.py, 56 x 40 m at east -337 to -281.
        for (text, south) in [("places.plot_1", -270.0), ("places.plot_2", -228.0)] {
            assert_eq!(
                point_of(&places, text),
                Vec3::new(-309.0, ROOT_M + 1.6, south),
                "{text}"
            );
        }
    }

    #[test]
    fn the_shipped_rows_are_the_thirteen_names_of_the_plan() {
        let rows = NameRows::builtin();
        let texts: BTreeSet<&str> = rows.names.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(rows.names.len(), THIRTEEN);
        assert_eq!(
            texts,
            BTreeSet::from([
                "places.weigh_house",
                "places.cradle",
                "places.tally_wall",
                "library.title",
                "nine_falls.8",
                "places.vault",
                "places.bench_hall_1",
                "places.bench_hall_2",
                "places.tree_wall",
                "places.covenant_lamp",
                "places.watch_stair",
                "places.plot_1",
                "places.plot_2",
            ])
        );
        let text = HomeText::builtin().unwrap();
        for row in &rows.names {
            assert!(
                !text.line(&row.text).is_empty(),
                "{}: a name without words",
                row.text
            );
        }
    }

    #[test]
    fn every_module_the_shipped_rows_stand_over_is_one_the_tests_know() {
        for row in &NameRows::builtin().names {
            if let Anchor::Roof(id) = &row.anchor {
                assert!(
                    MODULES.contains(&id.as_str()),
                    "{id}: add it to MODULES, or the placing tests would refuse the row"
                );
            }
        }
    }

    #[test]
    fn the_tests_use_the_height_of_the_city_root_the_game_has() {
        assert_eq!(builtin_table().root_height_m(), ROOT_M);
    }

    #[test]
    fn a_row_whose_module_is_not_in_the_city_is_one_clear_message() {
        let problem = NameRows::builtin()
            .place(&shown_city("weigh-house"), &builtin_table())
            .expect_err("the Weigh House has nothing to stand over");
        assert_eq!(
            problem,
            MissingModule {
                module: "weigh-house".into(),
                text: "places.weigh_house".into()
            },
            "without the lookup's error the missing module would be an unwrap's panic"
        );
        assert_eq!(
            problem.to_string(),
            "city_names.ron puts places.weigh_house over weigh-house, which the city \
             does not have"
        );
    }

    fn rock_city_over(scratch: &Scratch, city: NewCity) -> App {
        let mut app = settled(launch_app_with(
            scratch,
            &["--rock-city"],
            add_headless_visibility,
        ));
        app.insert_resource(city);
        run(&mut app, 3);
        app
    }

    fn standing(app: &mut App) -> usize {
        let world = app.world_mut();
        world
            .query_filtered::<(), With<CityName>>()
            .iter(world)
            .count()
    }

    fn points_standing(app: &mut App) -> BTreeSet<[u32; 3]> {
        let world = app.world_mut();
        world
            .query_filtered::<&WorldAnchor, With<CityName>>()
            .iter(world)
            .map(|anchor| anchor.0.to_array().map(f32::to_bits))
            .collect()
    }

    fn choice(app: &App) -> NameLabels {
        *app.world().resource::<NameLabels>()
    }

    // Install the city before add_game chooses which label systems to register.
    // Use simple boxes at opening-view scale, in MODULES order. The wall's three names come
    // from the table's slab, marker and plaque, not from a module.
    fn opening_app(scratch: &Scratch, mode: HomeMode) -> App {
        let save = scratch.0.join("month.ron");
        let flags: &[&str] = match mode {
            HomeMode::Live => &[
                "--home",
                "--continue",
                "--home-save",
                save.to_str().unwrap(),
                "--agent-playtest",
            ],
            HomeMode::RockCity => &["--rock-city"],
            HomeMode::Preview => unreachable!("F3 starts in live Home"),
        };
        let mut app = launch_app_with(scratch, flags, |app| {
            add_headless_visibility(app);
            let mut city = shown_city("");
            city.phase = Phase::Streaming;
            let mut models = StreamedModels::new(1 << 30);
            // East, top, south and half-depth, in metres.
            let boxes = [
                (10., 115., -110., 115.),
                (270., 45., 75., 35.),
                (205., 45., -175., 40.),
                (-140., 25., 280., 20.),
                (-265., 30., 235., 20.),
                (285., 35., 220., 20.),
                (-35., 45., 245., 20.),
                (420., 45., -240., 15.),
            ];
            for (part, (x, top, z, depth)) in city.parts.iter_mut().zip(boxes) {
                part.bounds = Bounds {
                    min: [x - 10., 0., z - depth],
                    max: [x + 10., top, z + depth],
                };
                models.estimate(part.path, 1);
                models.pin(part.path);
                models.insert_resident(part.path, Handle::default());
            }
            app.insert_resource(city)
                .insert_resource(models)
                .insert_resource(PipelineBacklog::default());
        });
        run(&mut app, 20);
        assert!(app.world_mut().run_system_cached(shows).unwrap());
        let world = app.world_mut();
        let covers: Vec<_> = world
            .query_filtered::<Entity, With<HomeCover>>()
            .iter(world)
            .collect();
        for cover in covers {
            world.despawn(cover);
        }
        app
    }

    type PreviewChip = Or<(With<CityName>, With<SilhouetteLabel>)>;

    // Supply the measurements missing without UI layout. Use the wider plot
    // and widest building chip for their groups, then let project_anchors
    // apply the real viewport, exclusion and overlap rules.
    fn measure_chips(
        mut chips: Query<(&Children, &mut ComputedNode), PreviewChip>,
        words: Query<&Text>,
    ) {
        for (children, mut node) in &mut chips {
            let text = &words.get(children[0]).unwrap().0;
            let width = if text.starts_with("Plot ") {
                58.0
            } else {
                116.0
            };
            node.unrounded_size = Vec2::new(width, 25.6);
            node.inverse_scale_factor = 1.0;
        }
    }

    #[test]
    fn f3_and_dedicated_preview_project_all_thirteen_names_at_1280_by_720() {
        for mode in [HomeMode::Live, HomeMode::RockCity] {
            let scratch = Scratch::new("city-names-opening");
            let mut app = opening_app(&scratch, mode);
            if mode == HomeMode::Live {
                tap(&mut app, KeyCode::F3);
                assert_eq!(*app.world().resource::<HomeMode>(), HomeMode::Preview);
            }
            let world = app.world_mut();
            set_camera_viewport(world, UVec2::new(1280, 720));
            world.run_system_cached(measure_chips).unwrap();
            let hint = world
                .query_filtered::<Entity, (With<HomeHint>, With<WorldAnchorExclusion>)>()
                .single(world)
                .unwrap();
            world.entity_mut(hint).insert((
                ComputedNode {
                    size: Vec2::new(290., 90.),
                    inverse_scale_factor: 1.0,
                    ..default()
                },
                UiGlobalTransform::from_xy(160., 60.),
            ));
            app.update();
            assert!(live_anchors(&mut app).is_empty());
            assert_eq!(standing(&mut app), THIRTEEN);
            assert_eq!(points_standing(&mut app).len(), POINTS);
            let world = app.world_mut();
            assert_no_legacy_effects(world);
            let visible = world
                .query_filtered::<&Visibility, With<CityName>>()
                .iter(world)
                .filter(|v| **v == Visibility::Inherited)
                .count();
            assert_eq!(visible, THIRTEEN, "launch mode {mode:?}");
        }
    }

    fn live_anchors(app: &mut App) -> Vec<(Entity, Vec3)> {
        let world = app.world_mut();
        let mut anchors: Vec<_> = world
            .query_filtered::<(Entity, &WorldAnchor), With<LiveLabel>>()
            .iter(world)
            .map(|(id, anchor)| (id, anchor.0))
            .collect();
        anchors.sort_by_key(|(id, _)| *id);
        anchors
    }

    #[test]
    fn mandatory_home_swaps_labels_on_f3_and_restores_live_interaction() {
        let scratch = Scratch::new("city-names-swap");
        let mut app = opening_app(&scratch, HomeMode::Live);
        let world = app.world_mut();
        let library = world
            .query_filtered::<Entity, With<LibraryMarker>>()
            .single(world)
            .unwrap();
        assert_no_legacy_effects(app.world_mut());
        let original = live_anchors(&mut app);
        assert!(original.iter().any(|(id, _)| *id == library));
        assert_eq!(standing(&mut app), 0);

        tap(&mut app, KeyCode::F3);
        assert_no_legacy_effects(app.world_mut());
        assert!(live_anchors(&mut app).is_empty());
        assert_eq!(standing(&mut app), THIRTEEN);
        assert_eq!(
            app.world().get::<Pickable>(library),
            Some(&Pickable::IGNORE)
        );
        for expected in [6, 0] {
            tap(&mut app, KeyCode::F2);
            let world = app.world_mut();
            assert_no_legacy_effects(world);
            let blocks = world
                .query_filtered::<&Visibility, With<SilhouetteView>>()
                .iter(world)
                .filter(|v| **v != Visibility::Hidden)
                .count();
            assert_eq!(blocks, expected);
            assert_eq!(
                world
                    .query_filtered::<&WorldAnchor, With<SilhouetteLabel>>()
                    .iter(world)
                    .count(),
                6
            );
            assert_eq!(standing(&mut app), THIRTEEN);
        }
        tap(&mut app, KeyCode::F3);
        assert_eq!(standing(&mut app), 0);
        assert_no_legacy_effects(app.world_mut());
        assert_eq!(live_anchors(&mut app), original);
        assert_eq!(
            app.world().get::<Pickable>(library),
            Some(&Pickable::default())
        );

        tap(&mut app, KeyCode::KeyL);
        tap(&mut app, KeyCode::F3);
        assert_no_legacy_effects(app.world_mut());
        assert!(live_anchors(&mut app).is_empty());
        assert_eq!(standing(&mut app), 0);
        tap(&mut app, KeyCode::KeyL);
        assert_eq!(standing(&mut app), THIRTEEN);
        tap(&mut app, KeyCode::F9);
        assert_eq!(standing(&mut app), 0);
        tap(&mut app, KeyCode::F9);
        run(&mut app, 20);
        assert_eq!(standing(&mut app), THIRTEEN);
        assert_no_legacy_effects(app.world_mut());
        assert!(live_anchors(&mut app).is_empty());
    }

    /// Lines and dots standing in the world, whoever they belong to.
    fn leader_parts(app: &mut App) -> usize {
        let world = app.world_mut();
        world
            .query_filtered::<(), Or<(With<LeaderLine>, With<LeaderDot>)>>()
            .iter(world)
            .count()
    }

    #[test]
    fn every_city_name_is_fanned_and_has_a_line() {
        let scratch = Scratch::new("city-names-fanned");
        let mut app = rock_city_over(&scratch, shown_city(""));
        let world = app.world_mut();
        let names: Vec<Entity> = world
            .query_filtered::<Entity, With<CityName>>()
            .iter(world)
            .collect();
        assert_eq!(names.len(), THIRTEEN);
        let mut parts = world.query::<(&ChildOf, Has<LeaderLine>, Has<LeaderDot>)>();
        for name in names {
            assert!(world.get::<Fanned>(name).is_some());
            let (lines, dots) = parts
                .iter(world)
                .filter(|(parent, ..)| parent.parent() == name)
                .fold((0, 0), |(l, d), (_, line, dot)| {
                    (l + usize::from(line), d + usize::from(dot))
                });
            assert_eq!((lines, dots), (1, 1), "one line and one dot for each name");
        }
    }

    #[test]
    fn l_and_f3_leave_no_line_or_dot_behind() {
        let scratch = Scratch::new("city-names-no-orphans");
        let mut app = opening_app(&scratch, HomeMode::Live);
        let world = app.world_mut();
        let fanned_live = world
            .query_filtered::<(), (With<Fanned>, With<LiveLabel>)>()
            .iter(world)
            .count();
        let fanned_districts = world
            .query_filtered::<(), (With<Fanned>, With<SilhouetteLabel>)>()
            .iter(world)
            .count();
        let fanned_live_home = 2 * (fanned_live + fanned_districts);
        assert_eq!(leader_parts(&mut app), fanned_live_home);

        tap(&mut app, KeyCode::F3);
        assert_eq!(
            leader_parts(&mut app),
            fanned_live_home + 2 * THIRTEEN,
            "the preview names add their own; the live ones stay with their stashed labels"
        );
        tap(&mut app, KeyCode::KeyL);
        assert_eq!(leader_parts(&mut app), fanned_live_home);
        tap(&mut app, KeyCode::KeyL);
        tap(&mut app, KeyCode::F3);
        assert_eq!(leader_parts(&mut app), fanned_live_home);
    }

    #[test]
    fn live_place_labels_take_their_anchor_from_the_rows_without_offsets() {
        let scratch = Scratch::new("city-names-live-rows");
        let mut app = opening_app(&scratch, HomeMode::Live);
        let table: &TableLayout = &app.world().resource::<HomeLook>().table;
        let places = NameRows::builtin()
            .place(app.world().resource::<NewCity>(), table)
            .unwrap();
        let world = app.world_mut();
        let mut labels = world.query::<(
            &WorldAnchor,
            &UiTransform,
            Option<&PlaceLabel>,
            Has<LibraryMarker>,
        )>();
        let mut anchored = 0;
        for (anchor, transform, label, library) in labels.iter(world) {
            let key = match (label, library) {
                (Some(label), _) => format!("places.{}", label.0.key()),
                (None, true) => "library.title".to_owned(),
                (None, false) => continue,
            };
            assert_eq!(anchor.0, point_of(&places, &key), "{key}");
            assert_eq!(
                transform.translation,
                Val2::percent(-50.0, -100.0),
                "{key}: the fan places the chip, not a per-name offset"
            );
            anchored += 1;
        }
        assert_eq!(
            anchored,
            THIRTEEN - 1,
            "every place and the Library, not Ember Shelf"
        );
    }

    #[test]
    fn the_names_stand_over_their_points_while_the_new_city_shows() {
        let scratch = Scratch::new("city-names-stand");
        let mut app = rock_city_over(&scratch, shown_city(""));
        assert_eq!(standing(&mut app), THIRTEEN);
        let expected: BTreeSet<[u32; 3]> = places_over_the_made_up_city()
            .iter()
            .map(|place| place.point.to_array().map(f32::to_bits))
            .collect();
        assert_eq!(
            points_standing(&mut app),
            expected,
            "a label is anchored at the point of its row"
        );
    }

    #[test]
    fn no_name_stands_while_the_new_city_does_not_show() {
        let scratch = Scratch::new("city-names-not-shown");
        let mut app = rock_city_over(&scratch, shown_city(""));
        assert_eq!(standing(&mut app), THIRTEEN);

        // Losing a part must leave neither label set in the layout.
        app.insert_resource(NewCity::awaiting());
        run(&mut app, 2);
        assert_eq!(standing(&mut app), 0);
        assert!(live_anchors(&mut app).is_empty());
    }

    #[test]
    fn preview_names_do_not_duplicate_live_labels() {
        let scratch = Scratch::new("city-names-live");
        let mut app = settled(live_home_app(&scratch, add_headless_visibility));
        app.insert_resource(shown_city(""));
        run(&mut app, 3);
        assert_eq!(
            standing(&mut app),
            0,
            "live labels belong to the interactive scene"
        );
    }

    #[test]
    fn l_hides_the_names_and_l_shows_them() {
        let scratch = Scratch::new("city-names-toggle");
        let mut app = rock_city_over(&scratch, shown_city(""));

        tap(&mut app, KeyCode::KeyL);
        assert_eq!(choice(&app), NameLabels::Hidden);
        assert_eq!(
            standing(&mut app),
            0,
            "without the key the names stay; without the take-away they stay in sight"
        );
        run(&mut app, 3);
        assert_eq!(standing(&mut app), 0, "and stay away");

        tap(&mut app, KeyCode::KeyL);
        assert_eq!(choice(&app), NameLabels::Shown);
        assert_eq!(standing(&mut app), THIRTEEN, "L again brings all of them");
    }

    #[test]
    fn the_choice_survives_the_f3_preview() {
        let scratch = Scratch::new("city-names-f3");
        let mut app = settled(live_home_playtest_app(&scratch, add_headless_visibility));
        app.insert_resource(shown_city(""));

        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);
        assert_eq!(standing(&mut app), THIRTEEN, "the preview shows the names");
        tap(&mut app, KeyCode::KeyL);
        assert_eq!(standing(&mut app), 0);

        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);
        tap(&mut app, KeyCode::F3);
        run(&mut app, 3);
        assert_eq!(
            standing(&mut app),
            0,
            "the choice held across a trip to live Home and back"
        );
        tap(&mut app, KeyCode::KeyL);
        assert_eq!(standing(&mut app), THIRTEEN);
    }

    #[test]
    fn the_choice_survives_the_f9_trip() {
        let scratch = Scratch::new("city-names-f9");
        let mut app = rock_city_over(&scratch, shown_city(""));

        tap(&mut app, KeyCode::F9);
        tap(&mut app, KeyCode::F9);
        run(&mut app, 3);
        assert_eq!(
            standing(&mut app),
            THIRTEEN,
            "Home's scene went with the trip and the names stand again"
        );

        tap(&mut app, KeyCode::KeyL);
        tap(&mut app, KeyCode::F9);
        tap(&mut app, KeyCode::F9);
        run(&mut app, 3);
        assert_eq!(choice(&app), NameLabels::Hidden);
        assert_eq!(
            standing(&mut app),
            0,
            "without the resource the trip would bring the names back"
        );
    }

    /// L does nothing while exactly `gates` are shut: each leg names what it proves.
    fn assert_l_does_nothing(app: &mut App, gates: &[&str]) {
        assert_eq!(shut_gates(app), gates);
        tap(app, KeyCode::KeyL);
        assert_eq!(choice(app), NameLabels::Shown, "{gates:?}");
        assert_eq!(standing(app), THIRTEEN, "{gates:?}");
    }

    #[test]
    fn l_does_nothing_while_a_dialog_pause_or_settings_is_open() {
        let scratch = Scratch::new("city-names-modals");
        let mut app = rock_city_over(&scratch, shown_city(""));

        // Only the dialog gate is shut: no Pause menu, no Settings.
        let dialog = app.world_mut().spawn(Dialog::default()).id();
        assert_l_does_nothing(&mut app, &["dialog"]);
        app.world_mut().despawn(dialog);

        // The Pause menu is itself a `Dialog` (`pause.rs`), so this leg shuts the Pause gate and
        // the dialog gate together; the gt_settings menu cannot be opened without its dialog.
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::PauseMenu);
        app.update();
        assert_l_does_nothing(&mut app, &["dialog", "pause"]);
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(MatchPhase::Running);
        app.update();

        // The Settings screen is no `Dialog`: only the Settings gate is shut.
        app.world_mut().write_message(OpenSettings);
        app.update();
        assert_l_does_nothing(&mut app, &["settings"]);
    }

    #[test]
    fn live_home_does_not_change_the_preview_label_preference() {
        let scratch = Scratch::new("city-names-old-base");
        let mut app = settled(live_home_app(&scratch, add_headless_visibility));
        let old_labels = |app: &mut App| {
            let world = app.world_mut();
            world.query::<&PlaceLabel>().iter(world).count()
        };
        let labels_before = old_labels(&mut app);
        assert!(labels_before > 0, "the old base has its labels");

        tap(&mut app, KeyCode::KeyL);
        run(&mut app, 2);
        assert_eq!(
            choice(&app),
            NameLabels::Shown,
            "without the city's `shows` L would change a choice that nothing shows"
        );
        assert_eq!(standing(&mut app), 0);
        assert_eq!(
            old_labels(&mut app),
            labels_before,
            "the old labels stay as they are"
        );
    }

    #[test]
    fn a_name_takes_no_click() {
        let scratch = Scratch::new("city-names-no-click");
        let mut app = rock_city_over(&scratch, shown_city(""));
        let world = app.world_mut();
        let names: Vec<(bool, bool, Option<Pickable>)> = world
            .query_filtered::<EntityRef, With<CityName>>()
            .iter(world)
            .map(|name| {
                (
                    name.contains::<Button>(),
                    name.contains::<Interactive>(),
                    name.get::<Pickable>().copied(),
                )
            })
            .collect();
        assert_eq!(names.len(), THIRTEEN);
        for name in names {
            assert_eq!(
                name,
                (false, false, Some(Pickable::IGNORE)),
                "a button or a pickable chip, like the old Library label, would take a click"
            );
        }
    }

    #[test]
    fn a_module_missing_from_the_city_leaves_the_names_off_with_one_refusal() {
        let scratch = Scratch::new("city-names-refused");
        let mut app = rock_city_over(&scratch, shown_city("weigh-house"));
        run(&mut app, 3);
        assert_eq!(standing(&mut app), 0, "no half set of names");
        let refusal = MissingModule {
            module: "weigh-house".into(),
            text: "places.weigh_house".into(),
        };
        assert_eq!(
            *app.world().resource::<NamePlaces>(),
            NamePlaces::Refused(refusal)
        );
    }

    /// The tick of the last write to the places: it moves when they are worked out again.
    fn places_written(app: &App) -> Tick {
        app.world().resource_ref::<NamePlaces>().last_changed()
    }

    #[test]
    fn the_refusal_is_worked_out_and_logged_once_not_every_frame() {
        let scratch = Scratch::new("city-names-refused-once");
        let mut app = rock_city_over(&scratch, shown_city("weigh-house"));
        let written = places_written(&app);
        run(&mut app, 5);
        assert_eq!(
            places_written(&app),
            written,
            "a refusal that is worked out every frame is a warning every frame"
        );
    }

    #[test]
    fn the_points_are_worked_out_once_however_often_the_names_stand() {
        let scratch = Scratch::new("city-names-worked-out-once");
        let mut app = rock_city_over(&scratch, shown_city(""));
        let written = places_written(&app);
        for _ in 0..2 {
            tap(&mut app, KeyCode::KeyL);
            tap(&mut app, KeyCode::KeyL);
        }
        run(&mut app, 3);
        assert_eq!(standing(&mut app), THIRTEEN);
        assert_eq!(
            places_written(&app),
            written,
            "each L press worked the points out again"
        );
    }

    #[test]
    fn the_rock_city_hints_name_l_and_live_home_has_none() {
        for hint in [TO_BATTLE, PREVIEW_TO_HOME] {
            let first_line = hint.lines().next().unwrap();
            assert!(
                first_line.split(" · ").any(|entry| entry == "L Names"),
                "`L Names` is on line 1, where the F7 and F8 windows do not cover it: {hint}"
            );
        }
        assert!(!LIVE_TO_BATTLE.contains("L Names"));
    }

    /// The Rock City hint stands at the top left, the news chip at the top centre (from x 404 with a
    /// digest) and the Plot names between them, from x 346. Inter Medium at the small text size is
    /// about 6.0 px a character, so lines of at most 46 characters end the hint's box before x 316.
    /// The exact width is measured by `tools/test_city_hints.py` with the font itself.
    #[test]
    fn the_rock_city_hints_are_narrow_enough_to_clear_the_plot_names() {
        for hint in [TO_BATTLE, PREVIEW_TO_HOME] {
            for line in hint.lines() {
                assert!(
                    line.chars().count() <= 46,
                    "{line:?} is wider than the room left of the Plot names"
                );
            }
            assert_eq!(hint.lines().count(), 4, "{hint}");
        }
    }
}
