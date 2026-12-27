//! The lamps of the Weigh House, in its lobby and around its great hall. The ones nearest to the
//! walker give light.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use serde::Deserialize;

use super::{OnFoot, OnFootSystems, rooms::House};
use crate::home::{HomeScene, driver::HomeLook};

const BURNING: usize = 8;
/// A lamp goes out over this way before a nearer one takes its light.
const FADE_M: f32 = 4.;
const COLOUR: Color = Color::srgb(1.0, 0.72, 0.45);
const RADIUS_M: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Lamp {
    place: Vec3,
    lumens: f32,
    range_m: f32,
}

#[derive(Deserialize)]
struct Places {
    pendants: Vec<Vec3>,
    /// On the wall of the great hall.
    hall_lamps: Vec<Vec3>,
}

#[derive(Resource)]
struct Lamps(Vec<Lamp>);

impl Lamps {
    fn of_the_house() -> Self {
        let places: Places =
            ron::from_str(include_str!("house_lamps.ron")).expect("built-in lamps of the house");
        let pendants = places.pendants.into_iter().map(|place| Lamp {
            place,
            lumens: 1_200_000.,
            range_m: 34.,
        });
        let hall_lamps = places.hall_lamps.into_iter().map(|place| Lamp {
            place,
            lumens: 250_000.,
            range_m: 18.,
        });
        Self(pendants.chain(hall_lamps).collect())
    }

    /// The lamps nearest to `feet` with their share of light. The first one that finds no light has
    /// none left, so no light jumps.
    fn nearest(&self, feet: Vec3) -> impl Iterator<Item = (Lamp, f32)> {
        let mut lamps: Vec<_> = self
            .0
            .iter()
            .map(|&lamp| (lamp, lamp.place.distance(feet)))
            .collect();
        lamps.sort_by(|a, b| a.1.total_cmp(&b.1));
        let next_m = lamps.get(BURNING).map_or(f32::INFINITY, |next| next.1);
        lamps
            .into_iter()
            .take(BURNING)
            .map(move |(lamp, way_m)| (lamp, ((next_m - way_m) / FADE_M).min(1.)))
    }
}

pub(super) fn add(app: &mut App) {
    app.insert_resource(Lamps::of_the_house()).add_systems(
        Update,
        (
            hang.run_if(resource_added::<OnFoot>),
            light.run_if(super::walking),
            take_down.run_if(resource_removed::<OnFoot>),
        )
            .in_set(OnFootSystems::Pose),
    );
}

#[derive(Component)]
struct HouseLight;

fn hang(mut commands: Commands) {
    for _ in 0..BURNING {
        commands.spawn((
            HomeScene,
            HouseLight,
            PointLight {
                color: COLOUR,
                intensity: 0.,
                radius: RADIUS_M,
                shadow_maps_enabled: false,
                ..default()
            },
            Visibility::Hidden,
        ));
    }
}

fn light(
    walk: Res<OnFoot>,
    house: Res<House>,
    lamps: Res<Lamps>,
    look: Res<HomeLook>,
    mut lights: Query<(&mut PointLight, &mut Transform, &mut Visibility), With<HouseLight>>,
) {
    let root = Vec3::Y * look.table.root_height_m();
    let burning = lamps.nearest(walk.walker.feet - root);
    for ((mut light, mut place, mut seen), (lamp, share)) in lights.iter_mut().zip(burning) {
        light.intensity = lamp.lumens * share;
        light.range = lamp.range_m;
        place.translation = lamp.place + root;
        seen.set_if_neq(if house.is_open() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

fn take_down(mut commands: Commands, lights: Query<Entity, With<HouseLight>>) {
    for light in &lights {
        commands.entity(light).try_despawn();
    }
}

/// A picture of one point that lets `share` of 255 of the sky's light through.
pub(super) fn flat_occlusion(share: u8) -> Image {
    Image::new_fill(
        Extent3d::default(),
        TextureDimension::D2,
        &[share; 4],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_light_changes_its_lamp_only_when_it_is_out() {
        let lamps = Lamps::of_the_house();
        let mut before: Vec<_> = lamps.nearest(Vec3::new(2., 57., -12.)).collect();
        // From the lobby across the great hall, a tenth of a unit at a time.
        for step in 1..1300 {
            let feet = Vec3::new(2., 57., -12. - 0.1 * step as f32);
            let now: Vec<_> = lamps.nearest(feet).collect();
            for (lamp, share) in &before {
                let after = now.iter().find(|(other, _)| other == lamp);
                let left = after.map_or(0., |(_, share)| *share);
                assert!((share - left).abs() < 0.06, "{lamp:?} jumps at {feet}");
            }
            before = now;
        }
    }

    #[test]
    fn past_the_lobby_every_lamp_hangs_on_the_great_halls_wall() {
        let lamps = Lamps::of_the_house();
        let middle = Vec2::new(1.6, -108.);
        let beyond = lamps.0.iter().filter(|lamp| lamp.place.z < -35.);
        assert_eq!(beyond.clone().count(), 20);
        for lamp in beyond {
            assert!(lamp.place.xz().distance(middle) < 39., "{lamp:?}");
        }
    }

    #[test]
    fn somebody_by_the_halls_wall_has_a_burning_lamp_near() {
        let lamps = Lamps::of_the_house();
        let feet = Vec3::new(7.2, 57., -141.);
        let (lamp, share) = lamps.nearest(feet).next().unwrap();
        assert!(lamp.place.distance(feet) < 12. && share == 1.);
    }
}
