//! Island geometry and the map's sections and parts, derived from the map data.

use crate::{
    AnchorId, BridgeId, BuildingId, CELL_LEN, Cell, CellRect, Half, IslandId, IslandKind,
    LEN_PER_M, Layer, Len, LipId, Lp, MilliHp, OutcropId, PillarId, Pos2, Seat, SectionId,
    SectionRole, SocketId, Speed, VeinId,
    body::Body,
    data::{BridgeRules, BuildingKind, DataError, GameData, IslandData, MAP_FILE, MapData},
    decimetres,
    grid::{Grid, snap_inside, snap_rect},
    hp, isqrt, metres,
};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Island {
    pub id: IslandId,
    pub name: String,
    pub kind: IslandKind,
    pub centre: Pos2,
    pub size: Pos2,
    pub deck_alt: Len,
    pub cols: u16,
    pub rows: u16,
    pub home_of: Option<Seat>,
    pub sections: [SectionId; 2],
    pub owner: Option<Seat>,
    pub flooded: bool,
    pub sealed: bool,
    /// Consecutive flooded ticks, the count of the swallow rule.
    pub flooded_ticks: u32,
    pub swallowed: bool,
}

/// One half of an island: the unit that falls.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Section {
    pub id: SectionId,
    pub island: IslandId,
    pub half: Half,
    pub role: SectionRole,
    pub cells: CellRect,
    pub state: SectionState,
    /// Refused for good by the route guard.
    pub fall_refused: bool,
    /// Who is paid when it falls.
    pub countdown_by: Option<Seat>,
}

/// `Gone` is bookkeeping for "removed"; the spec's three states are the first three.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SectionState {
    Stable,
    Countdown { ticks_left: u16 },
    Falling { alt: Len, speed: Speed },
    Gone,
}

