//! The recorded sun shadows: what the Sun shadows row lights by at Recorded. The sun never moves in
//! live Home, so `tools/sun_record` has recorded the shadows of a few squares of the plane square
//! to the sun once, far finer than a shadow map draws them. This loads such a record and hangs it
//! where the shaders find it.
//!
//! - **The record** is in the folder that `AETHERFALL_SUN_RECORD_DIR` names. At the start only its
//!   index is read and checked (`index.rs`); without the variable nothing is read.
//! - **The pictures** are read only while Recorded is chosen and can be used (`conditions.rs`):
//!   not where nothing would read them, and a new reading only once the gardens are fitted, so that
//!   the card's free memory is measured with the plants on it. They are never whole in memory: a
//!   thread reads strips (`reading.rs`), and the render world writes one a frame into pictures made
//!   empty (`card.rs`).
//! - **All or nothing.** Once all four are on the card and their sums are right, one clustered
//!   decal holds them, marked [`RECORD_TAG`]. Whatever stands against the record takes the decal
//!   away in the same frame and lets the pictures go.
//! - **The light** reads the pictures by `recorded_light.wesl`, wherever the decal hangs. The decal
//!   also tells it the wind's time, by its place.
//! - **A record that is not used** is never silent: `Home: recorded shadows unused: <why>`, once
//!   each time the reason changes. The tooltip of the Recorded choice opens with a line that says
//!   so (`opening_line.rs`), and with another while the record is loading: while the gardens are
//!   still to be planted, which is logged as no reason, and while the pictures are read.
//! - **Who else asks** ([`RecordInUse`]): what need not be drawn while the light reads the record,
//!   as the plants of `gardens/shadow_maps.rs`.

mod card;
mod conditions;
pub(in crate::home) mod index;
mod opening_line;
mod reading;
pub(in crate::home) mod recorded_light;
#[cfg(test)]
mod tests;

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    ecs::system::SystemParam,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    light::ClusteredDecal,
    prelude::*,
    render::{
        render_resource::{Extent3d, TextureDimension},
        renderer::RenderDevice,
    },
};
use gt_settings::Settings;

pub(in crate::home) use self::conditions::ShadowShader;
use self::{
    conditions::{Card, Surroundings, UltraGardens, Unused},
    index::{Installed, Slot, SunRecordIndex, read_index},
    opening_line::OpeningLine,
    reading::{Delivery, PictureFile, ReadError},
};
use crate::{
    AppState,
    home::{
        HomeMode,
        art::{
            city::{
                FirstPictureHold, folder_of_this_launch, gardens_folder, installed_register_digest,
            },
            gardens::{GardenDecoration, GardenRoot, InHouse},
            look::HomeLookSetting,
            sky::WeatherClock,
        },
        sun_shadows::{SUN_SHADOWS_SETTING, SunShadows},
        text::HomeText,
    },
    settings_help::OpeningLines,
};

/// The `tag` of the decal that holds the record, by which the shaders know it.
pub(in crate::home) const RECORD_TAG: u32 = 5179;
const FOLDER_VARIABLE: &str = "AETHERFALL_SUN_RECORD_DIR";
/// The Gardens row's key and its choices below Ultra. Any other stored value, and none, plants at
/// Ultra, as `GardenChoice` of `gardens.rs` has it.
const GARDENS_SETTING: &str = "gardens";
const GARDENS_BELOW_ULTRA: [&str; 3] = ["off", "low", "high"];
/// About as much of a picture as one frame writes to the card.
const STRIP_BYTES: usize = 32 << 20;
/// After a no of the card's own, how soon it is asked again.
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(1);
/// Where the decal hangs, so that it colours nothing. High above, it lies behind every eye that
/// looks down: Bevy's clustering on the GPU counts the depth of every decal, in view or not, into
/// how far it slices the lamps' clusters.
const HIGH_ABOVE_THE_CITY_M: Vec3 = Vec3::new(0.0, 1.0e7, 0.0);

/// Where this launch looks for a record, and for the gardens it must have been made of.
#[derive(Resource, Clone, Debug)]
struct RecordSources {
    folder: Option<PathBuf>,
    gardens: Result<PathBuf, String>,
}

