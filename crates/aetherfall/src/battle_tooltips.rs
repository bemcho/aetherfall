//! Which words each sign on the battle's screen has (owner, 23/12/2026: tooltips on all UI).
//! The box, its delay and its place are `gt_settings`'. The words, the switch and a sign's way of
//! letting the pointer through are the city's (`home::tooltips`); the battle's lines are the
//! `battle.*` ones of `data/home/tooltips.ron`.
//!
//! Three signs have no words. A tracer and the selection box last only while something happens,
//! and a ping blinks, so no pointer rests on it long enough for a box.

use af_sim::{TICK_HZ, metres};
use bevy::{
    prelude::*,
    ui::{UiGlobalTransform, UiSystems},
};
use gt_hud::FrameRateReadout;
use gt_settings::{TOOLTIP_Z, Tooltip};

use crate::{
    AppState, MatchSystems,
    args::Flags,
    driver::{BattlePace, Match},
    home::tooltips::{Pen, Tip, add_tooltips, fixed, fixed_pair, time_about, time_key},
    hud::{
        self, AttackMoveHintText, BattleTimeButton, CountdownBadge, CoverLabel, FloodBadge,
        HealthBar, IslandLabel, LivingLabel, NextPeakText, PausedStartText, PinnedLabel,
        ReadoutView, SuppressionBar, TideClockText, TimeLeftText, UnreachableLineText,
    },
    text,
    time_buttons::TimeButton,
    widgets::ui_rect,
};

/// Between a box and what it keeps off, as `gt_settings` has it.
const BOX_GAP_PX: f32 = 12.0;

pub(crate) fn add(app: &mut App, flags: &Flags) {
    add_tooltips(app, flags);
    add_fixed_words(app);
    app.add_systems(
        Update,
        (
            describe_time_buttons,
            describe_tide_clock,
            describe_next_peak,
            describe_islands,
            describe_flood_badges,
            describe_squads,
            describe_suppression,
            describe_cover,
        )
            // After the battle has drawn what these words speak of.
            .after(MatchSystems::Sync)
            .run_if(in_state(AppState::Match)),
    )
    .add_systems(
        PostUpdate,
        // After the template has placed its box, and before that place is laid out.
        open_the_frame_rates_box_below_the_time_buttons
            .after(UiSystems::Prepare)
            .before(UiSystems::Layout),
    );
}

type TimeButtonPlaces<'w, 's> = Query<
    'w,
    's,
    (&'static ComputedNode, &'static UiGlobalTransform),
    Or<(With<BattleTimeButton>, With<TimeButton>)>,
>;

/// The frame rate stands above the time buttons, and its box, where the template puts it, would
/// lie over them (lead, 23/12/2026). The template takes no wish for a box's place, so the box is
/// moved down here.
fn open_the_frame_rates_box_below_the_time_buttons(
    readout: Query<&Tooltip, With<FrameRateReadout>>,
    buttons: TimeButtonPlaces,
    lines: Query<&Text>,
    mut roots: Query<(&GlobalZIndex, &Children, &mut Node)>,
) {
    let Ok(words) = readout.single() else {
        return;
    };
    let lowest = buttons
        .iter()
        .filter(|(node, _)| !node.is_empty())
        .map(|(node, centre)| ui_rect(node, centre).max.y)
        .reduce(f32::max);
    let Some(lowest) = lowest else {
        return;
    };
    for (layer, children, mut node) in &mut roots {
        let says_it = children
            .first()
            .and_then(|&line| lines.get(line).ok())
            .is_some_and(|line| line.0 == words.about);
        if layer.0 == TOOLTIP_Z && says_it {
            node.top = px(lowest + BOX_GAP_PX);
            node.bottom = Val::Auto;
        }
    }
}

/// The signs whose words take nothing from the battle.
fn add_fixed_words(app: &mut App) {
    fixed_pair::<TimeLeftText>(app, Tip::TimeLeft, Tip::TimeLeftWinner);
    fixed_pair::<CountdownBadge>(app, Tip::Falls, Tip::FallsSquads);
    fixed::<PausedStartText>(app, Tip::BattleWaits);
    fixed::<UnreachableLineText>(app, Tip::NoWay);
    fixed::<AttackMoveHintText>(app, Tip::OrderWaits);
    fixed::<FrameRateReadout>(app, Tip::FrameRate);
}

