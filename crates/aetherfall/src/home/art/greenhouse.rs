//! The greenhouse a built Garden shelf shows, from a folder of its own beside the city's.
//!
//! - **The way back.** Whatever is missing or wrong, the grey box of `views.rs` stands as before,
//!   with one line in the log. The game never stops for the house.
//! - **When.** Its files are checked, off the main thread, once a shelf stands placed or built, so
//!   the house is ready days before it is built. It loads only when the city's own picture is
//!   complete.
//! - **`gt_stream`** loads it within the graphics card's budget. The house is asked for as standing
//!   [`BEHIND_THE_CITY_M`] away and the city's parts as showing, so it loads behind them. When the
//!   budget shrinks under what is on the card, nobody asks for the house, so it goes and never a
//!   part of the city, which would end the city.
//! - **Every Plot shows the same model.** A second house costs drawing and next to no memory.
//! - **Stone, metal and lamps** dress by the names of the maps and materials, like the city's.
//! - **Its plants** are the gardens' own, set by `gardens/house_plants.rs` where a [`StandingHouse`]
//!   is.
//! - **Its glass throws no shadow**: Bevy would draw a pane's as black as a wall's.
//! - **`gt_*`.** Loading is `gt_stream`'s. The template has no levels by distance (`levels.rs`).

mod files;

use std::path::PathBuf;

use bevy::{
    camera::visibility::VisibilitySystems,
    gltf::GltfMaterialName,
    light::NotShadowCaster,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, block_on, poll_once},
    world_serialization::WorldAsset,
};
use gt_stream::{StreamSystems, StreamedModels};

pub(crate) use self::files::Extent;
pub(super) use self::files::HousePlant;
use self::files::{CheckedHouse, HouseProblem, check_house};
use super::{
    city::{self, GREENHOUSE_SOURCE, folder_of_this_launch, greenhouse_folder},
    levels::{Family, Level},
};
use crate::{
    AppState,
    home::{
        HomeMode, HomeSystems,
        driver::{HomeGame, HomeLook},
        layout::TableLayout,
    },
};

/// The SHA-256 of the installed house's `house.json`, which names the city it was made for: a new
/// city needs a new list. With None every built shelf is a grey box, and nothing is looked for.
const INSTALLED_LIST: Option<&str> =
    Some("d8e5d9d5691996825fd3cc10ced7133f9220ca99ada1f6be5c35ef07101135b0");

/// None where no house is drawn.
pub(in crate::home) fn installed_list_digest() -> Option<&'static str> {
    INSTALLED_LIST
}

/// Any distance over 0 puts the house behind every part of the city.
const BEHIND_THE_CITY_M: f32 = 1.0;
/// How the material of its panes and of its lamps' bulbs begins.
const GLASS: &str = "Lantern | Glass";
/// The material of its walls and paving: stone that takes the city lamps' light and else stays as
/// its maps draw it (`stone.rs`).
pub(super) const GREENHOUSE_STONE: &str = "Greenhouse | Terrace stone";
/// The material of its columns' feet and its stair's posts: lit and drawn like the terrace stone, but
/// with the maps of the pieces they belong to, which are the house's own.
pub(super) const STONE_FOOT: &str = "Greenhouse | Stone foot";

/// Its pieces. Each switches by itself, like the stair lanterns and tall windows of their size.
pub(super) const FAMILY: Family = Family {
    prefix: "greenhouse-",
    meshes: &[
        ("column-near", Level::Near),
        ("column-middle", Level::Middle),
        ("column-far", Level::Far),
        ("rib-near", Level::Near),
        ("rib-middle", Level::Middle),
        ("rib-far", Level::Far),
        ("lamp-near", Level::Near),
        ("lamp-middle", Level::Middle),
        ("lamp-far", Level::Far),
        ("stair-post-near", Level::Near),
        ("stair-post-middle", Level::Middle),
        ("stair-post-far", Level::Far),
        ("corner-post-near", Level::Near),
        ("corner-post-middle", Level::Middle),
        ("corner-post-far", Level::Far),
        ("finial-near", Level::Near),
        ("finial-middle", Level::Middle),
        ("finial-far", Level::Far),
        ("door-near", Level::Near),
        ("door-middle", Level::Middle),
        ("door-far", Level::Far),
        ("beams-all", Level::Every),
        ("glass-all", Level::Every),
        ("bars-all", Level::Every),
        ("walls-all", Level::Every),
        ("treads-all", Level::Every),
        ("paving-all", Level::Every),
    ],
    middle_from_m: 45.0,
    far_from_m: 160.0,
};