impl RecordSources {
    fn of_this_launch() -> Self {
        Self {
            folder: std::env::var_os(FOLDER_VARIABLE)
                .filter(|folder| !folder.is_empty())
                .map(PathBuf::from),
            gardens: folder_of_this_launch()
                .map(|city| gardens_folder(&city))
                .map_err(|problem| problem.to_string()),
        }
    }

    /// For the tests, which name their own: what the machine that runs them has must not decide
    /// them.
    fn none() -> Self {
        Self {
            folder: None,
            gardens: Err("no test folder".to_owned()),
        }
    }
}

/// Why this launch has no record, as found at the start.
#[derive(Resource)]
struct NoRecord(Unused);

/// Why the record is not used, as noted last.
#[derive(Resource, Default)]
struct Told(Option<Unused>);

/// Where the record's pictures are.
#[derive(Resource, Default)]
enum Carrying {
    #[default]
    Nowhere,
    OnTheWay {
        delivery: Arc<Delivery>,
        pictures: [Handle<Image>; 4],
        since: Instant,
    },
    /// On the decal.
    Hung(Entity),
    /// Not to be had, until something lets them go and they are asked for again.
    Lost(ReadError),
}

impl Carrying {
    fn delivery(&self) -> Option<&Arc<Delivery>> {
        match self {
            Self::OnTheWay { delivery, .. } => Some(delivery),
            Self::Nowhere | Self::Hung(_) | Self::Lost(_) => None,
        }
    }
}

/// Hangs the record's decal or takes it away. What asks [`RecordInUse`] for a picture comes after
/// it.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::home) struct RecordCarried;

/// The record while the light reads it: from the picture in which its decal hangs to the one in
/// which the decal is taken away.
#[derive(SystemParam)]
pub(in crate::home) struct RecordInUse<'w> {
    index: Option<Res<'w, SunRecordIndex>>,
    carrying: Option<Res<'w, Carrying>>,
}

impl RecordInUse<'_> {
    pub(in crate::home) fn index(&self) -> Option<&SunRecordIndex> {
        let is_hung = matches!(self.carrying.as_deref(), Some(Carrying::Hung(_)));
        self.index.as_deref().filter(|_| is_hung)
    }
}

pub(in crate::home) fn add(app: &mut App) {
    if !app.world().contains_resource::<RecordSources>() {
        app.insert_resource(if cfg!(test) {
            RecordSources::none()
        } else {
            RecordSources::of_this_launch()
        });
    }
    app.init_resource::<Carrying>()
        .init_resource::<Card>()
        .init_resource::<ShadowShader>()
        .init_resource::<UltraGardens>()
        .init_resource::<Told>()
        .init_resource::<OpeningLines>()
        .add_systems(Startup, read_the_index)
        .add_systems(
            PostUpdate,
            (
                // Only then is the answer read below, in the same frame.
                judge_the_gardens
                    .run_if(resource_equals(SunShadows::Recorded))
                    .run_if(resource_exists::<SunRecordIndex>),
                card::read_the_card
                    .run_if(resource_exists::<RenderDevice>)
                    .run_if(the_card_is_asked),
                carry_the_record
                    .in_set(RecordCarried)
                    .run_if(resource_exists::<Assets<Image>>),
                tell_the_winds_time.run_if(resource_exists::<WeatherClock>),
                open_the_tooltip.run_if(resource_exists::<HomeText>),
            )
                .chain()
                .before(TransformSystems::Propagate),
        );
    card::add_writer(app);
}

fn read_the_index(mut commands: Commands, sources: Res<RecordSources>) {
    let Some(folder) = &sources.folder else {
        commands.insert_resource(NoRecord(Unused::NoFolder));
        return;
    };
    let installed = Installed {
        register: installed_register_digest(),
        gardens: sources.gardens.as_deref().map_err(String::as_str),
    };
    match read_index(folder, &installed) {
        Ok(index) => commands.insert_resource(index),
        Err(error) => commands.insert_resource(NoRecord(Unused::BadIndex(error))),
    }
}

