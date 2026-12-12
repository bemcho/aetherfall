//! Tide clock and screen-space text anchored over islands and sections.

use af_sim::{IslandId, SectionId, TICK_HZ, Tick, map::SectionState, tide};
use bevy::{
    camera::{CameraUpdateSystems, visibility::VisibilitySystems},
    ecs::system::SystemParam,
    prelude::*,
    text::FontSize,
    transform::TransformSystems,
    ui::{UiScale, UiSystems},
};

use crate::{
    AppState, MatchSystems,
    convert::{badge_point, label_point},
    driver::Match,
    sync::ViewSync,
    text,
    ui_theme::{UiFont, UiTheme},
};

#[derive(Component)]
pub struct TideClockText;

#[derive(Component)]
pub struct NextPeakText;

#[derive(Component)]
pub struct IslandLabel(pub IslandId);

#[derive(Component)]
pub struct FloodBadge(pub IslandId);

#[derive(Component)]
pub struct CountdownBadge(pub SectionId);

#[derive(Component)]
struct WorldText {
    point: Vec3,
    offset_y: f32,
}

impl WorldText {
    fn new(point: [f32; 3], offset_y: f32) -> Self {
        Self {
            point: Vec3::from_array(point),
            offset_y,
        }
    }

    fn components(self) -> impl Bundle {
        (
            self,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
            Visibility::Hidden,
            DespawnOnExit(AppState::Match),
        )
    }
}

type HudTextQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Text,
        &'static mut TextFont,
        &'static mut TextColor,
    ),
>;

#[derive(SystemParam)]
struct HudViews<'w, 's> {
    clock: Single<'w, 's, Entity, With<TideClockText>>,
    next_peak: Single<'w, 's, Entity, With<NextPeakText>>,
    labels: Query<'w, 's, (Entity, &'static IslandLabel)>,
    floods: Query<'w, 's, (Entity, &'static FloodBadge)>,
    countdowns: Query<'w, 's, (Entity, &'static CountdownBadge)>,
    texts: HudTextQuery<'w, 's>,
}

pub fn add_hud(app: &mut App) {
    app.add_systems(OnEnter(AppState::Match), spawn_hud)
        .add_systems(
            Update,
            sync_hud
                .in_set(MatchSystems::Sync)
                .after(ViewSync)
                .run_if(in_state(AppState::Match)),
        )
        .add_systems(
            PostUpdate,
            // Use this frame's orbit transform and viewport before UI layout.
            project_world_text
                .after(CameraUpdateSystems)
                .after(TransformSystems::Propagate)
                .before(VisibilitySystems::VisibilityPropagate)
                .before(UiSystems::Layout)
                .run_if(in_state(AppState::Match)),
        );
}

fn spawn_hud(mut commands: Commands, game: Res<Match>, theme: Res<UiTheme>) {
    let size = UiTheme::HUD_TEXT_PX;
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            column_gap: Val::Px(16.0),
            ..default()
        },
        Pickable::IGNORE,
        DespawnOnExit(AppState::Match),
        children![
            (
                TideClockText,
                hud_text(
                    String::new(),
                    theme.font(UiFont::Mono, size),
                    UiTheme::PRIMARY_TEXT,
                ),
            ),
            (
                NextPeakText,
                hud_text(
                    String::new(),
                    theme.font(UiFont::Mono, size),
                    UiTheme::SECONDARY_TEXT,
                ),
            ),
        ],
    ));

    for island in game.sim.islands().iter().filter(|island| !island.swallowed) {
        let label = text::altitude_label(&island.name, island.deck_alt);
        let (name, altitude) = label.split_at(island.name.len());
        commands.spawn((
            IslandLabel(island.id),
            WorldText::new(label_point(island), 0.0).components(),
            hud_text(
                name.to_owned(),
                theme.font(UiFont::Body, size),
                UiTheme::PRIMARY_TEXT,
            ),
            children![(
                TextSpan::new(altitude),
                theme.font(UiFont::Mono, size),
                TextColor(UiTheme::PRIMARY_TEXT),
                Pickable::IGNORE,
            )],
        ));
    }
}

