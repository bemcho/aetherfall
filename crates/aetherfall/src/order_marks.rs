//! A quiet mark on the deck for each order that waits while the battle is paused, so the player
//! sees that it was taken. The marks are read from the outbox. An order that the battle's own rule
//! refuses has none.

use std::collections::BTreeSet;

use af_sim::{
    Action, CELL_LEN, IslandId, Layer, Place, Pos2, Seat, Sim, SquadId, Target, Tick,
    map::section_of,
};
use bevy::{
    camera::CameraUpdateSystems,
    prelude::*,
    transform::TransformSystems,
    ui::{UiScale, UiSystems},
};
use gt_camera::{OrbitCamera, OrbitCameraSystems};

use crate::{
    AppState,
    convert::metres,
    driver::{BattlePace, Match},
    pick::DeckSurface,
    scene::SectionView,
    sync::{
        CompactRing, CompactRingOf, FOG_LIFT_M, RING_COLOR, RING_DIAMETER_PX, RING_OUTER_RADIUS_M,
        RingAssets, compact_ring_position, flat_on_deck, ring_ink, ring_room, ring_scale,
        room_to_the_rim, show_compact_ring,
    },
    ui_theme::UiTheme,
};

/// Each further mark on one spot is this many times as wide as the one before, so that it rings it.
const NEST_GROWTH: f32 = 1.6;
/// The widest mark, in those steps. Further ones on the spot fall together with it, or they would
/// circle squads nobody aimed at.
const WIDEST_NEST: u16 = 3;
/// How high a mark lies over the deck: on a level one above the fog of war, which would dim it.
const MARK_LIFT_M: f32 = FOG_LIFT_M + 0.06;
/// Each later mark lies this much higher, so that rings which cross do not flicker.
const STACK_M: f32 = 0.005;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Intent {
    Move,
    Attack,
}

impl Intent {
    fn colour(self) -> Color {
        match self {
            Self::Move => RING_COLOR,
            Self::Attack => UiTheme::DANGER,
        }
    }

    /// The least width of its mark, in steps of `NEST_GROWTH`: an attack's goes round the enemy,
    /// whose own sign would hide a narrower one.
    fn first_nest(self) -> u16 {
        match self {
            Self::Move => 0,
            Self::Attack => 1,
        }
    }
}

/// A place on a deck, island-local.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Spot {
    island: IslandId,
    at: Pos2,
}

