//! The card at a research topic's Trial (H3, owner 30/12/2026): open to all, or closed. It says what
//! each choice brings before the player picks one.
//!
//! The card follows the ledger: it shows while the Trial's prompt is open, after a load too, and
//! stands before the Call, whose journey would end the choice. A click or the left and right arrows
//! pick a column, Confirm or Enter sends the choice. Esc puts the card aside with no command; F8 and
//! a click on the hall of the topic's Bench bring it back.

use af_home::{
    command::{HomeAction, Prompt},
    covenant::bid_after_an_open_trial,
    data::HomeData,
    ledger::{Ledger, TrialManner},
};
use bevy::{prelude::*, ui::InteractionDisabled, ui_widgets::Activate};
use gt_hud::keys_on_world;
use gt_settings::settings_closed;

use super::{
    HomeSystems,
    cards::{
        CardSurface, DefaultButton, action_section, card_body, card_title, choice_card, relabel,
        spawn_raised_card, spawn_title_accent, title_row,
    },
    driver::{HomeGame, HomeLook},
    escape::{ClosesOnEscape, EscapePressed},
    hud_format::signed,
    hud_model::research_hall,
    input::ShelfTool,
    layout::Place,
    pick::HomeSelection,
    text::{HomeText, area_name, discovery_name, faction_name},
    ui_toggle::home_ui_shown,
};
use crate::{
    AppState,
    camera::a_card_picks_with_the_arrows,
    pause::pause_closed,
    ui_feedback::Skin,
    ui_theme::{ACTION_GAP_PX, CARD_INSET_PX, FirstLine, UiTheme},
    widgets::{self, OpensInFront, TextStyle},
};

const CARD_WIDTH_PX: f32 = 760.0;
const COLUMN_GAP_PX: f32 = 20.0;
/// Two columns stand side by side from here on; a narrower card puts them under each other.
const COLUMN_MIN_WIDTH_PX: f32 = 260.0;
const TITLE_LINE_PX: f32 = 13.0;

/// The card for the Trial of the discovery it names.
#[derive(Component)]
pub struct TrialCard(String);

/// The column the player has picked, if any.
#[derive(Component, Default, PartialEq)]
struct PickedManner(Option<TrialManner>);

/// One of the two choices, a column the player picks.
#[derive(Component)]
pub struct MannerColumn(TrialManner);

/// Sends the picked choice.
#[derive(Component)]
pub struct ConfirmTrial;

/// Esc put the card aside. It starts over when the Trial is answered and when Home is left.
#[derive(Resource, Default, PartialEq, Eq)]
pub(super) struct TrialPutAside(bool);

/// Asks for the card, which may be put aside or lie under a window.
#[derive(Event)]
pub(super) struct ShowTheTrial;

/// Registers the card. It reads the Table's selection and the shelf tool, which the input registers
/// in play.
pub(super) fn add_trial_card(app: &mut App) {
    app.init_resource::<TrialPutAside>()
        .init_resource::<HomeSelection>()
        .init_resource::<ShelfTool>()
        .add_observer(bring_the_trial_back)
        .add_systems(OnExit(AppState::Home), forget_that_it_was_put_aside)
        .add_systems(
            Update,
            pick_with_the_arrows
                .in_set(HomeSystems::Input)
                .run_if(keys_on_world())
                .run_if(pause_closed)
                .run_if(settings_closed())
                .run_if(home_ui_shown)
                .run_if(a_card_picks_with_the_arrows),
        )
        .add_systems(
            Update,
            (bring_it_back_on_a_hall_click, show_the_trial, show_the_pick)
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>),
        );
}

/// The discovery whose Trial waits for its answer.
pub(super) fn waiting_trial(ledger: &Ledger) -> Option<&str> {
    ledger.prompts.iter().find_map(|prompt| match prompt {
        Prompt::Trial { discovery } => Some(discovery.as_str()),
        _ => None,
    })
}

