//! Hand geometry is resolved once from the package. Capture adapters supply
//! anatomical angles, independent of exported bone names and joint axes.
use crate::{
    body::{
        Joint::{self, *},
        Pose, ARM_ROLES,
    },
    skeleton::rigid_rotation,
    Skeleton, TrackingView,
};
use glam::{Quat, Vec2, Vec3};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub(crate) const ALL: [Self; 2] = [Self::Left, Self::Right];
    pub(crate) fn wrist(self) -> Joint {
        ARM_ROLES[self as usize][3]
    }
    pub(crate) fn sign(self) -> f32 {
        if self == Self::Left {
            1.
        } else {
            -1.
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandPose {
    /// Projected wrist to middle knuckle. Omit when foreshortened.
    #[serde(default, deserialize_with = "direction")]
    pub direction: Option<[f32; 2]>,
    /// Flexion in radians. Thumb to little finger, proximal to distal.
    pub bend: [[f32; 3]; 5],
    /// Positive toward the index side of the palm.
    #[serde(default)]
    pub spread: [f32; 5],
}

// Only an omitted direction means "unmeasured". Reject explicit null input.
fn direction<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<[f32; 2]>, D::Error> {
    <[f32; 2]>::deserialize(d).map(Some)
}

impl HandPose {
    pub(crate) fn valid(&self) -> bool {
        self.direction
            .is_none_or(|v| (1e-6..=100.).contains(&Vec2::from(v).length_squared()))
            && self.bend.iter().flatten().all(|v| (0.0..=2.1).contains(v))
            && self.spread.iter().all(|v| v.abs() <= 0.6)
    }
    pub(crate) fn smooth_from(&mut self, old: &Self, alpha: f32) {
        if let (Some(a), Some(b)) = (old.direction, self.direction) {
            self.direction = Some(crate::body::smooth_direction(a, b, alpha));
        }
        for (v, prev) in self
            .bend
            .iter_mut()
            .flatten()
            .chain(&mut self.spread)
            .zip(old.bend.iter().flatten().chain(&old.spread))
        {
            *v = *prev + (*v - *prev) * alpha;
        }
    }
}

pub(crate) const DIGITS: [[[Joint; 3]; 5]; 2] = [
    [
        [LeftThumbProximal, LeftThumbIntermediate, LeftThumbDistal],
        [LeftIndexProximal, LeftIndexIntermediate, LeftIndexDistal],
        [LeftMiddleProximal, LeftMiddleIntermediate, LeftMiddleDistal],
        [LeftRingProximal, LeftRingIntermediate, LeftRingDistal],
        [LeftLittleProximal, LeftLittleIntermediate, LeftLittleDistal],
    ],
    [
        [RightThumbProximal, RightThumbIntermediate, RightThumbDistal],
        [RightIndexProximal, RightIndexIntermediate, RightIndexDistal],
        [
            RightMiddleProximal,
            RightMiddleIntermediate,
            RightMiddleDistal,
        ],
        [RightRingProximal, RightRingIntermediate, RightRingDistal],
        [
            RightLittleProximal,
            RightLittleIntermediate,
            RightLittleDistal,
        ],
    ],
];

#[derive(Debug)]
pub(crate) struct Knuckle {
    pub id: usize,
    pub segment: usize,
    axis: Vec3,
    fan_axis: Vec3,
    rest_bend: f32,
}
impl Knuckle {
    pub fn rotate(&self, s: &mut Skeleton, bend: f32, fan: f32) {
        let delta =
            Quat::from_axis_angle(self.fan_axis, fan) * Quat::from_axis_angle(self.axis, bend);
        let bone = &mut s.bones[self.id];
        bone.local_rot = (delta * bone.rest_local_rot).normalize();
    }
}

#[derive(Debug)]
pub(crate) struct Digit {
    pub index: usize,
    pub joints: Vec<Knuckle>,
    pub tip: usize,
    pub openness: f32,
    rest_spread: f32,
}

#[derive(Debug)]
pub(crate) struct HandRig {
    pub wrist: usize,
    pub side: Side,
    pub digits: Vec<Digit>,
    axis: Vec3,
}

impl HandRig {
    pub fn resolve(s: &Skeleton, indices: &BTreeMap<Joint, usize>, side: Side) -> Option<Self> {
        let wrist = *indices.get(&side.wrist())?;
        let bind = s.bones[wrist].rest_world_mat;
        rigid_rotation(bind)?;
        rigid_rotation(s.rest_parent(wrist))?;
        let sign = side.sign();
        let digits = DIGITS[side as usize];
        let roots = digits.map(|roles| {
            let id = *indices.get(&roles[0])?;
            s.is_ancestor(wrist, id).then_some(id)
        });
        // Use the widest reliable pair in anatomical order. A thumb is not
        // on the same plane, and helper bones need no conventional names.
        let mut best = None;
        let mut spread = 0.;
        for i in 1..roots.len() {
            let Some(a) = roots[i] else { continue };
            for &b in roots[i + 1..].iter().flatten() {
                if s.is_ancestor(a, b) || s.is_ancestor(b, a) {
                    continue;
                }
                let (x, y) = (
                    s.rest_pos(a) - s.rest_pos(wrist),
                    s.rest_pos(b) - s.rest_pos(wrist),
                );
                let along = ((x + y) * 0.5).normalize_or_zero();
                let across = x - y;
                let inward = along.cross(across) * sign;
                let width = inward.length();
                if width > spread
                    && width > 0.1 * x.length().max(y.length())
                    && width > 0.5 * across.length()
                    && x.dot(y) > 0.
                {
                    best = Some((along, inward / width, (x + y) * 0.5));
                    spread = width;
                }
            }
        }

        // Even a mitten can turn at the wrist. Use the middle knuckle, a
        // reliable palm midline or the continuation of a mapped forearm.
        let axis = roots[2]
            .map(|id| s.rest_pos(id) - s.rest_pos(wrist))
            .filter(|v| v.length_squared() > 1e-10)
            .or_else(|| best.map(|(_, _, mid)| mid))
            .or_else(|| {
                indices
                    .get(&ARM_ROLES[side as usize][2])
                    .map(|&id| (s.rest_pos(wrist) - s.rest_pos(id)) * 0.35)
            })?;
        let axis = bind.inverse().transform_vector3(axis);
        axis.try_normalize()?;
        let mut hand = Self {
            wrist,
            side,
            axis,
            digits: vec![],
        };
        let Some((along, palm, _)) = best else {
            return Some(hand);
        };
        let across = palm.cross(along) * sign;
        for (i, roles) in digits.into_iter().enumerate() {
            let Some(root) = roots[i] else { continue };
            if roots
                .iter()
                .flatten()
                .any(|&id| s.is_ancestor(id, root) || s.is_ancestor(root, id))
            {
                continue;
            }
            let ids = roles.map(|r| indices.get(&r).copied());
            let mut prev = wrist;
            let mut links = Vec::new();
            let mut joints = Vec::new();
            for (segment, id) in ids.into_iter().enumerate() {
                let Some(id) = id else { continue };
                if !s.is_ancestor(prev, id) {
                    break;
                }
                let Some(parent) = rigid_rotation(s.rest_parent(id)) else {
                    break;
                };
                if prev != wrist {
                    let Some(link) = (s.rest_pos(id) - s.rest_pos(prev)).try_normalize() else {
                        break;
                    };
                    links.push(link);
                }
                joints.push((id, segment, parent.inverse()));
                prev = id;
            }
            if joints.len() != ids.iter().flatten().count() || (i == 0 && links.is_empty()) {
                continue;
            }
            let initial = links.first().copied().unwrap_or(along);
            let target = if i == 0 { along + palm * 0.5 } else { palm };
            let Some(axis) = initial.cross(target).try_normalize() else {
                continue;
            };
            let rest_spread = if i == 0 {
                0.
            } else {
                initial
                    .dot(across)
                    .atan2(initial.dot(along))
                    .clamp(-0.6, 0.6)
            };
            let open = links
                .iter()
                .map(|link| {
                    if i == 0 {
                        (link.dot(along) + 0.25) / 0.7
                    } else {
                        (link.dot(along) - 0.35) / 0.55
                    }
                })
                .fold(if links.is_empty() { 0.5 } else { 1f32 }, f32::min)
                .clamp(0., 1.);
            let mut previous = along;
            let joints = joints
                .into_iter()
                .enumerate()
                .map(|(order, (id, segment, inverse))| {
                    // Account for an observable bend in the bind pose. No leaf
                    // direction is inferred using unnamed child nodes.
                    let rest_bend = if let Some(&link) = links.get(order) {
                        let a = if i == 0 && order == 0 {
                            0.
                        } else if order == 0 {
                            link.dot(palm).clamp(0., 1.).asin()
                        } else {
                            previous.angle_between(link)
                        };
                        previous = link;
                        a.min(1.6)
                    } else {
                        0.
                    };
                    Knuckle {
                        id,
                        segment,
                        axis: inverse * axis,
                        fan_axis: inverse * (palm * sign),
                        rest_bend,
                    }
                })
                .collect();
            hand.digits.push(Digit {
                index: i,
                joints,
                tip: prev,
                openness: open * open * (3. - 2. * open),
                rest_spread,
            });
        }
        Some(hand)
    }

    /// Called at the wrist during parent-first traversal. Explicit device
    /// rotations for the wrist or any individual phalanx have priority.
    pub fn apply(&self, s: &mut Skeleton, pose: &Pose, view: &TrackingView) {
        let Some(data) = pose.hands.get(&self.side) else {
            return;
        };
        for digit in &self.digits {
            let i = digit.index;
            for joint in &digit.joints {
                if pose
                    .joints
                    .contains_key(&DIGITS[self.side as usize][i][joint.segment])
                {
                    continue;
                }
                let limits = if i == 0 {
                    [0.85, 1.2, 1.4]
                } else {
                    [1.5, 1.95, 1.45]
                };
                let bend = data.bend[i][joint.segment].min(limits[joint.segment]);
                let fan = if joint.segment == 0 && i != 0 {
                    data.spread[i] - digit.rest_spread
                } else {
                    0.
                };
                joint.rotate(s, bend - joint.rest_bend, fan);
            }
        }
        if let Some(direction) = data
            .direction
            .filter(|_| !pose.joints.contains_key(&self.side.wrist()))
        {
            let vector = s.bones[self.wrist].world_mat.transform_vector3(self.axis);
            if view.align_vector(s, self.wrist, vector, direction) {
                // The wrist update already propagated the local finger changes.
                return;
            }
        }
        if !self.digits.is_empty() {
            s.update_subtree(self.wrist);
        }
    }
}
