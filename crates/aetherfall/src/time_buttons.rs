//! Pause, play, 2x and 3x as buttons, of which one is in effect, for the city's clock and for the battle's. How they look is
//! decided here; what holds a clock and what a press does belongs to the clock they stand on.

use af_home::rate::HomeSpeed;
use bevy::{ecs::system::SystemParam, prelude::*, text::LineHeight, ui::InteractionDisabled};

use crate::{
    ui_feedback::Skin,
    ui_theme::{ButtonLook, DISABLED_TEXT, UiFont, UiTheme, icons::StrokeIcon},
    widgets,
};

pub(crate) const BUTTON_PX: f32 = 40.0;
/// Room for the arrow, the number and the same margin on both sides.
const NUMBERED_BUTTON_WIDTH_PX: f32 = 48.0;
/// A sign alone needs less, so that four buttons stand beside the date at 1280 px.
const SIGN_BUTTON_WIDTH_PX: f32 = 32.0;
/// The same two on a low window.
const COMPACT_NUMBERED_WIDTH_PX: f32 = 42.0;
const COMPACT_SIGN_WIDTH_PX: f32 = 26.0;
/// The heading font at this size: thinner strokes fade on gold.
const NUMBER_PX: f32 = 16.0;
/// Text is blended in linear light, so the thin strokes of a dark number look pale on gold beside the
/// solid arrows of the same ink. Drawing the ink again this far to the side gives them its weight.
const THICKEN_ON_GOLD: Vec2 = Vec2::new(0.5, 0.0);
/// Room for the number without its arrow.
const SLIM_BUTTON_WIDTH_PX: f32 = 28.0;
/// On a low window the top line has less room, so the buttons are lower there.
pub(crate) const COMPACT_BUTTON_HEIGHT_PX: f32 = 20.0;
const SIGN_PX: f32 = 18.0;
const SIGN_GAP_PX: f32 = 2.0;
const BUTTON_GAP_PX: f32 = 4.0;
/// The room that one more button takes after the four.
pub(crate) const BESIDE_PX: f32 = BUTTON_GAP_PX + BUTTON_PX;

/// The room the buttons have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ButtonRoom {
    Full,
    /// Narrower: the numbers stand without their arrows.
    Slim,
    /// Low.
    Compact,
}

impl ButtonRoom {
    const fn height(self) -> f32 {
        match self {
            Self::Full | Self::Slim => BUTTON_PX,
            Self::Compact => COMPACT_BUTTON_HEIGHT_PX,
        }
    }
}

/// One of the four buttons. The city's carry it as their marker, for a tooltip to find.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TimeButton {
    Pause,
    Play,
    Double,
    Triple,
}

impl TimeButton {
    pub(crate) const ALL: [Self; 4] = [Self::Pause, Self::Play, Self::Double, Self::Triple];

    pub(crate) const fn width(self, room: ButtonRoom) -> f32 {
        match (room, self) {
            (ButtonRoom::Slim, _) => SLIM_BUTTON_WIDTH_PX,
            (ButtonRoom::Full, Self::Pause | Self::Play) => SIGN_BUTTON_WIDTH_PX,
            (ButtonRoom::Full, Self::Double | Self::Triple) => NUMBERED_BUTTON_WIDTH_PX,
            (ButtonRoom::Compact, Self::Pause | Self::Play) => COMPACT_SIGN_WIDTH_PX,
            (ButtonRoom::Compact, Self::Double | Self::Triple) => COMPACT_NUMBERED_WIDTH_PX,
        }
    }

    /// The speed that the button sets.
    pub(crate) fn speed(self) -> HomeSpeed {
        match self {
            Self::Pause => HomeSpeed::Paused,
            Self::Play => HomeSpeed::One,
            Self::Double => HomeSpeed::Two,
            Self::Triple => HomeSpeed::Three,
        }
    }

    /// The sign under `look`: a lock where the button waits for its day.
    fn sign(self, look: ButtonLook) -> StrokeIcon {
        match self {
            _ if look == ButtonLook::Flat => StrokeIcon::Lock,
            Self::Pause => StrokeIcon::Pause,
            Self::Play => StrokeIcon::Play,
            Self::Double => StrokeIcon::Fast,
            Self::Triple => StrokeIcon::Fastest,
        }
    }

    /// The number beside the arrows, which alone tells 2x and 3x apart where the arrows have no room.
    pub(crate) fn number<'a>(self, label: impl FnOnce(HomeSpeed) -> &'a str) -> Option<&'a str> {
        matches!(self, Self::Double | Self::Triple).then(|| label(self.speed()))
    }
}