/// The discovery whose card the player should see now. Any other card that holds the clock is
/// answered first, but the Call comes after the Trial. A game that never registered the card has no
/// `put_aside` and shows none.
pub(super) fn trial_on_screen<'a>(
    game: &'a HomeGame,
    put_aside: Option<&TrialPutAside>,
) -> Option<&'a str> {
    let ledger = game.sim.ledger();
    let wanted = put_aside.is_some_and(|aside| !aside.0);
    let comes_later = |prompt: &Prompt| prompt.blocks() && *prompt != Prompt::Call;
    if !wanted || ledger.prompts.iter().any(comes_later) || choice_is_sent(game) {
        return None;
    }
    waiting_trial(ledger)
}

fn choice_is_sent(game: &HomeGame) -> bool {
    game.outbox
        .iter()
        .any(|action| matches!(action, HomeAction::ChooseTrial { .. }))
}

fn forget_that_it_was_put_aside(mut put_aside: ResMut<TrialPutAside>) {
    *put_aside = TrialPutAside::default();
}

/// A card that is open comes to the front instead, for a window may lie over it.
fn bring_the_trial_back(
    _ask: On<ShowTheTrial>,
    mut put_aside: ResMut<TrialPutAside>,
    cards: Query<Entity, With<TrialCard>>,
    mut commands: Commands,
) {
    put_aside.set_if_neq(TrialPutAside(false));
    for card in &cards {
        commands.entity(card).insert(OpensInFront);
    }
}

fn put_the_trial_aside(_escape: On<EscapePressed>, mut put_aside: ResMut<TrialPutAside>) {
    put_aside.set_if_neq(TrialPutAside(true));
}

/// A click on the hall of the topic's Bench, or on any hall while the topic is stopped. The click
/// that places a shelf disarms the shelf tool; it selects nothing, so it does not count.
fn bring_it_back_on_a_hall_click(
    selection: Res<HomeSelection>,
    tool: Res<ShelfTool>,
    game: Res<HomeGame>,
    mut commands: Commands,
) {
    if !selection.is_changed() || tool.is_changed() {
        return;
    }
    let Some(clicked @ Place::BenchHall(_)) = selection.place else {
        return;
    };
    let ledger = game.sim.ledger();
    let at_its_hall = waiting_trial(ledger)
        .is_some_and(|discovery| research_hall(ledger, discovery).is_none_or(|at| at == clicked));
    if at_its_hall {
        commands.trigger(ShowTheTrial);
    }
}

fn show_the_trial(
    mut commands: Commands,
    mut put_aside: ResMut<TrialPutAside>,
    cards: Query<(Entity, &TrialCard)>,
    game: Res<HomeGame>,
    (look, theme): (Res<HomeLook>, Res<UiTheme>),
) {
    if waiting_trial(game.sim.ledger()).is_none() {
        put_aside.set_if_neq(TrialPutAside::default());
    }
    let wanted = trial_on_screen(&game, Some(&put_aside));
    let shown = cards.iter().next();
    if shown.map(|(_, card)| card.0.as_str()) == wanted {
        return;
    }
    if let Some((card, _)) = shown {
        commands.entity(card).despawn();
    }
    if let Some(discovery) = wanted {
        let words = TrialWords::of(discovery, game.sim.data(), &look.text);
        spawn_trial_card(&mut commands, &theme, &look.text, discovery, &words);
    }
}

/// The card's words: what is asked, what each choice brings, and what silence means.
#[derive(Debug, PartialEq, Eq)]
struct TrialWords {
    question: String,
    open: [String; 2],
    closed: [String; 2],
}

impl TrialWords {
    fn of(discovery: &str, data: &HomeData, text: &HomeText) -> Self {
        let topic = discovery_name(discovery, data);
        let bid = bid_after_an_open_trial(data, discovery)
            .expect("only a research topic's Trial asks how it is held");
        let reward = data.trust.open_trial;
        let aether = bid.aether.to_string();
        Self {
            question: text.line("trial_card.question").replace("{topic}", topic),
            open: [
                text.line("trial_card.open_trust")
                    .replace("{faction}", faction_name(reward.faction, text))
                    .replace("{trust}", &signed(reward.trust.into()))
                    .replace("{topic}", topic),
                text.line("trial_card.open_bid")
                    .replace("{faction}", faction_name(bid.faction, text))
                    .replace("{area}", area_name(bid.area, text))
                    .replace("{aether}", &aether),
            ],
            closed: [
                text.line("trial_card.closed_trust").to_owned(),
                text.line("trial_card.closed_gain")
                    .replace("{aether}", &aether),
            ],
        }
    }
}