/// The card is asked before a reading only: its free memory means nothing once the pictures take
/// it. Nor is it asked while something else stands against the record or is waited for, and after a
/// no of its own only once in [`ASK_AGAIN_AFTER`].
fn the_card_is_asked(
    around: Around,
    index: Option<Res<SunRecordIndex>>,
    carrying: Res<Carrying>,
    told: Res<Told>,
    clock: Res<Time<Real>>,
    mut asked_at: Local<Option<Duration>>,
) -> bool {
    let is_wanted = *around.shadows == SunShadows::Recorded
        && index.is_some()
        && matches!(*carrying, Carrying::Nowhere)
        && around.surroundings().before_the_card().is_none();
    let was_refused = told.0.as_ref().is_some_and(Unused::is_the_cards_no);
    let is_too_soon =
        was_refused && asked_at.is_some_and(|at| clock.elapsed() < at + ASK_AGAIN_AFTER);
    let asks = is_wanted && !is_too_soon;
    if asks {
        *asked_at = Some(clock.elapsed());
    }
    asks
}

/// The choice, and what the conditions are read from.
#[derive(SystemParam)]
struct Around<'w> {
    shadows: Res<'w, SunShadows>,
    state: Res<'w, State<AppState>>,
    mode: Option<Res<'w, HomeMode>>,
    golden_light: Option<Res<'w, HomeLookSetting>>,
    gardens: Res<'w, UltraGardens>,
    shader: Res<'w, ShadowShader>,
    card: Res<'w, Card>,
}

impl Around<'_> {
    fn surroundings(&self) -> Surroundings {
        Surroundings {
            live_home: *self.state.get() == AppState::Home
                && self.mode.as_deref() == Some(&HomeMode::Live),
            golden_light: self.golden_light.as_deref() == Some(&HomeLookSetting::On),
            gardens: *self.gardens,
            shader: *self.shader,
            card: *self.card,
        }
    }
}

/// Outdoor plants and far groups arrive with the root. A greenhouse adds its own chunks later.
/// Testing `Added` on these batches avoids reading every decoration's change tick on idle frames.
type NewPlanting = Or<(Added<GardenRoot>, Added<InHouse>)>;

/// The first-picture hold is updated later in the frame. Wait one frame on a new planting,
/// including one that arrived while Recorded was off.
fn judge_the_gardens(
    settings: Option<Res<Settings>>,
    plants: Query<(), With<GardenDecoration>>,
    new_plantings: Query<(), NewPlanting>,
    hold: Option<Res<FirstPictureHold>>,
    mut gardens: ResMut<UltraGardens>,
) {
    let stored = settings
        .as_deref()
        .and_then(|settings| settings.game_value(GARDENS_SETTING));
    let is_held = hold.as_ref().is_some_and(|hold| hold.0);
    // At the start of the game the gardens have not answered yet. Where this first runs later, a
    // refusal of theirs is told one frame late.
    let is_unanswered = hold.is_some_and(|hold| hold.is_added());
    let is_planted = !plants.is_empty();
    let is_to_come =
        is_held || (is_planted && !new_plantings.is_empty()) || (!is_planted && is_unanswered);
    let judged = if !is_ultra(stored) || !(is_planted || is_to_come) {
        UltraGardens::Lacking
    } else if is_to_come {
        UltraGardens::ToCome
    } else {
        UltraGardens::Planted
    };
    gardens.set_if_neq(judged);
}

fn is_ultra(stored_gardens: Option<&str>) -> bool {
    !stored_gardens.is_some_and(|value| GARDENS_BELOW_ULTRA.contains(&value))
}

/// Brings the record on its way, keeps it or lets it go, as the choice and the surroundings ask.
fn carry_the_record(
    mut commands: Commands,
    index: Option<Res<SunRecordIndex>>,
    none: Option<Res<NoRecord>>,
    around: Around,
    mut carrying: ResMut<Carrying>,
    mut images: ResMut<Assets<Image>>,
    mut told: ResMut<Told>,
) {
    if *around.shadows != SunShadows::Recorded {
        let_go(&mut commands, &mut carrying);
        told.0 = None;
        return;
    }
    let index = match (&index, &none) {
        (Some(index), _) => index,
        (None, Some(none)) => return tell(&none.0, &mut told.0),
        // The index is not read yet.
        (None, None) => return,
    };
    match against(&carrying, index, &around.surroundings()) {
        Some(why) => {
            // Pictures that could not be read stay marked so, lest they be read over and over.
            if !matches!(why, Unused::Unread(_)) {
                let_go(&mut commands, &mut carrying);
            }
            tell(&why, &mut told.0);
        }
        None => {
            told.0 = None;
            if let Some(next) = one_step_on(&mut commands, &carrying, index, &mut images) {
                *carrying = next;
            }
        }
    }
}