/// The speed's name in the log, and the battle's number on its buttons.
pub(crate) fn speed_name(speed: HomeSpeed) -> &'static str {
    match speed {
        HomeSpeed::Paused => "paused",
        HomeSpeed::One => "1x",
        HomeSpeed::Two => "2x",
        HomeSpeed::Three => "3x",
    }
}

/// The width of all four buttons with their gaps.
pub(crate) const fn row_px(room: ButtonRoom) -> f32 {
    TimeButton::Pause.width(room)
        + TimeButton::Play.width(room)
        + TimeButton::Double.width(room)
        + TimeButton::Triple.width(room)
        + 3.0 * BUTTON_GAP_PX
}

/// The row the four buttons stand in.
pub(crate) fn button_row() -> Node {
    Node {
        column_gap: px(BUTTON_GAP_PX),
        ..default()
    }
}

/// Puts `button` into `row`, found by `marker`. The caller adds what a press does.
pub(crate) fn spawn_time_button<'a>(
    commands: &'a mut Commands,
    row: Entity,
    marker: impl Component,
    button: TimeButton,
    number: Option<&str>,
    theme: &UiTheme,
    assets: &AssetServer,
) -> EntityCommands<'a> {
    let sign = button
        .sign(ButtonLook::Slate)
        .bundle(assets, UiTheme::PRIMARY_TEXT, SIGN_PX);
    let place = ChildOf(row);
    let Some(number) = number else {
        return commands.spawn((place, widgets::icon_button(marker, BUTTON_PX, sign)));
    };
    let number = (
        widgets::label(
            theme,
            number,
            NUMBER_PX,
            UiFont::Heading,
            UiTheme::PRIMARY_TEXT,
        ),
        // No air above and below, or the number would not fit the compact height.
        LineHeight::Px(NUMBER_PX),
    );
    let side_by_side = (
        Node {
            column_gap: px(SIGN_GAP_PX),
            align_items: AlignItems::Center,
            ..default()
        },
        Pickable::IGNORE,
        children![sign, number],
    );
    commands.spawn((place, widgets::icon_button(marker, BUTTON_PX, side_by_side)))
}

/// How a button stands. Of the four at most one is in effect or goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ButtonStand {
    /// Its speed is the clock's.
    InEffect,
    /// Its speed is the clock's again once what holds the clock is gone.
    GoesOn,
    Free,
    /// A press does nothing now.
    Resting,
    /// Its day has not come.
    Locked,
}

impl ButtonStand {
    /// The stand of `button` beside a clock at `speed` that runs, or that something holds.
    pub(crate) fn of(button: TimeButton, speed: HomeSpeed, clock: ClockMoves) -> Self {
        match (button.speed() == speed, clock) {
            (true, ClockMoves::Now) => Self::InEffect,
            (true, ClockMoves::Later) => Self::GoesOn,
            (false, ClockMoves::Now) => Self::Free,
            (false, ClockMoves::Later) | (_, ClockMoves::NoMore) => Self::Resting,
        }
    }

    pub(crate) fn look(self) -> ButtonLook {
        match self {
            Self::InEffect => ButtonLook::BrassIn,
            Self::GoesOn => ButtonLook::BrassInDimmed,
            Self::Free | Self::Resting => ButtonLook::Slate,
            Self::Locked => ButtonLook::Flat,
        }
    }

    fn takes_a_press(self) -> bool {
        matches!(self, Self::InEffect | Self::Free)
    }
}

/// When the player can move a clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClockMoves {
    Now,
    /// A card, a menu or a panel holds it.
    Later,
    /// Its Month or its battle is over.
    NoMore,
}

/// The buttons marked `M`, to be given their looks.
pub(crate) type BareButtons<'w, 's, M> = Query<
    'w,
    's,
    (
        Entity,
        &'static M,
        &'static mut Skin,
        Has<InteractionDisabled>,
    ),
>;

/// Gives each button the look of its stand. One that takes no press sends no `Activate`.
pub(crate) fn dress_buttons<M: Component>(
    buttons: &mut BareButtons<M>,
    commands: &mut Commands,
    stand_of: impl Fn(&M) -> ButtonStand,
) {
    for (entity, button, mut skin, was_disabled) in buttons {
        let stand = stand_of(button);
        skin.set_if_neq(Skin::Button(stand.look()));
        let disabled = !stand.takes_a_press();
        if disabled && !was_disabled {
            commands.entity(entity).insert(InteractionDisabled);
        } else if !disabled && was_disabled {
            commands.entity(entity).remove::<InteractionDisabled>();
        }
    }
}

