//! The home cards. The Tender card at the Vault (M12 Task 9, MOCK TenderCard; V2 L1540): the
//! finder picks one of the three seals and confirms it, which files the Tender as a home command.
//! The card opens when the Tender prompt opens, and again on `OpenTenderCard` (a click on the case
//! or the Vault). It closes on Confirm, Close or Escape, and whenever the prompt closes.
//!
//! The Say card at the Weigh House (M13 Task 10, MOCK SayCard; V2 L1543, L1551, L1569): V2's lines
//! of the Say, the day-16 consequences and the Cantor's box. It shows while the Say prompt waits,
//! and Continue dismisses the Say.
//!
//! Enter presses the default button of the topmost open card (HA 3.26 Keys).

use af_cards::use_row::Area;
use af_home::{
    command::{HomeAction, HomeEvent, Prompt},
    ledger::HomeState,
    sim::HomeSim,
    tender::{self, TenderOption},
};
use bevy::{
    input::InputSystems, prelude::*, text::LineBreak, ui::InteractionDisabled, ui_widgets::Activate,
};
use gt_hud::keys_on_world;
use gt_settings::{SettingsSystems, settings_closed};

use super::{
    HomeScene, HomeSystems,
    driver::{HomeEventMsg, HomeGame, HomeLook},
    text::{HomeText, SayCardText, TenderCardText, TenderColumn, say_card, tender_card_text},
    views::confirm_label,
};
use crate::{
    AppState,
    pause::pause_closed,
    ui_feedback::{Interactive, Lift, Skin},
    ui_theme::{ButtonLook, ButtonState, Elevation, UiFont, UiTheme},
    widgets,
};

// Look values from MOCK TenderCard: the panel's width and padding, the seal columns' gap, padding
// and height, the area swatch, and the title size of the Board 11 dialogs.
const CARD_WIDTH_PX: f32 = 1064.0;
const CARD_MAX_WIDTH_PERCENT: f32 = 96.0;
const CARD_PAD_PX: f32 = 20.0;
const CARD_GAP_PX: f32 = 12.0;
const COLUMN_GAP_PX: f32 = 16.0;
const COLUMN_PAD_PX: f32 = 16.0;
const COLUMN_HEIGHT_PX: f32 = 340.0;
const COLUMN_ROW_GAP_PX: f32 = 6.0;
const SWATCH_PX: f32 = 12.0;
const TITLE_PX: f32 = 24.0;
const USE_NAME_PX: f32 = 18.0;
// Look values from MOCK SayCard: the Say panel's width, the row labels' width and the rows'
// padding, the Cantor's box's width and padding, and its name's size.
const SAY_ROWS_WIDTH_PX: f32 = 692.0;
const SAY_LABEL_WIDTH_PX: f32 = 150.0;
const SAY_ROW_PAD_PX: f32 = 6.0;
const CANTOR_WIDTH_PX: f32 = 308.0;
const CANTOR_PAD: UiRect = UiRect::axes(Val::Px(16.0), Val::Px(14.0));
const CANTOR_NAME_PX: f32 = 15.0;
// Above the HUD panels and the key hint chip.
const CARD_Z: i32 = 10;

/// A home card's root: a centred, raised panel above the HUD. Cards stack by `GlobalZIndex`.
#[derive(Component)]
struct HomeCard;

/// The button Enter presses on its card (HA 3.26 Keys).
#[derive(Component)]
struct DefaultButton;

/// The Tender card; `picked` is the seal the player has chosen, if any.
#[derive(Component)]
pub struct TenderCard {
    pub picked: Option<Area>,
}

/// Opens the Tender card while the Tender prompt is open: written by a click on the case or the
/// Vault.
#[derive(Message)]
pub struct OpenTenderCard;

/// One seal's column, a card that picks its area when clicked.
#[derive(Component)]
struct SealColumn(Area);

/// The "Selected" badge on a seal's column.
#[derive(Component)]
struct SelectedBadge(Area);

#[derive(Component)]
struct ConfirmButton;

#[derive(Component)]
struct CloseButton;

/// The Say card: it shows while the Say prompt waits to be dismissed.
#[derive(Component)]
pub struct SayCard;

#[derive(Component)]
struct ContinueButton;