/// What a Garden shelf shows of the house now.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub(crate) struct ShownHouse {
    /// How far it reaches, once its files are known to be right.
    extent: Option<Extent>,
    /// The model, while all of it is on the graphics card.
    model: Option<Handle<WorldAsset>>,
}

impl ShownHouse {
    /// The model that stands on a Plot whose shelf is built; without one the grey box stands.
    pub(in crate::home) fn model(&self) -> Option<&Handle<WorldAsset>> {
        self.model.as_ref()
    }

    /// How far a built shelf reaches: the house, or the grey box in its place.
    pub(crate) fn built_extent(&self, table: &TableLayout) -> Extent {
        let house = self.extent.filter(|_| self.model.is_some());
        house.unwrap_or_else(|| Extent::of_box(table.shelf_box_m))
    }

    /// How far a placed shelf is going to reach.
    pub(in crate::home) fn placed_extent(&self, table: &TableLayout) -> Extent {
        self.extent
            .unwrap_or_else(|| Extent::of_box(table.shelf_box_m))
    }

    #[cfg(test)]
    pub(in crate::home) fn made(extent: Extent, model: Option<Handle<WorldAsset>>) -> Self {
        Self {
            extent: Some(extent),
            model,
        }
    }
}

/// On a house that stands: the middle of its Plot, in the world.
#[derive(Component, Clone, Copy, Debug)]
pub(in crate::home) struct StandingHouse(pub(in crate::home) Vec3);

/// What grows in every house; nothing until its files are known to be right.
#[derive(Resource, Default)]
pub(super) struct HousePlants(pub(super) Vec<HousePlant>);

/// Where a delivered house lies and what it must be.
#[derive(Clone, Debug)]
struct Delivery {
    folder: PathBuf,
    city: PathBuf,
    list_pin: &'static str,
}

impl Delivery {
    fn of_this_launch() -> Option<Self> {
        let list_pin = INSTALLED_LIST?;
        let city = folder_of_this_launch().ok()?;
        Some(Self {
            folder: greenhouse_folder(&city),
            city,
            list_pin,
        })
    }
}

/// The house's files, as far as they are known.
#[derive(Resource)]
enum Greenhouse {
    /// Not asked for yet, as no shelf stands.
    Delivered(Delivery),
    Checking(Task<Result<CheckedHouse, HouseProblem>>),
    Checked {
        path: &'static str,
        extent: Extent,
    },
    /// None was delivered, or what was is wrong: until the game starts again.
    Unavailable,
}

pub(in crate::home) fn add(app: &mut App) {
    add_house_of(app, Delivery::of_this_launch());
}

fn add_house_of(app: &mut App, delivery: Option<Delivery>) {
    app.init_resource::<ShownHouse>()
        .insert_resource(delivery.map_or(Greenhouse::Unavailable, Greenhouse::Delivered))
        .add_systems(
            Update,
            (
                (check_the_house.run_if(a_shelf_shows), finish_the_check)
                    .chain()
                    .run_if(in_state(AppState::Home)),
                // In a battle too: the handle it holds keeps the house's memory on the card.
                note_what_shows,
            )
                .chain()
                .before(HomeSystems::Sync),
        )
        .add_systems(
            Last,
            want_the_house
                .run_if(resource_exists::<StreamedModels>)
                .run_if(a_shelf_shows)
                .run_if(city::own_picture_complete)
                .before(StreamSystems),
        )
        .add_systems(
            PostUpdate,
            // A scene's meshes come between Update and here, so no picture shows the shadow.
            let_the_sun_through_the_glass.before(VisibilitySystems::CheckVisibility),
        );
}