fn manner_key(manner: TrialManner) -> &'static str {
    match manner {
        TrialManner::Open => "trial_card.open",
        TrialManner::Closed => "trial_card.closed",
    }
}

fn spawn_trial_card(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    discovery: &str,
    words: &TrialWords,
) {
    let card = spawn_raised_card(
        commands,
        CARD_WIDTH_PX,
        FirstLine::label_body(TITLE_LINE_PX),
        (
            TrialCard(discovery.to_owned()),
            PickedManner::default(),
            ClosesOnEscape,
        ),
        CardSurface::Dialog,
        percent(96),
    );
    commands.entity(card).observe(put_the_trial_aside);
    spawn_title_accent(commands, card);
    commands.spawn((
        ChildOf(card),
        title_row(),
        children![card_title(theme, text.line("trial_card.title"))],
    ));
    let body = card_body(commands, card, ACTION_GAP_PX);
    commands.entity(body).with_children(|body| {
        body.spawn(widgets::styled_text(
            theme,
            &words.question,
            TextStyle::Body,
        ));
        body.spawn(column_row()).with_children(|row| {
            spawn_column(row, theme, text, TrialManner::Open, &words.open);
            spawn_column(row, theme, text, TrialManner::Closed, &words.closed);
        });
        for key in ["trial_card.once", "trial_card.default"] {
            body.spawn(widgets::styled_text(theme, text.line(key), TextStyle::Note));
        }
    });
    let footer = action_section(commands, card);
    commands
        .spawn((
            ChildOf(footer),
            widgets::button(theme, confirm_words(None, text), ConfirmTrial),
            DefaultButton,
            InteractionDisabled,
        ))
        .observe(send_the_choice);
}

fn column_row() -> impl Bundle {
    (
        Node {
            flex_shrink: 0.,
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(COLUMN_GAP_PX),
            row_gap: px(ACTION_GAP_PX),
            ..default()
        },
        Pickable::IGNORE,
    )
}

fn spawn_column(
    row: &mut ChildSpawnerCommands,
    theme: &UiTheme,
    text: &HomeText,
    manner: TrialManner,
    lines: &[String],
) {
    let node = Node {
        flex_direction: FlexDirection::Column,
        flex_basis: px(COLUMN_MIN_WIDTH_PX),
        flex_grow: 1.,
        min_width: px(0),
        row_gap: px(ACTION_GAP_PX),
        padding: UiRect::all(px(CARD_INSET_PX)),
        ..default()
    };
    row.spawn((MannerColumn(manner), choice_card(node, false)))
        .observe(pick_the_column)
        .with_children(|column| {
            column.spawn(widgets::styled_text(
                theme,
                text.line(manner_key(manner)),
                TextStyle::CardTitle,
            ));
            for line in lines {
                column.spawn(widgets::styled_text(theme, line, TextStyle::Body));
            }
        });
}

fn pick_the_column(
    activate: On<Activate>,
    columns: Query<&MannerColumn>,
    mut cards: Query<&mut PickedManner>,
) {
    let Ok(column) = columns.get(activate.entity) else {
        return;
    };
    for mut picked in &mut cards {
        picked.set_if_neq(PickedManner(Some(column.0)));
    }
}

/// The left column is the open Trial and the right one the closed, so the two arrows name them.
fn pick_with_the_arrows(keys: Res<ButtonInput<KeyCode>>, mut cards: Query<&mut PickedManner>) {
    let manner = if keys.just_pressed(KeyCode::ArrowLeft) {
        TrialManner::Open
    } else if keys.just_pressed(KeyCode::ArrowRight) {
        TrialManner::Closed
    } else {
        return;
    };
    for mut picked in &mut cards {
        picked.set_if_neq(PickedManner(Some(manner)));
    }
}

