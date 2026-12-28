//! Report work the loader has actually finished. Each stage has a section of the bar.
//! Disk speed, rendering speed and the time left are all unknown.

use bevy::prelude::*;

use super::Loading;
use crate::{
    AppState,
    home::{CityWait, GardenLoading, LoadingStep},
    scene::{Cover, HomeCover},
    text,
    ui_theme::{UiFont, UiTheme},
};

#[derive(Component)]
pub(super) struct Fill;

#[derive(Component)]
pub(super) enum Label {
    Step,
    Count,
}

pub(super) fn spawn(caption: &mut ChildSpawnerCommands, theme: &UiTheme, preset: String) {
    caption
        .spawn((
            Loading,
            Node {
                width: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|loading| {
            loading
                .spawn((
                    Node {
                        width: percent(100),
                        justify_content: JustifyContent::SpaceBetween,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    for (label, initial) in
                        [(Label::Step, text::SPLASH_LOADING), (Label::Count, "")]
                    {
                        row.spawn((
                            label,
                            Text::new(initial),
                            theme.font(UiFont::Body, 20.),
                            TextColor(UiTheme::PRIMARY_TEXT),
                            Pickable::IGNORE,
                        ));
                    }
                });
            loading
                .spawn((
                    Node {
                        width: percent(100),
                        height: px(6),
                        ..default()
                    },
                    BackgroundColor(UiTheme::PANEL_BG),
                    Pickable::IGNORE,
                ))
                .with_child((
                    Fill,
                    Node {
                        width: percent(0),
                        height: percent(100),
                        ..default()
                    },
                    BackgroundColor(UiTheme::ACCENT),
                    Pickable::IGNORE,
                ));
            loading.spawn((
                Text::new(preset),
                theme.font(UiFont::BodyMedium, 17.),
                TextColor(UiTheme::PRIMARY_TEXT),
                Pickable::IGNORE,
            ));
        });
}

/// Only update text and layout when the work changes. A shader queue can refill, and
/// the first Home frame can request another group of assets. Never rewind the bar.
pub(super) fn update(
    city: CityWait,
    gardens: GardenLoading,
    state: Res<State<AppState>>,
    covers: Query<&Cover, With<HomeCover>>,
    mut last: Local<Option<(LoadingStep, Option<&'static str>)>>,
    mut labels: Query<(&Label, &mut Text)>,
    mut fill: Query<&mut Node, With<Fill>>,
) {
    let Some(mut step) = city.loading_step() else {
        return;
    };
    let cover = covers.single().ok();
    if matches!(step, LoadingStep::FirstFrame | LoadingStep::Gardens) {
        step = if *state.get() == AppState::Loading {
            LoadingStep::OpeningHome
        } else if step == LoadingStep::Gardens {
            gardens.step()
        } else if cover.is_some_and(|c| !c.checked_a_frame()) {
            LoadingStep::OpeningHome
        } else {
            LoadingStep::FirstFrame
        };
    }
    let pending = cover.and_then(|cover| cover.missing().first().copied());
    if *last == Some((step, pending)) {
        return;
    }
    *last = Some((step, pending));
    let (name, count, progress) = describe(step, pending);
    for (label, mut text) in &mut labels {
        let value = match label {
            Label::Step => name.as_str(),
            Label::Count => count.as_str(),
        };
        if text.0 != value {
            text.0 = value.to_owned();
        }
    }
    for mut node in &mut fill {
        if let Val::Percent(previous) = node.width
            && progress > previous
        {
            node.width = percent(progress);
        }
    }
}

fn describe(step: LoadingStep, pending: Option<&str>) -> (String, String, f32) {
    use LoadingStep::*;
    let counted = |name: &str, done: usize, total: usize, start: f32, end: f32| {
        let count = if total > 0 {
            format!("{done} / {total}")
        } else {
            String::new()
        };
        let share = done.min(total) as f32 / total.max(1) as f32;
        (name.to_owned(), count, start + share * (end - start))
    };
    let stage = |name: &str, at| (name.to_owned(), String::new(), at);
    match step {
        Starting => stage("Starting Rock City", 0.),
        Validating(done, total) => counted("Validating files", done, total, 0., 30.),
        Textures(done, total) => counted("Loading textures", done, total, 30., 45.),
        CityParts(done, total) => counted("Loading city parts", done, total, 45., 75.),
        Assembling => stage("Assembling Rock City", 75.),
        Water => stage("Preparing water", 78.),
        Shaders(0) => stage("Finishing shaders", 85.),
        Shaders(n) => ("Preparing shaders".into(), format!("{n} pending"), 80.),
        OpeningHome => stage("Opening Home", 87.),
        CheckingGardens => stage("Validating gardens", 88.),
        Gardens => stage("Planting gardens", 92.),
        PlantSurfaces(done, total) => counted("Loading plant materials", done, total, 89., 92.),
        GardenShaders(0) => stage("Finishing garden shaders", 94.),
        GardenShaders(n) => ("Garden shaders".into(), format!("{n} pending"), 93.),
        FirstFrame => match pending {
            Some("pipelines") => stage("Preparing shaders", 96.),
            Some(part) => stage(&format!("Preparing {part}"), 95.),
            None => stage("Rendering first frame", 98.),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_counts_files_textures_and_models_without_a_timer() {
        use LoadingStep::*;
        let mut previous = 0.;
        for step in [
            Validating(0, 0),
            Validating(2, 4),
            Textures(1, 2),
            CityParts(130, 203),
            Assembling,
            Water,
            Shaders(17),
            Shaders(0),
            OpeningHome,
            CheckingGardens,
            PlantSurfaces(2, 4),
            Gardens,
            GardenShaders(4),
            GardenShaders(0),
            FirstFrame,
        ] {
            let (name, _, fraction) = describe(step, None);
            assert!(!name.is_empty());
            assert!((previous..100.).contains(&fraction), "{step:?}");
            previous = fraction;
        }
        assert_eq!(describe(Validating(2, 4), None).2, 15.);
        assert_eq!(describe(Textures(3, 5), None).1, "3 / 5");
        assert_eq!(describe(Shaders(12), None).1, "12 pending");
        assert_eq!(describe(PlantSurfaces(22, 38), None).1, "22 / 38");
        assert_eq!(describe(FirstFrame, Some("sky")).0, "Preparing sky");
    }
}