/// What each button does, and then its key, or that the battle is over. A menu greys the buttons
/// too, but lies over them, so no box shows there.
fn describe_time_buttons(
    mut pen: Pen,
    (game, pace): (Res<Match>, Res<BattlePace>),
    buttons: Query<(Entity, &BattleTimeButton)>,
) {
    let over = game.sim.outcome().is_some();
    for (node, &BattleTimeButton(button)) in &buttons {
        let about = pen.about(time_about(button, pace.is_paused()));
        let words = if over {
            about.with_detail(pen.line(Tip::BattleOver))
        } else {
            pen.keyed(about, Tip::KeyPress, time_key(button))
        };
        pen.put(node, words);
    }
}

fn describe_tide_clock(
    mut pen: Pen,
    game: Res<Match>,
    clocks: Query<Entity, (With<TideClockText>, Without<Tooltip>)>,
) {
    let tide = &game.sim.data().balance.tide;
    for node in &clocks {
        let sea = pen.filled(
            Tip::BattleSea,
            &[("low", &tide.trough_m), ("high", &tide.peak_m)],
        );
        let words = pen.about(Tip::BattleClock).with_detail(sea);
        pen.put(node, words);
    }
}

fn describe_next_peak(mut pen: Pen, game: Res<Match>, lines: Query<Entity, With<NextPeakText>>) {
    let balance = &game.sim.data().balance;
    for node in &lines {
        let words = if hud::next_peak(&game.sim).is_some() {
            let near = pen.filled(
                Tip::NextPeakNear,
                &[("notice", &balance.tide.peak_notice_s)],
            );
            pen.about(Tip::NextPeak).with_detail(near)
        } else {
            let end = text::clock(balance.match_rules.hard_stop_s.saturating_mul(TICK_HZ));
            Tooltip::new(pen.filled(Tip::NoMorePeaks, &[("end", &end)]))
        };
        pen.put(node, words);
    }
}

/// A deck below the highest tide floods; the others never do.
fn describe_islands(
    mut pen: Pen,
    game: Res<Match>,
    names: Query<(Entity, &IslandLabel), Without<Tooltip>>,
) {
    let highest = metres(game.sim.data().balance.tide.peak_m.into());
    for (node, &IslandLabel(id)) in &names {
        let deck = game.sim.islands()[usize::from(id.0)].deck_alt;
        let sea = if deck < highest {
            Tip::IslandFloods
        } else {
            Tip::IslandDry
        };
        let words = pen.two(Tip::Island, sea);
        pen.put(node, words);
    }
}

/// A badge says "Sealed", or how long its island has been under water.
fn describe_flood_badges(
    mut pen: Pen,
    game: Res<Match>,
    badges: Query<(Entity, &FloodBadge), Changed<Text>>,
) {
    let tide = &game.sim.data().balance.tide;
    for (node, &FloodBadge(id)) in &badges {
        let words = if game.sim.islands()[usize::from(id.0)].flooded {
            let lost_s = tide.swallow_ticks / TICK_HZ;
            let hurts = pen.filled(Tip::Flooded, &[("hp", &tide.flood_hp_per_s)]);
            let lost = pen.filled(Tip::FloodedLost, &[("s", &lost_s)]);
            Tooltip::new(hurts).with_detail(lost)
        } else {
            let when = pen.filled(
                Tip::SealedWhen,
                &[("b", &tide.seal_before_s), ("a", &tide.seal_after_s)],
            );
            pen.about(Tip::Sealed).with_detail(when)
        };
        pen.put(node, words);
    }
}

type NewReadouts<'w, 's> =
    Query<'w, 's, (Entity, &'static ReadoutView, &'static Children), Added<ReadoutView>>;

