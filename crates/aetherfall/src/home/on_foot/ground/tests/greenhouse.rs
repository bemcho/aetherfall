//! A made-up greenhouse: glass at its east and west ends and behind, open to the south.

use super::*;

const FILE: &str = "greenhouse.solid";
const HALF_WIDE: f32 = 6.;
pub(in super::super::super) const HALF_DEEP: f32 = 5.;
const HIGH: f32 = 6.;
/// It stands over the border of two cells.
const PLOT: Vec3 = Vec3::new(30., 0., 14.);
/// South of its open side.
const BEFORE_IT: Vec3 = Vec3::new(30., 0., 26.);
/// Its house reaches a cell that the other one reaches too.
const OTHER_PLOT: Vec3 = Vec3::new(48., 0., 14.);

pub(super) fn list() -> String {
    "4d".repeat(32)
}

fn walls() -> Vec<Face> {
    let corner = Vec3::new(-HALF_WIDE, 0., -HALF_DEEP);
    let mut faces = wall(corner, Vec3::X * (2. * HALF_WIDE / 30.), HIGH);
    faces.extend(wall(corner, Vec3::Z * (2. * HALF_DEEP / 30.), HIGH));
    faces.extend(wall(
        corner.with_x(HALF_WIDE),
        Vec3::Z * (2. * HALF_DEEP / 30.),
        HIGH,
    ));
    faces
}

/// Writes the greenhouse's file into a baked city and names it in the index, as the baker does.
pub(in super::super::super) fn add_greenhouse(scratch: &Scratch) {
    let faces = walls();
    let bytes = packed_apart(&faces);
    fs::write(scratch.0.join(FILE), &bytes).unwrap();
    change_index(scratch, |index| {
        index["greenhouse"] = json!({
            "file": FILE, "triangles": faces.len(), "bytes": bytes.len(), "sha256": sum(&bytes),
            "list_sha256": list(), "low": [-HALF_WIDE, 0., -HALF_DEEP], "high": [HALF_WIDE, HIGH, HALF_DEEP],
        });
    });
}

fn country_with_a_greenhouse(test: &str) -> (Scratch, Ground) {
    let scratch = baked(test, &open_country());
    add_greenhouse(&scratch);
    let ground = open(&scratch.0).unwrap();
    (scratch, ground)
}

fn stops_a_body(ground: &Ground) -> bool {
    let beside = PLOT - Vec3::X * (HALF_WIDE + 2.);
    ground.step(beside, Vec2::X * 3., BODY, LIMITS).blocked
}

#[test]
fn a_greenhouse_is_no_stone_before_it_is_built() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-unbuilt");
    settle(&mut ground, BEFORE_IT);

    assert!(!stops_a_body(&ground));
}

#[test]
fn a_built_greenhouse_is_walked_into_as_one_mesh_with_the_ground() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-walked");
    ground.show_houses_on(vec![PLOT]);
    settle(&mut ground, BEFORE_IT);
    let mut stone = open_country();
    stone.extend(
        walls()
            .iter()
            .map(|face| face.map(|at| on_the_grid(at) + PLOT)),
    );
    let whole = SolidMesh::new(&stone).unwrap();

    let end = walk_alike(
        &ground,
        &whole,
        BEFORE_IT,
        &[
            // In by the open side, along the glass behind over the cells' border, against its end.
            (Vec2::NEG_Y * RUN, 30),
            (Vec2::new(RUN, -0.2), 20),
            (Vec2::new(-RUN, 0.), 30),
        ],
    );

    assert!(stops_a_body(&ground));
    let inner_west = PLOT.x - HALF_WIDE + BODY.radius_m;
    assert!((end.x - inner_west).abs() < 0.02, "{end}");
}

#[test]
fn the_ground_carries_the_walker_while_a_greenhouse_rises_beside_them() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-rises");
    settle(&mut ground, BEFORE_IT);

    ground.show_houses_on(vec![PLOT]);
    ground.hold_around(BEFORE_IT, Vec2::ZERO);

    assert_eq!(ground.state_at(BEFORE_IT), GroundState::Held);
    assert!(
        !ground.is_held_at(&[BEFORE_IT]),
        "nobody starts in old stone"
    );
    settle(&mut ground, BEFORE_IT);
    assert!(stops_a_body(&ground) && ground.is_held_at(&[BEFORE_IT]));
}

