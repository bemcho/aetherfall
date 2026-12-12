//! Temporary Rock City and battle preview.

pub mod layout;
mod scene;
pub mod text;

use bevy::prelude::*;
use gt_camera::OrbitCamera;
use gt_settings::{Actions, SettingsSystems, settings_closed};

use crate::{
    Action, AppState, camera,
    pause::pause_closed,
    scene::{IRONCROWN_PYLON, TIDEWARDEN_PYLON},
    ui_theme::{UiFont, UiTheme},
    widgets::{self, Corner},
};

use self::{layout::TableLayout, scene::FactionMarks, text::HomeText};

const TO_BATTLE: &str = "Rock City · F9 for battle";
const TO_ROCK_CITY: &str = "F9 for Rock City";

#[derive(Resource)]
struct PreviewTable {
    layout: TableLayout,
    text: HomeText,
}

pub(crate) fn add_preview(app: &mut App) {
    app.insert_resource(PreviewTable {
        layout: layout::builtin_table(),
        text: HomeText::builtin().unwrap_or_else(|error| panic!("{error}")),
    })
    .add_systems(OnEnter(AppState::Home), (spawn_home, spawn_hint))
    .add_systems(OnEnter(AppState::Match), spawn_hint)
    .add_systems(
        PreUpdate,
        toggle_preview
            .after(SettingsSystems::Actions)
            .run_if(pause_closed)
            .run_if(settings_closed()),
    );
}

fn spawn_home(
    mut commands: Commands,
    table: Res<PreviewTable>,
    theme: Res<UiTheme>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Camera3d::default(),
        Camera {
            clear_color: ClearColorConfig::Custom(camera::SKY),
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            near: camera::STRATEGY_NEAR_M,
            far: camera::FAR_M,
            ..default()
        }),
        OrbitCamera(layout::table_orbit(&table.layout)),
        camera::controls(false),
        DespawnOnExit(AppState::Home),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(-3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
        DespawnOnExit(AppState::Home),
    ));
    let marks = FactionMarks {
        ironcrown: IRONCROWN_PYLON,
        tidewardens: TIDEWARDEN_PYLON,
    };
    for root in scene::spawn_table(
        &mut commands,
        &table.layout,
        &table.text,
        &marks,
        &theme,
        &mut meshes,
        &mut materials,
    ) {
        commands.entity(root).insert(DespawnOnExit(AppState::Home));
    }
    info!("Home ready");
}

fn spawn_hint(mut commands: Commands, state: Res<State<AppState>>, theme: Res<UiTheme>) {
    let state = *state.get();
    let (corner, hint) = if state == AppState::Home {
        (Corner::TopLeft, TO_BATTLE)
    } else {
        (Corner::TopRight, TO_ROCK_CITY)
    };
    commands.spawn((
        widgets::panel(corner),
        GlobalZIndex(1),
        DespawnOnExit(state),
        children![widgets::label(
            &theme,
            hint,
            widgets::TEXT_PX,
            UiFont::BodyMedium,
            UiTheme::PRIMARY_TEXT,
        )],
    ));
}

fn toggle_preview(
    keys: Res<ButtonInput<KeyCode>>,
    actions: Res<Actions<Action>>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::F9) && !actions.just_pressed(Action::Pause) {
        match state.get() {
            AppState::Home => next.set(AppState::Match),
            AppState::Match => next.set(AppState::Home),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
