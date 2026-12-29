//! The private Tidewarden uses Roadside's original metre conversion and bone axes.
//! Keep all 19 links separate. Bind frames come from the supplied skin.
use gt_ragdoll::{JointLimit, PartKind, PartShape, RagdollBody, RagdollPart};

/// The surveyor's crouched walk reaches 2.34 rad at the knee in the supplied clip.
/// The corresponding limit on Roadside's passive body was 1.65 rad.
pub(super) const KNEE: JointLimit = JointLimit::Hinge {
    min: -0.07,
    max: 2.54,
};
pub(super) const ELBOW: JointLimit = JointLimit::Hinge {
    min: -2.50,
    max: 0.06,
};
pub(super) const HIP: JointLimit = JointLimit::Ball {
    swing: 1.88,
    twist: 0.45,
};

pub(super) fn tidewarden() -> RagdollBody {
    use PartKind::{Arm, Head, Leg};
    let mut body = RagdollBody::humanoid();
    let mut pieces = std::mem::take(&mut body.parts);
    // Keep the template's pelvis, back and chest. Add the neck and collarbones between
    // them and the head / upper arms. The existing parts are reordered by bone.
    for i in [3, 5, 8, 9, 12, 15, 18] {
        let (kind, center, shape, swing, twist) = match i {
            3 => (
                Head,
                [0., 0.024, 0.],
                PartShape::Sphere { radius: 0.032 },
                0.38,
                0.36,
            ),
            5 | 9 => (
                Arm,
                [0., 0.056, 0.],
                PartShape::Capsule {
                    radius: 0.032,
                    length: 0.112,
                },
                0.38,
                0.31,
            ),
            8 | 12 => (
                Arm,
                [0., 0.033, 0.],
                PartShape::Box {
                    size: [0.046, 0.084, 0.049],
                },
                0.85,
                0.60,
            ),
            // These feet run along local +Y and slope down. Their low corner is
            // 8.3 model centimetres beneath the ankle in the actual bind pose.
            _ => (
                Leg,
                [0., 0.042, 0.014],
                PartShape::Capsule {
                    radius: 0.028,
                    length: 0.138,
                },
                0.68,
                0.44,
            ),
        };
        pieces.push(RagdollPart {
            bone: i,
            parent: None,
            center,
            shape,
            kind,
            limit: JointLimit::Ball { swing, twist },
        });
    }
    pieces.sort_by_key(|part| part.bone);
    for (i, p) in pieces.iter_mut().enumerate() {
        p.parent = match i {
            0 => None,
            5 | 9 => Some(2),
            13 | 16 => Some(0),
            _ => Some(i - 1),
        };
        p.limit = match i {
            4 => JointLimit::Ball {
                swing: 0.45,
                twist: 0.46,
            },
            7 | 11 => ELBOW,
            13 | 16 => HIP,
            14 | 17 => KNEE,
            _ => p.limit,
        };
    }
    body.parts = pieces;
    body
}

/// Indices in the template's resolved bone order, left side first. Actors
/// sharing a topology can have different lengths and bind axes. Only these
/// profiles know the extra links of the full shoulder and spinal chains.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub chest: Option<usize>,
    pub neck: Option<usize>,
    pub head: usize,
    pub arms: [[usize; 3]; 2],
    pub legs: [[usize; 3]; 2],
}

impl Layout {
    pub const COMPACT: Self = Self {
        chest: None,
        neck: None,
        head: 2,
        arms: [[3, 4, 5], [6, 7, 8]],
        legs: [[9, 10, 11], [12, 13, 14]],
    };
    pub const FULL: Self = Self {
        chest: Some(2),
        neck: Some(3),
        head: 4,
        arms: [[6, 7, 8], [10, 11, 12]],
        legs: [[13, 14, 15], [16, 17, 18]],
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    Pelvis,
    Spine,
    Chest,
    Neck,
    Head,
    Collar,
    UpperArm,
    Forearm,
    Hand,
    Thigh,
    Shin,
    Boot,
}

impl Role {
    pub fn from_name(name: &str) -> Self {
        match name.split('.').next().unwrap() {
            "Hips" | "hips" => Self::Pelvis,
            "Spine" | "spine" => Self::Spine,
            "chest" => Self::Chest,
            "neck" => Self::Neck,
            "Head" | "head" => Self::Head,
            "shoulder" => Self::Collar,
            "Arm" | "upper_arm" => Self::UpperArm,
            "Forearm" | "forearm" => Self::Forearm,
            "Hand" | "hand" => Self::Hand,
            "Thigh" | "thigh" => Self::Thigh,
            "Shin" | "shin" => Self::Shin,
            "Foot" | "foot" => Self::Boot,
            _ => unreachable!("no physical bone for {name}"),
        }
    }

    pub fn mass_share(self, split_torso: bool) -> f32 {
        match self {
            Self::Pelvis => 14.,
            Self::Spine if split_torso => 13.,
            Self::Spine => 32.,
            Self::Chest => 17.4,
            Self::Neck => 1.2,
            Self::Head if split_torso => 5.8,
            Self::Head => 7.,
            Self::Collar => 0.8,
            Self::UpperArm => 2.7,
            Self::Forearm => 1.6,
            Self::Hand => 0.6,
            Self::Thigh => 14.,
            Self::Shin => 4.4,
            Self::Boot => 1.4,
        }
    }
}
