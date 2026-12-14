//! App-only Table art. All positions are resolved against the live Table layout.

use bevy::prelude::{Quat, Transform, Vec3};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::home::layout::{Place, TableLayout, segment_pose};

const TABLE_ART_FILE: &str = "table_art.ron";
pub const TABLE_ART_RON: &str = include_str!("../../../../../data/home/table_art.ron");
// M9A's initial cliff depth below the deck slab.
const UNDERSIDE_DEPTH_M: f32 = 220.0;
// Allow roundoff from rotating corners and adding them to a kilometre-scale deck.
const BOUNDS_EPSILON_M: f32 = 0.001;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum ModuleId {
    Slab,
    Parapet,
    Corner,
    Arcade,
    Stair,
    PlazaTile,
    Column,
    Arch,
    HallBay,
    Drum,
    Dome,
    Armillary,
    Compass,
    Banner,
    Pipe,
    Elbow,
    Cistern,
    Tank,
    Workshop,
    Gear,
    Flue,
    Rooflight,
    Planter,
    Cypress,
    Post,
    Window,
    Door,
    WallPanel,
    Cliff,
    RockSpur,
}

impl ModuleId {
    /// The closed module ID is also the GLB stem in both kit tiers.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Slab => "slab",
            Self::Parapet => "parapet",
            Self::Corner => "corner",
            Self::Arcade => "arcade",
            Self::Stair => "stair",
            Self::PlazaTile => "plaza_tile",
            Self::Column => "column",
            Self::Arch => "arch",
            Self::HallBay => "hall_bay",
            Self::Drum => "drum",
            Self::Dome => "dome",
            Self::Armillary => "armillary",
            Self::Compass => "compass",
            Self::Banner => "banner",
            Self::Pipe => "pipe",
            Self::Elbow => "elbow",
            Self::Cistern => "cistern",
            Self::Tank => "tank",
            Self::Workshop => "workshop",
            Self::Gear => "gear",
            Self::Flue => "flue",
            Self::Rooflight => "rooflight",
            Self::Planter => "planter",
            Self::Cypress => "cypress",
            Self::Post => "post",
            Self::Window => "window",
            Self::Door => "door",
            Self::WallPanel => "wall_panel",
            Self::Cliff => "cliff",
            Self::RockSpur => "rock_spur",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub enum Atlas {
    Masonry,
    Metal,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Module {
    pub id: ModuleId,
    pub atlas: Atlas,
    /// Minimum and maximum in the exported mesh frame, expressed as east, south, up.
    pub bounds_m: [[f32; 3]; 2],
    /// Mesh-space point that lands at the placement position, in the same axes.
    pub pivot_m: [f32; 3],
}

#[derive(Debug, Deserialize)]
pub enum Anchor {
    // Surface anchors use the deck top, with no inherited rotation.
    Place(Place),
    Window(usize),
    Segment(usize),
    Deck,
    /// Origin at the slab bottom.
    Underside,
    /// Centre of a named silhouette at the bottom of its altitude band.
    District(String),
}

#[derive(Debug)]
pub struct Instance {
    pub id: String,
    pub module: Module,
    pub anchor: Anchor,
    row: usize,
    offset_m: [f32; 3],
    yaw_deg: f32,
    scale: f32,
}

#[derive(Debug)]
pub struct TableArt {
    pub modules: BTreeMap<ModuleId, Module>,
    pub instances: Vec<Instance>,
    /// Optional offsets from the existing place-label positions, in east, south, up.
    pub label_offsets_m: BTreeMap<Place, [f32; 3]>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rows {
    modules: Vec<Module>,
    instances: Vec<Placement>,
    #[serde(default)]
    label_offsets: Vec<LabelOffset>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Placement {
    id: String,
    module: ModuleId,
    anchor: Anchor,
    offset_m: [f32; 3],
    yaw_deg: f32,
    scale: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LabelOffset {
    place: Place,
    offset_m: [f32; 3],
}

#[derive(Debug)]
pub enum ArtError {
    Parse(ron::error::SpannedError),
    Row {
        section: &'static str,
        index: usize,
        id: String,
        field: &'static str,
        reason: String,
    },
}

impl ArtError {
    fn row(
        section: &'static str,
        index: usize,
        id: impl Into<String>,
        field: &'static str,
        reason: impl Into<String>,
    ) -> Self {
        Self::Row {
            section,
            index,
            id: id.into(),
            field,
            reason: reason.into(),
        }
    }
}

impl fmt::Display for ArtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => write!(f, "{TABLE_ART_FILE}: (parse): {error}"),
            Self::Row {
                section,
                index,
                id,
                field,
                reason,
            } => {
                write!(
                    f,
                    "{TABLE_ART_FILE}: {section}[{index}] ({id:?}).{field}: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for ArtError {}

pub fn parse_table_art(text: &str, table: &TableLayout) -> Result<TableArt, ArtError> {
    let rows: Rows = ron::from_str(text).map_err(ArtError::Parse)?;
    let mut modules = BTreeMap::new();
    for (index, module) in rows.modules.into_iter().enumerate() {
        validate_module(&module, index)?;
        if modules.insert(module.id, module).is_some() {
            return Err(ArtError::row(
                "modules",
                index,
                module.id.as_str(),
                "id",
                "duplicate module ID",
            ));
        }
    }

    let mut ids = BTreeSet::new();
    let mut instances = Vec::with_capacity(rows.instances.len());
    for (index, row) in rows.instances.into_iter().enumerate() {
        let error =
            |field, reason| ArtError::row("instances", index, row.id.as_str(), field, reason);
        if row.id.trim().is_empty() {
            return Err(error("id", "instance ID must not be blank".to_owned()));
        }
        if !ids.insert(row.id.clone()) {
            return Err(error("id", "duplicate instance ID".to_owned()));
        }
        let module = modules
            .get(&row.module)
            .copied()
            .ok_or_else(|| error("module", format!("missing module {}", row.module.as_str())))?;
        let instance = Instance {
            id: row.id,
            module,
            anchor: row.anchor,
            row: index,
            offset_m: row.offset_m,
            yaw_deg: row.yaw_deg,
            scale: row.scale,
        };
        resolve(&instance, table)?;
        instances.push(instance);
    }

    let mut label_offsets_m = BTreeMap::new();
    for (index, row) in rows.label_offsets.into_iter().enumerate() {
        let error =
            |field, reason| ArtError::row("label_offsets", index, row.place.key(), field, reason);
        if !table.places.iter().any(|place| place.place == row.place) {
            return Err(error("place", format!("unknown place {}", row.place.key())));
        }
        if !to_world(row.offset_m).is_finite() {
            return Err(error("offset_m", "offset must be finite".to_owned()));
        }
        if label_offsets_m.insert(row.place, row.offset_m).is_some() {
            return Err(error("place", "duplicate label offset".to_owned()));
        }
    }

    Ok(TableArt {
        modules,
        instances,
        label_offsets_m,
    })
}

fn validate_module(module: &Module, index: usize) -> Result<(), ArtError> {
    let error = |field, reason| ArtError::row("modules", index, module.id.as_str(), field, reason);
    let [min, max] = module.bounds_m.map(to_world);
    if !min.is_finite() || !max.is_finite() || !min.cmplt(max).all() {
        return Err(error(
            "bounds_m",
            "bounds must be finite and have positive extents",
        ));
    }
    let pivot = to_world(module.pivot_m);
    if !pivot.is_finite() || !pivot.cmpge(min).all() || !pivot.cmple(max).all() {
        return Err(error(
            "pivot_m",
            "pivot must be finite and inside the module bounds",
        ));
    }
    Ok(())
}

pub fn resolve(instance: &Instance, table: &TableLayout) -> Result<Transform, ArtError> {
    let error = |field, reason| {
        ArtError::row(
            "instances",
            instance.row,
            instance.id.as_str(),
            field,
            reason,
        )
    };
    let offset = to_world(instance.offset_m);
    if !offset.is_finite() {
        return Err(error("offset_m", "offset must be finite".to_owned()));
    }
    if !instance.yaw_deg.is_finite() {
        return Err(error("yaw_deg", "yaw must be finite".to_owned()));
    }
    let scale = instance.scale;
    if !scale.is_finite() || scale <= 0.0 {
        return Err(error(
            "scale",
            "scale must be finite and positive".to_owned(),
        ));
    }
    let frame = anchor_frame(&instance.anchor, table).map_err(|why| error("anchor", why))?;
    // North is -Z. A clockwise quarter-turn sends it east (+X).
    let yaw = -instance.yaw_deg.rem_euclid(360.0).to_radians();
    let rotation = Quat::from_rotation_y(yaw);
    let pivot = to_world(instance.module.pivot_m);
    let transform = Transform::from_translation(frame.origin + offset - rotation * (pivot * scale))
        .with_rotation(rotation)
        .with_scale(Vec3::splat(scale));

    let [min, max] = instance.module.bounds_m.map(to_world);
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            for z in [min.z, max.z] {
                let point = transform.transform_point(Vec3::new(x, y, z));
                if !frame.contains(point) {
                    let region = match &instance.anchor {
                        Anchor::District(name) => format!("district {name}"),
                        Anchor::Underside => "the underside".to_owned(),
                        _ => "the deck".to_owned(),
                    };
                    return Err(error(
                        "bounds",
                        format!("transformed bounds extend outside {region}"),
                    ));
                }
            }
        }
    }
    Ok(transform)
}

struct AnchorFrame {
    origin: Vec3,
    min: Vec3,
    max: Vec3,
}

impl AnchorFrame {
    fn contains(&self, point: Vec3) -> bool {
        point.is_finite()
            && point.cmpge(self.min - Vec3::splat(BOUNDS_EPSILON_M)).all()
            && point.cmple(self.max + Vec3::splat(BOUNDS_EPSILON_M)).all()
    }
}

fn anchor_frame(anchor: &Anchor, table: &TableLayout) -> Result<AnchorFrame, String> {
    let [east, south] = match anchor {
        Anchor::District(name) => {
            let district = table
                .silhouettes
                .iter()
                .find(|row| row.district == name.as_str())
                .ok_or_else(|| format!("unknown district {name:?}"))?;
            let [east, south] = district.centre_m.map(|m| m as f32);
            let [half_width, half_depth] = district.size_m.map(|m| m as f32 * 0.5);
            let [bottom, top] = district.alt_m.map(|m| m as f32);
            return Ok(AnchorFrame {
                origin: Vec3::new(east, bottom, south),
                min: Vec3::new(east - half_width, bottom, south - half_depth),
                max: Vec3::new(east + half_width, top, south + half_depth),
            });
        }
        Anchor::Place(place) => table
            .places
            .iter()
            .find(|row| row.place == *place)
            .map(|row| row.centre_m.map(|m| m as f32))
            .ok_or_else(|| format!("unknown place {}", place.key()))?,
        Anchor::Window(index) => table
            .window_boxes
            .get(*index)
            .map(|centre| centre.map(|m| m as f32))
            .ok_or_else(|| format!("invalid window index {index}"))?,
        Anchor::Segment(index) => {
            let &[a, b] = table
                .stair_segments
                .get(*index)
                .ok_or_else(|| format!("invalid segment index {index}"))?;
            segment_pose(a, b).0
        }
        Anchor::Deck | Anchor::Underside => [0.0, 0.0],
    };
    let deck_top = table.deck.top_alt_m as f32;
    let slab_bottom = deck_top - table.deck.thickness_m as f32;
    let [half_width, half_depth] = table.deck.size_m.map(|m| m as f32 * 0.5);
    // Deck art may sit flush within the slab. Only Underside may extend below it.
    let (altitude, min_alt, max_alt) = if matches!(anchor, Anchor::Underside) {
        (slab_bottom, slab_bottom - UNDERSIDE_DEPTH_M, slab_bottom)
    } else {
        (deck_top, slab_bottom, f32::INFINITY)
    };
    Ok(AnchorFrame {
        origin: Vec3::new(east, altitude, south),
        min: Vec3::new(-half_width, min_alt, -half_depth),
        max: Vec3::new(half_width, max_alt, half_depth),
    })
}

fn to_world([east, south, up]: [f32; 3]) -> Vec3 {
    Vec3::new(east, up, south)
}

#[cfg(test)]
mod tests {
    use bevy::{
        camera::CameraProjection,
        prelude::{Dir3, PerspectiveProjection, Vec2},
        shape::{Aabb3d, RayCast3d},
    };

    use super::*;
    use crate::{
        camera::{FAR_M, STRATEGY_NEAR_M},
        home::layout::{builtin_table, parse_table, table_orbit},
    };

    const TABLE_RON: &str = include_str!("../../../../../data/home/table.ron");
    const BAY_ANCHOR: &str = "Place(WeighHouse)";
    const BAY_OFFSET: &str = "offset_m: (0, 0, 0)";

    #[test]
    fn table_art_resolves_the_pilots_without_a_game() {
        let table = builtin_table();
        let art = parse_table_art(TABLE_ART_RON, &table).unwrap();
        assert_eq!(art.modules[&ModuleId::HallBay].atlas, Atlas::Masonry);
        assert_eq!(art.modules[&ModuleId::Tank].atlas, Atlas::Metal);
        assert!(art.label_offsets_m.is_empty());
        assert_eq!(art.instances.len(), 2);

        let bay = &art.instances[0];
        assert!(matches!(&bay.anchor, Anchor::Place(Place::WeighHouse)));
        let bay_pose = resolve(bay, &table).unwrap();
        let [east, south] = table.place_box(Place::WeighHouse).centre_m;
        let deck_top = table.deck.top_alt_m as f32;
        assert_eq!(
            bay_pose.transform_point(to_world(bay.module.pivot_m)),
            Vec3::new(east as f32, deck_top, south as f32)
        );
        assert_eq!(
            bay_pose.transform_point(to_world(bay.module.bounds_m[0])).y,
            deck_top
        );

        let tank = &art.instances[1];
        assert!(matches!(&tank.anchor, Anchor::Underside));
        let tank_pose = resolve(tank, &table).unwrap();
        assert!(
            tank_pose
                .transform_point(to_world(tank.module.bounds_m[1]))
                .y
                < deck_top - table.deck.thickness_m as f32
        );
    }

    #[test]
    fn table_art_pilot_bounds_fit_the_m012_opening() {
        let table = builtin_table();
        let art = parse_table_art(TABLE_ART_RON, &table).unwrap();

        let orbit = table_orbit(&table);
        let camera_pose =
            Transform::from_translation(orbit.eye().into()).looking_at(orbit.focus.into(), Vec3::Y);
        let view_from_world = camera_pose.compute_affine().inverse();
        let viewport = Vec2::new(1920.0, 1080.0);
        let mut lens = PerspectiveProjection {
            near: STRATEGY_NEAR_M,
            far: FAR_M,
            ..Default::default()
        };
        lens.update(viewport.x, viewport.y);
        let clip_from_view = lens.get_clip_from_view();
        // Use the same three-percent inset as M012's near deck corners.
        let margin = viewport * 0.03;

        // Use the Table art plan's 40 px LOD scale as a floor on both axes.
        // The slab can mask projected tank geometry in this view.
        let min_size = Vec2::splat(40.0);
        for id in ["weigh_house_pilot", "hanging_tank_pilot"] {
            let instance = art
                .instances
                .iter()
                .find(|instance| instance.id == id)
                .unwrap_or_else(|| panic!("missing shipped placement {id}"));
            let pose = resolve(instance, &table).unwrap();
            let [min, max] = instance.module.bounds_m.map(to_world);
            let mut screen_min = Vec2::splat(f32::INFINITY);
            let mut screen_max = Vec2::splat(f32::NEG_INFINITY);
            for x in [min.x, max.x] {
                for y in [min.y, max.y] {
                    for z in [min.z, max.z] {
                        let point = pose.transform_point(Vec3::new(x, y, z));
                        let view = view_from_world.transform_point3(point);
                        assert!(
                            (lens.near..=lens.far).contains(&-view.z),
                            "{id} corner {point:?} clips at view depth {} m",
                            -view.z
                        );
                        let ndc = clip_from_view.project_point3(view);
                        let pixel = (Vec2::new(ndc.x, -ndc.y) + Vec2::ONE) * viewport * 0.5;
                        screen_min = screen_min.min(pixel);
                        screen_max = screen_max.max(pixel);
                    }
                }
            }
            assert!(
                screen_min.cmpge(margin).all() && screen_max.cmple(viewport - margin).all(),
                "{id} bounds {screen_min:?} to {screen_max:?} need {margin:?} px clearance"
            );
            let size = screen_max - screen_min;
            assert!(
                size.cmpge(min_size).all(),
                "{id} projects to {size:?} px and needs at least {min_size:?} px"
            );
        }
    }

    #[test]
    fn table_art_hanging_tank_clears_the_slab_in_the_m012_opening() {
        let table = builtin_table();
        let art = parse_table_art(TABLE_ART_RON, &table).unwrap();
        let tank = art
            .instances
            .iter()
            .find(|instance| instance.id == "hanging_tank_pilot")
            .expect("shipped hanging_tank_pilot placement");
        let pose = resolve(tank, &table).unwrap();
        let [min, max] = tank.module.bounds_m.map(to_world);
        // Sample the vertical centre line a quarter of the way up the tank.
        let mut sample = min.lerp(max, 0.5);
        sample.y = min.y + (max.y - min.y) * 0.25;

        let eye = Vec3::from_array(table_orbit(&table).eye());
        let [half_width, half_depth] = table.deck.size_m.map(|metres| metres as f32 * 0.5);
        let half_thickness = table.deck.thickness_m as f32 * 0.5;
        let slab = Aabb3d::new(
            Vec3::new(0.0, table.deck.top_alt_m as f32 - half_thickness, 0.0),
            Vec3::new(half_width, half_thickness, half_depth),
        );
        let slab_hit = |target: Vec3| {
            let (direction, length) = Dir3::new_and_length(target - eye).unwrap();
            RayCast3d::new(eye, direction, length)
                .aabb_intersection_at(&slab)
                .map(|distance| eye + *direction * distance)
        };

        let mut inboard_pose = pose;
        inboard_pose.translation.z -= half_depth;
        assert!(
            slab_hit(inboard_pose.transform_point(sample)).is_some(),
            "the slab should block the inboard tank control"
        );

        let target = pose.transform_point(sample);
        if let Some(hit) = slab_hit(target) {
            // A negative clearance places the underside crossing north of the south rim.
            let underside_t = (slab.min.y - eye.y) / (target.y - eye.y);
            let south_clearance_m = eye.lerp(target, underside_t).z - slab.max.z;
            panic!(
                "the sightline from {eye:?} to hanging_tank_pilot at {target:?} hits the slab \
                 at {hit:?} with {south_clearance_m:+.2} m south-rim clearance at the underside"
            );
        }
    }

    #[test]
    fn table_art_follows_a_moved_anchor_in_an_overridden_layout() {
        let original = builtin_table();
        let art = parse_table_art(TABLE_ART_RON, &original).unwrap();
        let [east, south] = original.place_box(Place::WeighHouse).centre_m;
        let moved = parse_table(&TABLE_RON.replacen(
            &format!("centre_m: ({east}, {south})"),
            &format!("centre_m: ({}, {})", east + 25, south - 15),
            1,
        ))
        .unwrap();
        let original_pose = resolve(&art.instances[0], &original).unwrap();
        let moved_pose = resolve(&art.instances[0], &moved).unwrap();
        assert_eq!(
            moved_pose.translation - original_pose.translation,
            Vec3::new(25.0, 0.0, -15.0)
        );
        let reparsed = parse_table_art(TABLE_ART_RON, &moved).unwrap();
        assert_eq!(resolve(&reparsed.instances[0], &moved).unwrap(), moved_pose);
    }

    #[test]
    fn table_art_uses_window_segment_and_district_origins() {
        let table = builtin_table();
        let ([mid_east, mid_south], _, _) =
            segment_pose(table.stair_segments[2][0], table.stair_segments[2][1]);
        let [window_east, window_south] = table.window_boxes[2];
        let district = &table.silhouettes[0];
        let [district_east, district_south] = district.centre_m;
        let top = table.deck.top_alt_m as f32;
        for (anchor, expected) in [
            (
                "Window(2)".to_owned(),
                Vec3::new(window_east as f32, top, window_south as f32),
            ),
            ("Segment(2)".to_owned(), Vec3::new(mid_east, top, mid_south)),
            (
                format!("District({:?})", district.district),
                Vec3::new(
                    district_east as f32,
                    district.alt_m[0] as f32,
                    district_south as f32,
                ),
            ),
        ] {
            let art = parse_table_art(&TABLE_ART_RON.replace(BAY_ANCHOR, &anchor), &table).unwrap();
            assert_eq!(
                resolve(&art.instances[0], &table).unwrap().translation,
                expected
            );
        }
    }

    #[test]
    fn table_art_rotates_clockwise_around_the_scaled_pivot() {
        let table = builtin_table();
        let text = TABLE_ART_RON
            .replacen("pivot_m: (0, 0, 0)", "pivot_m: (2, 3, 4)", 1)
            .replacen(BAY_OFFSET, "offset_m: (5, 6, 7)", 1)
            .replacen("yaw_deg: 0, scale: 1", "yaw_deg: 90, scale: 2", 1);
        let art = parse_table_art(&text, &table).unwrap();
        let bay = resolve(&art.instances[0], &table).unwrap();
        let [east, south] = table.place_box(Place::WeighHouse).centre_m;
        let target = Vec3::new(east as f32 + 5.0, 1607.0, south as f32 + 6.0);
        assert_eq!(bay.scale, Vec3::splat(2.0));
        assert!(
            bay.transform_point(Vec3::new(2.0, 4.0, 3.0))
                .distance(target)
                < 1e-4
        );
        assert!((bay.rotation * Vec3::NEG_Z).distance(Vec3::X) < 1e-6);
    }

    #[test]
    fn table_art_checks_the_rotated_footprint_instead_of_the_anchor_point() {
        let table = builtin_table();
        let south = table.deck.size_m[1] / 2 - 17;
        let at_rim = TABLE_ART_RON
            .replace(BAY_ANCHOR, "Deck")
            .replace(BAY_OFFSET, &format!("offset_m: (0, {south}, 0)"));
        parse_table_art(&at_rim, &table).unwrap();
        let turned = at_rim.replacen("yaw_deg: 0", "yaw_deg: 90", 1);
        assert_invalid(&turned, "instances[0]", "outside the deck");
    }

    #[test]
    fn table_art_tracks_the_slab_bottom_and_checks_underside_bounds() {
        let table = builtin_table();
        let art = parse_table_art(TABLE_ART_RON, &table).unwrap();
        let mut thicker = builtin_table();
        thicker.deck.thickness_m += 10;
        assert_eq!(
            resolve(&art.instances[1], &thicker).unwrap().translation.y,
            resolve(&art.instances[1], &table).unwrap().translation.y - 10.0,
        );

        for (original, replacement, reason) in [
            ("anchor: Underside", "anchor: Deck", "outside the deck"),
            ("380, -74", "380, -43", "outside the underside"),
            ("380, -74", "380, -221", "outside the underside"),
            ("380, -74", "390, -74", "outside the underside"),
        ] {
            let text = TABLE_ART_RON.replace(original, replacement);
            assert_invalid(&text, "instances[1]", reason);
        }
    }

    #[test]
    fn table_art_checks_the_district_footprint_and_altitude_band() {
        let text = TABLE_ART_RON.replace(BAY_ANCHOR, "District(\"bower\")");
        parse_table_art(&text, &builtin_table()).unwrap();
        for offset in ["offset_m: (0, 0, 100)", "offset_m: (0, 100, 0)"] {
            assert_invalid(
                &text.replace(BAY_OFFSET, offset),
                "instances[0]",
                "outside district bower",
            );
        }
    }

    #[test]
    fn table_art_rejects_bad_rows_with_diagnostics() {
        for (original, replacement, row, reason) in [
            ("id: tank", "id: hall_bay", "modules[1]", "duplicate"),
            ("-18, -15, 0", "18, -15, 0", "modules[0]", "bounds_m"),
            (
                "pivot_m: (0, 0, 0)",
                "pivot_m: (0, 0, 34)",
                "modules[0]",
                "pivot_m",
            ),
            (
                "hanging_tank_pilot",
                "weigh_house_pilot",
                "instances[1]",
                "duplicate",
            ),
            (
                "module: hall_bay",
                "module: window",
                "instances[0]",
                "missing module window",
            ),
            (
                BAY_ANCHOR,
                "Place(BenchHall(2))",
                "instances[0]",
                "unknown place bench_hall_3",
            ),
            (BAY_ANCHOR, "Window(40)", "instances[0]", "window index 40"),
            (
                BAY_ANCHOR,
                "Segment(12)",
                "instances[0]",
                "segment index 12",
            ),
            (
                BAY_ANCHOR,
                "District(\"unknown\")",
                "instances[0]",
                "unknown district",
            ),
            (
                BAY_OFFSET,
                "offset_m: (NaN, 0, 0)",
                "instances[0]",
                "offset_m",
            ),
            ("yaw_deg: 0", "yaw_deg: inf", "instances[0]", "yaw_deg"),
            ("scale: 1", "scale: 0", "instances[0]", "scale"),
            ("scale: 1", "scale: -1", "instances[0]", "scale"),
        ] {
            assert_invalid(
                &TABLE_ART_RON.replacen(original, replacement, 1),
                row,
                reason,
            );
        }
    }

    #[test]
    fn table_art_rejects_bad_ron_with_the_source_position() {
        for (text, reason) in [
            ("(pilots: [])".to_owned(), "pilots"),
            (TABLE_ART_RON.replacen("yaw_deg", "yaw", 1), "yaw"),
            (
                TABLE_ART_RON.replacen("module: hall_bay", "module: \"../hall_bay\"", 1),
                "(parse)",
            ),
            (
                TABLE_ART_RON.replacen("module: hall_bay", "module: spaceship", 1),
                "spaceship",
            ),
        ] {
            let error = parse_table_art(&text, &builtin_table()).unwrap_err();
            assert!(matches!(&error, ArtError::Parse(error) if error.span.start.line > 0));
            let message = error.to_string();
            assert!(message.starts_with("table_art.ron: (parse):"), "{message}");
            assert!(message.contains(reason), "{message}");
        }
    }

    #[test]
    fn table_art_accepts_at_most_one_finite_label_offset_per_existing_place() {
        let text = TABLE_ART_RON.replacen(
            "    instances:",
            "    label_offsets: [(place: WeighHouse, offset_m: (1, 2, 3))],\n    instances:",
            1,
        );
        let art = parse_table_art(&text, &builtin_table()).unwrap();
        assert_eq!(art.label_offsets_m[&Place::WeighHouse], [1.0, 2.0, 3.0]);
        let duplicate = text.replace(
            "(place: WeighHouse, offset_m: (1, 2, 3))",
            "(place: WeighHouse, offset_m: (1, 2, 3)), (place: WeighHouse, offset_m: (0, 0, 0))",
        );
        assert_invalid(&duplicate, "label_offsets[1]", "duplicate");
        assert_invalid(
            &text.replace("place: WeighHouse", "place: Plot(2)"),
            "label_offsets[0]",
            "unknown place",
        );
        assert_invalid(
            &text.replace("(1, 2, 3)", "(1, 2, NaN)"),
            "label_offsets[0]",
            "offset_m",
        );
    }

    fn assert_invalid(text: &str, row: &str, reason: &str) {
        let error = parse_table_art(text, &builtin_table())
            .unwrap_err()
            .to_string();
        assert!(
            error.starts_with(&format!("table_art.ron: {row} ")),
            "{error}"
        );
        assert!(error.contains(reason), "{error}");
    }
}