impl Section {
    pub fn attached(&self) -> bool {
        matches!(
            self.state,
            SectionState::Stable | SectionState::Countdown { .. }
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Anchor {
    pub id: AnchorId,
    pub island: IslandId,
    pub section: SectionId,
    /// Island-local, the listed position.
    pub pos: Pos2,
    pub lp: Lp,
    pub base_pylon_hp: MilliHp,
    pub pylon: Body,
    pub core: Body,
    /// 2 x 2 cells on the deck and, for the Core, the Underside.
    pub pylon_cells: CellRect,
    pub core_cells: CellRect,
    pub holder: Option<Seat>,
}

impl Anchor {
    pub fn online(&self, sections: &[Section]) -> bool {
        self.pylon.alive() && self.core.alive() && sections[usize::from(self.section.0)].attached()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Pillar {
    pub id: PillarId,
    pub island: IslandId,
    pub section: SectionId,
    pub pos: Pos2,
    pub cells: CellRect,
    pub body: Body,
    pub targetable: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Vein {
    pub id: VeinId,
    pub island: IslandId,
    pub section: SectionId,
    pub pos: Pos2,
    pub cells: CellRect,
    pub refinery: Option<BuildingId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Socket {
    pub id: SocketId,
    pub island: IslandId,
    pub section: SectionId,
    pub pos: Pos2,
    pub cell: Cell,
    pub bridge: Option<BridgeId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Lip {
    pub id: LipId,
    pub island: IslandId,
    pub section: SectionId,
    pub pos: Pos2,
    pub cell: Cell,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Outcrop {
    pub id: OutcropId,
    pub island: IslandId,
    pub cells: CellRect,
}

/// Two sockets a bridge can join. `a < b`; `length` is horizontal.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SocketPair {
    pub a: SocketId,
    pub b: SocketId,
    pub length: Len,
}

pub(crate) fn build_islands(map: &MapData) -> Vec<Island> {
    map.islands
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let id = u8::try_from(index).expect("validated island count");
            let size = Pos2 {
                x: metres(i64::from(row.size_m.0)),
                y: metres(i64::from(row.size_m.1)),
            };
            Island {
                id: IslandId(id),
                name: row.name.clone(),
                kind: row.kind,
                centre: Pos2 {
                    x: metres(i64::from(row.centre_m.0)),
                    y: metres(i64::from(row.centre_m.1)),
                },
                size,
                deck_alt: metres(i64::from(row.deck_m)),
                cols: u16::try_from(size.x / CELL_LEN).expect("validated grid width"),
                rows: u16::try_from(size.y / CELL_LEN).expect("validated grid height"),
                home_of: row.home_of,
                sections: [SectionId(id * 2), SectionId(id * 2 + 1)],
                owner: row.home_of,
                flooded: false,
                sealed: false,
                flooded_ticks: 0,
                swallowed: false,
            }
        })
        .collect()
}

/// Every pair of sockets on two different islands that is inside the bridge limits (L3994),
/// sorted by `(a, b)` with `a < b`. The list is computed from the socket table, not authored.
pub fn bridge_pairs(
    islands: &[Island],
    sockets: &[Socket],
    bridge: &BridgeRules,
) -> Vec<SocketPair> {
    let max_span = metres(bridge.max_span_m.into());
    let max_span2 = i128::from(max_span).pow(2);
    let max_rise = metres(bridge.max_rise_m.into());
    let map_pos = |socket: &Socket| {
        let island = &islands[usize::from(socket.island.0)];
        (
            Pos2 {
                x: island.centre.x + socket.pos.x,
                y: island.centre.y + socket.pos.y,
            },
            island.deck_alt,
        )
    };
    let mut pairs = Vec::new();
    for (index, a) in sockets.iter().enumerate() {
        for b in &sockets[index + 1..] {
            if a.island == b.island {
                continue;
            }
            let ((pos_a, alt_a), (pos_b, alt_b)) = (map_pos(a), map_pos(b));
            let dx = i128::from(pos_a.x) - i128::from(pos_b.x);
            let dy = i128::from(pos_a.y) - i128::from(pos_b.y);
            let dist2 = dx * dx + dy * dy;
            if dist2 > max_span2 || (alt_a - alt_b).abs() > max_rise {
                continue;
            }
            let Ok(dist2) = u64::try_from(dist2) else {
                continue;
            };
            let length = Len::try_from(isqrt(dist2)).expect("the root of a u64 fits in Len");
            pairs.push(SocketPair {
                a: a.id,
                b: b.id,
                length,
            });
        }
    }
    pairs
}

/// A pair is usable while the sections under both sockets stand, whether or not a bridge is on it.
pub fn pair_usable(pair: &SocketPair, sockets: &[Socket], sections: &[Section]) -> bool {
    [pair.a, pair.b].into_iter().all(|id| {
        let socket = &sockets[usize::from(id.0)];
        sections[usize::from(socket.section.0)].attached()
    })
}

const DECK: usize = Layer::Deck as usize;
const UNDERSIDE: usize = Layer::Underside as usize;

/// Which section a cell is on. The middle row of an odd-height island is north (L3991).
pub fn section_of(island: &Island, cell: Cell) -> SectionId {
    let north_rows = island.rows.div_ceil(2);
    island.sections[usize::from(cell.row >= north_rows)]
}

/// Everything `Sim::new` takes from the map data: the layout of every island and the grids with
/// the blockers of its Pylons, outcrops, Gravity Cores and pillars.
pub(crate) struct StaticMap {
    pub islands: Vec<Island>,
    pub sections: Vec<Section>,
    pub anchors: Vec<Anchor>,
    pub pillars: Vec<Pillar>,
    pub veins: Vec<Vein>,
    pub sockets: Vec<Socket>,
    pub lips: Vec<Lip>,
    pub outcrops: Vec<Outcrop>,
    pub grids: Vec<[Grid; 2]>,
}

pub(crate) fn build(data: &GameData) -> Result<StaticMap, DataError> {
    let (refinery_cols, refinery_rows) = data.building(BuildingKind::Refinery).size_m;
    let refinery = (cells_across(refinery_cols), cells_across(refinery_rows));
    let mut map = StaticMap {
        islands: build_islands(&data.map),
        sections: Vec::new(),
        anchors: Vec::new(),
        pillars: Vec::new(),
        veins: Vec::new(),
        sockets: Vec::new(),
        lips: Vec::new(),
        outcrops: Vec::new(),
        grids: Vec::new(),
    };
    for (index, row) in data.map.islands.iter().enumerate() {
        let island = map.islands[index].clone();
        let mut grids = [
            Grid::new(island.cols, island.rows),
            Grid::new(island.cols, island.rows),
        ];
        map.add_sections(&island);
        map.add_anchors(&island, row, &mut grids);
        map.add_pillars(&island, row, &mut grids);
        map.add_veins(&island, row, &grids, refinery)?;
        map.add_sockets(&island, row, &grids);
        map.add_lips(&island, row, &grids);
        map.add_outcrops(&island, row, &mut grids);
        map.grids.push(grids);
    }
    Ok(map)
}

fn cells_across(size_m: i32) -> u16 {
    u16::try_from(i64::from(size_m) / (CELL_LEN / LEN_PER_M)).expect("validated building size")
}

fn next_id(len: usize) -> u8 {
    u8::try_from(len).expect("validated map item count")
}

/// The island-local position, deck cell and section of a map point already checked by `parse_map`.
fn locate(island: &Island, deck: &Grid, at_dm: (i32, i32)) -> (Pos2, Cell, SectionId) {
    let pos = Pos2 {
        x: decimetres(at_dm.0.into()),
        y: decimetres(at_dm.1.into()),
    };
    let cell = deck
        .cell_at(pos)
        .expect("a validated position is on the deck");
    (pos, cell, section_of(island, cell))
}

impl StaticMap {
    fn add_sections(&mut self, island: &Island) {
        let north_rows = island.rows.div_ceil(2);
        let flagship = island.kind == IslandKind::Flagship;
        let halves = [
            (Half::North, 0..north_rows, SectionRole::Keel),
            (Half::South, north_rows..island.rows, SectionRole::Outer),
        ];
        for (half, rows, flagship_role) in halves {
            self.sections.push(Section {
                id: island.sections[half as usize],
                island: island.id,
                half,
                role: if flagship {
                    flagship_role
                } else {
                    SectionRole::Plain
                },
                cells: CellRect {
                    min: Cell {
                        col: 0,
                        row: rows.start,
                    },
                    cols: island.cols,
                    rows: rows.end - rows.start,
                },
                state: SectionState::Stable,
                fall_refused: false,
                countdown_by: None,
            });
        }
    }

    fn add_anchors(&mut self, island: &Island, row: &IslandData, grids: &mut [Grid; 2]) {
        for anchor in &row.anchors {
            let (pos, _, section) = locate(island, &grids[DECK], anchor.at_dm);
            // The Pylon stands on the deck and its Gravity Core directly below it.
            let cells = snap_rect(&grids[DECK], pos, 2, 2);
            grids[DECK].set_blocked(cells, true);
            grids[UNDERSIDE].set_blocked(cells, true);
            self.anchors.push(Anchor {
                id: AnchorId(next_id(self.anchors.len())),
                island: island.id,
                section,
                pos,
                lp: anchor.lp,
                base_pylon_hp: hp(anchor.pylon_hp.into()),
                pylon: Body::new(hp(anchor.pylon_hp.into()), true),
                core: Body::new(hp(anchor.core_hp.into()), true),
                pylon_cells: cells,
                core_cells: cells,
                // A flagship's anchors start held by its seat; the rest wait to be captured.
                holder: island.home_of,
            });
        }
    }

    fn add_pillars(&mut self, island: &Island, row: &IslandData, grids: &mut [Grid; 2]) {
        for pillar in &row.pillars {
            let (pos, _, section) = locate(island, &grids[DECK], pillar.at_dm);
            let cells = snap_rect(&grids[DECK], pos, 2, 2);
            grids[UNDERSIDE].set_blocked(cells, true);
            self.pillars.push(Pillar {
                id: PillarId(next_id(self.pillars.len())),
                island: island.id,
                section,
                pos,
                cells,
                body: Body::new(hp(pillar.hp.into()), true),
                targetable: pillar.targetable,
            });
        }
    }

    fn add_veins(
        &mut self,
        island: &Island,
        row: &IslandData,
        grids: &[Grid; 2],
        refinery: (u16, u16),
    ) -> Result<(), DataError> {
        for (index, vein) in row.veins.iter().enumerate() {
            let (pos, _, section) = locate(island, &grids[DECK], vein.at_dm);
            let error = |reason| {
                DataError::new(
                    MAP_FILE,
                    format!(
                        "{:?}: veins[{index}]: Refinery footprint {reason}",
                        island.name
                    ),
                )
            };
            let cells = snap_inside(&grids[DECK], pos, refinery.0, refinery.1)
                .ok_or_else(|| error("is not inside the deck"))?;
            let last_cell = Cell {
                row: cells.min.row + cells.rows - 1,
                ..cells.min
            };
            if section_of(island, cells.min) != section || section_of(island, last_cell) != section
            {
                return Err(error("straddles the break line"));
            }
            self.veins.push(Vein {
                id: VeinId(next_id(self.veins.len())),
                island: island.id,
                section,
                pos,
                cells,
                refinery: None,
            });
        }
        Ok(())
    }

    fn add_sockets(&mut self, island: &Island, row: &IslandData, grids: &[Grid; 2]) {
        for socket in &row.sockets {
            let (pos, cell, section) = locate(island, &grids[DECK], socket.at_dm);
            self.sockets.push(Socket {
                id: SocketId(next_id(self.sockets.len())),
                island: island.id,
                section,
                pos,
                cell,
                bridge: None,
            });
        }
    }

    fn add_lips(&mut self, island: &Island, row: &IslandData, grids: &[Grid; 2]) {
        for lip in &row.lips {
            let (pos, cell, section) = locate(island, &grids[DECK], lip.at_dm);
            self.lips.push(Lip {
                id: LipId(next_id(self.lips.len())),
                island: island.id,
                section,
                pos,
                cell,
            });
        }
    }

    fn add_outcrops(&mut self, island: &Island, row: &IslandData, grids: &mut [Grid; 2]) {
        for outcrop in &row.outcrops {
            let (pos, _, _) = locate(island, &grids[DECK], outcrop.centre_dm);
            let (cols, rows) = outcrop.size_cells;
            let cells = snap_rect(&grids[DECK], pos, cols, rows);
            grids[DECK].set_blocked(cells, true);
            self.outcrops.push(Outcrop {
                id: OutcropId(next_id(self.outcrops.len())),
                island: island.id,
                cells,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LEN_PER_DM, Layer, data::GameData, hp, testkit::sim, trace::Scenario};

    const fn cell(col: u16, row: u16) -> Cell {
        Cell { col, row }
    }

    const fn rect(col: u16, row: u16, cols: u16, rows: u16) -> CellRect {
        CellRect {
            min: cell(col, row),
            cols,
            rows,
        }
    }

    #[test]
    fn the_seven_islands_come_from_the_table() {
        let islands = build_islands(&GameData::builtin().map);
        let stillhold = &islands[0];
        assert_eq!(
            (stillhold.centre, stillhold.size, stillhold.deck_alt),
            (
                Pos2 {
                    x: metres(-600),
                    y: 0
                },
                Pos2 {
                    x: metres(260),
                    y: metres(260)
                },
                metres(460),
            )
        );
        assert_eq!(
            (stillhold.cols, stillhold.rows, stillhold.home_of),
            (130, 130, Some(Seat::West))
        );
        assert_eq!(
            islands
                .iter()
                .map(|island| (island.cols, island.rows))
                .collect::<Vec<_>>(),
            [
                (130, 130),
                (75, 75),
                (30, 30),
                (30, 30),
                (75, 75),
                (130, 130),
                (75, 75)
            ]
        );
        assert_eq!(islands[6].id, IslandId(6));
        assert_eq!(islands[6].sections, [SectionId(12), SectionId(13)]);
        assert_eq!(islands[6].name, "The Sink");
    }

    #[test] // AC10: an odd count centres on the nearest cell centre
    fn an_outcrop_snaps_per_axis() {
        let s = sim(Scenario::default());
        // Stillhold (118, -15)
        assert_eq!(s.outcrops()[0].cells, rect(123, 55, 2, 5));
        // Bellwether (-63, -15)
        assert_eq!(s.outcrops()[2].cells, rect(5, 28, 2, 5));
        // The Sink (-67, -63)
        assert_eq!(s.outcrops()[16].cells, rect(2, 5, 5, 2));
    }

    #[test] // AC11
    fn a_point_on_the_deck_edge_takes_the_edge_cell_and_a_boundary_point_the_cell_nearer_the_centre()
     {
        let s = sim(Scenario::default());
        assert_eq!(s.sockets()[0].cell, cell(129, 57)); // Stillhold (130, -15)
        assert_eq!(s.sockets()[2].cell, cell(0, 30)); // Bellwether (-75, -15): y is a cell boundary
        assert_eq!(s.sockets()[3].cell, cell(0, 44)); // Bellwether (-75, 15)
        assert_eq!(s.sockets()[10].cell, cell(22, 29)); // Vigil (15, 30)
        assert_eq!(s.lips()[15].cell, cell(24, 29)); // Vigil (20, 30): 5 m from that socket, another cell (C12)
        assert_eq!(s.lips()[32].cell, cell(15, 0)); // The Sink (-45, -75)
    }

    #[test] // Req 30, Req 33
    fn every_island_has_a_north_and_a_south_section_and_a_plateaus_middle_row_is_north() {
        let s = sim(Scenario::default());
        assert_eq!(s.sections().len(), 14);
        let sink = &s.islands()[6];
        assert_eq!(s.sections()[12].cells, rect(0, 0, 75, 38));
        assert_eq!(s.sections()[13].cells, rect(0, 38, 75, 37));
        assert_eq!(section_of(sink, cell(10, 37)), SectionId(12));
        assert_eq!(section_of(sink, cell(10, 38)), SectionId(13));
        assert_eq!(
            (
                s.sections()[0].role,
                s.sections()[1].role,
                s.sections()[2].role
            ),
            (SectionRole::Keel, SectionRole::Outer, SectionRole::Plain)
        );
        assert!(
            s.sections()
                .iter()
                .all(|x| x.state == SectionState::Stable && !x.fall_refused)
        );
    }

    #[test] // Req 35, L3987: both Sink sockets north; Spire south-edge sockets south
    fn items_are_on_the_section_their_cell_row_gives() {
        let s = sim(Scenario::default());
        assert_eq!(
            (s.sockets()[22].section, s.sockets()[23].section),
            (SectionId(12), SectionId(12))
        );
        assert_eq!(
            (s.sockets()[10].section, s.sockets()[15].section),
            (SectionId(5), SectionId(7))
        );
        assert_eq!(
            (
                s.anchors()[6].section,
                s.anchors()[14].section,
                s.anchors()[15].section
            ),
            (SectionId(4), SectionId(12), SectionId(13))
        );
        assert_eq!(
            (s.pillars()[10].section, s.pillars()[11].section),
            (SectionId(5), SectionId(5))
        );
        assert_eq!(s.veins()[18].section, SectionId(13)); // The Sink's south vein (0, 55)
        assert_eq!(s.veins()[6].section, SectionId(3)); // Bellwether's south vein
    }

    #[test] // Req 41, Req 88
    fn bodies_carry_the_tables_hit_points_and_every_one_is_capped() {
        let s = sim(Scenario::default());
        let a = s.anchors();
        // Stillhold Keel
        assert_eq!(
            (a[0].lp, a[0].pylon.max_hp, a[0].core.max_hp),
            (180, hp(1500), hp(2400))
        );
        // Stillhold Outer
        assert_eq!((a[2].lp, a[2].core.max_hp), (180, hp(1600)));
        // Lowbell
        assert_eq!((a[10].lp, a[10].pylon.max_hp), (150, hp(1200)));
        assert_eq!(
            (a[4].lp, a[4].pylon.max_hp, a[4].core.max_hp),
            (150, hp(1200), hp(1600))
        );
        assert!(
            a.iter()
                .all(|x| x.pylon.capped && x.core.capped && x.pylon.hp == x.pylon.max_hp)
        );
        assert!(
            s.pillars()
                .iter()
                .all(|p| p.body.capped && p.body.max_hp == hp(1600))
        );
        assert_eq!(s.pillars().iter().filter(|p| !p.targetable).count(), 8);
    }

    #[test] // architecture 3.5, 3.12
    fn flagship_anchors_start_held_and_every_anchor_starts_online() {
        let s = sim(Scenario::default());
        assert!(
            s.anchors()[..4]
                .iter()
                .all(|a| a.holder == Some(Seat::West))
        );
        assert!(
            s.anchors()[10..14]
                .iter()
                .all(|a| a.holder == Some(Seat::East))
        );
        assert!(
            s.anchors()[4..10]
                .iter()
                .chain(&s.anchors()[14..])
                .all(|a| a.holder.is_none())
        );
        assert!(s.anchors().iter().all(|a| a.online(s.sections())));
    }

    #[test] // Req 33, Req 38, Req 40
    fn pylons_and_outcrops_block_deck_cells_and_cores_and_pillars_block_underside_cells() {
        let s = sim(Scenario::default());
        let (deck, under) = (
            s.grid(IslandId(1), Layer::Deck),
            s.grid(IslandId(1), Layer::Underside),
        );
        assert_eq!((under.cols(), under.rows()), (deck.cols(), deck.rows()));
        assert!(!deck.walkable(cell(36, 18)) && !under.walkable(cell(18, 18)));
        assert!(!under.walkable(cell(37, 19))); // the Core under the north Pylon
        assert!(deck.walkable(cell(18, 18))); // a pillar does not block the deck
        assert!(!deck.walkable(cell(5, 28)) && under.walkable(cell(5, 28))); // an outcrop is deck only
        assert!(!s.grid(IslandId(0), Layer::Underside).walkable(cell(14, 32))); // a flagship pillar still blocks
        assert!(deck.walkable(s.sockets()[2].cell) && deck.walkable(s.lips()[8].cell));
    }

    #[test] // Req 36, L3994
    fn cinder_strait_has_exactly_26_pairs() {
        let s = sim(Scenario::default());
        let ids: Vec<(u8, u8)> = s.bridge_pairs().iter().map(|p| (p.a.0, p.b.0)).collect();
        assert_eq!(
            ids,
            [
                (0, 2),
                (0, 3),
                (1, 2),
                (1, 3), // Stillhold - Bellwether
                (4, 6),
                (4, 7),
                (5, 6),
                (5, 7), // Bellwether - Vigil
                (8, 11),
                (8, 12),
                (9, 11),
                (9, 12),
                (9, 15), // Vigil - Torch, and Vigil's south-east to Torch's south edge
                (9, 22),
                (10, 12),
                (10, 22), // Vigil - The Sink; Vigil's south edge to Torch's south-west
                (12, 23),
                (13, 16),
                (13, 17),
                (14, 16),
                (14, 17), // Torch - The Sink; Torch - Gallow
                (15, 23),
                (18, 20),
                (18, 21),
                (19, 20),
                (19, 21), // Torch - The Sink; Gallow - Lowbell
            ]
        );
    }

    #[test] // L3994: 104, 108.2, 100, 116.0 and 119.9 m
    fn pair_lengths_are_the_specs() {
        let s = sim(Scenario::default());
        let length = |a, b| {
            s.bridge_pairs()
                .iter()
                .find(|p| (p.a.0, p.b.0) == (a, b))
                .unwrap()
                .length
        };
        assert_eq!(length(0, 2), metres(104));
        assert_eq!(length(0, 3) / LEN_PER_DM, 1_082);
        assert_eq!(length(10, 22), metres(100));
        assert_eq!(length(9, 22) / LEN_PER_DM, 1_159); // 115.97 m, the spec's 116.0
        assert_eq!(length(9, 15) / LEN_PER_DM, 1_199);
    }

    #[test] // the limits bind: The Sink is 80 m below Bellwether, Stillhold 80 m above Vigil
    fn no_pair_is_longer_than_120_m_or_steeper_than_40_m() {
        let s = sim(Scenario::default());
        assert!(s.bridge_pairs().iter().all(|p| p.length <= metres(120)));
        let alt = |id: SocketId| {
            s.islands()[usize::from(s.sockets()[usize::from(id.0)].island.0)].deck_alt
        };
        assert!(
            s.bridge_pairs()
                .iter()
                .all(|p| (alt(p.a) - alt(p.b)).abs() <= metres(40))
        );
    }

    #[test]
    fn a_bridge_distance_beyond_i64_squared_is_out_of_range() {
        let mut data = GameData::builtin();
        data.map.islands[0].centre_m.0 = -400_000;
        let map = build(&data).unwrap();
        let pairs = bridge_pairs(&map.islands, &map.sockets, &data.balance.bridge);
        assert_eq!(pairs.len(), 22);
        assert!(pairs.iter().all(|pair| pair.a.0 >= 2 && pair.b.0 >= 2));
    }

    #[test] // Req 36
    fn a_pair_is_usable_while_both_sections_stand() {
        let s = sim(Scenario::default());
        let mut sections = s.sections().to_vec();
        let pair = s.bridge_pairs()[0]; // sockets 0 and 2: sections 0 and 2
        assert!(pair_usable(&pair, s.sockets(), &sections));
        sections[2].state = SectionState::Countdown { ticks_left: 10 };
        assert!(pair_usable(&pair, s.sockets(), &sections)); // attached while it counts down
        sections[2].state = SectionState::Falling { alt: 0, speed: 0 };
        assert!(!pair_usable(&pair, s.sockets(), &sections));
    }

    #[test] // a vein blocks nothing until a Refinery stands on it (AC14); its cells are the Refinery's
    fn a_veins_cells_are_the_refinery_footprint() {
        let s = sim(Scenario::default());
        // Stillhold (-100, -100): 5 x 5 cells; the tie between two cell centres goes toward the middle
        assert_eq!(s.veins()[0].cells, rect(13, 13, 5, 5));
        assert!(s.veins().iter().all(|v| v.refinery.is_none()));
        assert!(s.grid(IslandId(0), Layer::Deck).walkable(cell(14, 14)));
    }

    #[test]
    fn a_vein_whose_refinery_straddles_the_break_line_names_the_file_and_field() {
        let mut data = GameData::builtin();
        data.map.islands[2].veins[0].at_dm = (0, 30);
        let error = build(&data)
            .err()
            .expect("a straddling footprint was accepted");
        assert_eq!(error.file, MAP_FILE);
        assert!(error.message.contains("Vigil"), "{error}");
        assert!(error.message.contains("veins[0]"), "{error}");
        assert!(error.message.contains("break line"), "{error}");
    }
}