/// Moves the decal as many metres east as the wind has seconds: by its place the shaders push the
/// plants' shade with the gusts that sway the plants. Colouring nothing, it may hang anywhere.
fn tell_the_winds_time(
    clock: Res<WeatherClock>,
    carrying: Res<Carrying>,
    mut places: Query<&mut Transform>,
) {
    if let Carrying::Hung(entity) = *carrying
        && let Ok(mut place) = places.get_mut(entity)
    {
        place.translation.x = clock.seconds();
    }
}

/// Has the Recorded choice's tooltip say why the record is not in use, or that it is on its way.
fn open_the_tooltip(
    around: Around,
    told: Res<Told>,
    carrying: Res<Carrying>,
    text: Res<HomeText>,
    mut lines: ResMut<OpeningLines>,
    mut shown: Local<Option<OpeningLine>>,
) {
    let opening = match &told.0 {
        Some(why) => OpeningLine::of(why),
        None => carrying.delivery().map(|_| OpeningLine::Loading),
    };
    // In a light of the view's own the row does not count, whatever else is lacking.
    let opening = opening.filter(|_| {
        let surroundings = around.surroundings();
        surroundings.live_home && !surroundings.golden_light
    });
    if *shown == opening {
        return;
    }
    *shown = opening;
    let line = opening.map(|opening| text.line(opening.text_key()));
    lines.set(SUN_SHADOWS_SETTING, SunShadows::Recorded.stored(), line);
}

/// What stands against the record as things are.
fn against(
    carrying: &Carrying,
    index: &SunRecordIndex,
    surroundings: &Surroundings,
) -> Option<Unused> {
    surroundings
        .lacking(index.picture_side())
        // A wait holds back a new reading only: what is read or hangs stays through a replanting.
        .filter(|why| !why.is_a_wait() || matches!(carrying, Carrying::Nowhere))
        .or_else(|| match carrying {
            Carrying::Nowhere => surroundings.lacking_room(index.picture_bytes()),
            Carrying::Lost(error) => Some(Unused::Unread(error.clone())),
            Carrying::OnTheWay { .. } | Carrying::Hung(_) => None,
        })
}

/// Where the pictures are next, if they move.
fn one_step_on(
    commands: &mut Commands,
    carrying: &Carrying,
    index: &SunRecordIndex,
    images: &mut Assets<Image>,
) -> Option<Carrying> {
    match carrying {
        Carrying::Nowhere => Some(start_reading(index, images)),
        Carrying::OnTheWay {
            delivery,
            pictures,
            since,
        } => match delivery.outcome()? {
            Ok(()) => {
                let entity = commands.spawn(decal(pictures.clone())).id();
                info!(
                    "Home: recorded shadows ready: {} squares in {:.1} s",
                    index.squares.len(),
                    since.elapsed().as_secs_f32()
                );
                Some(Carrying::Hung(entity))
            }
            Err(error) => Some(Carrying::Lost(error.clone())),
        },
        Carrying::Hung(_) | Carrying::Lost(_) => None,
    }
}

fn let_go(commands: &mut Commands, carrying: &mut ResMut<Carrying>) {
    match **carrying {
        Carrying::Nowhere => return,
        Carrying::Hung(entity) => commands.entity(entity).try_despawn(),
        Carrying::OnTheWay { .. } | Carrying::Lost(_) => {}
    }
    **carrying = Carrying::Nowhere;
}

