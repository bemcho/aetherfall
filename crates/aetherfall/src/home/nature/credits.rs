use bevy::{prelude::*, text::LineBreak};
use gt_settings::{Dialog, DialogChoice, DialogChosen, DialogDefaults, DialogRow, DialogSystems};

use crate::{home::driver::HomeLook, pause::MatchPhase};

struct Credit {
    title: String,
    author: String,
    licence: String,
    licence_url: String,
    page: String,
    changes: String,
}

#[derive(Component)]
struct Credits(Vec<Credit>);

pub(crate) fn add(app: &mut App) {
    app.add_systems(
        Update,
        read_credits
            .after(DialogSystems::Input)
            .before(DialogSystems::Draw),
    );
}

pub(crate) fn open(mut commands: Commands, look: Res<HomeLook>, defaults: Res<DialogDefaults>) {
    type Recording = (String, String, String, String, String, String);
    let records: Vec<Recording> =
        ron::from_str(include_str!("../../../../../data/home/sound_credits.ron"))
            .expect("the embedded sound credits");
    let recordings: Vec<_> = records
        .into_iter()
        .map(
            |(title, author, licence, licence_url, page, changes)| Credit {
                title,
                author,
                licence,
                licence_url,
                page,
                changes,
            },
        )
        .collect();
    let rows = recordings
        .iter()
        .map(|credit| DialogRow {
            detail: format!("{} · {}", credit.author, credit.licence),
            ..DialogRow::new(&credit.title)
        })
        .collect();
    let mut style = defaults.0.clone();
    style.z += 1;
    style.panel.width = px(880);
    style.back_button = Some(look.text.line("saves.back").into());
    style.viewport = Some(Node {
        height: Val::Vh(44.),
        margin: UiRect::top(px(12)),
        ..default()
    });
    style.detail_linebreak = LineBreak::WordOrCharacter;
    style.name = Some(Node {
        width: px(230),
        ..default()
    });
    let dialog = Dialog {
        title: look.text.line("nature.credits").into(),
        hint: look.text.line("nature.credit_hint").into(),
        rows,
        ..default()
    };
    commands.spawn((
        Credits(recordings),
        dialog,
        style,
        DespawnOnExit(MatchPhase::PauseMenu),
    ));
}

fn read_credits(
    mut choices: MessageReader<DialogChosen>,
    mut windows: Query<(&Credits, &mut Dialog)>,
    mut commands: Commands,
) {
    for picked in choices.read() {
        let Ok((credits, mut dialog)) = windows.get_mut(picked.dialog) else {
            continue;
        };
        match picked.choice {
            DialogChoice::Back => commands.entity(picked.dialog).despawn(),
            DialogChoice::Row(i) => {
                let credit = &credits.0[i];
                dialog.hint = format!(
                    "{} · {}\n{}\n{}",
                    credit.title, credit.changes, credit.page, credit.licence_url
                );
            }
            DialogChoice::Answer { .. } => {}
        }
    }
}
