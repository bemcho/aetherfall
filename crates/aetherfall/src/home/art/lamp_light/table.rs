//! The kinds of lamp of `data/home/lamp_light.ron`.

use std::{f32::consts::PI, fmt};

use bevy::prelude::*;
use serde::Deserialize;

use super::lamps::{Flame, LampNode};

pub(super) const LAMPS_RON: &str = include_str!("../../../../../../data/home/lamp_light.ron");

/// What one unit of a kind's colour is in the map, in candela.
pub(super) const CANDELA_PER_UNIT: f32 = 1024.0;
const LARGEST_HALF: f32 = 65_504.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LampFile {
    lamps: Vec<LampRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LampRow {
    node: String,
    flame: (f32, f32, f32),
    colour: (f32, f32, f32),
    strength: f32,
    reach_m: f32,
    above_m: f32,
}

/// Why the table of the lamps cannot be used.
#[derive(Debug)]
pub(super) enum LampTableError {
    Syntax(ron::error::SpannedError),
    NoLamps,
    UnnamedNode,
    NotFinite { node: String },
    NotPositive { node: String },
    TooStrong { node: String },
    Overlapping { node: String, other: String },
}

impl fmt::Display for LampTableError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("lamp_light.ron: ")?;
        match self {
            Self::Syntax(error) => write!(formatter, "{error}"),
            Self::NoLamps => formatter.write_str("no lamp is named"),
            Self::UnnamedNode => formatter.write_str("a lamp has an empty node name"),
            Self::NotFinite { node } => {
                write!(formatter, "{node:?} has a number that is not finite")
            }
            Self::NotPositive { node } => write!(
                formatter,
                "{node:?} needs a colour, strength, reach_m and above_m above zero"
            ),
            Self::TooStrong { node } => write!(formatter, "{node:?} is too strong for the map"),
            Self::Overlapping { node, other } => {
                write!(formatter, "{other:?} begins with {node:?}")
            }
        }
    }
}

impl std::error::Error for LampTableError {}

/// One kind of lamp.
#[derive(Debug)]
pub(super) struct LampKind {
    /// How the name of its node begins.
    pub(super) node: String,
    pub(super) flame: Vec3,
    /// Colour times strength, in the map's units.
    pub(super) light: Vec3,
    pub(super) reach_m: f32,
    pub(super) above_m: f32,
}

impl LampKind {
    fn checked(row: LampRow) -> Result<Self, LampTableError> {
        let node = row.node;
        if node.is_empty() {
            return Err(LampTableError::UnnamedNode);
        }
        let (flame, colour) = (Vec3::from(row.flame), Vec3::from(row.colour));
        let amounts = [row.strength, row.reach_m, row.above_m];
        if !(flame.is_finite() && colour.is_finite() && amounts.iter().all(|one| one.is_finite())) {
            return Err(LampTableError::NotFinite { node });
        }
        if colour.min_element() <= 0.0 || amounts.iter().any(|&one| one <= 0.0) {
            return Err(LampTableError::NotPositive { node });
        }
        // A point light's lumens over the whole sphere are its candela.
        let light = colour * (row.strength / (4.0 * PI) / CANDELA_PER_UNIT);
        if light.max_element() > LARGEST_HALF {
            return Err(LampTableError::TooStrong { node });
        }
        Ok(Self {
            node,
            flame,
            light,
            reach_m: row.reach_m,
            above_m: row.above_m,
        })
    }
}

/// The kinds of lamp of `data/home/lamp_light.ron`.
#[derive(Resource, Debug)]
pub(super) struct LampTable {
    pub(super) kinds: Vec<LampKind>,
}

impl LampTable {
    pub(super) fn parse(text: &str) -> Result<Self, LampTableError> {
        let file: LampFile = ron::from_str(text).map_err(LampTableError::Syntax)?;
        if file.lamps.is_empty() {
            return Err(LampTableError::NoLamps);
        }
        let kinds = file
            .lamps
            .into_iter()
            .map(LampKind::checked)
            .collect::<Result<Vec<_>, _>>()?;
        check_names_apart(&kinds)?;
        Ok(Self { kinds })
    }

    /// The kind of the lamp that a node called `name` is: the kind's `node` and then a number.
    pub(super) fn kind_of(&self, name: &str) -> Option<usize> {
        self.kinds
            .iter()
            .position(|kind| name.strip_prefix(&kind.node).is_some_and(is_number))
    }

    /// Where the lamps' lights stand, in an order that depends on nothing but themselves.
    pub(super) fn flames<'a>(
        &self,
        lamps: impl Iterator<Item = (&'a LampNode, &'a GlobalTransform)>,
    ) -> Vec<Flame> {
        let mut flames: Vec<Flame> = lamps
            .map(|(&LampNode(kind), node)| Flame {
                at: node.transform_point(self.kinds[kind].flame),
                kind,
            })
            .collect();
        flames.sort_by(Flame::order);
        flames
    }
}

/// No name may begin another, so that a node is one kind only.
fn check_names_apart(kinds: &[LampKind]) -> Result<(), LampTableError> {
    for (index, kind) in kinds.iter().enumerate() {
        let others = kinds
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != index);
        for (_, other) in others {
            if other.node.starts_with(&kind.node) {
                return Err(LampTableError::Overlapping {
                    node: kind.node.clone(),
                    other: other.node.clone(),
                });
            }
        }
    }
    Ok(())
}

fn is_number(rest: &str) -> bool {
    !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit())
}
