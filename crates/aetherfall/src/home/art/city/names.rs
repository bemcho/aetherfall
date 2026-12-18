//! The place names over the new Rock City (step 2c of the Rock City plan). Read-only: a name takes
//! no click and starts no flight (those are plan step 7a). L shows and hides them (owner decision
//! 2026-12-18: "yes and some toggle key").
//!
//! Where each name stands is data (`data/home/city_names.ron`): a module of the city, or a free
//! court, and a clearance above its top. The tops come from `bounds.max` of each module in the
//! city's `threshold/placement.json`, read once when the names first stand. A row whose module the
//! placement does not know is one clear message in the log, and no name stands.
//!
//! The names exist only while they show: the new city shows and the choice is `Shown`. Hiding them
//! takes their entities away and showing them spawns the labels anew, so there is nothing to hide
//! after the Table labels' `project_anchors` set their visibility, no flash, and a hidden name
//! takes no label space from the others. A new label stays hidden until its first layout. The choice
//! lives in a resource, so it holds across F3 and the F9 trip, which despawn the labels with Home.

use std::{collections::BTreeMap, fmt, fs, path::Path};

use bevy::prelude::*;
use gt_settings::{Dialog, SettingsSystems, settings_closed};
use serde::Deserialize;

use super::{NewCity, shows};
use crate::{
    AppState,
    home::{HomeMode, HomeScene, driver::HomeLook, scene::label_at},
    pause::pause_closed,
    scene::TIDEWARDEN_PYLON,
    ui_theme::UiTheme,
};

const NAMES_RON: &str = include_str!("../../../../../../data/home/city_names.ron");
/// Where each module's bounds stand, as in `files::PLACEMENT`, which a test keeps in step.
const PLACEMENT: &str = "threshold/placement.json";

/// What the last L press asked for.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
enum NameLabels {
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
    default_clearance_m: f32,
    names: Vec<NameRow>,
}

#[derive(Deserialize)]
struct NameRow {
    /// The key of the words in `text.ron`.
    text: String,
    anchor: Anchor,
    clearance_m: Option<f32>,
}

#[derive(Deserialize)]
enum Anchor {
    /// Over the middle of the module's top.
    Top(String),
    /// Over the middle of the module's south face, at the height of its top plus the clearance.
    SouthFace(String),
    /// Over a free court, `ground_m` above the city root.
    Court {
        east: f32,
        south: f32,
        ground_m: f32,
    },
}

impl NameRows {
    /// The rows the game ships. They are checked by the tests, so a bad file stops the game at its
    /// start, as `builtin_table` does.
    fn builtin() -> Self {
        ron::from_str(NAMES_RON).unwrap_or_else(|error| panic!("data/home/city_names.ron: {error}"))
    }

    /// Where every name stands, `east, up, south` in metres, with the city root `root_m` up.
    fn place(
        &self,
        bounds: &BTreeMap<String, Bounds>,
        root_m: f32,
    ) -> Result<Vec<NamePlace>, NamesProblem> {
        self.names
            .iter()
            .map(|row| self.place_row(row, bounds, root_m))
            .collect()
    }

    fn place_row(
        &self,
        row: &NameRow,
        bounds: &BTreeMap<String, Bounds>,
        root_m: f32,
    ) -> Result<NamePlace, NamesProblem> {
        let clearance_m = row.clearance_m.unwrap_or(self.default_clearance_m);
        let up = |top_m: f32| root_m + top_m + clearance_m;
        let module = |id: &str| {
            bounds.get(id).ok_or_else(|| NamesProblem::MissingModule {
                module: id.to_owned(),
                text: row.text.clone(),
            })
        };
        let point = match &row.anchor {
            Anchor::Top(id) => {
                let module = module(id)?;
                Vec3::new(
                    module.middle_east(),
                    up(module.top()),
                    module.middle_south(),
                )
            }
            Anchor::SouthFace(id) => {
                let module = module(id)?;
                Vec3::new(module.middle_east(), up(module.top()), module.south_face())
            }
            Anchor::Court {
                east,
                south,
                ground_m,
            } => Vec3::new(*east, up(*ground_m), *south),
        };
        Ok(NamePlace {
            text: row.text.clone(),
            point,
        })
    }
}

/// A name and the point it stands on.
#[derive(Clone, Debug, PartialEq)]
struct NamePlace {
    text: String,
    point: Vec3,
}