fn let_the_sun_through_the_glass(
    mut commands: Commands,
    arrived: Query<(Entity, &GltfMaterialName), Added<GltfMaterialName>>,
    parents: Query<&ChildOf>,
    houses: Query<(), With<StandingHouse>>,
) {
    for (mesh, material) in &arrived {
        let is_a_houses = || {
            parents
                .iter_ancestors(mesh)
                .any(|node| houses.contains(node))
        };
        if material.0.starts_with(GLASS) && is_a_houses() {
            commands.entity(mesh).insert(NotShadowCaster);
        }
    }
}

/// Rock City hides its shelves.
fn a_shelf_shows(game: Option<Res<HomeGame>>, mode: Option<Res<HomeMode>>) -> bool {
    let hidden = mode.is_some_and(|mode| *mode == HomeMode::RockCity);
    !hidden && game.is_some_and(|game| !game.sim.ledger().shelves.is_empty())
}

fn check_the_house(look: Res<HomeLook>, mut house: ResMut<Greenhouse>) {
    let Greenhouse::Delivered(delivery) = &*house else {
        return;
    };
    let Delivery {
        folder,
        city,
        list_pin,
    } = delivery.clone();
    let plot_m = smallest_plot_m(&look.table);
    *house = Greenhouse::Checking(
        AsyncComputeTaskPool::get()
            .spawn(async move { check_house(&folder, &city, list_pin, plot_m) }),
    );
}

/// East by south: a house that fits here fits on every Plot.
fn smallest_plot_m(table: &TableLayout) -> [f32; 2] {
    table
        .plots()
        .map(|box_| [box_.size_m[0] as f32, box_.size_m[1] as f32])
        .fold([f32::MAX; 2], |least, plot| {
            [least[0].min(plot[0]), least[1].min(plot[1])]
        })
}

fn finish_the_check(
    mut commands: Commands,
    mut house: ResMut<Greenhouse>,
    models: Option<ResMut<StreamedModels>>,
) {
    let Greenhouse::Checking(check) = &mut *house else {
        return;
    };
    let Some(checked) = block_on(poll_once(check)) else {
        return;
    };
    *house = match checked {
        Ok(checked) => {
            let path = format!("{GREENHOUSE_SOURCE}://{}", checked.model);
            let path: &'static str = Box::leak(path.into_boxed_str());
            if let Some(mut models) = models {
                models.estimate(path, checked.bytes);
            }
            commands.insert_resource(HousePlants(checked.plants));
            Greenhouse::Checked {
                path,
                extent: checked.extent,
            }
        }
        Err(problem) => {
            warn!("Home: greenhouse unavailable, its grey box stands: {problem}");
            Greenhouse::Unavailable
        }
    };
}

/// `gt_stream` drops only what nobody wants when the card holds more than its budget.
fn want_the_house(house: Res<Greenhouse>, mut models: ResMut<StreamedModels>) {
    if models.resident_bytes() > models.budget() {
        return;
    }
    if let Greenhouse::Checked { path, .. } = *house {
        models.want(path, BEHIND_THE_CITY_M);
    }
}

fn note_what_shows(
    house: Res<Greenhouse>,
    models: Option<Res<StreamedModels>>,
    mut shown: ResMut<ShownHouse>,
) {
    let now = match *house {
        Greenhouse::Checked { path, extent } => ShownHouse {
            extent: Some(extent),
            model: models.and_then(|models| models.scene(path)),
        },
        _ => ShownHouse::default(),
    };
    shown.set_if_neq(now);
}

#[cfg(test)]
pub(super) mod stand_in {
    use super::*;