fn hud_text(content: String, font: TextFont, ink: Color) -> impl Bundle {
    (
        Text::new(content),
        font,
        TextColor(ink),
        TextLayout::no_wrap(),
        Pickable::IGNORE,
    )
}

fn sync_hud(mut commands: Commands, game: Res<Match>, theme: Res<UiTheme>, mut views: HudViews) {
    let sim = &game.sim;
    let tick = sim.tick();
    let balance = &sim.data().balance;
    let tide_rules = &balance.tide;
    let hard_stop = balance.match_rules.hard_stop_s.saturating_mul(TICK_HZ);
    let next_peak = (tick < hard_stop)
        .then(|| tide::next_peak(tide_rules, tick))
        .filter(|&peak| peak < hard_stop);
    let size = UiTheme::HUD_TEXT_PX;
    set_text(
        &mut views.texts,
        *views.clock,
        format!(
            "{}  {}",
            text::clock(tick),
            text::tide_line(sim.tide_surface(), tide::phase(tide_rules, tick))
        ),
        size,
        UiTheme::PRIMARY_TEXT,
    );
    let notice = tide_rules.peak_notice_s.saturating_mul(TICK_HZ);
    let (size, ink) = if text::peak_is_near(tick, next_peak, notice) {
        (size * 1.5, UiTheme::WARNING)
    } else {
        (size, UiTheme::SECONDARY_TEXT)
    };
    set_text(
        &mut views.texts,
        *views.next_peak,
        text::next_peak_line(tick, next_peak),
        size,
        ink,
    );

    let islands = sim.islands();
    for (entity, &IslandLabel(id)) in &views.labels {
        if islands[usize::from(id.0)].swallowed {
            commands.entity(entity).despawn();
        }
    }

    for island in islands {
        let existing = views
            .floods
            .iter()
            .find_map(|(entity, badge)| (island.id == badge.0).then_some(entity));
        let contents = if island.swallowed {
            None
        } else {
            let ink = if island.flooded {
                UiTheme::WARNING
            } else {
                UiTheme::SECONDARY_TEXT
            };
            text::flood_badge(island.flooded, island.flooded_ticks, island.sealed)
                .map(|line| (line, ink))
        };
        sync_badge(
            &mut commands,
            &mut views.texts,
            &theme,
            existing,
            FloodBadge(island.id),
            WorldText::new(label_point(island), UiTheme::HUD_TEXT_PX + 6.0),
            contents,
        );
    }

    for section in sim.sections() {
        let existing = views
            .countdowns
            .iter()
            .find_map(|(entity, badge)| (section.id == badge.0).then_some(entity));
        let island = &islands[usize::from(section.island.0)];
        let contents = match section.state {
            SectionState::Countdown { ticks_left } if !island.swallowed => {
                let ink = if Tick::from(ticks_left) <= TICK_HZ {
                    UiTheme::DANGER
                } else {
                    UiTheme::WARNING
                };
                Some((text::countdown_badge(ticks_left), ink))
            }
            _ => None,
        };
        sync_badge(
            &mut commands,
            &mut views.texts,
            &theme,
            existing,
            CountdownBadge(section.id),
            WorldText::new(badge_point(island, section), 0.0),
            contents,
        );
    }
}

fn set_text(texts: &mut HudTextQuery, entity: Entity, content: String, size: f32, ink: Color) {
    let (mut text, mut font, mut color) = texts.get_mut(entity).expect("a HUD text entity");
    text.set_if_neq(Text::new(content));
    if font.font_size != FontSize::Px(size) {
        font.font_size = FontSize::Px(size);
    }
    color.set_if_neq(TextColor(ink));
}