/// The box of a module in the city's frame: `east, up, south` in metres, up from the city root.
#[derive(Clone, Copy, Deserialize)]
struct Bounds {
    min: [f32; 3],
    max: [f32; 3],
}

impl Bounds {
    fn middle_east(self) -> f32 {
        (self.min[0] + self.max[0]) * 0.5
    }

    fn middle_south(self) -> f32 {
        (self.min[2] + self.max[2]) * 0.5
    }

    fn top(self) -> f32 {
        self.max[1]
    }

    fn south_face(self) -> f32 {
        self.max[2]
    }
}

#[derive(Deserialize)]
struct Placement {
    parts: Vec<PlacedBounds>,
}

#[derive(Deserialize)]
struct PlacedBounds {
    id: String,
    bounds: Bounds,
}

/// Why the names do not stand. One line of the log says it, once.
#[derive(Clone, Debug, PartialEq, Eq)]
enum NamesProblem {
    NoCityFolder(String),
    Unreadable(String),
    Malformed(String),
    MissingModule { module: String, text: String },
}

impl fmt::Display for NamesProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoCityFolder(reason) => write!(formatter, "the city has no folder: {reason}"),
            Self::Unreadable(reason) => write!(formatter, "{PLACEMENT} cannot be read: {reason}"),
            Self::Malformed(reason) => write!(formatter, "{PLACEMENT} is not valid: {reason}"),
            Self::MissingModule { module, text } => write!(
                formatter,
                "city_names.ron puts {text} over the module {module}, which {PLACEMENT} does not have"
            ),
        }
    }
}

fn read_bounds(folder: &Path) -> Result<BTreeMap<String, Bounds>, NamesProblem> {
    let bytes = fs::read(folder.join(PLACEMENT))
        .map_err(|error| NamesProblem::Unreadable(error.to_string()))?;
    let placement: Placement = serde_json::from_slice(&bytes)
        .map_err(|error| NamesProblem::Malformed(error.to_string()))?;
    Ok(placement
        .parts
        .into_iter()
        .map(|part| (part.id, part.bounds))
        .collect())
}

/// Where the names stand: not read yet, read, or refused for one reason.
#[derive(Resource, Debug, Default, PartialEq)]
enum NamePlaces {
    #[default]
    Unread,
    Ready(Vec<NamePlace>),
    Refused(NamesProblem),
}

impl NamePlaces {
    fn read(rows: &NameRows, city: &NewCity, root_m: f32) -> Self {
        let places = city
            .folder
            .as_ref()
            .map_err(|problem| NamesProblem::NoCityFolder(problem.to_string()))
            .and_then(|folder| read_bounds(folder))
            .and_then(|bounds| rows.place(&bounds, root_m));
        match places {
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
            // Like F2: ignored while a dialog, the Pause menu or Settings is open. And, since the
            // old labels stay as they are, ignored while the new city does not show.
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
                stand_names
                    .run_if(names_wanted)
                    .run_if(not(any_with_component::<CityName>)),
                take_names_away
                    .run_if(not(names_wanted))
                    .run_if(any_with_component::<CityName>),
            )
                .run_if(in_state(AppState::Home)),
        );
}

