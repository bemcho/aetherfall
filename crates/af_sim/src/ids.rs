//! Identifiers and grid coordinates shared by simulation rules and command text.

use serde::{Deserialize, Serialize};

macro_rules! ids {
    ($repr:ty: $($name:ident),+ $(,)?) => {
        $(
            #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
            #[serde(transparent)]
            pub struct $name(pub $repr);
        )+
    };
}

ids!(u8: IslandId, SectionId, AnchorId, PillarId, VeinId, SocketId, LipId, OutcropId, UnitTypeId);
ids!(u32: SquadId, BuildingId, BridgeId);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Seat {
    West,
    East,
}

impl Seat {
    /// West, then East: the order of every per-seat array.
    pub const BOTH: [Seat; 2] = [Seat::West, Seat::East];

    pub fn other(self) -> Seat {
        match self {
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::West => 0,
            Self::East => 1,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Faction {
    Ironcrown,
    Tidewardens,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Layer {
    Deck,
    Underside,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Half {
    North,
    South,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum IslandKind {
    Flagship,
    Plateau,
    Spire,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum SectionRole {
    Keel,
    Outer,
    Plain,
}

/// Ordered by column, then row. Use `Grid::index` for cell-index tie-breaks.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct Cell {
    pub col: u16,
    pub row: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct CellRect {
    pub min: Cell,
    pub cols: u16,
    pub rows: u16,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seats_and_ids_behave() {
        assert_eq!(
            (Seat::West.other(), Seat::West.index(), Seat::East.index()),
            (Seat::East, 0, 1)
        );
        assert_eq!(Seat::East.other(), Seat::West);
        assert!(SquadId(2) > SquadId(1));
        assert_eq!(ron::to_string(&IslandId(6)).unwrap(), "6");
        assert_eq!(ron::from_str::<IslandId>("6").unwrap(), IslandId(6));
        assert_eq!(
            ron::from_str::<Cell>("(col: 64, row: 64)").unwrap(),
            Cell { col: 64, row: 64 }
        );
    }
}