pub fn add_cards(app: &mut App) {
    app.add_message::<OpenTenderCard>()
        .add_systems(
            Update,
            press_the_default_button_on_enter
                .in_set(HomeSystems::Input)
                .run_if(keys_on_world())
                .run_if(pause_closed)
                .run_if(settings_closed())
                .run_if(any_with_component::<HomeCard>),
        )
        .add_systems(
            PreUpdate,
            close_card_on_escape
                .after(InputSystems)
                .before(SettingsSystems::Actions)
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed())
                .run_if(any_with_component::<TenderCard>),
        )
        .add_systems(
            Update,
            (
                open_tender_card,
                close_card_when_the_prompt_closes,
                show_the_picked_seal,
                name_the_picked_seal_on_confirm,
                close_say_card_when_the_say_is_dismissed,
                open_say_card,
            )
                .chain()
                .in_set(HomeSystems::Sync)
                .run_if(resource_exists::<HomeGame>),
        );
}

/// Enter presses the enabled default button of the topmost card; a disabled one (Confirm before a
/// seal is picked) ignores it.
fn press_the_default_button_on_enter(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    cards: Query<(Entity, &GlobalZIndex), With<HomeCard>>,
    children: Query<&Children>,
    defaults: Query<(), (With<DefaultButton>, Without<InteractionDisabled>)>,
) {
    if !keys.just_pressed(KeyCode::Enter) {
        return;
    }
    let Some((topmost, _)) = cards.iter().max_by_key(|(_, z)| z.0) else {
        return;
    };
    let pressed = children
        .iter_descendants(topmost)
        .find(|&entity| defaults.contains(entity));
    if let Some(entity) = pressed {
        commands.trigger(Activate { entity });
    }
}

/// A centred card root of `width_px`, raised above the HUD. It takes the pointer, so a click on it
/// never reaches the Table below.
fn spawn_card_root(commands: &mut Commands, width_px: f32, card: impl Bundle) -> Entity {
    let node = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(50.0),
        top: Val::Percent(50.0),
        width: Val::Px(width_px),
        max_width: Val::Percent(CARD_MAX_WIDTH_PERCENT),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(CARD_GAP_PX),
        padding: UiRect::all(Val::Px(CARD_PAD_PX)),
        ..default()
    };
    commands
        .spawn((
            card,
            HomeCard,
            HomeScene,
            widgets::panel_at(node),
            UiTransform::from_translation(Val2::percent(-50.0, -50.0)),
            GlobalZIndex(CARD_Z),
        ))
        .insert(Pickable::default())
        .id()
}

fn say_prompt_open(sim: &HomeSim) -> bool {
    sim.ledger().prompts.contains(&Prompt::Say)
}

/// The card shows while the Say waits, opening after a load too; not once Continue has sent the
/// dismissal, so it does not open again before the dismissal applies.
fn open_say_card(
    mut commands: Commands,
    cards: Query<(), With<SayCard>>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    let dismissing = game.outbox.contains(&HomeAction::Dismiss(Prompt::Say));
    if !cards.is_empty() || dismissing || !say_prompt_open(&game.sim) {
        return;
    }
    let words = say_card(game.sim.ledger(), game.sim.data(), &look.text)
        .expect("the Say opens its prompt after it makes the covenant");
    spawn_say_card(&mut commands, &theme, &look.text, &words);
}

fn close_say_card_when_the_say_is_dismissed(
    mut commands: Commands,
    game: Res<HomeGame>,
    cards: Query<Entity, With<SayCard>>,
) {
    if !say_prompt_open(&game.sim) {
        for card in &cards {
            commands.entity(card).despawn();
        }
    }
}

/// Continue dismisses the Say and closes the card.
fn continue_after_the_say(
    _activate: On<Activate>,
    mut commands: Commands,
    cards: Query<Entity, With<SayCard>>,
    mut game: ResMut<HomeGame>,
) {
    game.outbox.push(HomeAction::Dismiss(Prompt::Say));
    for card in &cards {
        commands.entity(card).despawn();
    }
}

