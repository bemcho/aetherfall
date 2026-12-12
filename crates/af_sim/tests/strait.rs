//! The Cinder Strait table checked against the layout rules of design volume 1, 12.3.

use af_sim::{
    IslandKind,
    data::{GameData, IslandData},
};

fn island(name: &str) -> IslandData {
    let data = GameData::builtin();
    data.map
        .islands
        .into_iter()
        .find(|island| island.name == name)
        .unwrap_or_else(|| panic!("no island named {name}"))
}

#[test] // Req 27, architecture 4.3
fn the_table_has_the_counted_totals() {
    let m = GameData::builtin().map;
    let sum = |f: fn(&IslandData) -> usize| m.islands.iter().map(f).sum::<usize>();
    assert_eq!(m.islands.len(), 7);
    assert_eq!(sum(|i| i.anchors.len()), 16);
    assert_eq!(sum(|i| i.pillars.len()), 28);
    assert_eq!(
        sum(|i| i.pillars.iter().filter(|p| !p.targetable).count()),
        8
    );
    assert_eq!(sum(|i| i.veins.len()), 19);
    assert_eq!(sum(|i| i.sockets.len()), 24);
    assert_eq!(sum(|i| i.lips.len()), 36);
    assert_eq!(sum(|i| i.outcrops.len()), 18);
}

#[test] // Req 31, L3989; Req 41, L3923; Req 88, L3470
fn flagship_anchors_are_at_65_65_and_stillholds_are_reinforced() {
    for (name, lp, pylon) in [("Stillhold", 180, 1500), ("Lowbell", 150, 1200)] {
        let at: Vec<_> = island(name)
            .anchors
            .iter()
            .map(|a| (a.at_dm, a.lp, a.pylon_hp, a.core_hp))
            .collect();
        assert_eq!(
            at,
            [
                ((-650, -650), lp, pylon, 2400),
                ((650, -650), lp, pylon, 2400),
                ((-650, 650), lp, pylon, 1600),
                ((650, 650), lp, pylon, 1600)
            ]
        );
    }
}

#[test] // Req 31
fn a_plateau_has_a_pylon_at_each_section_centre_and_a_spire_one_on_its_north_section() {
    for name in ["Bellwether", "Gallow", "The Sink"] {
        let at: Vec<_> = island(name)
            .anchors
            .iter()
            .map(|a| (a.at_dm, a.lp, a.pylon_hp, a.core_hp))
            .collect();
        assert_eq!(
            at,
            [((0, -375), 150, 1200, 1600), ((0, 375), 150, 1200, 1600)]
        );
    }
    for name in ["Vigil", "Torch"] {
        assert_eq!(
            island(name)
                .anchors
                .iter()
                .map(|a| a.at_dm)
                .collect::<Vec<_>>(),
            [(0, -150)]
        );
    }
}

#[test] // Req 32, L3990
fn pillars_are_at_the_quarter_points_and_flagship_pillars_at_100_65() {
    let at = |name| {
        island(name)
            .pillars
            .iter()
            .map(|p| p.at_dm)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        at("Stillhold"),
        [(-1000, -650), (1000, -650), (-1000, 650), (1000, 650)]
    );
    assert_eq!(
        at("Bellwether"),
        [(-375, -375), (375, -375), (-375, 375), (375, 375)]
    );
    assert_eq!(
        at("Vigil"),
        [(-150, -150), (150, -150), (-150, 150), (150, 150)]
    );
    assert!(GameData::builtin().map.islands.iter().all(|i| {
        i.pillars
            .iter()
            .all(|p| p.hp == 1600 && p.targetable == (i.kind != IslandKind::Flagship))
    }));
}

#[test] // Req 34, L3992
fn veins_follow_the_vein_rule() {
    let at = |name| {
        island(name)
            .veins
            .iter()
            .map(|p| p.at_dm)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        at("Lowbell"),
        [(-1000, -1000), (1000, -1000), (-1000, 1000), (1000, 1000)]
    );
    assert_eq!(at("The Sink"), [(-500, -550), (500, -550), (0, 550)]);
    assert_eq!(at("Torch"), [(0, 200)]);
}

#[test] // Req 35, L3993
fn sockets_follow_the_socket_rule() {
    let at = |name| {
        island(name)
            .sockets
            .iter()
            .map(|p| p.at_dm)
            .collect::<Vec<_>>()
    };
    assert_eq!(at("Stillhold"), [(1300, -150), (1300, 150)]);
    assert_eq!(at("Lowbell"), [(-1300, -150), (-1300, 150)]);
    assert_eq!(
        at("Gallow"),
        [(-750, -150), (-750, 150), (750, -150), (750, 150)]
    );
    assert_eq!(
        at("Vigil"),
        [
            (-300, -150),
            (-300, 150),
            (300, -150),
            (300, 150),
            (150, 300)
        ]
    );
    assert_eq!(
        at("Torch"),
        [
            (-300, -150),
            (-300, 150),
            (300, -150),
            (300, 150),
            (-150, 300)
        ]
    );
    assert_eq!(at("The Sink"), [(-670, -750), (670, -750)]);
}

