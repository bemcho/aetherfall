//! Island geometry and the map's sections and parts, derived from the map data.

use crate::{
    AnchorId, BridgeId, BuildingId, CELL_LEN, Cell, CellRect, Half, IslandId, IslandKind, Len,
    LipId, Lp, MilliHp, OutcropId, PillarId, Pos2, Seat, SectionId, SectionRole, SocketId, Speed,
    VeinId, body::Body, data::MapData, metres,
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

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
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

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::GameData;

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
}