/// The title and subtitle; the rows beside the Cantor's box; the Bench-idle note beside Continue.
fn spawn_say_card(commands: &mut Commands, theme: &UiTheme, text: &HomeText, words: &SayCardText) {
    let width = SAY_ROWS_WIDTH_PX + COLUMN_GAP_PX + CANTOR_WIDTH_PX + 2.0 * CARD_PAD_PX;
    let card = spawn_card_root(commands, width, SayCard);
    commands.spawn((
        ChildOf(card),
        widgets::label(
            theme,
            &words.title,
            TITLE_PX,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ),
    ));
    wrapped(commands.spawn((
        ChildOf(card),
        widgets::label(
            theme,
            &words.subtitle,
            widgets::SMALL_TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ),
    )));
    let body = commands
        .spawn((
            ChildOf(card),
            Node {
                column_gap: Val::Px(COLUMN_GAP_PX),
                align_items: AlignItems::End,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    spawn_say_rows(commands, body, theme, &words.rows);
    spawn_cantor_box(commands, body, theme, text, &words.cantor);
    let footer = spawn_footer(commands, card, theme, std::slice::from_ref(&words.note));
    commands
        .spawn((
            ChildOf(footer),
            widgets::button(theme, text.line("say_card.continue"), ContinueButton),
            DefaultButton,
        ))
        .observe(continue_after_the_say);
}

/// "Result   Carried": one ruled row per line, the label in a fixed column and the value wrapping.
fn spawn_say_rows(
    commands: &mut Commands,
    body: Entity,
    theme: &UiTheme,
    rows: &[(String, String)],
) {
    let table = commands
        .spawn((
            ChildOf(body),
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_basis: Val::ZERO,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for (label, value) in rows {
        let row = commands
            .spawn((
                ChildOf(table),
                Node {
                    column_gap: Val::Px(CARD_GAP_PX),
                    padding: UiRect::vertical(Val::Px(SAY_ROW_PAD_PX)),
                    border: UiRect::top(Val::Px(1.0)),
                    ..default()
                },
                BorderColor::all(UiTheme::PANEL_BORDER),
                Pickable::IGNORE,
            ))
            .id();
        let mut label_cell = commands.spawn((
            ChildOf(row),
            widgets::label(
                theme,
                label,
                widgets::SMALL_TEXT_PX,
                UiFont::Body,
                UiTheme::SECONDARY_TEXT,
            ),
        ));
        label_cell.insert(Node {
            width: Val::Px(SAY_LABEL_WIDTH_PX),
            flex_shrink: 0.0,
            ..default()
        });
        wrapped(label_cell);
        wrapped(commands.spawn((
            ChildOf(row),
            widgets::label(
                theme,
                value,
                widgets::SMALL_TEXT_PX,
                UiFont::Body,
                UiTheme::PRIMARY_TEXT,
            ),
        )));
    }
}

/// The Cantor reads the Say (V2 L1551): a flush well with her name over her line.
fn spawn_cantor_box(
    commands: &mut Commands,
    body: Entity,
    theme: &UiTheme,
    text: &HomeText,
    cantor: &str,
) {
    let mut node = Node {
        width: Val::Px(CANTOR_WIDTH_PX),
        flex_shrink: 0.0,
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(COLUMN_ROW_GAP_PX),
        padding: CANTOR_PAD,
        ..default()
    };
    let well = Elevation::Flush.components(&mut node);
    let cantor_box = commands
        .spawn((ChildOf(body), node, well, Pickable::IGNORE))
        .id();
    commands.spawn((
        ChildOf(cantor_box),
        widgets::label(
            theme,
            text.line("say_card.cantor_name"),
            CANTOR_NAME_PX,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ),
    ));
    wrapped(commands.spawn((
        ChildOf(cantor_box),
        widgets::label(
            theme,
            cantor,
            widgets::TEXT_PX,
            UiFont::Body,
            UiTheme::PRIMARY_TEXT,
        ),
    )));
}

fn tender_prompt_open(sim: &HomeSim) -> bool {
    sim.ledger().prompts.contains(&Prompt::Tender)
}

/// The card opens when the Tender prompt opens or a click asks for it, while the prompt is open.
fn open_tender_card(
    mut commands: Commands,
    mut requests: MessageReader<OpenTenderCard>,
    mut events: MessageReader<HomeEventMsg>,
    cards: Query<(), With<TenderCard>>,
    game: Res<HomeGame>,
    look: Res<HomeLook>,
    theme: Res<UiTheme>,
) {
    let asked = requests.read().count() > 0;
    let prompted = events
        .read()
        .filter(|message| matches!(message.event, HomeEvent::PromptOpened(Prompt::Tender)))
        .count()
        > 0;
    if !(asked || prompted) || !cards.is_empty() || !tender_prompt_open(&game.sim) {
        return;
    }
    let options = tender_options(&game.sim);
    // The prompt is open only from the proof at dusk to the next dawn's Keepers' filing.
    let proved_on = game.sim.ledger().day;
    let words = tender_card_text(&options, proved_on, game.sim.data(), &look.text);
    let areas: Vec<Area> = options.iter().map(|option| option.area).collect();
    spawn_tender_card(&mut commands, &theme, &look.text, &words, &areas);
}

fn tender_options(sim: &HomeSim) -> Vec<TenderOption> {
    let state = HomeState {
        tick: sim.tick(),
        ledger: sim.ledger().clone(),
    };
    tender::options(&state, sim.data())
}

/// A filing by the Keepers or a script closes the card with the prompt.
fn close_card_when_the_prompt_closes(
    mut commands: Commands,
    game: Res<HomeGame>,
    cards: Query<Entity, With<TenderCard>>,
) {
    if !tender_prompt_open(&game.sim) {
        despawn_cards(&mut commands, &cards);
    }
}

/// Esc closes the card and is spent here, so it does not also open the pause menu.
fn close_card_on_escape(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: Commands,
    cards: Query<Entity, With<TenderCard>>,
) {
    if !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    keys.clear_just_pressed(KeyCode::Escape);
    despawn_cards(&mut commands, &cards);
}

fn despawn_cards(commands: &mut Commands, cards: &Query<Entity, With<TenderCard>>) {
    for card in cards {
        commands.entity(card).despawn();
    }
}

fn pick_seal(activate: On<Activate>, seals: Query<&SealColumn>, mut cards: Query<&mut TenderCard>) {
    let Ok(seal) = seals.get(activate.entity) else {
        return;
    };
    for mut card in &mut cards {
        card.picked = Some(seal.0);
    }
}

/// Confirm files the picked seal and closes the card; with no seal picked it does nothing.
fn confirm_seal(
    _activate: On<Activate>,
    mut commands: Commands,
    cards: Query<(Entity, &TenderCard)>,
    mut game: ResMut<HomeGame>,
) {
    for (card, tender_card) in &cards {
        let Some(area) = tender_card.picked else {
            continue;
        };
        game.outbox.push(HomeAction::FileTender { area });
        commands.entity(card).despawn();
    }
}

fn close_card(
    _activate: On<Activate>,
    mut commands: Commands,
    cards: Query<Entity, With<TenderCard>>,
) {
    despawn_cards(&mut commands, &cards);
}

/// The picked seal's column wears the brass rim and its "Selected" badge.
fn show_the_picked_seal(
    cards: Query<&TenderCard, Changed<TenderCard>>,
    mut seals: Query<(&SealColumn, &mut Skin)>,
    mut badges: Query<(&SelectedBadge, &mut Visibility)>,
) {
    let Ok(card) = cards.single() else {
        return;
    };
    for (seal, mut skin) in &mut seals {
        skin.set_if_neq(Skin::Card {
            chosen: card.picked == Some(seal.0),
        });
    }
    for (badge, mut visibility) in &mut badges {
        visibility.set_if_neq(shown_if(card.picked == Some(badge.0)));
    }
}

/// Confirm names the picked seal, and stays disabled until one is picked.
fn name_the_picked_seal_on_confirm(
    mut commands: Commands,
    look: Res<HomeLook>,
    cards: Query<&TenderCard, Changed<TenderCard>>,
    confirms: Query<Entity, With<ConfirmButton>>,
    children: Query<&Children>,
    mut texts: Query<&mut Text>,
) {
    let Ok(card) = cards.single() else {
        return;
    };
    let words = confirm_words(card.picked, &look.text);
    for confirm in &confirms {
        match card.picked {
            Some(_) => commands.entity(confirm).remove::<InteractionDisabled>(),
            None => commands.entity(confirm).insert(InteractionDisabled),
        };
        for label in children.iter_descendants(confirm) {
            if let Ok(mut text) = texts.get_mut(label) {
                text.0.clone_from(&words);
            }
        }
    }
}

fn confirm_words(picked: Option<Area>, text: &HomeText) -> String {
    match picked {
        Some(area) => confirm_label(area, text),
        None => text.line("tender_card.confirm_unpicked").to_owned(),
    }
}

fn shown_if(shown: bool) -> Visibility {
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// One centred panel: the title, the header, the prompt, the three seals side by side, and the
/// footer beside Close and Confirm.
fn spawn_tender_card(
    commands: &mut Commands,
    theme: &UiTheme,
    text: &HomeText,
    words: &TenderCardText,
    areas: &[Area],
) {
    let card = spawn_card_root(commands, CARD_WIDTH_PX, TenderCard { picked: None });
    // An owned line, so the label does not borrow from the closure's argument.
    let line = |words: &str, px: f32, role: UiFont, colour: Color| {
        (
            ChildOf(card),
            widgets::label(theme, words.to_owned(), px, role, colour),
        )
    };
    commands.spawn(line(
        &words.title,
        TITLE_PX,
        UiFont::Heading,
        UiTheme::PRIMARY_TEXT,
    ));
    for header in &words.header {
        commands.spawn(line(
            header,
            widgets::TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ));
    }
    wrapped(commands.spawn(line(
        &words.prompt,
        widgets::TEXT_PX,
        UiFont::Body,
        UiTheme::PRIMARY_TEXT,
    )));
    spawn_seals(commands, card, theme, text, &words.columns, areas);
    let footer = spawn_footer(commands, card, theme, &words.footer);
    spawn_tender_buttons(commands, footer, theme, text);
}

fn spawn_seals(
    commands: &mut Commands,
    card: Entity,
    theme: &UiTheme,
    text: &HomeText,
    columns: &[TenderColumn],
    areas: &[Area],
) {
    let seals = commands
        .spawn((
            ChildOf(card),
            Node {
                column_gap: Val::Px(COLUMN_GAP_PX),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for (column, &area) in columns.iter().zip(areas) {
        let seal = commands
            .spawn((
                ChildOf(seals),
                SealColumn(area),
                bevy::ui_widgets::Button,
                Interactive,
                Lift::card(),
                Skin::Card { chosen: false },
                Node {
                    flex_grow: 1.0,
                    flex_basis: Val::ZERO,
                    min_height: Val::Px(COLUMN_HEIGHT_PX),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(COLUMN_ROW_GAP_PX),
                    padding: UiRect::all(Val::Px(COLUMN_PAD_PX)),
                    ..default()
                },
            ))
            .observe(pick_seal)
            .id();
        spawn_seal_lines(commands, seal, theme, text, column, area);
    }
}

/// A seal's area, use, kind and first use, its measures, Aether and Mark, and what it adds at home.
fn spawn_seal_lines(
    commands: &mut Commands,
    seal: Entity,
    theme: &UiTheme,
    text: &HomeText,
    column: &TenderColumn,
    area: Area,
) {
    spawn_area_heading(commands, seal, theme, text, column, area);
    // An owned line, so the label does not borrow from the closure's argument.
    let line = |words: &str, px: f32, role: UiFont, colour: Color| {
        (
            ChildOf(seal),
            widgets::label(theme, words.to_owned(), px, role, colour),
        )
    };
    commands.spawn(line(
        &column.use_name,
        USE_NAME_PX,
        UiFont::Heading,
        UiTheme::PRIMARY_TEXT,
    ));
    commands.spawn(line(
        &column.object,
        widgets::SMALL_TEXT_PX,
        UiFont::Body,
        UiTheme::SECONDARY_TEXT,
    ));
    wrapped(commands.spawn(line(
        &column.text,
        widgets::TEXT_PX,
        UiFont::Body,
        UiTheme::PRIMARY_TEXT,
    )));
    for (label_key, value) in [
        ("tender_card.measures_label", &column.measures),
        ("tender_card.aether_label", &column.aether),
        ("tender_card.mark_label", &column.mark),
    ] {
        spawn_fact(commands, seal, theme, text.line(label_key), value);
    }
    let at_home = format!(
        "{} {}",
        text.line("tender_card.at_home_label"),
        column.at_home
    );
    let rule = commands
        .spawn((
            ChildOf(seal),
            Node {
                border: UiRect::top(Val::Px(1.0)),
                padding: UiRect::top(Val::Px(CARD_GAP_PX)),
                ..default()
            },
            BorderColor::all(UiTheme::PANEL_BORDER),
            Pickable::IGNORE,
        ))
        .id();
    wrapped(commands.spawn((
        ChildOf(rule),
        widgets::label(
            theme,
            at_home,
            widgets::SMALL_TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ),
    )));
}

/// The area's swatch and word, and the "Selected" badge shown while it is picked.
fn spawn_area_heading(
    commands: &mut Commands,
    seal: Entity,
    theme: &UiTheme,
    text: &HomeText,
    column: &TenderColumn,
    area: Area,
) {
    let ink = area_ink(area);
    let heading = commands.spawn((ChildOf(seal), widgets::row())).id();
    commands.spawn((
        ChildOf(heading),
        Node {
            width: Val::Px(SWATCH_PX),
            height: Val::Px(SWATCH_PX),
            ..default()
        },
        BackgroundColor(ink),
        Pickable::IGNORE,
    ));
    commands.spawn((
        ChildOf(heading),
        widgets::label(
            theme,
            &column.area,
            widgets::TEXT_PX,
            UiFont::BodyMedium,
            ink,
        ),
    ));
    // The selected state is raised brass with dark ink, as a selected button wears it.
    let mut badge = Node {
        padding: widgets::CHIP_PADDING,
        ..default()
    };
    let brass = ButtonLook::Brass.components(ButtonState::Rest, &mut badge);
    commands.spawn((
        ChildOf(heading),
        SelectedBadge(area),
        Visibility::Hidden,
        badge,
        brass,
        Pickable::IGNORE,
        children![widgets::label(
            theme,
            text.line("tender_card.selected"),
            widgets::SMALL_TEXT_PX,
            UiFont::BodyMedium,
            UiTheme::ON_ACCENT,
        )],
    ));
}

/// "Measures   Hearth +3, Guard -1": the label, then the value, which wraps.
fn spawn_fact(commands: &mut Commands, seal: Entity, theme: &UiTheme, label: &str, value: &str) {
    let fact = commands
        .spawn((
            ChildOf(seal),
            Node {
                justify_content: JustifyContent::SpaceBetween,
                column_gap: Val::Px(CARD_GAP_PX),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(fact),
        widgets::label(
            theme,
            label,
            widgets::TEXT_PX,
            UiFont::Body,
            UiTheme::SECONDARY_TEXT,
        ),
    ));
    wrapped(commands.spawn((
        ChildOf(fact),
        widgets::label(
            theme,
            value,
            widgets::TEXT_PX,
            UiFont::Mono,
            UiTheme::PRIMARY_TEXT,
        ),
    )));
}

/// A card's footer: its `lines` on the left. The caller puts the buttons on the right.
fn spawn_footer(
    commands: &mut Commands,
    card: Entity,
    theme: &UiTheme,
    lines: &[String],
) -> Entity {
    let row = commands
        .spawn((
            ChildOf(card),
            Node {
                column_gap: Val::Px(COLUMN_GAP_PX),
                align_items: AlignItems::End,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let column = commands
        .spawn((
            ChildOf(row),
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_basis: Val::ZERO,
                row_gap: Val::Px(COLUMN_ROW_GAP_PX),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for line in lines {
        wrapped(commands.spawn((
            ChildOf(column),
            widgets::label(
                theme,
                line,
                widgets::TEXT_PX,
                UiFont::Body,
                UiTheme::SECONDARY_TEXT,
            ),
        )));
    }
    row
}

/// Close, and Confirm, the default, disabled until a seal is picked.
fn spawn_tender_buttons(commands: &mut Commands, footer: Entity, theme: &UiTheme, text: &HomeText) {
    commands
        .spawn((
            ChildOf(footer),
            widgets::button(theme, text.line("tender_card.close"), CloseButton),
        ))
        .observe(close_card);
    commands
        .spawn((
            ChildOf(footer),
            widgets::button(
                theme,
                text.line("tender_card.confirm_unpicked"),
                ConfirmButton,
            ),
            DefaultButton,
            InteractionDisabled,
        ))
        .observe(confirm_seal);
}

/// Long lines wrap at word boundaries; `widgets::label` keeps a line whole.
fn wrapped(mut label: EntityCommands) {
    label.insert(TextLayout::linebreak(LineBreak::WordBoundary));
}

/// The area's mark colour, named with its word beside it (HA section 8).
fn area_ink(area: Area) -> Color {
    match area {
        Area::War => UiTheme::WAR,
        Area::Science => UiTheme::SCIENCE,
        Area::Planet => UiTheme::PLANET,
        Area::People => UiTheme::PEOPLE,
        Area::Horizon => UiTheme::HORIZON,
        Area::Common => UiTheme::NEUTRAL,
    }
}

#[cfg(test)]
mod tests {
    use af_home::{
        command::HomeCommand,
        ledger::DiscoveryState,
        testkit::{home, run_to_tick, start_day1},
        time::dusk_of,
    };

    use super::*;
    use crate::{
        home::{
            covenant_scene::say_homes::staged_save,
            driver::HomeSpeed,
            home_app_with,
            scene::{CaseSpot, SealedCase, add_sealed_case, case_point},
        },
        tests::tap,
    };

    /// Home after the start card and Long Count's start, run to `tick`. Long Count is proved at the
    /// dusk of day 10, and the Tender card can be filed from the next tick.
    fn staged_at(tick: af_home::time::HomeTick) -> HomeSim {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, tick);
        sim
    }

    fn tender_app(sim: HomeSim) -> App {
        let mut app = home_app_with(sim);
        add_cards(&mut app);
        add_sealed_case(&mut app);
        app.update();
        app
    }

    /// Home loaded from the staged save `say_people_win`, at the Say on day 16, clock paused.
    fn say_app() -> App {
        let mut app = home_app_with(staged_save("say_people_win"));
        add_cards(&mut app);
        app.update();
        app
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query_filtered::<(), With<C>>().iter(world).count()
    }

    fn game(app: &App) -> &HomeGame {
        app.world().resource::<HomeGame>()
    }

    fn cards(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<TenderCard>>()
            .iter(world)
            .collect()
    }

    fn the_one<C: Component>(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<C>>()
            .single(world)
            .unwrap()
    }

    fn seal(app: &mut App, area: Area) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &SealColumn)>()
            .iter(world)
            .find_map(|(entity, seal)| (seal.0 == area).then_some(entity))
            .unwrap()
    }

    fn open_card(app: &mut App) {
        app.world_mut().write_message(OpenTenderCard);
        app.update();
        assert_eq!(cards(app).len(), 1);
    }

    fn frames(app: &mut App, count: u32) {
        for _ in 0..count {
            app.update();
        }
    }

    fn case_translation(app: &mut App) -> Vec3 {
        let case = the_one::<SealedCase>(app);
        app.world().get::<Transform>(case).unwrap().translation
    }

    #[test]
    fn the_tender_prompt_opens_the_card_and_pauses_home() {
        let mut app = tender_app(staged_at(dusk_of(10)));
        assert!(cards(&mut app).is_empty());
        app.world_mut().resource_mut::<HomeGame>().speed = HomeSpeed::One;
        for _ in 0..20 {
            if game(&app).sim.tick() > dusk_of(10) {
                break;
            }
            app.update();
        }
        assert_eq!(game(&app).sim.tick(), dusk_of(10) + 1);
        assert_eq!(cards(&mut app).len(), 1);
        assert_eq!(game(&app).speed, HomeSpeed::Paused);
        frames(&mut app, 20);
        assert_eq!(game(&app).sim.tick(), dusk_of(10) + 1);
        assert_eq!(cards(&mut app).len(), 1);
    }

    #[test]
    fn confirm_is_disabled_until_an_area_is_picked() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        open_card(&mut app);
        let confirm = the_one::<ConfirmButton>(&mut app);
        assert!(app.world().get::<InteractionDisabled>(confirm).is_some());
        app.world_mut().trigger(Activate { entity: confirm });
        assert!(game(&app).outbox.is_empty());
        app.update();
        assert_eq!(cards(&mut app).len(), 1);

        let planet = seal(&mut app, Area::Planet);
        app.world_mut().trigger(Activate { entity: planet });
        app.update();
        assert!(app.world().get::<InteractionDisabled>(confirm).is_none());
    }

    #[test]
    fn confirm_files_the_picked_area() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        open_card(&mut app);
        let planet = seal(&mut app, Area::Planet);
        app.world_mut().trigger(Activate { entity: planet });
        app.update();
        let confirm = the_one::<ConfirmButton>(&mut app);
        app.world_mut().trigger(Activate { entity: confirm });
        assert_eq!(
            game(&app).outbox,
            [HomeAction::FileTender { area: Area::Planet }]
        );
        app.update();
        assert!(cards(&mut app).is_empty());
        let ledger = game(&app).sim.ledger();
        assert_eq!(ledger.discoveries["PLA-2c"], DiscoveryState::Sealed);
        assert!(!ledger.prompts.contains(&Prompt::Tender));
    }

    #[test]
    fn the_card_closed_without_filing_opens_again_from_the_vault() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        open_card(&mut app);
        tap(&mut app, KeyCode::Escape);
        assert!(cards(&mut app).is_empty());
        assert!(game(&app).sim.ledger().prompts.contains(&Prompt::Tender));
        open_card(&mut app);

        let close = the_one::<CloseButton>(&mut app);
        app.world_mut().trigger(Activate { entity: close });
        app.update();
        assert!(cards(&mut app).is_empty());
        assert!(game(&app).outbox.is_empty());
        open_card(&mut app);
    }

    #[test]
    fn a_filed_tender_moves_the_case_to_the_vault() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        let table = &app.world().resource::<HomeLook>().table;
        let (hall, vault) = (
            case_point(table, CaseSpot::BenchHall),
            case_point(table, CaseSpot::VaultDoor),
        );
        assert_eq!(case_translation(&mut app), hall);

        app.world_mut()
            .resource_mut::<HomeGame>()
            .outbox
            .push(HomeAction::FileTender { area: Area::Planet });
        frames(&mut app, 10);
        let moving = case_translation(&mut app);
        assert!(moving != hall && moving != vault, "{moving}");
        // 2 s of 50 ms frames, and a few more.
        frames(&mut app, 40);
        assert_eq!(case_translation(&mut app), vault);
    }

    #[test]
    fn the_say_card_opens_with_the_say_and_enter_dismisses_it() {
        let mut app = say_app();
        assert_eq!(count::<SayCard>(&mut app), 1);
        assert_eq!(count::<ContinueButton>(&mut app), 1);
        let tick = game(&app).sim.tick();

        tap(&mut app, KeyCode::Enter);
        app.update();
        assert_eq!(
            game(&app).log.commands,
            [HomeCommand {
                tick,
                action: HomeAction::Dismiss(Prompt::Say),
            }]
        );
        assert!(!game(&app).sim.ledger().prompts.contains(&Prompt::Say));
        assert_eq!(count::<SayCard>(&mut app), 0);
        frames(&mut app, 5);
        assert_eq!(count::<SayCard>(&mut app), 0);
    }

    #[test]
    fn continue_dismisses_the_say_once() {
        let mut app = say_app();
        let continue_button = the_one::<ContinueButton>(&mut app);
        app.world_mut().trigger(Activate {
            entity: continue_button,
        });
        assert_eq!(game(&app).outbox, [HomeAction::Dismiss(Prompt::Say)]);
        frames(&mut app, 5);
        assert_eq!(count::<SayCard>(&mut app), 0);
        assert_eq!(game(&app).log.commands.len(), 1);
    }

    #[test]
    fn enter_confirms_the_picked_seal_and_not_before() {
        let mut app = tender_app(staged_at(dusk_of(10) + 1));
        open_card(&mut app);
        tap(&mut app, KeyCode::Enter);
        assert!(game(&app).outbox.is_empty());
        assert_eq!(cards(&mut app).len(), 1);

        let planet = seal(&mut app, Area::Planet);
        app.world_mut().trigger(Activate { entity: planet });
        app.update();
        tap(&mut app, KeyCode::Enter);
        app.update();
        assert!(cards(&mut app).is_empty());
        assert_eq!(
            game(&app).sim.ledger().discoveries["PLA-2c"],
            DiscoveryState::Sealed
        );
    }
}