/// The picked column wears the brass rim, and Confirm names it.
fn show_the_pick(
    mut commands: Commands,
    look: Res<HomeLook>,
    cards: Query<&PickedManner, Changed<PickedManner>>,
    mut columns: Query<(&MannerColumn, &mut Skin)>,
    confirms: Query<Entity, With<ConfirmTrial>>,
    children: Query<&Children>,
    mut texts: Query<&mut Text>,
) {
    let Ok(PickedManner(Some(picked))) = cards.single() else {
        return;
    };
    for (column, mut skin) in &mut columns {
        skin.set_if_neq(Skin::Card {
            chosen: column.0 == *picked,
        });
    }
    for confirm in &confirms {
        commands.entity(confirm).remove::<InteractionDisabled>();
        let words = confirm_words(Some(*picked), &look.text);
        relabel(confirm, &words, &children, &mut texts);
    }
}

fn confirm_words(picked: Option<TrialManner>, text: &HomeText) -> String {
    let key = match picked {
        Some(TrialManner::Open) => "trial_card.confirm_open",
        Some(TrialManner::Closed) => "trial_card.confirm_closed",
        None => "trial_card.confirm_unpicked",
    };
    text.line(key).to_owned()
}

/// Sends the picked choice once; the card goes with it.
fn send_the_choice(
    _activate: On<Activate>,
    cards: Query<(&TrialCard, &PickedManner)>,
    mut game: ResMut<HomeGame>,
) {
    for (card, picked) in &cards {
        let Some(manner) = picked.0 else {
            continue;
        };
        if !choice_is_sent(&game) {
            game.outbox.push(HomeAction::ChooseTrial {
                discovery: card.0.clone(),
                manner,
            });
        }
    }
}

/// Months at a Trial, for the tests of every screen that shows one.
#[cfg(test)]
pub(crate) mod trial_homes {
    use af_cards::{pack::builtin_slice, use_row::Area};
    use af_home::{
        ids::BenchId,
        jobs::JobChoice,
        sim::HomeSim,
        testkit::{
            act_accepted, from_state, home, home_with, run_quietly_to_tick, run_to_tick,
            start_day1, state_of,
        },
        time::{dawn_of, dusk_of},
    };

    use super::*;
    use crate::home::cards::card_homes::{quiet_say_sim, staged_at};

    pub(crate) const LONG_COUNT: &str = "PLA-2c";
    pub(crate) const STORM_SALT: &str = "PLA-2d";

    /// Long Count at its Trial, on day 5.
    pub(crate) fn trial_sim() -> HomeSim {
        let sim = staged_at(dawn_of(5) + 1);
        assert_eq!(waiting_trial(sim.ledger()), Some(LONG_COUNT));
        sim
    }

    /// Storm Salt at its Trial on the morning of the Call, day 15.
    pub(crate) fn trial_and_call_sim() -> HomeSim {
        // The travel tests reopen this Month through the normal launcher. Its card
        // pack must match the one in the save, even before anyone asks a Question.
        let mut sim = home_with(
            HomeData::builtin().unwrap(),
            home().setup().clone(),
            Some(builtin_slice().unwrap()),
        );
        start_day1(&mut sim);
        run_to_tick(&mut sim, dusk_of(10) + 1);
        act_accepted(&mut sim, HomeAction::FileTender { area: Area::Planet });
        run_quietly_to_tick(&mut sim, dawn_of(11) + 1);
        let storm_salt = HomeAction::Assign {
            bench: BenchId(0),
            job: JobChoice::Research {
                discovery: STORM_SALT.to_owned(),
            },
        };
        act_accepted(&mut sim, storm_salt);
        run_quietly_to_tick(&mut sim, dawn_of(15) + 1);
        let trial = Prompt::Trial {
            discovery: STORM_SALT.to_owned(),
        };
        assert_eq!(sim.ledger().prompts, [trial, Prompt::Call]);
        sim
    }

    /// Storm Salt's quiet Say on day 26, its Trial having been open.
    pub(crate) fn bid_sim() -> HomeSim {
        let unopposed = quiet_say_sim();
        let mut state = state_of(&unopposed);
        state
            .ledger
            .trial_manners
            .insert(STORM_SALT.to_owned(), TrialManner::Open);
        from_state(unopposed.data().clone(), unopposed.setup().clone(), state)
    }
}

#[cfg(test)]
mod tests;