#[test]
fn a_greenhouse_does_not_rise_round_the_walker() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-round");
    let in_its_wall = PLOT - Vec3::X * HALF_WIDE;
    settle(&mut ground, in_its_wall);

    ground.show_houses_on(vec![PLOT]);
    settle(&mut ground, in_its_wall);
    assert!(ground.is_clear(in_its_wall, BODY));

    settle(&mut ground, BEFORE_IT);
    assert!(stops_a_body(&ground));
    settle(&mut ground, PLOT);
    assert!(stops_a_body(&ground), "it stays once the walker is in it");
}

#[test]
fn a_greenhouse_that_is_gone_stops_nobody() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-gone");
    ground.show_houses_on(vec![PLOT]);
    settle(&mut ground, BEFORE_IT);

    ground.show_houses_on(Vec::new());
    settle(&mut ground, BEFORE_IT);

    assert!(!stops_a_body(&ground));
}

#[test]
fn only_the_cells_that_a_greenhouse_reaches_are_read_again() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-reads");
    settle(&mut ground, BEFORE_IT);

    ground.show_houses_on(vec![PLOT]);
    let mut reads = settle(&mut ground, BEFORE_IT);
    reads.sort_unstable();

    assert_eq!(reads, [HOME_TILE, EAST_TILE]);
}

#[test]
fn an_index_with_an_impossible_greenhouse_is_refused() {
    let (scratch, _) = country_with_a_greenhouse("greenhouse-box");
    change_index(&scratch, |index| {
        index["greenhouse"]["high"] = json!([-7., 6., 5.]);
    });

    assert!(matches!(open(&scratch.0), Err(GroundError::DamagedIndex)));
}

#[test]
fn a_house_waits_if_the_walker_got_into_its_way_while_it_was_read() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-late");
    let in_its_wall = PLOT - Vec3::X * HALF_WIDE;
    settle(&mut ground, BEFORE_IT);

    ground.show_houses_on(vec![PLOT]);
    hold_until(&mut ground, BEFORE_IT, Vec2::ZERO, |ground| {
        ground.staged.len() == 1
    });
    settle(&mut ground, in_its_wall);
    assert!(ground.is_clear(in_its_wall, BODY));

    settle(&mut ground, BEFORE_IT);
    assert!(stops_a_body(&ground));
}

#[test]
fn a_house_comes_into_all_its_cells_in_one_picture() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-at-once");
    settle(&mut ground, BEFORE_IT);
    let holds = |ground: &Ground, tile| !ground.held[&tile].houses.is_empty();
    let before = FREED_OFF_THE_PICTURE.get();

    ground.show_houses_on(vec![PLOT]);
    hold_until(&mut ground, BEFORE_IT, Vec2::ZERO, |ground| {
        assert_eq!(holds(ground, HOME_TILE), holds(ground, EAST_TILE));
        holds(ground, HOME_TILE)
    });

    assert!(ground.staged.is_empty());
    assert_eq!(FREED_OFF_THE_PICTURE.get() - before, 2, "the old stone");
}

#[test]
fn a_house_that_goes_stays_solid_while_the_walker_is_in_it() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-goes-late");
    ground.show_houses_on(vec![PLOT]);
    settle(&mut ground, BEFORE_IT);

    ground.show_houses_on(Vec::new());
    settle(&mut ground, PLOT);
    assert!(stops_a_body(&ground));

    settle(&mut ground, BEFORE_IT);
    assert!(!stops_a_body(&ground));
}

#[test]
fn a_greenhouse_keeps_its_floor_until_the_whole_body_is_clear() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-reach");
    ground.show_houses_on(vec![PLOT]);
    settle(&mut ground, BEFORE_IT);
    ground.show_houses_on(Vec::new());

    let beside = |gap| PLOT - Vec3::X * (HALF_WIDE + gap);
    // The usual border still protects an upright walker. Only the longer
    // body keeps the house solid past that border.
    assert_eq!(ground.houses_round(beside(1.9), BODY.radius_m), [PLOT]);
    assert!(ground.houses_round(beside(2.1), BODY.radius_m).is_empty());
    assert_eq!(ground.houses_round(beside(3.5), 3.6), [PLOT]);
    assert!(ground.houses_round(beside(3.7), 3.6).is_empty());
}