impl Spot {
    fn falls_together_with(self, other: Self) -> bool {
        self.island == other.island && self.at.dist2(other.at) < CELL_LEN * CELL_LEN
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
struct OrderMark {
    intent: Intent,
    spot: Spot,
    /// Its place among the marks, the oldest order first.
    rank: u16,
    /// How many steps of `NEST_GROWTH` it is wider than the narrowest mark, wider than every older
    /// one on the same spot.
    nest: u16,
}

pub(crate) fn add_order_marks(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (keep_order_marks, place_order_marks)
            .chain()
            .after(OrbitCameraSystems)
            .after(CameraUpdateSystems)
            .before(TransformSystems::Propagate)
            .before(UiSystems::Layout)
            .run_if(in_state(AppState::Match)),
    );
}

/// The marks of the orders that waited at the last look. To ask whether the battle takes an order
/// plans a route for each of its squads, too dear for every frame, and the answer stays the same
/// while neither the orders nor the battle's step change.
#[derive(Default)]
struct Judged {
    step: Tick,
    orders: Vec<Action>,
    marks: Vec<OrderMark>,
}

impl Judged {
    fn marks(&mut self, game: &Match) -> &[OrderMark] {
        let step = game.sim.tick();
        if self.step != step || self.orders != game.outbox {
            *self = Self {
                step,
                orders: game.outbox.clone(),
                marks: waiting_marks(game),
            };
        }
        &self.marks
    }
}

/// The marks of the orders in the outbox. Of the orders a squad was given only the last counts. A
/// refused order changes nothing: it has no mark, and the squad's earlier order still counts.
fn waiting_marks(game: &Match) -> Vec<OrderMark> {
    let mut ordered_later = BTreeSet::new();
    let mut aims = Vec::new();
    for order in game.outbox.iter().rev() {
        if game.sim.check(game.human, order).is_err() {
            continue;
        }
        let squads = ordered_squads(order);
        let still_counts = squads.iter().any(|id| !ordered_later.contains(id));
        ordered_later.extend(squads.iter().copied());
        if still_counts && let Some(aim) = aim_of(&game.sim, game.human, order) {
            aims.push(aim);
        }
    }
    aims.reverse();
    numbered(&aims)
}

fn ordered_squads(order: &Action) -> &[SquadId] {
    match order {
        Action::Move { squads, .. }
        | Action::Attack { squads, .. }
        | Action::Hold { squads }
        | Action::Stop { squads } => squads,
        Action::Surrender => &[],
    }
}

/// What a mark of `order` shows and where, if it has one. The battle draws the decks only.
fn aim_of(sim: &Sim, human: Seat, order: &Action) -> Option<(Intent, Spot)> {
    match order {
        Action::Move { to, attack, .. } => (to.layer == Layer::Deck).then(|| {
            let spot = Spot {
                island: to.island,
                at: sim.grid(to.island, to.layer).centre(to.cell),
            };
            let intent = if *attack {
                Intent::Attack
            } else {
                Intent::Move
            };
            (intent, spot)
        }),
        Action::Attack { target, .. } => {
            target_spot(sim, human, *target).map(|spot| (Intent::Attack, spot))
        }
        Action::Hold { .. } | Action::Stop { .. } | Action::Surrender => None,
    }
}

/// Where the player sees `target`. A squad out of sight has no such place.
fn target_spot(sim: &Sim, human: Seat, target: Target) -> Option<Spot> {
    match target {
        Target::Squad(id) if sim.sees(human, id) => match sim.squad(id)?.place {
            Place::Ground {
                island,
                layer: Layer::Deck,
                pos,
            } => Some(Spot { island, at: pos }),
            _ => None,
        },
        Target::Pylon(id) => sim.anchors().get(usize::from(id.0)).map(|anchor| Spot {
            island: anchor.island,
            at: anchor.pos,
        }),
        Target::Squad(_)
        | Target::Building(_)
        | Target::Core(_)
        | Target::Pillar(_)
        | Target::BridgeHead(..) => None,
    }
}

fn numbered(aims: &[(Intent, Spot)]) -> Vec<OrderMark> {
    let mut marks: Vec<OrderMark> = Vec::with_capacity(aims.len());
    for &(intent, spot) in aims {
        let nest = marks
            .iter()
            .filter(|older| older.spot.falls_together_with(spot))
            .map(|older| older.nest + 1)
            .max()
            .unwrap_or_default()
            .clamp(intent.first_nest(), WIDEST_NEST);
        marks.push(OrderMark {
            intent,
            spot,
            rank: marks.len() as u16,
            nest,
        });
    }
    marks
}

/// Spawns and despawns until the marks in the world are those of the orders that wait. A battle
/// that runs shows none.
fn keep_order_marks(
    mut commands: Commands,
    (game, pace, rings): (Res<Match>, Res<BattlePace>, Res<RingAssets>),
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut attack_ink: Local<Option<Handle<StandardMaterial>>>,
    mut judged: Local<Judged>,
    shown: Query<(Entity, &OrderMark)>,
) {
    let mut missing = if pace.is_paused() {
        judged.marks(&game).to_vec()
    } else {
        Vec::new()
    };
    for (entity, mark) in &shown {
        match missing.iter().position(|wanted| wanted == mark) {
            Some(index) => {
                missing.swap_remove(index);
            }
            None => commands.entity(entity).despawn(),
        }
    }
    for mark in missing {
        let ink = match mark.intent {
            Intent::Move => rings.selection_ink(),
            Intent::Attack => attack_ink
                .get_or_insert_with(|| materials.add(ring_ink(mark.intent.colour())))
                .clone(),
        };
        commands
            .spawn((
                DespawnOnExit(AppState::Match),
                mark,
                rings.ground_ring(ink),
                Transform::default(),
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .with_related::<CompactRingOf>(rings.compact_ring(mark.intent.colour()));
    }
}

/// Where a mark lies in the world and how wide the deck lets it be.
struct Site {
    centre: Vec3,
    tilt: Quat,
    room: f32,
}

type Sections<'w, 's> = Query<
    'w,
    's,
    (
        &'static SectionView,
        &'static DeckSurface,
        &'static Transform,
    ),
    Without<OrderMark>,
>;

/// None where the section under the mark is gone.
fn site_of(sim: &Sim, sections: &Sections, mark: OrderMark) -> Option<Site> {
    let Spot { island, at } = mark.spot;
    let deck = &sim.islands()[usize::from(island.0)];
    let section_id = section_of(deck, sim.grid(island, Layer::Deck).cell_at(at)?);
    let (_, surface, pose) = sections.iter().find(|(view, ..)| view.0 == section_id)?;
    let local = Vec2::new(metres(at.x), metres(at.y));
    let offset = local - surface.centre;
    let lift = MARK_LIFT_M + STACK_M * f32::from(mark.rank);
    let section = &sim.sections()[usize::from(section_id.0)];
    Some(Site {
        centre: pose.transform_point(Vec3::new(offset.x, lift, offset.y)),
        tilt: pose.rotation,
        room: ring_room(sim, section, at).min(room_to_the_rim(deck, local)),
    })
}

type MarkCameras<'w, 's> =
    Query<'w, 's, (&'static Camera, &'static Transform), (With<OrbitCamera>, Without<OrderMark>)>;
type MarkViews<'w, 's> = Query<
    'w,
    's,
    (
        &'static OrderMark,
        &'static CompactRing,
        &'static mut Transform,
        &'static mut Visibility,
    ),
>;

/// Lays each mark on its deck, wide enough to read at this zoom. Where the deck has no room for
/// that, the compact ring stands in, as it does for the selection.
fn place_order_marks(
    game: Res<Match>,
    cameras: MarkCameras,
    sections: Sections,
    mut marks: MarkViews,
    mut compact_rings: Query<&mut Node, With<CompactRingOf>>,
    ui_scale: Option<Res<UiScale>>,
) {
    let camera = cameras
        .single()
        .ok()
        .map(|(camera, eye)| (camera, GlobalTransform::from(*eye)));
    let ui_scale = ui_scale.as_deref().map_or(1.0, |scale| scale.0);
    for (&mark, compact, mut transform, mut visibility) in &mut marks {
        let Ok(mut node) = compact_rings.get_mut(compact.node()) else {
            continue;
        };
        // Not held back by the rim: the marks on one spot would fall together there, and an
        // attack's would hide behind the enemy's sign.
        let growth = NEST_GROWTH.powi(i32::from(mark.nest));
        let Some(site) = site_of(&game.sim, &sections, mark) else {
            visibility.set_if_neq(Visibility::Hidden);
            show_compact_ring(&mut node, None, RING_DIAMETER_PX * growth, ui_scale);
            continue;
        };
        let readable = camera
            .as_ref()
            .and_then(|(camera, eye)| ring_scale(camera, eye, site.centre, site.tilt))
            .map_or(1.0, |scale| scale.max(1.0));
        let widest = site.room / RING_OUTER_RADIUS_M;
        let scale = readable.min(widest) * growth;
        transform.set_if_neq(Transform {
            translation: site.centre,
            rotation: site.tilt * flat_on_deck(),
            scale: Vec3::new(scale, scale, 1.0),
        });
        visibility.set_if_neq(Visibility::Inherited);
        let stand_in = camera
            .as_ref()
            .filter(|_| readable > widest)
            .and_then(|(camera, eye)| {
                let decks = sections.iter().map(|(_, surface, pose)| (surface, pose));
                compact_ring_position(camera, eye, site.centre, false, decks)
            });
        show_compact_ring(&mut node, stand_in, RING_DIAMETER_PX * growth, ui_scale);
    }
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, time::Duration};

    use af_sim::{Cell, Dest, Order};
    use bevy::{
        camera::visibility::RenderLayers,
        input::ButtonState,
        math::DVec2,
        time::TimeUpdateStrategy,
        window::{PrimaryWindow, WindowResolution},
    };
    use gt_settings::{OpenSettings, SettingsOpen};

    use super::*;
    use crate::{
        GameFlags,
        camera::{MAX_ZOOM_M, MIN_ZOOM_M},
        driver::{Driver, LookAt, build_match, lay_out_battle},
        input::Selection,
        sync::{SelectionRing, tests::set_viewport},
        tests::{FRAME, Scratch, game_app, launch_app_with, mouse, tap},
    };

    const BELLWETHER: IslandId = IslandId(1);
    const VIGIL: IslandId = IslandId(2);
    const FIRST: SquadId = SquadId(1);
    const SECOND: SquadId = SquadId(2);
    const SEEN: SquadId = SquadId(3);
    const UNSEEN: SquadId = SquadId(4);
    const ON_VIGIL: SquadId = SquadId(5);
    const THIRD: SquadId = SquadId(6);
    const WINDOW: UVec2 = UVec2::new(1_280, 720);

    /// Three squads of the player on Bellwether and one on Vigil, an enemy 20 m from the first and
    /// another out of sight.
    fn scenario(scratch: &Scratch) -> PathBuf {
        let path = scratch.0.join("marks.ron");
        std::fs::write(
            &path,
            r#"(
                squads: [
                    (seat: West, unit: "Bulwark Squad", at: (island: 1, layer: Deck, cell: (col: 10, row: 37))),
                    (seat: West, unit: "Bulwark Squad", at: (island: 1, layer: Deck, cell: (col: 10, row: 40))),
                    (seat: East, unit: "Tideline Skirmishers", at: (island: 1, layer: Deck, cell: (col: 20, row: 37))),
                    (seat: East, unit: "Tideline Skirmishers", at: (island: 1, layer: Deck, cell: (col: 70, row: 37))),
                    (seat: West, unit: "Bulwark Squad", at: (island: 2, layer: Deck, cell: (col: 14, row: 17))),
                    (seat: West, unit: "Bulwark Squad", at: (island: 1, layer: Deck, cell: (col: 10, row: 43))),
                ],
            )"#,
        )
        .expect("a scenario file");
        path
    }

    struct Battle {
        app: App,
        window: Entity,
    }

    /// The battle of `scenario` with a window of 1280 x 720, running unless `flags` say otherwise.
    fn battle(scratch: &Scratch, flags: &[&str]) -> Battle {
        let path = scenario(scratch);
        let path = path.to_str().expect("a UTF-8 path");
        let mut app = game_app(scratch, &[["--scenario", path].as_slice(), flags].concat());
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        frames(&mut app, 4);
        let world = app.world_mut();
        let mut opened = world
            .get_mut::<Window>(window)
            .expect("the window just spawned");
        opened.focused = true;
        opened.resolution = WindowResolution::new(WINDOW.x, WINDOW.y);
        set_viewport(world, WINDOW, 1.0);
        Battle { app, window }
    }

    /// A battle that has begun and stands in a pause.
    fn paused_battle(scratch: &Scratch) -> Battle {
        let mut battle = battle(scratch, &[]);
        toggle_pause(&mut battle.app);
        set_frame(&mut battle.app, Duration::ZERO);
        battle.app.update();
        battle
    }

    fn frames(app: &mut App, count: usize) {
        for _ in 0..count {
            app.update();
        }
    }

    fn set_frame(app: &mut App, duration: Duration) {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(duration));
    }

