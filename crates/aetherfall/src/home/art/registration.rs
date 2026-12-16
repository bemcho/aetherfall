//! Validates Table art and preloads its shared kit for the Home geometry root.

use std::{fs, io::ErrorKind, path::Path};

use bevy::{
    image::{CompressedImageFormatSupport, CompressedImageFormats},
    prelude::*,
    world_serialization::WorldAsset,
};

use super::{
    assets::{KitLifecycle, KitLifecycleAction, KitLoadToken, TableKit, kit_status, load_kit},
    layout::{TABLE_ART_RON, TableArt, parse_table_art},
};
use crate::{
    AppState,
    home::{HomeScene, driver::HomeLook, layout::TableLayout, scene::TableDeck},
};

const ART_PATH: &str = "home/table_art.ron";

#[derive(Resource)]
struct TableArtRegistration {
    art: TableArt,
    kit: Option<TableKit>,
    lifecycle: KitLifecycle,
    live: Option<(Entity, KitLoadToken)>,
}

impl TableArtRegistration {
    fn leave(&mut self) {
        if let Some((_, token)) = self.live.take() {
            self.lifecycle.exit(token);
        }
    }
}

pub(in crate::home) fn add(app: &mut App, data_dir: Option<&Path>) {
    let table = &app.world().resource::<HomeLook>().table;
    let Some(art) = load_art(data_dir, table)
        .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"))
    else {
        return;
    };

    app.insert_resource(TableArtRegistration {
        art,
        kit: None,
        lifecycle: KitLifecycle::default(),
        live: None,
    })
    // Let the surface pass in Update request its atlas maps with the existing sampler.
    .add_systems(PostUpdate, preload_kit.run_if(in_state(AppState::Home)))
    .add_systems(OnExit(AppState::Home), leave_home);
}