#[test]
fn a_walker_far_below_a_plot_does_not_keep_its_house_waiting() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-below");
    let below = PLOT - Vec3::Y * 20.;
    settle(&mut ground, below);

    ground.show_houses_on(vec![PLOT]);
    settle(&mut ground, below);

    assert!(stops_a_body(&ground));
}

#[test]
fn a_house_that_goes_while_it_is_read_never_comes() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-changed");
    settle(&mut ground, BEFORE_IT);

    ground.show_houses_on(vec![PLOT]);
    ground.hold_around(BEFORE_IT, Vec2::ZERO);
    ground.show_houses_on(Vec::new());
    hold_until(&mut ground, BEFORE_IT, Vec2::ZERO, |ground| {
        assert!(!stops_a_body(ground));
        ground.coming.is_none()
    });

    assert!(ground.is_held_at(&[BEFORE_IT]));
}

#[test]
fn both_plots_have_their_house_in_whatever_order_the_world_names_them() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-two");
    ground.show_houses_on(vec![PLOT, OTHER_PLOT]);
    settle(&mut ground, BEFORE_IT);
    let wests = [PLOT, OTHER_PLOT].map(|plot| plot - Vec3::X * HALF_WIDE);
    assert!(wests.iter().all(|&wall| !ground.is_clear(wall, BODY)));

    ground.show_houses_on(vec![OTHER_PLOT, PLOT]);

    assert_eq!(settle(&mut ground, BEFORE_IT), []);
    assert!(ground.is_held_at(&[at(40., 16.)]));
}

#[test]
fn a_walk_can_begin_behind_a_house_only_once_its_stone_is_known() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-sight");
    let over_its_floor = PLOT + Vec3::Y;
    assert!(!ground.is_in_a_house(over_its_floor));

    ground.show_houses_on(vec![PLOT]);

    assert!(ground.is_in_a_house(over_its_floor));
    assert!(!ground.is_in_a_house(PLOT + Vec3::Y * (HIGH + 1.)));
}

#[test]
fn the_city_is_walked_without_a_greenhouse_that_cannot_be_read() {
    let (scratch, mut ground) = country_with_a_greenhouse("greenhouse-damaged");
    fs::write(scratch.0.join(FILE), b"other").unwrap();
    ground.show_houses_on(vec![PLOT]);

    settle(&mut ground, BEFORE_IT);

    assert_eq!(ground.state_at(BEFORE_IT), GroundState::Held);
    assert!(ground.is_held_at(&[BEFORE_IT]) && !stops_a_body(&ground));
}

#[test]
fn another_house_than_the_drawn_one_stops_nobody() {
    let (scratch, _) = country_with_a_greenhouse("greenhouse-other");
    change_index(&scratch, |index| {
        index["greenhouse"]["list_sha256"] = json!("5e".repeat(32));
    });
    let mut ground = open(&scratch.0).unwrap();
    ground.show_houses_on(vec![PLOT]);

    settle(&mut ground, BEFORE_IT);

    assert!(ground.is_held_at(&[BEFORE_IT]) && !stops_a_body(&ground));
}

#[test]
fn a_house_does_not_rise_into_a_body_beside_its_wall() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-beside");
    let beside = PLOT - Vec3::X * (HALF_WIDE + BODY.radius_m / 2.);
    settle(&mut ground, beside);

    ground.show_houses_on(vec![PLOT]);
    settle(&mut ground, beside);

    assert!(ground.is_clear(beside, BODY));
}

#[test]
fn a_house_waits_while_the_other_one_comes() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-one-waits");
    let in_the_first = PLOT - Vec3::X * 3.;
    settle(&mut ground, in_the_first);

    ground.show_houses_on(vec![PLOT, OTHER_PLOT]);
    settle(&mut ground, in_the_first);

    assert!(!ground.is_clear(OTHER_PLOT + Vec3::X * HALF_WIDE, BODY));
    assert!(ground.is_clear(PLOT - Vec3::X * HALF_WIDE, BODY));
}

#[test]
fn a_house_comes_into_kept_cells_that_are_no_longer_read_ahead() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-kept");
    let two_cells_on = at(70., 16.);
    settle(&mut ground, BEFORE_IT);
    settle(&mut ground, two_cells_on);

    ground.show_houses_on(vec![PLOT]);
    settle(&mut ground, two_cells_on);

    for tile in [HOME_TILE, EAST_TILE] {
        assert_eq!(ground.held[&tile].houses, [PLOT], "{tile:?}");
    }
}