    fn toggle_pause(app: &mut App) {
        app.world_mut().resource_mut::<BattlePace>().toggle_pause();
    }

    fn give(app: &mut App, order: Action) {
        app.world_mut().resource_mut::<Match>().outbox.push(order);
        app.update();
    }

    fn game(app: &App) -> &Match {
        app.world().resource::<Match>()
    }

    fn cell(col: u16, row: u16) -> Cell {
        Cell { col, row }
    }

    fn march(squads: &[SquadId], island: IslandId, cell: Cell) -> Action {
        Action::Move {
            squads: squads.to_vec(),
            to: Dest {
                island,
                layer: Layer::Deck,
                cell,
            },
            attack: false,
        }
    }

    fn attack(squad: SquadId, target: Target) -> Action {
        Action::Attack {
            squads: vec![squad],
            target,
        }
    }

    fn spot(app: &App, island: IslandId, cell: Cell) -> Spot {
        Spot {
            island,
            at: game(app).sim.grid(island, Layer::Deck).centre(cell),
        }
    }

    /// The point of the level deck under `spot`, in the world.
    fn on_deck(app: &App, spot: Spot) -> Vec3 {
        let island = &game(app).sim.islands()[usize::from(spot.island.0)];
        Vec3::new(
            metres(island.centre.x + spot.at.x),
            metres(island.deck_alt),
            metres(island.centre.y + spot.at.y),
        )
    }