/// Notes why the record is not used, and logs it unless it is the reason noted last or only a
/// wait.
fn tell(why: &Unused, told: &mut Option<Unused>) {
    if told.as_ref() == Some(why) {
        return;
    }
    if why.is_a_fault() {
        warn!("Home: recorded shadows unused: {why}");
    } else if !why.is_a_wait() {
        info!("Home: recorded shadows unused: {why}");
    }
    *told = Some(why.clone());
}

fn start_reading(index: &SunRecordIndex, images: &mut Assets<Image>) -> Carrying {
    let side = index.picture_side();
    let pictures = Slot::ALL.map(|slot| images.add(empty_picture(side, slot)));
    let files = Slot::ALL.map(|slot| PictureFile {
        slot,
        side,
        sha256: index.sums[slot as usize].clone(),
    });
    let ids = pictures.each_ref().map(Handle::id);
    match Delivery::start(index.folder.clone(), files, STRIP_BYTES, ids) {
        Ok(delivery) => Carrying::OnTheWay {
            delivery: Arc::new(delivery),
            pictures,
            since: Instant::now(),
        },
        Err(error) => Carrying::Lost(error),
    }
}

/// A picture of the card's alone, not yet written.
fn empty_picture(side: u32, slot: Slot) -> Image {
    let mut picture = Image::new_uninit(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        slot.format(),
        RenderAssetUsages::RENDER_WORLD,
    );
    // Bevy reads every decal picture with the first one's sampler, the clouds' pattern too, so
    // this is the sampler of `weather/cloud_shade.rs`.
    picture.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    picture
}

/// The decal that holds the pictures. Its slots are named for materials; the shaders read them as
/// the record's four.
fn decal(pictures: [Handle<Image>; 4]) -> impl Bundle {
    let [first_surfaces, second_surfaces, first_plants, second_plants] = pictures;
    (
        Name::new("Recorded sun shadows"),
        ClusteredDecal {
            base_color_texture: Some(first_surfaces),
            emissive_texture: Some(second_surfaces),
            normal_map_texture: Some(first_plants),
            metallic_roughness_texture: Some(second_plants),
            tag: RECORD_TAG,
        },
        Transform::from_translation(HIGH_ABOVE_THE_CITY_M),
        NoFrustumCulling,
    )
}

/// The record's pictures wherever a test wants them, for the tests of those who ask
/// [`RecordInUse`].
#[cfg(test)]
pub(in crate::home) mod fixtures {
    use bevy::prelude::*;

    use super::{
        Carrying, ShadowShader, add, conditions::Card, index::SunRecordIndex, reading::ReadError,
        start_reading,
    };
    use crate::home::{HomeMode, sun_shadows::SunShadows};

    /// Where the pictures can be.
    #[derive(Clone, Copy, Debug)]
    pub(in crate::home) enum Pictures {
        Nowhere,
        OnTheWay,
        OnTheDecal,
        Lost,
    }

    /// Puts the pictures of the world's record there.
    pub(in crate::home) fn put(world: &mut World, pictures: Pictures) {
        let carrying = match pictures {
            Pictures::Nowhere => Carrying::Nowhere,
            Pictures::OnTheWay => {
                start_reading(world.resource::<SunRecordIndex>(), &mut Assets::default())
            }
            Pictures::OnTheDecal => Carrying::Hung(world.spawn_empty().id()),
            Pictures::Lost => Carrying::Lost(ReadError::NoThread("made up".to_owned())),
        };
        world.insert_resource(carrying);
    }

    /// Adds the record's own systems to a game in live Home, with Recorded chosen, the record of
    /// `index` on its decal and all there that it asks of the card and the shader.
    pub(in crate::home) fn add_with_a_hung_record(app: &mut App, index: SunRecordIndex) {
        let card = Card {
            reads_16_bit: true,
            widest_picture: u32::MAX,
            clustered_decals: true,
            free_bytes: Some(u64::MAX),
        };
        app.init_resource::<Time<Real>>()
            .insert_resource(index)
            .insert_resource(card)
            .insert_resource(ShadowShader::ReadsTheRecord)
            .insert_resource(SunShadows::Recorded)
            .insert_resource(HomeMode::Live);
        add(app);
        put(app.world_mut(), Pictures::OnTheDecal);
    }
}
