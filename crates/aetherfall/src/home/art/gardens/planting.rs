//! The gardens as entities: one per plant and tier, sharing one mesh and one material per species
//! and tier, so Bevy's GPU preprocessing batches each species into a few draws.
//!
//! The garden root hangs from the city root, which carries the city altitude, so the release's
//! deck-relative metres are applied once and the gardens hide whenever the city does. Under the
//! root the plants are grouped in chunks of 64 m: a chunk beyond the reach of its farthest drawn
//! plant is hidden whole, so its plants skip the per-entity visibility work. The plants are
//! decoration: not pickable, without colliders, and marked [`GardenDecoration`] so the city's
//! routes and label occlusion can leave them out.

#[cfg(test)]
mod tests {
    use super::*;

    fn plant_at(east: f32, south: f32) -> Plant {
        Plant {
            id: "p".to_owned(),
            species: "cypress".to_owned(),
            east,
            south,
            yaw: std::f32::consts::FRAC_PI_2,
            height: 10.0,
            radius: 2.0,
            elevation: PerTier {
                detail: 3.0,
                distance: 3.1,
            },
            scale: PerTier {
                detail: [4.0, 10.0],
                distance: [4.2, 10.5],
            },
        }
    }

    #[test]
    fn a_plant_falls_in_the_64_m_cell_that_holds_its_root() {
        assert_eq!(cell_of(&plant_at(0.0, 0.0)), IVec2::new(0, 0));
        assert_eq!(cell_of(&plant_at(63.9, 64.0)), IVec2::new(0, 1));
        assert_eq!(cell_of(&plant_at(-0.1, -64.1)), IVec2::new(-1, -2));
    }

    #[test]
    fn a_plant_stands_at_its_root_with_its_yaw_and_tier_scale() {
        let plant = plant_at(10.0, 20.0);
        let transform = plant_transform(&plant, Tier::Distance, Vec3::new(32.0, 0.0, 32.0));
        assert_eq!(transform.translation, Vec3::new(-22.0, 3.1, -12.0));
        assert_eq!(transform.scale, Vec3::new(4.2, 10.5, 4.2));
        // +X turns to -Z under a quarter turn about +Y, as glTF's rotation [0, sin, 0, cos] does.
        assert!(
            transform
                .rotation
                .mul_vec3(Vec3::X)
                .abs_diff_eq(Vec3::NEG_Z, 1e-6)
        );
    }

    #[test]
    fn the_bounds_widen_by_the_sway_and_keep_the_height() {
        let bounds = SpeciesBounds {
            radius: 0.5,
            base: 0.002,
            height: 1.0,
        };
        let aabb = swaying_bounds(&bounds, &plant_at(0.0, 0.0), Tier::Detail);
        // A 10 m plant sways up to 5.1 m at its top; the mesh is 4x wider than a metre unit.
        let half_width = 0.5 + 5.1 / 4.0;
        assert!((aabb.half_extents.x - half_width).abs() < 1e-5, "{aabb:?}");
        assert!((aabb.half_extents.z - half_width).abs() < 1e-5);
        assert!((aabb.min().y - 0.002).abs() < 1e-6 && (aabb.max().y - 1.002).abs() < 1e-6);
    }

    #[test]
    fn a_chunk_is_culled_whole_beyond_its_reach_of_every_camera() {
        let middle = Vec3::new(32.0, 0.0, 32.0);
        assert!(chunk_in_reach(
            middle,
            100.0,
            &[Vec3::new(32.0, 99.0, 32.0)]
        ));
        assert!(!chunk_in_reach(
            middle,
            100.0,
            &[Vec3::new(32.0, 101.0, 32.0)]
        ));
        assert!(chunk_in_reach(
            middle,
            100.0,
            &[Vec3::splat(10_000.0), Vec3::new(40.0, 10.0, 40.0)]
        ));
        assert!(!chunk_in_reach(middle, 100.0, &[]));
    }

    #[test]
    fn the_species_file_loads_from_the_city_source() {
        assert_eq!(
            species_asset(Tier::Detail, "holm-oak").to_string(),
            "city://gardens/species/detail/holm-oak.glb"
        );
        assert_eq!(surface_label(), "Material0/std");
    }
}
