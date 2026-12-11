//! Island geometry derived from the map's file order and measurements.

use crate::{CELL_LEN, IslandId, IslandKind, Len, Pos2, Seat, SectionId, data::MapData, metres};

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
}

#[cfg_attr(not(test), expect(dead_code, reason = "first used by Task 7"))]
pub(crate) fn build_islands(map: &MapData) -> Vec<Island> {
    map.islands
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let north = u8::try_from(index * 2).expect("validated section count");
            let size = Pos2 {
                x: metres(i64::from(row.size_m.0)),
                y: metres(i64::from(row.size_m.1)),
            };
            Island {
                id: IslandId(north / 2),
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
                sections: [SectionId(north), SectionId(north + 1)],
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