/// A readout's words, and those of its health and its count, which come from its unit.
fn describe_squads(
    mut pen: Pen,
    game: Res<Match>,
    readouts: NewReadouts,
    health_bars: Query<(), With<HealthBar>>,
    counts: Query<(), With<LivingLabel>>,
) {
    for (readout, &ReadoutView(id), children) in &readouts {
        let Some(squad) = game.sim.squad(id) else {
            continue;
        };
        let unit = game.sim.data().unit(squad.unit);
        let whose = if squad.seat == game.human {
            Tip::OwnSquad
        } else {
            Tip::EnemySquad
        };
        let words = pen.two(whose, Tip::SquadParts);
        pen.put(readout, words);
        let soldiers = pen.filled(
            Tip::HealthSoldiers,
            &[("n", &unit.soldiers), ("hp", &unit.soldier_hp)],
        );
        let health = pen.about(Tip::Health).with_detail(soldiers);
        let standing = pen.filled(Tip::Living, &[("n", &unit.soldiers)]);
        let living = Tooltip::new(standing).with_detail(pen.line(Tip::LivingFire));
        for child in children.iter() {
            if health_bars.contains(child) {
                pen.put(child, health.clone());
            } else if counts.contains(child) {
                pen.put(child, living.clone());
            }
        }
    }
}

/// The suppression bar and the pinned sign, whose words are the same for every squad.
fn describe_suppression(
    mut pen: Pen,
    game: Res<Match>,
    bars: Query<Entity, (With<SuppressionBar>, Without<Tooltip>)>,
    pinned: Query<Entity, (With<PinnedLabel>, Without<Tooltip>)>,
) {
    let rules = &game.sim.data().balance.suppression;
    let full = rules.pinned_at * 100 / rules.max;
    for node in &bars {
        let pins = pen.filled(
            Tip::SuppressionPins,
            &[("full", &full), ("s", &rules.decay_after_s)],
        );
        let words = pen.about(Tip::Suppression).with_detail(pins);
        pen.put(node, words);
    }
    for node in &pinned {
        let slowed = pen.filled(
            Tip::Pinned,
            &[
                ("fire", &percent(rules.pinned_fire_pm)),
                ("walk", &percent(rules.pinned_speed_pm)),
            ],
        );
        let until = pen.filled(Tip::PinnedUntil, &[("full", &full)]);
        pen.put(node, Tooltip::new(slowed).with_detail(until));
    }
}

fn percent(per_mille: i32) -> i32 {
    per_mille / 10
}