fn load_art(data_dir: Option<&Path>, table: &TableLayout) -> Result<Option<TableArt>, String> {
    let Some(data_dir) = data_dir else {
        return parse_table_art(TABLE_ART_RON, table)
            .map(Some)
            .map_err(|error| format!("data/{ART_PATH}: {error}"));
    };

    let path = data_dir.join(ART_PATH);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            warn!("{} is missing; keeping grey Table geometry", path.display());
            return Ok(None);
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    parse_table_art(&text, table)
        .map(Some)
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn preload_kit(
    mut registration: ResMut<TableArtRegistration>,
    decks: Query<&ChildOf, With<TableDeck>>,
    roots: Query<(), (With<HomeScene>, Without<ChildOf>)>,
    server: Option<Res<AssetServer>>,
    scenes: Option<Res<Assets<WorldAsset>>>,
    images: Option<Res<Assets<Image>>>,
    support: Option<Res<CompressedImageFormatSupport>>,
) {
    let root = decks
        .single()
        .ok()
        .map(ChildOf::parent)
        .filter(|&root| roots.contains(root));
    if registration.live.map(|(root, _)| root) != root {
        registration.leave();
    }

    let (Some(root), Some(server), Some(_), Some(_), Some(support)) =
        (root, server, scenes, images, support)
    else {
        return;
    };
    if registration.art.instances.is_empty() || !support.0.contains(CompressedImageFormats::BC) {
        return;
    }

    let token = if let Some((_, token)) = registration.live {
        token
    } else {
        let token = registration.lifecycle.enter();
        registration.live = Some((root, token));
        token
    };
    if registration.lifecycle.is_pending(token) {
        let kit = registration.kit.get_or_insert_with(|| load_kit(&server));
        let status = kit_status(kit, &server);
        // Consume readiness once per root. The visible pilot is wired after baseline capture.
        if let KitLifecycleAction::Diagnose(paths) = registration.lifecycle.observe(token, status) {
            warn!(
                "Table kit failed to load; keeping grey Table geometry: {}",
                paths.join(", ")
            );
        }
    }
}

fn leave_home(mut registration: ResMut<TableArtRegistration>) {
    registration.leave();
}

#[cfg(test)]
mod tests {
    use af_home::{
        command::{HomeAction, HomeCommand, Prompt},
        rate::FIXED_STEPS_PER_HOME_TICK,
        time::HomeTick,
        trace::{pack_for_log, run_log},
    };
    use bevy::{
        gltf::GltfPlugin, image::ImageLoader, mesh::MeshPlugin, state::app::StatesPlugin,
        world_serialization::WorldSerializationPlugin,
    };

    use super::*;
    use crate::{
        args,
        home::{
            add_home,
            art::{assets::KitStatus, layout::resolve},
            driver::{HomeGame, build_look},
            layout::{Place, builtin_table},
            scene::PlaceView,
        },
        tests::{Scratch, base_app},
        ui_theme::add_ui_theme,
    };

    #[test]
    fn built_in_art_registers_without_a_game_or_render_assets() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin).insert_state(AppState::Home);
        app.insert_resource(build_look(&args::parse(&[]).unwrap()).unwrap());
        add(&mut app, None);

        let root = app.world_mut().spawn(HomeScene).id();
        app.world_mut().spawn((ChildOf(root), TableDeck));
        app.update();

        let registration = registration(&app);
        assert_eq!(registration.art.instances.len(), 2);
        assert!(registration.kit.is_none());
        assert!(registration.live.is_none());
        assert!(!app.world().contains_resource::<HomeGame>());
    }

    #[test]
    fn override_art_uses_the_layout_installed_by_the_home_driver() {
        let scratch = Scratch::new("table-art-layout-override");
        copy_home_override(&scratch);
        let table_path = scratch.0.join("home/table.ron");
        let table = fs::read_to_string(&table_path).unwrap();
        let table = table.replacen("centre_m: (40, -60)", "centre_m: (15, -60)", 1);
        fs::write(table_path, table).unwrap();

        // The bay at this offset fits only when the Weigh House anchor moves west.
        let art = TABLE_ART_RON.replacen("offset_m: (0, 0, 0)", "offset_m: (550, 0, 0)", 1);
        assert!(parse_table_art(&art, &builtin_table()).is_err());
        fs::write(scratch.0.join(ART_PATH), art).unwrap();
        let app = home_app(&scratch, false);

        let table = &app.world().resource::<HomeLook>().table;
        let pose = resolve(&registration(&app).art.instances[0], table).unwrap();
        assert_eq!(pose.translation, Vec3::new(565.0, 1600.0, -60.0));
    }

    #[test]
    fn explicit_invalid_overrides_name_the_file_and_row() {
        let scratch = Scratch::new("table-art-invalid-override");
        copy_home_override(&scratch);
        let path = scratch.0.join(ART_PATH);
        let invalid_row = TABLE_ART_RON.replacen("scale: 1", "scale: 0", 1);
        for (text, diagnostic) in [
            ("(\n    modules: [!", "2:"),
            (
                invalid_row.as_str(),
                "instances[0] (\"weigh_house_pilot\").scale",
            ),
        ] {
            fs::write(&path, text).unwrap();
            let Err(panic) = std::panic::catch_unwind(|| home_app(&scratch, false)) else {
                panic!("the app accepted invalid Table art");
            };
            let error = panic.downcast::<String>().unwrap();
            assert!(error.contains(path.to_str().unwrap()), "{error}");
            assert!(error.contains(diagnostic), "{error}");
        }
    }

    #[test]
    fn home_reentry_reuses_the_kit_and_invalidates_the_exited_geometry_root() {
        let scratch = Scratch::new("table-kit-home-reentry");
        copy_home_override(&scratch);
        fs::write(scratch.0.join(ART_PATH), TABLE_ART_RON).unwrap();
        let mut app = home_app(&scratch, true);
        assert!(registration(&app).kit.is_none());

        enter(&mut app, AppState::Home);
        let (first_root, first_token) = registration(&app).live.unwrap();
        let (geometry, _, first_pose) = grey_weigh_house(&mut app);
        assert_eq!(geometry, first_root);
        let scene_id = registration(&app).kit.as_ref().unwrap().models["hall_bay"]
            .medium
            .id();
        app.update();
        assert_eq!(registration(&app).live, Some((first_root, first_token)));

        enter(&mut app, AppState::Menu);
        assert!(app.world().get_entity(first_root).is_err());
        let mut loading = app.world_mut().resource_mut::<TableArtRegistration>();
        assert!(loading.live.is_none());
        assert_eq!(
            loading.kit.as_ref().unwrap().models["hall_bay"].medium.id(),
            scene_id
        );
        assert_eq!(
            loading.lifecycle.observe(first_token, KitStatus::Ready),
            KitLifecycleAction::IgnoreStale,
        );

        enter(&mut app, AppState::Home);
        let (second_root, second_token) = registration(&app).live.unwrap();
        assert_ne!(second_root, first_root);
        assert_ne!(second_token, first_token);
        let mut loading = app.world_mut().resource_mut::<TableArtRegistration>();
        assert_eq!(
            loading.kit.as_ref().unwrap().models["hall_bay"].medium.id(),
            scene_id
        );
        assert_eq!(
            loading.lifecycle.observe(first_token, KitStatus::Ready),
            KitLifecycleAction::IgnoreStale,
        );
        let (geometry, _, second_pose) = grey_weigh_house(&mut app);
        assert_eq!(geometry, second_root);
        assert_eq!(second_pose, first_pose);
    }

    #[test]
    fn home_without_bc_keeps_the_grey_weigh_house_without_starting_the_kit() {
        let scratch = Scratch::new("table-kit-no-bc");
        copy_home_override(&scratch);
        fs::write(scratch.0.join(ART_PATH), TABLE_ART_RON).unwrap();
        let mut app = home_app(&scratch, true);
        app.insert_resource(CompressedImageFormatSupport(CompressedImageFormats::empty()));
        assert!(!registration(&app).art.instances.is_empty());

        for _ in 0..2 {
            enter(&mut app, AppState::Home);
            let (root, house) = assert_non_bc_fallback(&mut app);
            app.update();
            assert_eq!(assert_non_bc_fallback(&mut app), (root, house));

            enter(&mut app, AppState::Menu);
            assert!(app.world().get_entity(root).is_err());
            assert!(app.world().get_entity(house).is_err());
            assert_no_kit_request(&app);
        }
    }

    #[test]
    fn adding_art_preserves_home_commands_tick_hashes_and_save_bytes() {
        let scratch = Scratch::new("table-art-replay-parity");
        copy_home_override(&scratch);
        let save_path = scratch.0.join("save.ron");
        let save_bytes = b"(home_save: staged)\n";
        fs::write(&save_path, save_bytes).unwrap();
        let mut without = home_app(&scratch, true);
        assert!(!without.world().contains_resource::<TableArtRegistration>());
        fs::write(scratch.0.join(ART_PATH), TABLE_ART_RON).unwrap();
        let mut with = home_app(&scratch, true);
        assert!(with.world().contains_resource::<TableArtRegistration>());

        let begin = HomeAction::Dismiss(Prompt::StartCard);
        for app in [&mut without, &mut with] {
            enter(app, AppState::Home);
            reach_tick(app, 1);
            app.world_mut()
                .resource_mut::<HomeGame>()
                .outbox
                .push(begin.clone());
        }
        assert!(registration(&with).kit.is_some());

        let mut hashes = Vec::new();
        for tick in [60, 120] {
            reach_tick(&mut without, tick);
            reach_tick(&mut with, tick);
            let hash = game(&without).sim.state_hash();
            assert_eq!(game(&with).sim.state_hash(), hash);
            hashes.push(format!("{tick} {hash:016x}"));
        }
        for app in [&without, &with] {
            let game = game(app);
            assert_eq!(
                game.log.commands,
                [HomeCommand {
                    tick: 1,
                    action: begin.clone()
                }]
            );
            let pack = pack_for_log(&game.log, game.sim.pack().cloned()).unwrap();
            assert_eq!(
                run_log(game.sim.data().clone(), pack, &game.log, 120),
                hashes
            );
            assert_eq!(game.save_path, save_path);
            assert_eq!(fs::read(&game.save_path).unwrap(), save_bytes);
        }
        assert_eq!(game(&with).log, game(&without).log);
        assert_eq!(game(&with).save_job().text, game(&without).save_job().text);
    }

    fn copy_home_override(scratch: &Scratch) {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/home");
        let home = scratch.0.join("home");
        fs::create_dir(&home).unwrap();
        for file in [
            "events.ron",
            "home.ron",
            "pattern_book.ron",
            "table.ron",
            "text.ron",
            "tree_pla.ron",
        ] {
            fs::copy(source.join(file), home.join(file)).unwrap();
        }
    }

    fn home_app(scratch: &Scratch, load_assets: bool) -> App {
        let save = scratch.0.join("save.ron");
        let args = [
            "--home",
            "--new",
            "--age-seed",
            "7",
            "--home-save",
            save.to_str().unwrap(),
            "--data",
            scratch.0.to_str().unwrap(),
        ];
        let flags = args::parse(&args.map(str::to_owned)).unwrap();
        let mut app = base_app(scratch, &args);
        app.insert_resource(Time::<Fixed>::from_hz(20.0))
            .insert_state(AppState::Loading);
        if load_assets {
            app.add_plugins((WorldSerializationPlugin, MeshPlugin, GltfPlugin::default()))
                .init_asset::<Image>()
                .init_asset::<StandardMaterial>()
                .init_asset::<AnimationClip>()
                .insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC))
                .register_asset_loader(ImageLoader::new(CompressedImageFormats::BC));
        }
        add_ui_theme(&mut app);
        add_home(&mut app, &flags);
        app.finish();
        app.cleanup();
        app.update();
        app
    }

    fn enter(app: &mut App, state: AppState) {
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(state);
        app.update();
    }

    fn registration(app: &App) -> &TableArtRegistration {
        app.world().resource::<TableArtRegistration>()
    }

    fn game(app: &App) -> &HomeGame {
        app.world().resource::<HomeGame>()
    }

    fn reach_tick(app: &mut App, target: HomeTick) {
        let remaining = target - game(app).sim.tick();
        for _ in 0..remaining * FIXED_STEPS_PER_HOME_TICK {
            if game(app).sim.tick() == target {
                break;
            }
            app.update();
        }
        assert_eq!(game(app).sim.tick(), target);
    }

    fn assert_no_kit_request(app: &App) {
        let registration = registration(app);
        assert!(registration.live.is_none(), "a live kit token was issued");
        assert!(registration.kit.is_none(), "the Table kit was requested");
    }

    fn assert_non_bc_fallback(app: &mut App) -> (Entity, Entity) {
        assert_no_kit_request(app);
        let (root, house, pose) = grey_weigh_house(app);
        assert_eq!(
            pose,
            Transform::from_xyz(40.0, 1_620.0, -60.0).with_scale(Vec3::new(120.0, 40.0, 80.0)),
        );

        let world = app.world();
        let mesh = world.get::<Mesh3d>(house).unwrap();
        assert!(world.resource::<Assets<Mesh>>().get(&mesh.0).is_some());
        let material = world
            .get::<MeshMaterial3d<StandardMaterial>>(house)
            .unwrap();
        let material = world
            .resource::<Assets<StandardMaterial>>()
            .get(&material.0)
            .unwrap();
        assert_eq!(material.base_color, Color::srgb(0.54, 0.54, 0.54));
        assert!(material.base_color_texture.is_none());
        (root, house)
    }

    fn grey_weigh_house(app: &mut App) -> (Entity, Entity, Transform) {
        let world = app.world_mut();
        assert!(
            world
                .query_filtered::<Entity, With<HomeScene>>()
                .iter(world)
                .count()
                > 1
        );
        let mut deck = world.query_filtered::<&ChildOf, With<TableDeck>>();
        let root = deck.single(world).unwrap().parent();
        assert!(world.get::<HomeScene>(root).is_some());
        assert!(world.get::<ChildOf>(root).is_none());
        let mut places = world.query::<(Entity, &PlaceView)>();
        let mut houses = places
            .iter(world)
            .filter_map(|(entity, view)| (view.0 == Place::WeighHouse).then_some(entity));
        let house = houses.next().expect("there is a live WeighHouse");
        assert!(houses.next().is_none(), "more than one live WeighHouse");
        assert_eq!(world.get::<ChildOf>(house).unwrap().parent(), root);
        let pose = *world.get::<Transform>(house).unwrap();
        assert!(pose.scale.x > 1.0);
        (root, house, pose)
    }
}