fn sync_badge(
    commands: &mut Commands,
    texts: &mut HudTextQuery,
    theme: &UiTheme,
    existing: Option<Entity>,
    marker: impl Component,
    anchor: WorldText,
    contents: Option<(String, Color)>,
) {
    let size = UiTheme::HUD_SMALL_PX;
    match (existing, contents) {
        (Some(entity), Some((line, ink))) => set_text(texts, entity, line, size, ink),
        (Some(entity), None) => commands.entity(entity).despawn(),
        (None, Some((line, ink))) => {
            commands.spawn((
                marker,
                anchor.components(),
                hud_text(line, theme.font(UiFont::Body, size), ink),
            ));
        }
        (None, None) => {}
    }
}

fn project_world_text(
    cameras: Query<(&Camera, &GlobalTransform, &gt_camera::OrbitCamera)>,
    scale: Option<Res<UiScale>>,
    mut labels: Query<(&WorldText, &mut Node, &mut Visibility)>,
) {
    let camera = cameras
        .single()
        .ok()
        .filter(|(_, _, orbit)| orbit.0.distance > crate::camera::CLOSE_VIEW_M)
        .and_then(|(camera, transform, _)| {
            Some((camera, transform, camera.logical_viewport_rect()?))
        });
    let scale = scale.as_deref().map_or(1.0, |scale| scale.0);
    for (anchored, mut node, mut visibility) in &mut labels {
        let position = camera.and_then(|(camera, transform, viewport)| {
            let point = camera.world_to_viewport(transform, anchored.point).ok()?;
            viewport.contains(point).then_some(point - viewport.min)
        });
        if let Some(position) = position {
            let left = Val::Px(position.x / scale);
            let top = Val::Px(position.y / scale + anchored.offset_y);
            if node.left != left || node.top != top {
                node.left = left;
                node.top = top;
            }
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_sim::{Sim, data::GameData};
    use bevy::{
        camera::{CameraProjection, RenderTargetInfo},
        time::TimeUpdateStrategy,
    };

    use super::*;
    use crate::driver::LookAt;
    use crate::tests::{Scratch, game_app};

    const FALL_SCENARIO: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/scenarios/sink_flood_and_fall.ron"
    );

    fn hud_app(scratch: &Scratch) -> App {
        let mut app = game_app(scratch, &["--scenario", FALL_SCENARIO]);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        app
    }

    fn advance(app: &mut App, tick: Tick) {
        let sim = &mut app.world_mut().resource_mut::<Match>().sim;
        while sim.tick() < tick {
            sim.step(&[]);
        }
        app.update();
    }

    fn text_of<C: Component>(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let mut text = world
            .query_filtered::<(&Text, Option<&Children>), With<C>>()
            .iter(world)
            .map(|(root, children)| {
                let mut label = root.0.clone();
                if let Some(children) = children {
                    for child in children.iter() {
                        label.push_str(&world.get::<TextSpan>(child).unwrap().0);
                    }
                }
                label
            })
            .collect::<Vec<_>>();
        text.sort();
        text
    }

    fn assert_text_style<C: Component>(app: &mut App, role: UiFont, size: f32, color: Color) {
        let world = app.world_mut();
        let mut labels = world.query_filtered::<(&TextFont, &TextColor), With<C>>();
        let (font, ink) = labels.single(world).unwrap();
        assert_eq!(*font, world.resource::<UiTheme>().font(role, size));
        assert_eq!(ink.0, color);
    }

    fn assert_ignores_pointer<C: Component>(app: &mut App) {
        let world = app.world_mut();
        let mut nodes = world.query_filtered::<(Entity, Option<&Pickable>), With<C>>();
        for (entity, pickable) in nodes.iter(world) {
            assert_eq!(pickable, Some(&Pickable::IGNORE));
            if let Some(children) = world.get::<Children>(entity) {
                for child in children.iter() {
                    assert_eq!(world.get::<Pickable>(child), Some(&Pickable::IGNORE));
                }
            }
        }
    }

    #[test]
    fn the_hud_has_a_clock_and_a_label_per_island_and_none_of_it_takes_the_pointer() {
        let scratch = Scratch::new("tide-hud");
        let mut app = hud_app(&scratch);
        advance(&mut app, 1);
        assert_eq!(
            text_of::<IslandLabel>(&mut app),
            [
                "Bellwether 420 m",
                "Gallow 420 m",
                "Lowbell 400 m",
                "Stillhold 460 m",
                "The Sink 340 m",
                "Torch 380 m",
                "Vigil 380 m",
            ]
        );
        assert_eq!(
            text_of::<TideClockText>(&mut app),
            ["00:00  Tide 120 m, low"]
        );
        assert_eq!(text_of::<NextPeakText>(&mut app), ["Next peak in 2:59"]);
        assert_ignores_pointer::<TideClockText>(&mut app);
        assert_ignores_pointer::<NextPeakText>(&mut app);
        assert_ignores_pointer::<IslandLabel>(&mut app);

        let world = app.world_mut();
        let mut clock = world.query_filtered::<&ChildOf, With<TideClockText>>();
        let row = clock.single(world).unwrap().parent();
        assert_eq!(world.get::<Pickable>(row), Some(&Pickable::IGNORE));
        let mut labels = world.query_filtered::<&Visibility, With<IslandLabel>>();
        assert!(
            labels
                .iter(world)
                .all(|visibility| *visibility == Visibility::Hidden)
        );
    }

    #[test]
    fn an_island_label_tracks_the_camera_in_the_same_frame_and_hides_outside_the_view() {
        let scratch = Scratch::new("tide-hud-projection");
        let mut app = hud_app(&scratch);
        let world = app.world_mut();
        let (camera_entity, mut camera) = world
            .query_filtered::<(Entity, &mut Camera), With<Camera3d>>()
            .single_mut(world)
            .unwrap();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: UVec2::new(1_280, 720),
            scale_factor: 1.0,
        });
        camera.computed.clip_from_view = PerspectiveProjection {
            aspect_ratio: 1_280.0 / 720.0,
            ..default()
        }
        .get_clip_from_view();

        let label = world
            .query::<(Entity, &IslandLabel)>()
            .iter(world)
            .find_map(|(entity, id)| (id.0 == IslandId(0)).then_some(entity))
            .unwrap();
        let look = |app: &mut App, x_m| {
            app.world_mut().write_message(LookAt {
                x_m,
                y_m: 0.0,
                distance_m: 300.0,
            });
            app.update();
        };
        let visible_left = |app: &App| {
            assert_eq!(
                app.world().get::<Visibility>(label),
                Some(&Visibility::Inherited)
            );
            let Val::Px(left) = app.world().get::<Node>(label).unwrap().left else {
                panic!("expected a projected pixel position");
            };
            left
        };

        look(&mut app, -600.0);
        let start = visible_left(&app);
        look(&mut app, -570.0);
        let panned = visible_left(&app);
        assert!(panned > 0.0 && panned < start, "{start} -> {panned}");

        look(&mut app, 600.0);
        assert_eq!(
            app.world().get::<Visibility>(label),
            Some(&Visibility::Hidden)
        );

        look(&mut app, -600.0);
        visible_left(&app);
        app.world_mut().write_message(LookAt {
            x_m: -600.0,
            y_m: 0.0,
            distance_m: crate::camera::MIN_ZOOM_M,
        });
        app.world_mut().get_mut::<WorldText>(label).unwrap().point = Vec3::new(-600.0, 463.0, 0.0);
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(label),
            Some(&Visibility::Hidden)
        );
        look(&mut app, -600.0);
        visible_left(&app);
        let behind = app
            .world()
            .get::<GlobalTransform>(camera_entity)
            .unwrap()
            .transform_point(Vec3::Z * 100.0);
        app.world_mut().get_mut::<WorldText>(label).unwrap().point = behind;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(label),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn the_badges_follow_the_scenario() {
        let scratch = Scratch::new("tide-hud-badges");
        let mut app = hud_app(&scratch);
        advance(&mut app, 1_000);
        assert_eq!(text_of::<CountdownBadge>(&mut app), ["Falls in 10 s"]);
        assert!(text_of::<FloodBadge>(&mut app).is_empty());
        assert_ignores_pointer::<CountdownBadge>(&mut app);
        assert_text_style::<CountdownBadge>(
            &mut app,
            UiFont::Body,
            UiTheme::HUD_SMALL_PX,
            UiTheme::WARNING,
        );
        advance(&mut app, 1_199);
        assert_eq!(text_of::<CountdownBadge>(&mut app), ["Falls in 1 s"]);
        assert_text_style::<CountdownBadge>(
            &mut app,
            UiFont::Body,
            UiTheme::HUD_SMALL_PX,
            UiTheme::DANGER,
        );
        advance(&mut app, 1_200);
        assert!(text_of::<CountdownBadge>(&mut app).is_empty());
        advance(&mut app, 1_400);
        assert!(text_of::<CountdownBadge>(&mut app).is_empty());
        advance(&mut app, 2_151);
        assert_eq!(text_of::<FloodBadge>(&mut app), ["Sealed"]);
        assert_ignores_pointer::<FloodBadge>(&mut app);
        assert_text_style::<FloodBadge>(
            &mut app,
            UiFont::Body,
            UiTheme::HUD_SMALL_PX,
            UiTheme::SECONDARY_TEXT,
        );
        advance(&mut app, 3_952);
        assert_eq!(text_of::<FloodBadge>(&mut app), ["Flooded 30 s, sealed"]);
        assert_text_style::<FloodBadge>(
            &mut app,
            UiFont::Body,
            UiTheme::HUD_SMALL_PX,
            UiTheme::WARNING,
        );
        advance(&mut app, 5_351);
        assert!(text_of::<FloodBadge>(&mut app).is_empty());
    }

    #[test]
    fn the_next_peak_is_emphasized_until_the_hold_and_stops_at_the_match_limit() {
        let scratch = Scratch::new("tide-hud-peak");
        let mut app = hud_app(&scratch);
        let size = UiTheme::HUD_TEXT_PX;
        advance(&mut app, 2_399);
        assert_text_style::<NextPeakText>(&mut app, UiFont::Mono, size, UiTheme::SECONDARY_TEXT);
        advance(&mut app, 2_400);
        assert_eq!(text_of::<NextPeakText>(&mut app), ["Next peak in 1:00"]);
        assert_text_style::<NextPeakText>(&mut app, UiFont::Mono, size * 1.5, UiTheme::WARNING);
        advance(&mut app, 3_600);
        assert_eq!(text_of::<NextPeakText>(&mut app), ["Next peak in 0:00"]);
        assert_text_style::<NextPeakText>(&mut app, UiFont::Mono, size, UiTheme::SECONDARY_TEXT);

        let mut data = GameData::builtin();
        data.balance.match_rules.hard_stop_s = 180;
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            game.log.data_hash = data.hash();
            game.sim = Sim::new(data, &game.log.setup).unwrap();
        }
        app.update();
        assert_eq!(text_of::<NextPeakText>(&mut app), ["No more peaks"]);
    }

    #[test]
    fn swallowing_an_island_despawns_its_label_and_badge() {
        let scratch = Scratch::new("tide-hud-swallow");
        let mut app = game_app(&scratch, &[]);
        let mut data = GameData::builtin();
        data.map.islands[6].deck_m = 335;
        {
            let mut game = app.world_mut().resource_mut::<Match>();
            game.log.data_hash = data.hash();
            game.sim = Sim::new(data, &game.log.setup).unwrap();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.update();
        advance(&mut app, 4_487);
        assert_eq!(text_of::<IslandLabel>(&mut app).len(), 7);
        assert_eq!(text_of::<FloodBadge>(&mut app), ["Flooded 59 s, sealed"]);
        advance(&mut app, 4_488);
        assert_eq!(text_of::<IslandLabel>(&mut app).len(), 6);
        assert!(text_of::<FloodBadge>(&mut app).is_empty());
    }
}