/// The new city shows and the player has not hidden the names.
fn names_wanted(
    choice: Res<NameLabels>,
    city: Option<Res<NewCity>>,
    mode: Option<Res<HomeMode>>,
) -> bool {
    *choice == NameLabels::Shown && shows(city, mode)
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
    if *places == NamePlaces::Unread {
        *places = NamePlaces::read(&rows, &city, look.table.root_height_m());
    }
    let NamePlaces::Ready(places) = &*places else {
        return;
    };
    for place in places {
        commands.spawn((
            CityName,
            HomeScene,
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
    use std::{collections::BTreeSet, path::PathBuf};

    use bevy::{time::TimeUpdateStrategy, ui_widgets::Button};
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::*;
    use crate::{
        home::{
            LIVE_TO_BATTLE, PREVIEW_TO_HOME, TO_BATTLE,
            art::city::{Phase, files::fixtures::placement_file},
            layout::builtin_table,
            live_home_app,
            scene::PlaceLabel,
            tests::add_headless_visibility,
            text::HomeText,
        },
        pause::MatchPhase,
        tests::{Scratch, launch_app_with, tap},
        ui_feedback::Interactive,
        widgets::WorldAnchor,
    };

    const ROOT_M: f32 = 1_600.0;
    const THIRTEEN: usize = 13;

    /// The modules the shipped rows stand over, in the order of the made-up placement.
    const MODULES: [&str; 9] = [
        "armillary",
        "south-works",
        "rc-11-west-plaza-wall",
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

    /// Writes the made-up placement into `folder`, without the module `leaving_out`.
    fn write_placement(folder: &Path, leaving_out: &str) {
        let parts: Vec<String> = MODULES
            .iter()
            .enumerate()
            .filter(|(_, id)| **id != leaving_out)
            .map(|(index, id)| {
                let Bounds { min, max } = made_up(index);
                format!(r#"{{"id":"{id}","bounds":{{"min":{min:?},"max":{max:?}}},"other":1}}"#)
            })
            .collect();
        let path = folder.join(PLACEMENT);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!(r#"{{"parts":[{}]}}"#, parts.join(","))).unwrap();
    }

    fn places_over(scratch: &Scratch) -> Vec<NamePlace> {
        write_placement(&scratch.0, "");
        let bounds = read_bounds(&scratch.0).unwrap();
        NameRows::builtin().place(&bounds, ROOT_M).unwrap()
    }

    fn point_of(places: &[NamePlace], text: &str) -> Vec3 {
        places
            .iter()
            .find(|place| place.text == text)
            .unwrap_or_else(|| panic!("no name {text}"))
            .point
    }

    fn over_the_top_of(module: &str, clearance_m: f32) -> Vec3 {
        let module = made_up_module(module);
        Vec3::new(
            module.middle_east(),
            ROOT_M + module.top() + clearance_m,
            module.middle_south(),
        )
    }

    #[test]
    fn each_name_stands_over_the_top_of_its_building_plus_its_clearance() {
        let scratch = Scratch::new("city-names-over-tops");
        let places = places_over(&scratch);
        let default = NameRows::builtin().default_clearance_m;
        for (text, module) in [
            ("places.weigh_house", "armillary"),
            ("places.cradle", "south-works"),
            ("places.tally_wall", "rc-11-west-plaza-wall"),
            ("places.vault", "rc-10-compass-vault"),
            ("places.bench_hall_1", "rc-39-southwest-house"),
            ("places.bench_hall_2", "rc-33-west-long-hall"),
            ("places.tree_wall", "garden-15-copper-conservatory"),
            ("places.covenant_lamp", "rc-50-west-stair-lantern"),
            ("places.watch_stair", "rc-52-northeast-dome"),
        ] {
            assert_eq!(
                point_of(&places, text),
                over_the_top_of(module, default),
                "{text} over {module}: without the placement's bounds and the root height it \
                 would stand at the old base's height"
            );
        }
    }

    #[test]
    fn the_plots_stand_over_their_court_above_the_root() {
        let scratch = Scratch::new("city-names-plots");
        let places = places_over(&scratch);
        let default = NameRows::builtin().default_clearance_m;
        assert_eq!(
            point_of(&places, "places.plot_1"),
            Vec3::new(-309.0, ROOT_M + 1.6 + default, -270.0)
        );
        assert_eq!(
            point_of(&places, "places.plot_2"),
            Vec3::new(-309.0, ROOT_M + 1.6 + default, -228.0)
        );
    }

    #[test]
    fn the_library_stands_above_the_tally_wall_and_ember_shelf_on_its_south_face_below() {
        let scratch = Scratch::new("city-names-wall");
        let places = places_over(&scratch);
        let wall = made_up_module("rc-11-west-plaza-wall");
        let library = point_of(&places, "library.title");
        let tally_wall = point_of(&places, "places.tally_wall");
        let ember_shelf = point_of(&places, "nine_falls.8");
        assert!(
            library.y > tally_wall.y && tally_wall.y > ember_shelf.y,
            "without their own clearances the three names would stand on one spot: \
             {library} {tally_wall} {ember_shelf}"
        );
        assert_eq!(
            (library.x, library.z),
            (tally_wall.x, tally_wall.z),
            "the Library stands straight over the Tally Wall"
        );
        assert_eq!(
            (ember_shelf.x, ember_shelf.z),
            (wall.middle_east(), wall.south_face()),
            "Ember Shelf stands on the south face, where the plan puts the plaque"
        );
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
    fn the_tests_use_the_height_of_the_city_root_the_game_has() {
        assert_eq!(builtin_table().root_height_m(), ROOT_M);
    }

    /// The module the row of `text` stands over, if it stands over one.
    fn module_of<'a>(rows: &'a NameRows, text: &str) -> Option<&'a str> {
        let row = rows.names.iter().find(|row| row.text == text).unwrap();
        match &row.anchor {
            Anchor::Top(id) | Anchor::SouthFace(id) => Some(id.as_str()),
            Anchor::Court { .. } => None,
        }
    }

    #[test]
    fn the_modules_are_those_of_the_plan() {
        let rows = NameRows::builtin();
        for (text, module) in [
            ("places.weigh_house", Some("armillary")),
            ("places.cradle", Some("south-works")),
            ("places.tally_wall", Some("rc-11-west-plaza-wall")),
            ("library.title", Some("rc-11-west-plaza-wall")),
            ("nine_falls.8", Some("rc-11-west-plaza-wall")),
            ("places.vault", Some("rc-10-compass-vault")),
            ("places.bench_hall_1", Some("rc-39-southwest-house")),
            ("places.bench_hall_2", Some("rc-33-west-long-hall")),
            ("places.tree_wall", Some("garden-15-copper-conservatory")),
            ("places.covenant_lamp", Some("rc-50-west-stair-lantern")),
            ("places.watch_stair", Some("rc-52-northeast-dome")),
            ("places.plot_1", None),
            ("places.plot_2", None),
        ] {
            assert_eq!(module_of(&rows, text), module, "{text}");
        }
    }

    #[test]
    fn the_placement_file_is_the_one_the_city_check_reads() {
        assert_eq!(PLACEMENT, placement_file());
    }

    #[test]
    fn a_row_whose_module_is_not_in_the_placement_is_one_clear_message() {
        let scratch = Scratch::new("city-names-missing-module");
        write_placement(&scratch.0, "armillary");
        let bounds = read_bounds(&scratch.0).unwrap();
        let problem = NameRows::builtin()
            .place(&bounds, ROOT_M)
            .expect_err("the Weigh House has nothing to stand over");
        assert_eq!(
            problem,
            NamesProblem::MissingModule {
                module: "armillary".into(),
                text: "places.weigh_house".into()
            },
            "without the lookup's error the missing module would be an unwrap's panic"
        );
        assert_eq!(
            problem.to_string(),
            "city_names.ron puts places.weigh_house over the module armillary, which \
             threshold/placement.json does not have"
        );
    }

    #[test]
    fn an_unreadable_or_broken_placement_is_a_problem_not_a_panic() {
        let scratch = Scratch::new("city-names-bad-placement");
        assert!(matches!(
            read_bounds(&scratch.0),
            Err(NamesProblem::Unreadable(_))
        ));
        let path = scratch.0.join(PLACEMENT);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "{ not json").unwrap();
        assert!(matches!(
            read_bounds(&scratch.0),
            Err(NamesProblem::Malformed(_))
        ));
    }

    /// A city whose placement is the made-up one, shown.
    fn shown_city(folder: PathBuf) -> NewCity {
        NewCity {
            phase: Phase::Shown,
            ..NewCity::new(Ok(folder))
        }
    }

    fn made_up_city(scratch: &Scratch, leaving_out: &str) -> PathBuf {
        let folder = scratch.0.join("made-up-city");
        write_placement(&folder, leaving_out);
        folder
    }

    fn run(app: &mut App, frames: usize) {
        for _ in 0..frames {
            app.update();
        }
    }

    /// Home after its first frames, with the clock stopped so that only the keys change it.
    fn settled(mut app: App) -> App {
        run(&mut app, 10);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            std::time::Duration::ZERO,
        ));
        app.update();
        app
    }

    /// The Rock City view of a `--rock-city` launch over a made-up city that shows.
    fn rock_city_over(scratch: &Scratch, folder: PathBuf) -> App {
        let mut app = settled(launch_app_with(
            scratch,
            &["--rock-city"],
            add_headless_visibility,
        ));
        app.insert_resource(shown_city(folder));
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

    #[test]
    fn the_names_stand_over_their_points_while_the_new_city_shows() {
        let scratch = Scratch::new("city-names-stand");
        let folder = made_up_city(&scratch, "");
        let mut app = rock_city_over(&scratch, folder.clone());
        assert_eq!(standing(&mut app), THIRTEEN);
        let expected: BTreeSet<[u32; 3]> = NameRows::builtin()
            .place(&read_bounds(&folder).unwrap(), ROOT_M)
            .unwrap()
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
        let folder = made_up_city(&scratch, "");
        let mut app = rock_city_over(&scratch, folder);
        assert_eq!(standing(&mut app), THIRTEEN);

        // A part went missing: the old city is back, and its labels with it.
        app.insert_resource(NewCity::awaiting());
        run(&mut app, 2);
        assert_eq!(
            standing(&mut app),
            0,
            "without the city's `shows` the names would stand beside the old base"
        );
    }

    #[test]
    fn no_name_stands_in_live_home_over_the_old_base() {
        let scratch = Scratch::new("city-names-live");
        let folder = made_up_city(&scratch, "");
        let mut app = settled(live_home_app(&scratch, add_headless_visibility));
        app.insert_resource(shown_city(folder));
        run(&mut app, 3);
        assert_eq!(
            standing(&mut app),
            0,
            "live Home shows the old base, whatever the city says"
        );
    }

    #[test]
    fn l_hides_the_names_and_l_shows_them() {
        let scratch = Scratch::new("city-names-toggle");
        let folder = made_up_city(&scratch, "");
        let mut app = rock_city_over(&scratch, folder);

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
        let folder = made_up_city(&scratch, "");
        let mut app = settled(live_home_app(&scratch, add_headless_visibility));
        app.insert_resource(shown_city(folder));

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
        let folder = made_up_city(&scratch, "");
        let mut app = rock_city_over(&scratch, folder);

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

    /// The gates that are shut now, among a dialog, the Pause menu and Settings.
    fn shut_gates(app: &mut App) -> Vec<&'static str> {
        let world = app.world_mut();
        let dialog_open = world.query::<&Dialog>().iter(world).next().is_some();
        let paused = world
            .get_resource::<State<MatchPhase>>()
            .is_some_and(|phase| *phase.get() != MatchPhase::Running);
        [
            (dialog_open, "dialog"),
            (paused, "pause"),
            (world.contains_resource::<SettingsOpen>(), "settings"),
        ]
        .into_iter()
        .filter_map(|(shut, gate)| shut.then_some(gate))
        .collect()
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
        let folder = made_up_city(&scratch, "");
        let mut app = rock_city_over(&scratch, folder);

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
    fn l_does_nothing_in_live_home_on_the_old_base() {
        let scratch = Scratch::new("city-names-old-base");
        let mut app = settled(live_home_app(&scratch, add_headless_visibility));
        let old_labels = |app: &mut App| -> Vec<Visibility> {
            let world = app.world_mut();
            world
                .query_filtered::<&Visibility, With<PlaceLabel>>()
                .iter(world)
                .copied()
                .collect()
        };
        let before = old_labels(&mut app);
        assert!(!before.is_empty());

        tap(&mut app, KeyCode::KeyL);
        run(&mut app, 2);
        assert_eq!(
            choice(&app),
            NameLabels::Shown,
            "without the city's `shows` L would change a choice that nothing shows"
        );
        assert_eq!(
            old_labels(&mut app),
            before,
            "the old labels stay as they are"
        );
    }

    #[test]
    fn a_name_takes_no_click() {
        let scratch = Scratch::new("city-names-no-click");
        let folder = made_up_city(&scratch, "");
        let mut app = rock_city_over(&scratch, folder);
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
    fn a_module_missing_from_the_placement_leaves_the_names_off_with_one_refusal() {
        let scratch = Scratch::new("city-names-refused");
        let folder = made_up_city(&scratch, "armillary");
        let mut app = rock_city_over(&scratch, folder);
        run(&mut app, 3);
        assert_eq!(standing(&mut app), 0, "no half set of names");
        let refusal = NamesProblem::MissingModule {
            module: "armillary".into(),
            text: "places.weigh_house".into(),
        };
        assert_eq!(
            *app.world().resource::<NamePlaces>(),
            NamePlaces::Refused(refusal),
            "the refusal is kept, so the file is read and the line logged once"
        );
    }

    #[test]
    fn the_rock_city_hints_end_their_keys_with_l_names_and_live_home_has_none() {
        for hint in [TO_BATTLE, PREVIEW_TO_HOME] {
            let keys = hint.lines().next().unwrap();
            assert!(keys.ends_with(" · L Names"), "{hint}");
        }
        assert!(!LIVE_TO_BATTLE.contains("L Names"));
    }
}