    /// Asks for a checked house at `path` in every frame, as a standing shelf does.
    pub(in crate::home::art) fn ask_for(app: &mut App, path: &'static str) {
        app.insert_resource(Greenhouse::Checked {
            path,
            extent: Extent::of_box([40, 20, 8]),
        })
        .add_systems(Last, want_the_house.before(StreamSystems));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use af_home::{
        command::HomeAction, ids::PlotId, rate::HomeSpeed, sim::HomeSim, testkit, time::dawn_of,
        trace::HomeLog,
    };

    use super::{files::fixtures::MadeHouse, *};
    use crate::{
        home::{home_app_mounting, live_home_app},
        tests::{Scratch, tap},
    };

    const HOUSE: &str = "greenhouse://level-1.glb";

    #[test]
    fn the_installed_greenhouse_and_its_walking_stone_share_the_city_pin() {
        let Ok(city) = folder_of_this_launch() else {
            return;
        };
        if !city.is_dir() {
            return;
        }
        let table = TableLayout::of_installed_city(&city).expect("the installed city table");
        let pin = installed_list_digest().expect("the greenhouse list for this city");
        check_house(
            &greenhouse_folder(&city),
            &city,
            pin,
            smallest_plot_m(&table),
        )
        .expect("the greenhouse model fits the installed city");
        let cells = city::walk_folder()
            .expect("walking folder")
            .join("cells/cells.json");
        let index: serde_json::Value =
            serde_json::from_slice(&std::fs::read(cells).expect("the installed walking cells"))
                .expect("the walking index");
        assert_eq!(index["greenhouse"]["list_sha256"], pin);
    }

    #[test]
    fn only_the_glass_of_a_standing_house_throws_no_shadow() {
        let mut app = App::new();
        app.add_systems(PostUpdate, let_the_sun_through_the_glass);
        let world = app.world_mut();
        let house = world.spawn(StandingHouse(Vec3::ZERO)).id();
        let node = world.spawn(ChildOf(house)).id();
        let elsewhere = world.spawn_empty().id();
        let mut mesh_of = |material: &str, parent| {
            let material = GltfMaterialName(material.to_owned());
            world.spawn((material, ChildOf(parent))).id()
        };
        let pane = mesh_of(GLASS, node);
        let others = [mesh_of("Lantern | Bronze", node), mesh_of(GLASS, elsewhere)];
        app.update();
        assert!(app.world().get::<NotShadowCaster>(pane).is_some());
        for other in others {
            assert!(app.world().get::<NotShadowCaster>(other).is_none());
        }
    }

    fn month_with_a_placed_shelf() -> HomeSim {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        testkit::act(&mut sim, HomeAction::PlaceShelf { plot: PlotId(0) });
        sim
    }

    fn app_with(made: &MadeHouse, list_pin: String, sim: HomeSim) -> App {
        let delivery = Delivery {
            folder: made.folder(),
            city: made.city(),
            list_pin: list_pin.leak(),
        };
        home_app_mounting(sim, |app| add_house_of(app, Some(delivery)))
    }

    /// Runs the app until the check, on its own thread, has said something.
    fn finish_checking(app: &mut App) {
        for _ in 0..10_000 {
            app.update();
            let house = app.world().resource::<Greenhouse>();
            if matches!(house, Greenhouse::Checked { .. } | Greenhouse::Unavailable) {
                return;
            }
            std::thread::yield_now();
        }
        panic!("the check did not end");
    }

    #[test]
    fn nothing_is_looked_for_while_no_shelf_stands() {
        let made = MadeHouse::new("greenhouse-idle");
        let mut app = app_with(&made, made.deliver(), testkit::home());
        app.update();
        assert!(matches!(
            app.world().resource::<Greenhouse>(),
            Greenhouse::Delivered(_)
        ));
    }

    #[test]
    fn nothing_is_looked_for_while_rock_city_hides_the_shelf() {
        let made = MadeHouse::new("greenhouse-rock-city");
        let mut app = app_with(&made, made.deliver(), month_with_a_placed_shelf());
        app.insert_resource(HomeMode::RockCity);
        app.update();
        assert!(matches!(
            app.world().resource::<Greenhouse>(),
            Greenhouse::Delivered(_)
        ));
    }

    #[test]
    fn a_placed_shelf_has_the_house_checked_and_reaches_as_far() {
        let made = MadeHouse::new("greenhouse-placed");
        let mut app = app_with(&made, made.deliver(), month_with_a_placed_shelf());
        finish_checking(&mut app);
        app.update();
        let table = &app.world().resource::<HomeLook>().table;
        let shown = app.world().resource::<ShownHouse>();
        assert_eq!(shown.placed_extent(table).south_m, 16.0);
        assert_eq!(
            shown.built_extent(table),
            Extent::of_box(table.shelf_box_m),
            "the box stands until the model is there"
        );
    }

    #[test]
    fn a_checked_house_on_the_card_is_the_one_that_shows() {
        let made = MadeHouse::new("greenhouse-shown");
        let mut app = app_with(&made, made.deliver(), month_with_a_placed_shelf());
        finish_checking(&mut app);
        let mut models = StreamedModels::new(1 << 30);
        models.insert_resident(HOUSE, Handle::default());
        app.insert_resource(models);
        app.update();
        let table = &app.world().resource::<HomeLook>().table;
        let shown = app.world().resource::<ShownHouse>();
        assert!(shown.model().is_some());
        assert_eq!(shown.built_extent(table).south_m, 16.0);
    }

    /// The game itself, live in Home, over a Month whose one shelf is built.
    fn game_with_a_built_shelf(scratch: &Scratch) -> App {
        let mut month = month_with_a_placed_shelf();
        testkit::run_to_tick(&mut month, dawn_of(5));
        testkit::act_nothing(&mut month);
        let mut app = live_home_app(scratch, |_| {});
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.log = HomeLog::new(month.data().hash(), None, month.setup().clone());
        game.sim = month;
        game.speed = HomeSpeed::Paused;
        game.outbox.clear();
        app
    }

    /// Puts a checked house on the card, so that it stands on the built shelf.
    fn stand_the_house(app: &mut App) -> Handle<WorldAsset> {
        let model = Assets::<WorldAsset>::default().reserve_handle();
        let mut models = StreamedModels::new(1 << 30);
        models.insert_resident(HOUSE, model.clone());
        app.insert_resource(models)
            .insert_resource(Greenhouse::Checked {
                path: HOUSE,
                extent: Extent::of_box([40, 20, 8]),
            });
        app.update();
        assert_eq!(times_standing(app, &model), 1);
        model
    }

    fn times_standing(app: &mut App, model: &Handle<WorldAsset>) -> usize {
        let world = app.world_mut();
        let mut roots = world.query::<&WorldAssetRoot>();
        roots.iter(world).filter(|root| root.0 == *model).count()
    }

    /// Presses the key that goes from Home into a battle and from there back.
    fn go_to(app: &mut App, state: AppState) {
        tap(app, KeyCode::F9);
        assert_eq!(*app.world().resource::<State<AppState>>().get(), state);
    }

    #[test]
    fn nothing_keeps_a_house_that_leaves_the_card_during_a_battle() {
        let scratch = Scratch::new("greenhouse-battle");
        let mut app = game_with_a_built_shelf(&scratch);
        let model = stand_the_house(&mut app);

        go_to(&mut app, AppState::Match);
        app.insert_resource(StreamedModels::new(1 << 30));
        app.update();

        let Handle::Strong(held) = &model else {
            panic!("a model on the card is held by strong handles");
        };
        assert_eq!(Arc::strong_count(held), 1, "only this test's own");
    }

    #[test]
    fn a_house_stands_once_again_after_a_battle() {
        let scratch = Scratch::new("greenhouse-return");
        let mut app = game_with_a_built_shelf(&scratch);
        let model = stand_the_house(&mut app);

        go_to(&mut app, AppState::Match);
        assert_eq!(times_standing(&mut app, &model), 0);

        go_to(&mut app, AppState::Home);
        assert_eq!(times_standing(&mut app, &model), 1);
    }

    #[test]
    fn in_the_game_itself_a_houses_glass_throws_no_shadow() {
        let scratch = Scratch::new("greenhouse-glass");
        let mut app = game_with_a_built_shelf(&scratch);
        stand_the_house(&mut app);
        let world = app.world_mut();
        let house = world
            .query_filtered::<Entity, With<StandingHouse>>()
            .single(world)
            .expect("the house stands");
        let pane = world
            .spawn((GltfMaterialName(GLASS.to_owned()), ChildOf(house)))
            .id();
        app.update();
        assert!(app.world().get::<NotShadowCaster>(pane).is_some());
    }

    #[test]
    fn a_wrong_house_leaves_the_grey_box() {
        let made = MadeHouse::new("greenhouse-wrong");
        made.deliver();
        let mut app = app_with(&made, "another pin".into(), month_with_a_placed_shelf());
        finish_checking(&mut app);
        app.update();
        assert_eq!(*app.world().resource::<ShownHouse>(), ShownHouse::default());
    }
}