/// The buttons marked `M` in their looks.
pub(crate) type DressedButtons<'w, 's, M> =
    Query<'w, 's, (Entity, &'static M, &'static Skin, Has<InteractionDisabled>)>;

/// The signs and numbers on the buttons, to be drawn after the feedback, which dims and restores a
/// label's ink on its own.
#[derive(SystemParam)]
pub(crate) struct TimeSigns<'w, 's> {
    assets: Res<'w, AssetServer>,
    children: Query<'w, 's, &'static Children>,
    images: Query<'w, 's, &'static mut ImageNode>,
    numbers: Query<'w, 's, (&'static mut TextColor, Option<&'static TextShadow>)>,
    commands: Commands<'w, 's>,
}

impl TimeSigns<'_, '_> {
    /// Draws what stands on `button`, the entity `entity`.
    pub(crate) fn draw(&mut self, entity: Entity, button: TimeButton, skin: Skin, disabled: bool) {
        let Skin::Button(look) = skin else {
            return;
        };
        let ink = if disabled && look == ButtonLook::Slate {
            DISABLED_TEXT
        } else {
            look.ink()
        };
        let thickening = thickening_on(look);
        let sign: Handle<Image> = self.assets.load(button.sign(look).path());
        for part in self.children.iter_descendants(entity) {
            if let Ok(mut image) = self.images.get_mut(part)
                && (image.image != sign || image.color != ink)
            {
                image.image = sign.clone();
                image.color = ink;
            }
            if let Ok((mut color, shadow)) = self.numbers.get_mut(part) {
                color.set_if_neq(TextColor(ink));
                if shadow.copied() != thickening {
                    match thickening {
                        Some(thickening) => self.commands.entity(part).insert(thickening),
                        None => self.commands.entity(part).remove::<TextShadow>(),
                    };
                }
            }
        }
    }
}

/// The number on gold is drawn twice, to be as dark as its arrows.
fn thickening_on(look: ButtonLook) -> Option<TextShadow> {
    (look == ButtonLook::BrassIn).then_some(TextShadow {
        offset: THICKEN_ON_GOLD,
        color: UiTheme::ON_ACCENT,
    })
}

/// The buttons' nodes, to be sized before the layout.
#[derive(SystemParam)]
pub(crate) struct TimeButtonNodes<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    signs: Query<'w, 's, (), With<ImageNode>>,
    numbers: Query<'w, 's, (), With<Text>>,
    nodes: Query<'w, 's, &'static mut Node>,
}

impl TimeButtonNodes<'_, '_> {
    /// Gives `button`, the entity `entity`, its size in `room`.
    pub(crate) fn fit(&mut self, entity: Entity, button: TimeButton, skin: Skin, room: ButtonRoom) {
        self.resize(entity, button.width(room), room.height());
        // Where there is no room for both, the number tells more than its arrows, and the lock more
        // than the number.
        let has_both = matches!(button, TimeButton::Double | TimeButton::Triple);
        let one_only = has_both && room == ButtonRoom::Slim;
        let locked = skin == Skin::Button(ButtonLook::Flat);
        for part in self.children.iter_descendants(entity) {
            let hidden = if self.signs.contains(part) {
                one_only && !locked
            } else if self.numbers.contains(part) {
                one_only && locked
            } else {
                continue;
            };
            let display = if hidden { Display::None } else { Display::Flex };
            if let Ok(node) = self.nodes.get_mut(part) {
                node.map_unchanged(|node| &mut node.display)
                    .set_if_neq(display);
            }
        }
    }

    /// Gives a button with a word, which stands after the four, its size in `room`.
    pub(crate) fn fit_beside(&mut self, entity: Entity, room: ButtonRoom) {
        self.resize(entity, BUTTON_PX, room.height());
    }

    /// Sizes the hit target of a button and the face inside it.
    fn resize(&mut self, entity: Entity, width: f32, height: f32) {
        let Ok(faces) = self.children.get(entity) else {
            return;
        };
        for part in std::iter::once(entity).chain(faces.iter()) {
            if let Ok(mut node) = self.nodes.get_mut(part)
                && (node.min_width, node.min_height) != (px(width), px(height))
            {
                (node.min_width, node.min_height) = (px(width), px(height));
            }
        }
    }
}