type RewrittenCoverSigns<'w, 's> =
    Query<'w, 's, (Entity, &'static Text), (With<CoverLabel>, Changed<Text>)>;

/// Follows the letter the cover sign shows.
fn describe_cover(mut pen: Pen, game: Res<Match>, signs: RewrittenCoverSigns) {
    let combat = &game.sim.data().balance.combat;
    for (node, shown) in &signs {
        let (about, harm) = match shown.0.as_str() {
            text::COVER_HIGH => (
                pen.filled(Tip::HighCover, &[("m", &combat.cover_reach_m)]),
                &combat.high_cover_pm,
            ),
            text::COVER_LOW => (pen.line(Tip::LowCover).to_owned(), &combat.low_cover_pm),
            _ => continue,
        };
        let taken = pen.filled(
            Tip::CoverHarm,
            &[
                ("k", &percent(harm.kinetic)),
                ("e", &percent(harm.energy)),
                ("x", &percent(harm.explosive)),
            ],
        );
        pen.put(node, Tooltip::new(about).with_detail(taken));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_sim::{Action as SimAction, Command, Faction, SquadId, Tick};
    use bevy::{
        input::ButtonState,
        picking::{hover::HoverMap, pointer::PointerId},
        time::TimeUpdateStrategy,
        ui_widgets::{Button, ButtonPlugin},
        window::PrimaryWindow,
    };
    use gt_settings::{Binding, Rebind, SetGameValue, TooltipPlugin, TooltipsEnabled};

    use super::*;
    use crate::{
        Action,
        home::live_home_app,
        input::Selection,
        tests::{
            FRAME, SKELETON_SCENARIO, Scratch, game_app, game_app_with, mouse, sight_scenario,
        },
        time_buttons::TimeButton,
        widgets::{
            overlaps_columns,
            ui_fixtures::{
                add_ui_layout, load_theme_fonts, open_the_screen, queue_motion, rect_on_screen,
            },
        },
    };

    const FALL_SCENARIO: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/scenarios/sink_flood_and_fall.ron"
    );
    /// What fits one line of a box, as the city's words are held to.
    const LINE_CHARS: usize = 52;
    /// Longer than the box waits under a pointer.
    const REST_FRAMES: u32 = 40;

    /// A battle on a laid-out screen whose time stands still.
    fn battle(scratch: &Scratch, scenario: &str, flags: &[&str]) -> (App, Entity) {
        let flags = [&["--scenario", scenario][..], flags].concat();
        standing_still(game_app_with(scratch, &flags, lay_out))
    }

    fn lay_out(app: &mut App) {
        add_ui_layout(app);
        app.add_plugins(ButtonPlugin);
        open_the_screen(app);
    }

    /// `app`, laid out in the game's fonts, its time held, and its window.
    fn standing_still(mut app: App) -> (App, Entity) {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        // The first frame brings the theme with its fonts.
        app.update();
        load_theme_fonts(&mut app);
        settle(&mut app);
        let world = app.world_mut();
        let screen = world
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(world)
            .expect("one window");
        (app, screen)
    }

    fn settle(app: &mut App) {
        for _ in 0..4 {
            app.update();
        }
    }

    fn step_to(app: &mut App, tick: Tick) {
        let sim = &mut app.world_mut().resource_mut::<Match>().sim;
        while sim.tick() < tick {
            sim.step(&[]);
        }
        settle(app);
    }

    fn one<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, F>()
            .iter(world)
            .next()
            .expect("such a sign")
    }

    fn words_of(app: &App, node: Entity) -> Tooltip {
        app.world()
            .get::<Tooltip>(node)
            .expect("the sign has words")
            .clone()
    }

    fn button_words(app: &mut App, wanted: TimeButton) -> Tooltip {
        let world = app.world_mut();
        let node = world
            .query::<(Entity, &BattleTimeButton)>()
            .iter(world)
            .find(|(_, button)| button.0 == wanted)
            .expect("the button")
            .0;
        words_of(app, node)
    }

    type Painted = (
        Entity,
        Option<&'static Text>,
        Option<&'static GlobalZIndex>,
        Has<Button>,
        Has<HealthBar>,
        Has<SuppressionBar>,
    );

    /// Every text, button and bar, but not the marks drawn under the interface.
    fn signs(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Painted, With<Node>>()
            .iter(world)
            .filter(|&(_, text, layer, button, health, suppression)| {
                let under_the_interface = layer.is_some_and(|layer| layer.0 < 0);
                let written = text.is_some_and(|text| !text.0.is_empty());
                !under_the_interface && (written || button || health || suppression)
            })
            .map(|(node, ..)| node)
            .collect()
    }

    /// The words the box would show on `node`: its own, or else those of what holds it.
    fn box_of(world: &World, node: Entity) -> Option<&Tooltip> {
        std::iter::successors(Some(node), |&node| {
            world.get::<ChildOf>(node).map(ChildOf::parent)
        })
        .find_map(|node| world.get::<Tooltip>(node))
    }

    fn assert_every_sign_has_words(app: &mut App) {
        let signs = signs(app);
        assert!(!signs.is_empty(), "the screen has no sign to check");
        let world = app.world();
        for node in signs {
            let shown = world.get::<Text>(node).map(|text| text.0.as_str());
            let words = box_of(world, node)
                .filter(|words| !words.about.is_empty())
                .unwrap_or_else(|| panic!("no words on {node}, which shows {shown:?}"));
            let lines = std::iter::once(&words.about).chain(&words.detail);
            for line in lines {
                assert!(line.chars().count() <= LINE_CHARS, "too long: {line}");
                assert!(!line.contains(['{', '}']), "not filled: {line}");
            }
        }
    }

    #[test]
    fn every_sign_on_the_battles_screen_has_words() {
        let scratch = Scratch::new("battle-tips-signs");
        let (mut app, _) = battle(&scratch, SKELETON_SCENARIO, &["--paused-start"]);
        assert_every_sign_has_words(&mut app);
    }

    #[test]
    fn a_flood_and_a_falling_section_have_words_that_follow_them() {
        let scratch = Scratch::new("battle-tips-flood");
        let (mut app, _) = battle(&scratch, FALL_SCENARIO, &[]);

        step_to(&mut app, 1_000);
        let countdown = one::<With<CountdownBadge>>(&mut app);
        assert_eq!(
            words_of(&app, countdown).about,
            "This half of the island is about to fall."
        );
        assert_every_sign_has_words(&mut app);

        step_to(&mut app, 2_200);
        let badge = one::<With<FloodBadge>>(&mut app);
        assert_eq!(
            words_of(&app, badge).detail.as_deref(),
            Some("From 60 s before a flood to 45 s after it.")
        );

        step_to(&mut app, 3_400);
        let badge = one::<With<FloodBadge>>(&mut app);
        assert_eq!(
            words_of(&app, badge).about,
            "Under water: Ironcrown squads lose 10 HP a second."
        );
        assert_every_sign_has_words(&mut app);
    }

    #[test]
    fn the_flood_words_name_the_only_side_the_water_hurts() {
        let scratch = Scratch::new("battle-tips-immune");
        let app = game_app(&scratch, &["--scenario", SKELETON_SCENARIO]);
        let data = app.world().resource::<Match>().sim.data();
        for unit in &data.units {
            assert_eq!(
                unit.flood_immune,
                unit.faction != Faction::Ironcrown,
                "{}",
                unit.name
            );
        }
    }

    #[test]
    fn the_cover_sign_says_how_much_its_cover_spares() {
        let scratch = Scratch::new("battle-tips-cover");
        let (mut app, _) = battle(&scratch, SKELETON_SCENARIO, &[]);
        let sign = app
            .world_mut()
            .spawn((
                CoverLabel(SquadId(99)),
                Node::default(),
                Text::new(text::COVER_HIGH),
            ))
            .id();
        app.update();

        let words = words_of(&app, sign);
        assert_eq!(words.about, "High cover: rock within 3 m.");
        assert_eq!(
            words.detail.as_deref(),
            Some("Lets through kinetic 35%, energy 60%, blast 35%.")
        );
    }

    #[test]
    fn a_time_button_names_the_key_that_is_bound() {
        let scratch = Scratch::new("battle-tips-keys");
        let (mut app, _) = battle(&scratch, SKELETON_SCENARIO, &[]);
        let pause = button_words(&mut app, TimeButton::PausePlay);
        assert_eq!(pause.detail.as_deref(), Some("Key: Space"));

        app.world_mut().write_message(Rebind {
            action: Action::HomePause,
            binding: Binding::Key(KeyCode::KeyP),
        });
        settle(&mut app);

        let pause = button_words(&mut app, TimeButton::PausePlay);
        assert_eq!(pause.detail.as_deref(), Some("Key: P"));
    }

    #[test]
    fn minus_and_equal_are_named_by_the_signs_on_their_caps() {
        let scratch = Scratch::new("battle-tips-caps");
        let (mut app, _) = battle(&scratch, SKELETON_SCENARIO, &[]);
        for (button, detail) in [
            (TimeButton::Double, "Key: -"),
            (TimeButton::Triple, "Key: ="),
        ] {
            let words = button_words(&mut app, button);
            assert_eq!(words.detail.as_deref(), Some(detail));
        }
    }

    fn assert_says<S: Component>(app: &mut App, about: &str, detail: &str) {
        let sign = one::<With<S>>(app);
        let words = words_of(app, sign);
        assert_eq!(words.about, about);
        assert_eq!(words.detail.as_deref(), Some(detail));
    }

    #[test]
    fn each_part_of_a_readout_has_words_of_its_own() {
        let scratch = Scratch::new("battle-tips-parts");
        let (mut app, _) = battle(&scratch, SKELETON_SCENARIO, &[]);
        let health = one::<With<HealthBar>>(&mut app);
        assert_eq!(
            words_of(&app, health).about,
            "The squad's health, all its soldiers together."
        );
        let count = one::<With<LivingLabel>>(&mut app);
        assert_eq!(
            words_of(&app, count).detail,
            Some("Fewer soldiers do less harm.".to_owned())
        );
        assert_says::<SuppressionBar>(
            &mut app,
            "Suppression: the bar fills while fired on.",
            "Pinned at 50%. Eases after 3 quiet seconds.",
        );
        assert_says::<PinnedLabel>(
            &mut app,
            "Pinned: fires at 50%, walks at 50% speed.",
            "Until suppression drops below 50%.",
        );
    }

    #[test]
    fn after_the_last_peak_the_sign_says_how_far_it_counts() {
        let scratch = Scratch::new("battle-tips-last-peak");
        let (mut app, _) = battle(&scratch, SKELETON_SCENARIO, &[]);
        step_to(&mut app, 35 * 60 * TICK_HZ);
        let sign = one::<With<NextPeakText>>(&mut app);
        assert_eq!(
            words_of(&app, sign).about,
            "This clock counts peaks up to 35:00."
        );
    }

    #[test]
    fn a_readout_says_whose_squad_it_is() {
        let scratch = Scratch::new("battle-tips-whose");
        let both_sides = sight_scenario(&scratch);
        let (mut app, _) = battle(&scratch, both_sides.to_str().unwrap(), &[]);
        // The squads see each other from the first step on.
        step_to(&mut app, 1);
        let world = app.world_mut();
        let readouts: Vec<_> = world
            .query::<(&ReadoutView, &Tooltip)>()
            .iter(world)
            .map(|(readout, words)| (readout.0, words.about.clone()))
            .collect();
        for side in ["Your squad.", "An enemy squad."] {
            assert!(
                readouts.iter().any(|(_, about)| about == side),
                "{side} is nowhere in {readouts:?}"
            );
        }
        let game = world.resource::<Match>();
        for (id, about) in readouts {
            let own = game.sim.squad(id).expect("a squad in sight").seat == game.human;
            let expected = if own {
                "Your squad."
            } else {
                "An enemy squad."
            };
            assert_eq!(about, expected);
        }
    }

    #[test]
    fn an_islands_name_says_whether_the_sea_reaches_it() {
        let scratch = Scratch::new("battle-tips-islands");
        let (mut app, _) = battle(&scratch, SKELETON_SCENARIO, &[]);
        let world = app.world_mut();
        let names: Vec<_> = world
            .query::<(&IslandLabel, &Tooltip)>()
            .iter(world)
            .map(|(name, words)| (name.0, words.detail.clone()))
            .collect();
        assert!(!names.is_empty());
        let islands = world.resource::<Match>().sim.islands();
        for (id, detail) in names {
            let expected = if islands[usize::from(id.0)].deck_alt < metres(360) {
                "The sea floods it when it rises higher."
            } else {
                "It stands above the highest tide."
            };
            assert_eq!(detail.as_deref(), Some(expected));
        }
    }

    #[test]
    fn the_battles_clock_says_how_far_the_sea_swings() {
        let scratch = Scratch::new("battle-tips-clock");
        let (mut app, _) = battle(&scratch, SKELETON_SCENARIO, &[]);
        assert_says::<TideClockText>(
            &mut app,
            "The battle's time, and the sea's height now.",
            "The sea swings between 120 and 360 m.",
        );
        assert_says::<NextPeakText>(
            &mut app,
            "Time until the sea next stands at its highest.",
            "It grows large in the last 60 seconds.",
        );
    }

    #[test]
    fn a_grey_time_button_says_that_the_battle_is_over() {
        let scratch = Scratch::new("battle-tips-over");
        let (mut app, _) = battle(&scratch, SKELETON_SCENARIO, &[]);
        let mut game = app.world_mut().resource_mut::<Match>();
        let surrender = Command {
            tick: game.sim.tick(),
            seat: game.human,
            action: SimAction::Surrender,
        };
        game.sim.step(&[surrender]);
        settle(&mut app);

        let double = button_words(&mut app, TimeButton::Double);
        assert_eq!(double.detail.as_deref(), Some("The battle is over."));
    }

    /// Puts the pointer of the window and of picking at `at`.
    fn rest_on(app: &mut App, screen: Entity, at: Vec2) {
        app.world_mut()
            .get_mut::<Window>(screen)
            .expect("the window")
            .set_cursor_position(Some(at));
        queue_motion(app, screen, at);
        settle(app);
    }

    /// Whether the pointer rests on `sign`, by way of a stand-in that is no interface.
    fn box_finds(app: &App, sign: Entity) -> bool {
        let hovered = app.world().resource::<HoverMap>();
        let mut hits = hovered.get(&PointerId::Mouse).into_iter().flatten();
        hits.any(|(&hit, _)| {
            app.world().get::<Node>(hit).is_none()
                && app.world().get::<ChildOf>(hit).map(ChildOf::parent) == Some(sign)
        })
    }

    fn orders_of_a_right_click(app: &mut App) -> Vec<SimAction> {
        app.world_mut().resource_mut::<Match>().outbox.clear();
        for state in [ButtonState::Pressed, ButtonState::Released] {
            mouse(app, MouseButton::Right, state);
            app.update();
        }
        app.world().resource::<Match>().outbox.clone()
    }

    #[test]
    fn a_right_click_on_a_sign_with_words_orders_the_squad_as_before() {
        let scratch = Scratch::new("battle-tips-click");
        let (mut app, screen) = battle(&scratch, SKELETON_SCENARIO, &[]);
        app.world_mut().resource_mut::<Selection>().0 = vec![SquadId(1)];
        let name = one::<With<IslandLabel>>(&mut app);
        let rect = rect_on_screen(&app, name);
        // The height, at the name's end, is a text part of its own.
        for at in [
            Vec2::new(rect.min.x + 5.0, rect.center().y),
            Vec2::new(rect.max.x - 5.0, rect.center().y),
        ] {
            rest_on(&mut app, screen, at);
            assert!(box_finds(&app, name), "no box at {at}");
            let through_the_sign = orders_of_a_right_click(&mut app);
            assert_eq!(through_the_sign.len(), 1, "at {at}");

            app.world_mut()
                .entity_mut(name)
                .insert(Pickable::IGNORE)
                .remove::<Tooltip>();
            settle(&mut app);
            app.world_mut().entity_mut(name).insert(Visibility::Hidden);
            assert_eq!(
                orders_of_a_right_click(&mut app),
                through_the_sign,
                "at {at}"
            );
            app.world_mut()
                .entity_mut(name)
                .insert(Visibility::Inherited);
            settle(&mut app);
        }
    }

    fn box_says(app: &mut App, words: &str) -> bool {
        let world = app.world_mut();
        let lines: Vec<Entity> = world
            .query::<(Entity, &Text)>()
            .iter(world)
            .filter(|(_, text)| text.0 == words)
            .map(|(line, _)| line)
            .collect();
        lines.into_iter().any(|line| {
            std::iter::successors(Some(line), |&node| {
                world.get::<ChildOf>(node).map(ChildOf::parent)
            })
            .all(|node| world.get::<Visibility>(node) != Some(&Visibility::Hidden))
        })
    }

    /// Rests the pointer long enough for the box, away first so that it starts anew.
    fn point_and_wait(app: &mut App, screen: Entity, at: Vec2) {
        rest_on(app, screen, Vec2::new(5.0, 300.0));
        rest_on(app, screen, at);
        let_time_pass(app);
    }

    fn let_time_pass(app: &mut App) {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        for _ in 0..REST_FRAMES {
            app.update();
        }
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        settle(app);
    }

    #[test]
    fn the_switch_off_shows_no_box_on_the_battles_screen() {
        let scratch = Scratch::new("battle-tips-off");
        let (mut app, screen) = battle(&scratch, SKELETON_SCENARIO, &["--paused-start"]);
        let line = one::<With<PausedStartText>>(&mut app);
        let at = rect_on_screen(&app, line).center();
        let words = words_of(&app, line).about;
        point_and_wait(&mut app, screen, at);
        assert!(box_says(&mut app, &words), "no box with the switch On");

        app.world_mut().write_message(SetGameValue {
            key: "tooltips".to_owned(),
            value: "off".to_owned(),
        });
        settle(&mut app);
        point_and_wait(&mut app, screen, at);

        assert!(!app.world().resource::<TooltipsEnabled>().0);
        assert!(!box_says(&mut app, &words));
    }

    /// Where the box that says `words` stands.
    fn box_of_words(app: &mut App, words: &str) -> Rect {
        let world = app.world_mut();
        let frame = world
            .query::<(&Text, &ChildOf)>()
            .iter(world)
            .find_map(|(text, line)| (text.0 == words).then_some(line.parent()))
            .expect("a box");
        rect_on_screen(app, frame)
    }

    /// Rests the pointer on the frame rate. Its box must be drawn below the time buttons `B`.
    fn assert_frame_rate_box_below<B: Component>(app: &mut App, screen: Entity) {
        // The readout has nothing to show before half a second of frames.
        let_time_pass(app);
        let readout = one::<With<FrameRateReadout>>(app);
        let words = words_of(app, readout).about;
        let at = rect_on_screen(app, readout).center();
        point_and_wait(app, screen, at);
        assert!(box_says(app, &words), "no box");
        let shown = box_of_words(app, &words);
        let world = app.world_mut();
        let buttons: Vec<Rect> = world
            .query_filtered::<Entity, With<B>>()
            .iter(world)
            .collect::<Vec<_>>()
            .into_iter()
            .map(|button| rect_on_screen(app, button))
            .collect();
        assert!(
            buttons
                .iter()
                .any(|&button| overlaps_columns(button, shown)),
            "the box is nowhere near the buttons: {shown:?}"
        );
        for button in buttons {
            assert!(shown.min.y >= button.max.y, "{shown:?} covers {button:?}");
        }
    }

    #[test]
    fn the_frame_rates_box_opens_below_the_battles_time_buttons() {
        let scratch = Scratch::new("battle-tips-frame-rate");
        let (mut app, screen) = battle(&scratch, SKELETON_SCENARIO, &["--paused-start"]);
        assert_frame_rate_box_below::<BattleTimeButton>(&mut app, screen);
    }

    #[test]
    fn the_frame_rates_box_opens_below_the_citys_time_buttons() {
        let scratch = Scratch::new("city-tips-frame-rate");
        let (mut app, screen) = standing_still(live_home_app(&scratch, lay_out));
        assert_frame_rate_box_below::<TimeButton>(&mut app, screen);
    }

    #[derive(Resource, Default)]
    struct Rewritten(usize);

    fn count_rewritten(mut count: ResMut<Rewritten>, changed: Query<(), Changed<Tooltip>>) {
        count.0 += changed.iter().count();
    }

    #[test]
    fn a_standing_battle_writes_no_words_again() {
        let scratch = Scratch::new("battle-tips-still");
        let (mut app, _) = battle(&scratch, SKELETON_SCENARIO, &[]);
        app.init_resource::<Rewritten>()
            .add_systems(Last, count_rewritten);
        // The first count sees every box as new.
        app.update();
        app.world_mut().resource_mut::<Rewritten>().0 = 0;

        settle(&mut app);

        assert_eq!(app.world().resource::<Rewritten>().0, 0);
    }

    fn has_one_box(app: &App) -> bool {
        app.get_added_plugins::<TooltipPlugin>().len() == 1
    }

    #[test]
    fn a_battle_started_straight_away_has_the_box_once() {
        let scratch = Scratch::new("battle-tips-direct");
        let app = game_app(&scratch, &["--scenario", SKELETON_SCENARIO]);
        assert!(has_one_box(&app));
    }

    #[test]
    fn a_game_started_in_the_city_has_the_box_once() {
        let scratch = Scratch::new("battle-tips-city");
        let app = live_home_app(&scratch, |_| {});
        assert!(has_one_box(&app));
    }
}