#[test]
fn a_new_cell_that_was_read_before_a_house_came_gets_it_too() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-stale");
    ground.coming = Some(ground.read_off_the_picture(HOME_TILE, &[]));
    ground.show_houses_on(vec![PLOT]);
    ground.change_houses(&[PLOT]);

    settle(&mut ground, BEFORE_IT);

    assert!(stops_a_body(&ground));
}

#[test]
fn a_cell_that_cannot_be_read_again_does_not_keep_the_house_from_the_others() {
    let (scratch, mut ground) = country_with_a_greenhouse("greenhouse-failed-cell");
    settle(&mut ground, BEFORE_IT);
    fs::write(scratch.0.join("1_0.solid"), b"other").unwrap();

    ground.show_houses_on(vec![PLOT]);
    settle(&mut ground, BEFORE_IT);

    assert_eq!(ground.held[&HOME_TILE].houses, [PLOT]);
    assert_eq!(ground.state_at(at(40., 16.)), GroundState::Held);
}

#[test]
fn the_stone_of_a_house_is_read_only_once() {
    let (scratch, mut ground) = country_with_a_greenhouse("greenhouse-kept-stone");
    ground.show_houses_on(vec![PLOT]);
    settle(&mut ground, BEFORE_IT);
    fs::remove_file(scratch.0.join(FILE)).unwrap();

    ground.show_houses_on(vec![PLOT, OTHER_PLOT]);
    settle(&mut ground, BEFORE_IT);

    assert!(!ground.is_clear(OTHER_PLOT + Vec3::X * HALF_WIDE, BODY));
}

#[test]
fn leaving_the_walk_in_the_middle_of_a_change_frees_all_its_stone() {
    let (_scratch, mut ground) = country_with_a_greenhouse("greenhouse-leaving");
    settle(&mut ground, BEFORE_IT);
    ground.show_houses_on(vec![PLOT]);
    hold_until(&mut ground, BEFORE_IT, Vec2::ZERO, |ground| {
        ground.staged.len() == 1
    });
    let all = ground.held.len() + 1 + usize::from(ground.coming.is_some());
    let before = FREED_OFF_THE_PICTURE.get();

    drop(ground);

    assert_eq!(FREED_OFF_THE_PICTURE.get() - before, all);
}

const REAL_PLOTS: [Vec3; 2] = [Vec3::new(-309., 1.62, -241.), Vec3::new(-251., 1.6, -241.)];

fn installed_ground() -> Ground {
    let folder = PathBuf::from(
        std::env::var_os("AETHERFALL_WALK_CELLS").expect("AETHERFALL_WALK_CELLS names the cells"),
    );
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    block_on(Ground::open(folder, CityPins::installed(), 0.)).unwrap()
}

/// A house waits for feet near it, and hands hold far above the feet. So nobody may hang over ground
/// that lies lower than the house waits for: it would come round their hands.
#[test]
#[ignore = "needs the installed city's cells, baked with its greenhouse"]
fn beside_both_real_plots_no_ground_lies_too_low_for_the_house_to_wait() {
    let mut ground = installed_ground();
    let waits_for = ground.border_units.max(BODY.radius_m);
    for plot in REAL_PLOTS {
        settle(&mut ground, plot);
        let house = ground.greenhouse.as_ref().expect("a greenhouse");
        let floors = floors_beside(&ground, house, plot, waits_for);
        let heights = floors.iter().flatten().map(|at| at.y - plot.y);
        println!(
            "{plot}: {} places from {:?} to {:?}",
            floors.len(),
            heights.clone().min_by(f32::total_cmp),
            heights.max_by(f32::total_cmp)
        );
        assert!(floors.len() > 1000, "{plot}: only {} places", floors.len());
        let is_waited_for =
            |floor: &Option<Vec3>| floor.is_some_and(|at| house.is_within(plot, at, waits_for));
        let too_low = floors
            .iter()
            .filter(|floor| !is_waited_for(floor))
            .collect::<Vec<_>>();
        assert!(too_low.is_empty(), "{plot}: {too_low:?}");
    }
}