    struct Shown {
        mark: OrderMark,
        pose: Transform,
        entity: Entity,
        node: Entity,
    }

    /// The marks in the world, the oldest order first.
    fn shown(app: &mut App) -> Vec<Shown> {
        let world = app.world_mut();
        let mut shown: Vec<_> = world
            .query::<(Entity, &OrderMark, &Transform, &Visibility, &CompactRing)>()
            .iter(world)
            .map(|(entity, &mark, &pose, &visibility, compact)| {
                assert_eq!(visibility, Visibility::Inherited);
                Shown {
                    mark,
                    pose,
                    entity,
                    node: compact.node(),
                }
            })
            .collect();
        shown.sort_by_key(|shown| shown.mark.rank);
        shown
    }

    fn aims(app: &mut App) -> Vec<(Intent, Spot)> {
        shown(app)
            .iter()
            .map(|shown| (shown.mark.intent, shown.mark.spot))
            .collect()
    }

    fn material(app: &App, entity: Entity) -> &StandardMaterial {
        let handle = app
            .world()
            .get::<MeshMaterial3d<StandardMaterial>>(entity)
            .expect("a mark's material");
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(&handle.0)
            .expect("the material")
    }

    fn assert_lies_at(app: &App, mark: &Shown, spot: Spot) {
        let above = mark.pose.translation - on_deck(app, spot);
        assert!(above.xz().length() < 1e-3, "{above}");
        assert!(above.y > FOG_LIFT_M && above.y < 0.4, "{above}");
    }

