//! The lamps of the Weigh House, in its lobby and around its great hall. Every one of them gives
//! light, without a shadow, while the house is open. Places and lengths are in city units.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use serde::Deserialize;

use super::{OnFoot, OnFootSystems, great_hall::HallStrengths, rooms::House};
use crate::home::{HomeScene, driver::HomeLook};

/// The lantern towers' lamps have it too.
pub(super) const COLOUR: Color = Color::srgb(1.0, 0.72, 0.45);
const RADIUS_UNITS: f32 = 0.6;
const PENDANT_LUMENS: f32 = 1_200_000.;
const PENDANT_RANGE_UNITS: f32 = 34.;
const HALL_LAMP_RANGE_UNITS: f32 = 18.;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Lamp {
    place: Vec3,
    lumens: f32,
    range_units: f32,
}

#[derive(Resource, Deserialize)]
struct Places {
    pendants: Vec<Vec3>,
    /// On the wall of the great hall.
    hall_lamps: Vec<Vec3>,
}

impl Places {
    fn of_the_house() -> Self {
        ron::from_str(include_str!("house_lamps.ron")).expect("built-in lamps of the house")
    }

    fn lamps(&self, hall_lamp_lumens: f32) -> impl Iterator<Item = Lamp> {
        let pendants = self.pendants.iter().map(|&place| Lamp {
            place,
            lumens: PENDANT_LUMENS,
            range_units: PENDANT_RANGE_UNITS,
        });
        let hall_lamps = self.hall_lamps.iter().map(move |&place| Lamp {
            place,
            lumens: hall_lamp_lumens,
            range_units: HALL_LAMP_RANGE_UNITS,
        });
        pendants.chain(hall_lamps)
    }
}

pub(super) fn add(app: &mut App) {
    app.insert_resource(Places::of_the_house()).add_systems(
        Update,
        (
            hang.run_if(resource_added::<OnFoot>),
            show_in_an_open_house.run_if(super::walking),
            take_down.run_if(resource_removed::<OnFoot>),
        )
            .chain()
            .in_set(OnFootSystems::Pose),
    );
}

#[derive(Component)]
struct HouseLight;

fn hang(
    mut commands: Commands,
    places: Res<Places>,
    strengths: Res<HallStrengths>,
    look: Res<HomeLook>,
) {
    let root = Vec3::Y * look.table.root_height_m();
    for lamp in places.lamps(strengths.wall_lamps()) {
        commands.spawn((
            HomeScene,
            HouseLight,
            PointLight {
                color: COLOUR,
                intensity: lamp.lumens,
                range: lamp.range_units,
                radius: RADIUS_UNITS,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(lamp.place + root),
            Visibility::Hidden,
        ));
    }
}

fn show_in_an_open_house(house: Res<House>, mut lamps: Query<&mut Visibility, With<HouseLight>>) {
    let wanted = if house.is_open() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut seen in &mut lamps {
        seen.set_if_neq(wanted);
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
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::home::{layout::builtin_table, text::HomeText};

    fn hung_house() -> World {
        let mut world = World::new();
        world.insert_resource(Places::of_the_house());
        world.insert_resource(HallStrengths::built_in());
        world.insert_resource(HomeLook {
            table: builtin_table(),
            text: HomeText::builtin().expect("Home's words"),
        });
        world.insert_resource(House::default());
        world.run_system_once(hang).expect("the lamps hang");
        world
    }

    /// Fails if a lamp gets no light of its own, or one lies anywhere but at its lamp.
    #[test]
    fn every_lamp_gives_its_light_at_its_own_place() {
        let mut world = hung_house();
        let root = world.resource::<HomeLook>().table.root_height_m();
        let lamps: Vec<Lamp> = world
            .resource::<Places>()
            .lamps(HallStrengths::built_in().wall_lamps())
            .collect();
        assert_eq!(lamps.len(), 30);
        let mut lights = world.query_filtered::<(&PointLight, &Transform), With<HouseLight>>();
        let lights: Vec<_> = lights.iter(&world).collect();
        assert_eq!(lights.len(), lamps.len());
        for lamp in lamps {
            let at = lamp.place + Vec3::Y * root;
            let found = lights.iter().any(|(light, place)| {
                place.translation == at
                    && light.intensity == lamp.lumens
                    && light.range == lamp.range_units
                    && !light.shadow_maps_enabled
            });
            assert!(found, "{lamp:?}");
        }
    }

    /// Fails if the wall's lamps do not take the number of the file, or a pendant does.
    #[test]
    fn the_halls_lamps_take_the_walls_lumens() {
        let places = Places::of_the_house();
        let lamps: Vec<Lamp> = places.lamps(77.).collect();
        let of_the_wall = lamps.iter().filter(|lamp| lamp.lumens == 77.);
        assert_eq!(of_the_wall.count(), places.hall_lamps.len());
        assert!(
            lamps[..places.pendants.len()]
                .iter()
                .all(|lamp| lamp.lumens == PENDANT_LUMENS)
        );
    }

    /// Fails if a lamp is lit while the house is shut, or stays dark in an open one.
    #[test]
    fn no_lamp_is_lit_while_the_house_is_shut_and_all_go_with_the_walk() {
        let mut world = hung_house();
        let mut seen = world.query_filtered::<&Visibility, With<HouseLight>>();
        for (house, wanted) in [
            (House::default(), Visibility::Hidden),
            (House::seen_from_inside(), Visibility::Inherited),
            (House::ready(), Visibility::Hidden),
        ] {
            world.insert_resource(house);
            world
                .run_system_once(show_in_an_open_house)
                .expect("the house is looked at");
            assert!(seen.iter(&world).all(|seen| *seen == wanted));
        }
        world.run_system_once(take_down).expect("the walk ends");
        assert_eq!(seen.iter(&world).count(), 0);
    }

    #[test]
    fn past_the_lobby_every_lamp_hangs_on_the_great_halls_wall() {
        let places = Places::of_the_house();
        let middle = Vec2::new(1.6, -108.);
        let beyond = places.lamps(1.).filter(|lamp| lamp.place.z < -35.);
        let mut count = 0;
        for lamp in beyond {
            assert!(lamp.place.xz().distance(middle) < 39., "{lamp:?}");
            count += 1;
        }
        assert_eq!(count, 20);
    }
}