/// The floor at each half unit so near the house that it waits there for somebody at the Plot's height.
fn floors_beside(
    ground: &Ground,
    house: &Greenhouse,
    plot: Vec3,
    waits_for: f32,
) -> Vec<Option<Vec3>> {
    const WIDEST: i16 = 60;
    (-WIDEST..=WIDEST)
        .flat_map(|east| {
            (-WIDEST..=WIDEST).map(move |south| [east, south].map(|n| f32::from(n) * 0.5))
        })
        .map(|[east, south]| plot + Vec3::new(east, 0., south))
        .filter(|&at| house.is_within(plot, at, waits_for))
        .map(|at| {
            ground
                .floor(at, 2., 80.)
                .map(|(height, _)| at.with_y(height))
        })
        .collect()
}

#[test]
#[ignore = "needs the installed city's cells, baked with its greenhouse"]
fn both_real_houses_are_entered_by_their_open_side_and_have_walls() {
    let mut ground = installed_ground();
    ground.show_houses_on(REAL_PLOTS.to_vec());
    for plot in REAL_PLOTS {
        settle(&mut ground, plot + Vec3::Z * 10.);
        let [west, east] = [-1., 1.].map(|side| {
            let street = plot + Vec3::new(side * 3., 0., 10.);
            let (floor, _) = ground.floor(street, 2., 2.).unwrap();
            let reached = places_reached_in(&ground, plot, street.with_y(floor));
            println!("in on side {side}");
            print_plan(plot, &reached);
            reached
        });
        let is_on_the_upper_beds = |at: &Vec3| at.y > plot.y + 2.5 && at.z < plot.z - 2.;
        for reached in [&west, &east] {
            assert!(reached.iter().any(is_on_the_upper_beds), "no way up");
        }
        let reached = [west, east].concat();
        for (way, near) in [(Vec2::X, 9.), (Vec2::NEG_X, 9.), (Vec2::NEG_Y, 3.5)] {
            let is_near_the_wall =
                |at: &&Vec3| at.z < plot.z + 4. && (**at - plot).xz().dot(way) > near;
            let by_the_wall: Vec<_> = reached.iter().filter(is_near_the_wall).collect();
            assert!(!by_the_wall.is_empty(), "{way}");
            for &from in by_the_wall {
                let off = walk(&ground, from, way * RUN, 8) - plot;
                assert!(
                    off.x.abs() < 11.6 && off.z > -5.6,
                    "out at {off} from {from}"
                );
            }
        }
    }
}

/// Every place between the house's end walls that a walker gets to from the street, going in on that
/// side of the front's middle column where `street` lies.
fn places_reached_in(ground: &Ground, plot: Vec3, street: Vec3) -> Vec<Vec3> {
    const STRIDE: f32 = 0.25;
    let place = |at: Vec3| ((at - plot) / STRIDE).round().as_ivec3();
    let mut seen = BTreeSet::from([place(street).to_array()]);
    let mut reached = vec![street];
    let mut next = 0;
    while let Some(&from) = reached.get(next) {
        next += 1;
        for eighth in 0..8_u8 {
            let way = Vec2::from_angle(f32::from(eighth) * FRAC_PI_4) * STRIDE;
            let at = ground.step(from, way, BODY, LIMITS).feet;
            let off = at - plot;
            let is_in = off.z < 4.9;
            let is_on_its_side = off.x * (street - plot).x > 0.;
            let is_in_front_or_in = off.x.abs() < 11. && off.z < 10.5 && (is_in || is_on_its_side);
            if is_in_front_or_in && seen.insert(place(at).to_array()) {
                reached.push(at);
            }
        }
    }
    reached
}

/// The highest floor reached in each square of one unit, in whole units over the plot.
fn print_plan(plot: Vec3, reached: &[Vec3]) {
    println!("{plot}: {} places", reached.len());
    for south in -6..=10_i8 {
        let row: String = (-11..=11_i8)
            .map(|east| {
                let square = Vec2::new(east.into(), south.into());
                reached
                    .iter()
                    .filter(|&&at| (at - plot).xz().round() == square)
                    .map(|at| at.y - plot.y)
                    .reduce(f32::max)
                    .map_or("  .".into(), |up| format!("{up:3.0}"))
            })
            .collect();
        println!("{south:4} {row}");
    }
}