    fn look_at(app: &mut App, spot: Spot, distance_m: f32) {
        let at = on_deck(app, spot);
        app.world_mut().write_message(LookAt {
            x_m: at.x,
            y_m: at.z,
            distance_m,
        });
        frames(app, 2);
    }

    fn eye(app: &mut App) -> (Camera, GlobalTransform) {
        let world = app.world_mut();
        let (camera, pose) = world
            .query_filtered::<(&Camera, &GlobalTransform), With<OrbitCamera>>()
            .single(world)
            .expect("the battle camera");
        (camera.clone(), *pose)
    }

    /// The widest distance on screen between two visible points of the mark's outer edge.
    fn pixels_across(app: &mut App, pose: Transform) -> f32 {
        let (camera, eye) = eye(app);
        let viewport = camera.logical_viewport_rect().expect("a viewport");
        let edge: Vec<Vec2> = (0..32_u8)
            .filter_map(|step| {
                let turn = f32::from(step) / 32.0 * std::f32::consts::TAU;
                let local = Vec3::new(turn.cos(), turn.sin(), 0.0) * RING_OUTER_RADIUS_M;
                camera
                    .world_to_viewport(&eye, pose.transform_point(local))
                    .ok()
            })
            .filter(|&pixel| viewport.contains(pixel))
            .collect();
        edge.iter()
            .flat_map(|from| edge.iter().map(|to| from.distance(*to)))
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_waiting_move_shows_one_mark_at_its_destination_on_the_right_deck_and_layer() {
        let scratch = Scratch::new("mark-move");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;

        give(app, march(&[ON_VIGIL], VIGIL, cell(18, 17)));
        give(
            app,
            Action::Move {
                squads: vec![SECOND],
                to: Dest {
                    island: BELLWETHER,
                    layer: Layer::Underside,
                    cell: cell(30, 37),
                },
                attack: false,
            },
        );

        let destination = spot(app, VIGIL, cell(18, 17));
        let marks = shown(app);
        assert_eq!(marks.len(), 1, "the way to the underside is refused");
        assert_eq!(marks[0].mark.intent, Intent::Move);
        assert_lies_at(app, &marks[0], destination);
        assert_eq!(
            app.world().get::<RenderLayers>(marks[0].entity),
            Some(&RenderLayers::default())
        );
        let world = app.world_mut();
        let selection_ink = world
            .query_filtered::<&MeshMaterial3d<StandardMaterial>, With<SelectionRing>>()
            .iter(world)
            .next()
            .expect("a selection ring")
            .0
            .clone();
        assert_eq!(
            world.get::<MeshMaterial3d<StandardMaterial>>(marks[0].entity),
            Some(&MeshMaterial3d(selection_ink))
        );
    }

    #[test]
    fn a_waiting_attack_shows_one_mark_at_the_target_in_the_themes_colour_of_danger() {
        let scratch = Scratch::new("mark-attack");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;
        let enemy = game(app).sim.squad(SEEN).expect("the seen enemy");
        let Place::Ground { island, pos, .. } = enemy.place else {
            panic!("the enemy stands on a deck");
        };
        let pylon = game(app)
            .sim
            .anchors()
            .iter()
            .find(|anchor| anchor.island == BELLWETHER)
            .map(|anchor| (anchor.id, anchor.pos))
            .expect("Bellwether has a Pylon");

        give(app, attack(FIRST, Target::Squad(SEEN)));
        give(app, attack(SECOND, Target::Pylon(pylon.0)));

        let marks = shown(app);
        let at = [
            Spot { island, at: pos },
            Spot {
                island: BELLWETHER,
                at: pylon.1,
            },
        ];
        assert_eq!(marks.len(), at.len());
        for (mark, spot) in marks.iter().zip(at) {
            assert_eq!(mark.mark.intent, Intent::Attack);
            assert_lies_at(app, mark, spot);
            assert_eq!(material(app, mark.entity).base_color, UiTheme::DANGER);
            let border = app.world().get::<BorderColor>(mark.node);
            assert_eq!(border, Some(&BorderColor::all(UiTheme::DANGER)));
        }
    }

    #[test]
    fn the_mark_of_an_attack_is_wider_than_that_of_a_move() {
        let scratch = Scratch::new("mark-attack-wide");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;

        give(app, march(&[FIRST], BELLWETHER, cell(37, 37)));
        give(app, attack(SECOND, Target::Squad(SEEN)));

        let marks = shown(app);
        let [march, attack] = [marks[0].pose.scale.x, marks[1].pose.scale.x];
        assert!(attack > march * 1.2, "{attack} against {march}");
    }

    #[test]
    fn a_waiting_attack_move_is_marked_as_an_attack() {
        let scratch = Scratch::new("mark-attack-move");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;

        give(
            app,
            Action::Move {
                squads: vec![FIRST],
                to: Dest {
                    island: BELLWETHER,
                    layer: Layer::Deck,
                    cell: cell(30, 37),
                },
                attack: true,
            },
        );

        let destination = spot(app, BELLWETHER, cell(30, 37));
        assert_eq!(aims(app), [(Intent::Attack, destination)]);
    }

    #[test]
    fn only_the_last_order_of_a_squad_counts_and_an_order_of_a_group_is_one_mark() {
        let scratch = Scratch::new("mark-last-order");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;
        let [first, second, third] = [cell(30, 30), cell(40, 37), cell(50, 45)];
        let at = |app: &App, cell| (Intent::Move, spot(app, BELLWETHER, cell));

        give(app, march(&[FIRST], BELLWETHER, first));
        give(app, march(&[FIRST], BELLWETHER, second));
        assert_eq!(aims(app), [at(app, second)]);

        give(app, march(&[FIRST, SECOND], BELLWETHER, third));
        assert_eq!(aims(app), [at(app, third)]);

        give(
            app,
            Action::Stop {
                squads: vec![FIRST],
            },
        );
        assert_eq!(aims(app), [at(app, third)], "the second squad still goes");

        give(
            app,
            Action::Hold {
                squads: vec![SECOND],
            },
        );
        assert!(aims(app).is_empty());

        give(app, march(&[FIRST], BELLWETHER, first));
        give(app, Action::Surrender);
        assert_eq!(aims(app), [at(app, first)]);
    }

    #[test]
    fn the_marks_read_the_outbox_and_change_nothing() {
        let scratch = Scratch::new("mark-reads-outbox");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;
        let orders = [
            march(&[FIRST], BELLWETHER, cell(30, 30)),
            attack(SECOND, Target::Squad(SEEN)),
        ];
        let hash = game(app).sim.state_hash();
        let logged = game(app).log.commands.clone();

        for order in &orders {
            give(app, order.clone());
        }
        frames(app, 5);

        assert_eq!(shown(app).len(), 2);
        assert_eq!(game(app).outbox, orders);
        assert_eq!(game(app).log.commands, logged);
        assert_eq!(game(app).sim.state_hash(), hash);

        app.world_mut().resource_mut::<Match>().outbox.clear();
        app.update();
        assert_eq!(shown(app).len(), 0);
    }

    #[test]
    fn the_marks_stand_only_while_the_battle_is_paused() {
        let scratch = Scratch::new("mark-paused-only");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;
        give(app, march(&[FIRST], BELLWETHER, cell(30, 30)));
        let node = shown(app)[0].node;

        toggle_pause(app);
        app.update();
        assert_eq!(shown(app).len(), 0, "gone before the first step drains it");
        assert!(app.world().get_entity(node).is_err());

        give(app, march(&[SECOND], BELLWETHER, cell(40, 37)));
        assert_eq!(game(app).outbox.len(), 2);
        assert_eq!(shown(app).len(), 0, "nothing flashes in a running battle");

        set_frame(app, FRAME);
        app.update();
        assert!(game(app).outbox.is_empty());
        set_frame(app, Duration::ZERO);
        toggle_pause(app);
        app.update();
        assert_eq!(shown(app).len(), 0);
    }

    #[test]
    fn the_order_that_begins_a_battle_flashes_no_mark() {
        let scratch = Scratch::new("mark-first-order");
        let mut battle = battle(&scratch, &["--paused-start"]);
        let app = &mut battle.app;
        set_frame(app, Duration::ZERO);
        assert!(app.world().resource::<BattlePace>().is_paused());

        give(app, march(&[FIRST], BELLWETHER, cell(30, 30)));

        assert!(!app.world().resource::<BattlePace>().is_paused());
        assert_eq!(game(app).outbox.len(), 1);
        assert_eq!(shown(app).len(), 0);
    }

    #[test]
    fn the_marks_stay_through_escape_settings_and_a_trip_home_and_a_new_battle_has_none() {
        let scratch = Scratch::new("mark-stays");
        let mut app = launch_app_with(&scratch, &["--rock-city"], |_| {});
        app.update();
        tap(&mut app, KeyCode::F9);
        app.world_mut()
            .resource_mut::<BattlePace>()
            .run_at(af_home::rate::HomeSpeed::One);
        frames(&mut app, 3);
        toggle_pause(&mut app);
        set_frame(&mut app, Duration::ZERO);
        give(&mut app, march(&[FIRST], BELLWETHER, cell(30, 30)));
        let taken = aims(&mut app);
        assert_eq!(taken.len(), 1);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(aims(&mut app), taken);
        tap(&mut app, KeyCode::Escape);
        app.world_mut().write_message(OpenSettings);
        frames(&mut app, 3);
        assert!(app.world().contains_resource::<SettingsOpen>());
        assert_eq!(aims(&mut app), taken);
        tap(&mut app, KeyCode::Escape);

        tap(&mut app, KeyCode::F9);
        let state = app.world().resource::<State<AppState>>();
        assert_eq!(*state.get(), AppState::Home);
        assert_eq!(shown(&mut app).len(), 0);
        tap(&mut app, KeyCode::F9);
        assert_eq!(aims(&mut app), taken);

        let next = build_match(&app.world().resource::<GameFlags>().0).expect("a new battle");
        let driver = Driver::fresh(&next.sim, None);
        lay_out_battle(
            &mut app.world_mut().commands(),
            next,
            driver,
            None,
            BattlePace::PAUSED,
        );
        app.world_mut().flush();
        app.update();
        assert_eq!(shown(&mut app).len(), 0);
    }

    #[test]
    fn a_click_on_a_mark_is_a_click_on_the_ground() {
        let scratch = Scratch::new("mark-click");
        let mut battle = paused_battle(&scratch);
        let marked = cell(30, 37);
        let destination = spot(&battle.app, BELLWETHER, marked);
        look_at(&mut battle.app, destination, 100.0);
        give(&mut battle.app, march(&[FIRST], BELLWETHER, marked));
        let mark = &shown(&mut battle.app)[0];
        let world = battle.app.world();
        for entity in [mark.entity, mark.node] {
            assert_eq!(world.get::<Pickable>(entity), Some(&Pickable::IGNORE));
        }
        let at = mark.pose.translation;
        let (camera, eye) = eye(&mut battle.app);
        let pixel = camera.world_to_viewport(&eye, at).expect("on screen");

        battle.app.world_mut().resource_mut::<Selection>().0 = vec![SECOND];
        battle
            .app
            .world_mut()
            .get_mut::<Window>(battle.window)
            .expect("the window")
            .set_physical_cursor_position(Some(DVec2::new(pixel.x.into(), pixel.y.into())));
        mouse(&mut battle.app, MouseButton::Right, ButtonState::Pressed);
        battle.app.update();

        assert_eq!(
            game(&battle.app).outbox.last(),
            Some(&march(&[SECOND], BELLWETHER, marked))
        );
    }

    #[test]
    fn an_attack_on_a_target_out_of_sight_shows_no_mark() {
        let scratch = Scratch::new("mark-unseen");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;
        assert!(game(app).sim.sees(game(app).human, SEEN));
        assert!(!game(app).sim.sees(game(app).human, UNSEEN));
        give(app, march(&[FIRST], BELLWETHER, cell(30, 30)));
        let world = app.world_mut();
        let compact_rings = world.query::<&CompactRingOf>().iter(world).count();

        give(app, attack(FIRST, Target::Squad(UNSEEN)));

        let destination = spot(app, BELLWETHER, cell(30, 30));
        assert_eq!(aims(app), [(Intent::Move, destination)]);
        let world = app.world_mut();
        assert_eq!(
            world.query::<&CompactRingOf>().iter(world).count(),
            compact_rings
        );
    }

    #[test]
    fn a_refused_order_has_no_mark_and_the_order_before_it_keeps_its_own_and_is_carried_out() {
        let scratch = Scratch::new("mark-refused");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;
        let taken = march(&[FIRST], BELLWETHER, cell(30, 30));
        let destination = spot(app, BELLWETHER, cell(30, 30));

        for refused in [
            march(&[FIRST], VIGIL, cell(18, 17)),
            march(&[FIRST, ON_VIGIL], BELLWETHER, cell(40, 37)),
            attack(FIRST, Target::Squad(SECOND)),
        ] {
            app.world_mut().resource_mut::<Match>().outbox.clear();
            give(app, refused.clone());
            assert!(aims(app).is_empty(), "{refused:?}");

            app.world_mut().resource_mut::<Match>().outbox.clear();
            give(app, taken.clone());
            give(app, refused.clone());
            assert_eq!(aims(app), [(Intent::Move, destination)], "{refused:?}");
        }

        toggle_pause(app);
        set_frame(app, FRAME);
        frames(app, 4);
        let order = &game(app).sim.squad(FIRST).expect("the first squad").order;
        assert!(
            matches!(order, Order::Move { to } if to.island == BELLWETHER && to.cell == cell(30, 30)),
            "{order:?}"
        );
    }

    #[test]
    fn a_mark_is_readable_at_the_nearest_and_the_farthest_zoom() {
        let scratch = Scratch::new("mark-zoom");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;
        let middle = cell(37, 37);
        let destination = spot(app, BELLWETHER, middle);
        give(app, march(&[FIRST], BELLWETHER, middle));

        for distance_m in [MIN_ZOOM_M, MAX_ZOOM_M] {
            look_at(app, destination, distance_m);
            let pose = shown(app)[0].pose;
            let across = pixels_across(app, pose);
            assert!(across >= RING_DIAMETER_PX, "{across} at {distance_m} m");
        }
    }

    #[test]
    fn a_mark_the_deck_has_no_room_for_shows_the_compact_ring() {
        let scratch = Scratch::new("mark-rim");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;
        let rim = cell(0, 37);
        let destination = spot(app, BELLWETHER, rim);
        give(app, march(&[FIRST], BELLWETHER, rim));

        look_at(app, destination, MAX_ZOOM_M);

        let mark = &shown(app)[0];
        assert!(mark.pose.scale.x * RING_OUTER_RADIUS_M <= 1.0 + 1e-3);
        let node = app.world().get::<Node>(mark.node).expect("a compact ring");
        assert_eq!(node.display, Display::Flex);
        assert_eq!(node.width, Val::Px(RING_DIAMETER_PX));
    }

    #[test]
    fn a_mark_lies_still_above_the_fog_of_war_and_the_marks_before_it() {
        let scratch = Scratch::new("mark-flicker");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;
        give(app, march(&[FIRST], BELLWETHER, cell(30, 30)));
        give(app, attack(SECOND, Target::Squad(SEEN)));

        let before = shown(app);
        frames(app, 5);
        let after = shown(app);

        for (old, new) in before.iter().zip(&after) {
            assert_eq!(old.entity, new.entity);
            assert_eq!(old.pose, new.pose);
            assert!(material(app, new.entity).depth_bias > 0.0);
        }
        let deck = on_deck(app, after[0].mark.spot).y;
        let lifts: Vec<_> = after
            .iter()
            .map(|shown| shown.pose.translation.y - deck)
            .collect();
        assert!(lifts[0] > FOG_LIFT_M && lifts[1] > lifts[0], "{lifts:?}");
    }

    #[test]
    fn each_further_mark_on_one_spot_rings_the_one_before() {
        let scratch = Scratch::new("mark-nest");
        let mut battle = paused_battle(&scratch);
        let app = &mut battle.app;

        give(app, march(&[FIRST], BELLWETHER, cell(37, 37)));
        give(app, march(&[SECOND], BELLWETHER, cell(37, 37)));
        give(app, march(&[THIRD], BELLWETHER, cell(37, 37)));

        let marks = shown(app);
        assert_eq!(marks.len(), 3);
        for pair in marks.windows(2) {
            let [inner, outer] = [pair[0].pose.scale.x, pair[1].pose.scale.x];
            assert!(
                outer * crate::sync::RING_INNER_RADIUS_M > inner * RING_OUTER_RADIUS_M,
                "a gap between {inner} and {outer}"
            );
        }

        let aim = (Intent::Attack, marks[0].mark.spot);
        let nests: Vec<_> = numbered(&[aim; 5]).iter().map(|mark| mark.nest).collect();
        assert_eq!(nests, [1, 2, 3, 3, 3]);
    }
}