#[test] // Req 37, L3995
fn lip_points_follow_the_lip_rule() {
    let at = |name| {
        island(name)
            .lips
            .iter()
            .map(|p| p.at_dm)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        at("Stillhold"),
        [
            (-1200, -1300),
            (1200, -1300),
            (-1300, -650),
            (1300, -650),
            (-1200, 1300),
            (1200, 1300),
            (-1300, 650),
            (1300, 650)
        ]
    );
    assert_eq!(
        at("Bellwether"),
        [(-650, -750), (650, -750), (-650, 750), (650, 750)]
    );
    assert_eq!(
        at("Vigil"),
        [(-200, -300), (200, -300), (-200, 300), (200, 300)]
    );
    assert_eq!(
        at("The Sink"),
        [(-450, -750), (450, -750), (-650, 750), (650, 750)]
    );
}

#[test] // Req 38, L3996
fn outcrops_sit_12_m_inboard_of_their_sockets_with_the_long_side_facing_them() {
    let at = |name| {
        island(name)
            .outcrops
            .iter()
            .map(|o| (o.centre_dm, o.size_cells))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        at("Stillhold"),
        [((1180, -150), (2, 5)), ((1180, 150), (2, 5))]
    );
    assert_eq!(
        at("Bellwether"),
        [
            ((-630, -150), (2, 5)),
            ((-630, 150), (2, 5)),
            ((630, -150), (2, 5)),
            ((630, 150), (2, 5))
        ]
    );
    // north-west and south-east
    assert_eq!(at("Vigil"), [((-180, -150), (2, 5)), ((180, 150), (2, 5))]);
    // north-east and south-west
    assert_eq!(at("Torch"), [((180, -150), (2, 5)), ((-180, 150), (2, 5))]);
    assert_eq!(
        at("The Sink"),
        [((-670, -630), (5, 2)), ((670, -630), (5, 2))]
    );
}

/// Everything about an island that a mirror image keeps, with each item list as a sorted set
/// of positions whose x is multiplied by `x_sign`. `with_values` adds the Pylon values and the
/// deck altitude, which differ between the two flagships.
fn signature(row: &IslandData, x_sign: i32, with_values: bool) -> String {
    fn sorted<T: Ord>(mut items: Vec<T>) -> Vec<T> {
        items.sort_unstable();
        items
    }
    let at = |(x, y): (i32, i32)| (x * x_sign, y);
    let anchors = sorted(
        (row.anchors.iter())
            .map(|a| (at(a.at_dm), a.core_hp))
            .collect(),
    );
    let pillars = sorted(
        (row.pillars.iter())
            .map(|p| (at(p.at_dm), p.hp, p.targetable))
            .collect(),
    );
    let veins = sorted(row.veins.iter().map(|p| at(p.at_dm)).collect());
    let sockets = sorted(row.sockets.iter().map(|p| at(p.at_dm)).collect());
    let lips = sorted(row.lips.iter().map(|p| at(p.at_dm)).collect());
    let outcrops = sorted(
        (row.outcrops.iter())
            .map(|o| (at(o.centre_dm), o.size_cells))
            .collect(),
    );
    let values = if with_values {
        let pylons: Vec<_> = row.anchors.iter().map(|a| (a.lp, a.pylon_hp)).collect();
        format!("{pylons:?} {}", row.deck_m)
    } else {
        String::new()
    };
    format!(
        "{:?} {:?} {} {anchors:?} {pillars:?} {veins:?} {sockets:?} {lips:?} {outcrops:?} {:?} {values}",
        row.kind,
        row.size_m,
        row.centre_m.1,
        row.command_core_dm.map(at),
    )
}

#[test] // Req 27, L3967
fn the_map_mirrors_across_x_0_except_flagship_altitudes_and_factions() {
    // lp, pylon_hp, deck_m and faction are left out of the comparison for the flagship pair only.
    let pairs = [
        ("Stillhold", "Lowbell"),
        ("Bellwether", "Gallow"),
        ("Vigil", "Torch"),
        ("The Sink", "The Sink"),
    ];
    for (west, east) in pairs {
        let (west, east) = (island(west), island(east));
        assert_eq!(west.centre_m.0, -east.centre_m.0, "{}", west.name);
        let same_values = west.kind != IslandKind::Flagship;
        assert_eq!(
            signature(&west, -1, same_values),
            signature(&east, 1, same_values)
        );
        if same_values {
            assert_eq!(west.faction, east.faction);
        }
    }
}

#[test] // Req 30, L3988
fn each_flagship_has_its_command_core_at_the_keel_centre() {
    assert_eq!(island("Stillhold").command_core_dm, Some((0, -650)));
    assert_eq!(island("Lowbell").command_core_dm, Some((0, -650)));
    assert!(island("Bellwether").command_core_dm.is_none());
}
