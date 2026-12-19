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
use glam::{Mat3, Quat, Vec2, Vec3};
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
    #[serde(default, deserialize_with = "measured")]
    pub direction: Option<[f32; 2]>,
    /// Camera frame rotation: +Y points to the middle knuckle, +Z out
    /// through the palm. Independent of the rig and of pose.space.
    #[serde(default, deserialize_with = "measured")]
    pub palm: Option<[f32; 4]>,
    #[serde(default, deserialize_with = "measured")]
    pub target: Option<ArmTarget>,
    /// Flexion in radians. Thumb to little finger, proximal to distal.
    pub bend: [[f32; 3]; 5],
    /// Positive toward the index side of the palm.
    #[serde(default)]
    pub spread: [f32; 5],
}

// Reject explicit null input. An omitted observation is unmeasured.
fn measured<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    Face,
    Shoulder,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmTarget {
    pub anchor: Anchor,
    /// Face: palm center from the eye midpoint in face widths.
    /// Shoulder: wrist from the upper arm root in arm lengths.
    pub offset: [f32; 3],
    /// Last observed shoulder-to-elbow direction in the image.
    #[serde(default, deserialize_with = "measured")]
    pub pole: Option<[f32; 2]>,
}

impl ArmTarget {
    fn valid(&self) -> bool {
        self.offset.iter().all(|v| v.abs() <= 2.)
            && (0.0..=1.).contains(&self.offset[2])
            && self.pole.is_none_or(valid_direction)
    }
}
fn valid_direction(v: [f32; 2]) -> bool {
    (1e-6..=100.).contains(&Vec2::from(v).length_squared())
}

impl HandPose {
    pub(crate) fn valid(&self) -> bool {
        self.direction.is_none_or(valid_direction)
            && self
                .palm
                .is_none_or(|q| (0.0001..=100.).contains(&Quat::from_array(q).length_squared()))
            && self.target.is_none_or(|target| target.valid())
            && self.bend.iter().flatten().all(|v| (0.0..=2.1).contains(v))
            && self.spread.iter().all(|v| v.abs() <= 0.6)
    }
    pub(crate) fn smooth_from(&mut self, old: &Self, alpha: f32) {
        if let (Some(a), Some(b)) = (old.direction, self.direction) {
            self.direction = Some(crate::body::smooth_direction(a, b, alpha));
        }
        if let (Some(a), Some(b)) = (old.palm, self.palm) {
            self.palm = Some(
                Quat::from_array(a)
                    .normalize()
                    .slerp(Quat::from_array(b).normalize(), alpha)
                    .normalize()
                    .to_array(),
            );
        }
        if let (Some(a), Some(b)) = (old.target, &mut self.target) {
            if a.anchor == b.anchor {
                b.offset = Vec3::from(a.offset).lerp(b.offset.into(), alpha).to_array();
                if let (Some(p), Some(q)) = (a.pole, b.pole) {
                    b.pole = Some(crate::body::smooth_direction(p, q, alpha));
                }
            }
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
    // Rotation from the exported wrist's basis to our anatomical frame.
    basis_inverse: Option<Quat>,
    pub center_length: f32,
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
        let center_length = axis.length() * 0.5;
        let axis = bind.inverse().transform_vector3(axis);
        axis.try_normalize()?;
        let mut hand = Self {
            wrist,
            side,
            axis,
            center_length,
            basis_inverse: None,
            digits: vec![],
        };
        let Some((along, palm, _)) = best else {
            return Some(hand);
        };
        let y = axis.normalize();
        let normal = bind.inverse().transform_vector3(palm);
        if let Some(x) = y.cross(normal).try_normalize() {
            hand.basis_inverse = Some(
                Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y)))
                    .normalize()
                    .inverse(),
            );
        }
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

    pub fn has_palm(&self) -> bool {
        self.basis_inverse.is_some()
    }

    pub fn drives_wrist(&self, data: &HandPose) -> bool {
        data.direction.is_some() || data.palm.is_some()
    }

    pub fn palm_rotation(&self, data: &HandPose, view: &TrackingView, wrist: Vec3) -> Option<Quat> {
        let basis = self.basis_inverse?;
        let palm = view.palm_rotation(
            wrist,
            Quat::from_array(data.palm?).normalize(),
            data.direction,
        )?;
        Some((palm * basis).normalize())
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
        if !pose.joints.contains_key(&self.side.wrist()) && self.aim(s, data, view) {
            return;
        }
        if !self.digits.is_empty() {
            s.update_subtree(self.wrist);
        }
    }

    pub fn aim(&self, s: &mut Skeleton, data: &HandPose, view: &TrackingView) -> bool {
        let p = s.world_pos(self.wrist);
        if let Some(rotation) = self.palm_rotation(data, view, p) {
            s.set_world_rot(self.wrist, rotation);
            return true;
        }
        if !self.drives_wrist(data) {
            return false;
        }
        // Aim from the carried bind pose on every pass. A second swing
        // from a pre-IK wrist would accumulate roll on a simple glove.
        let wrist = &s.bones[self.wrist];
        let neutral = (s.world_rot(self.wrist) * wrist.local_rot.inverse() * wrist.rest_local_rot)
            .normalize();
        let vector = neutral * self.axis;
        // A hand without a palm plane still has a longitudinal axis. Swing
        // it toward the measured knuckles without inventing a twist.
        if let Some(q) = data
            .palm
            .and_then(|q| view.palm_rotation(p, Quat::from_array(q).normalize(), data.direction))
        {
            let swing = Quat::from_rotation_arc(vector.normalize(), q * Vec3::Y);
            let rotation = (swing * neutral).normalize();
            if rotation.is_finite() {
                s.set_world_rot(self.wrist, rotation);
                return true;
            }
        }
        let Some(direction) = data.direction else {
            return false;
        };
        let previous = wrist.local_rot;
        s.bones[self.wrist].local_rot = wrist.rest_local_rot;
        if view.align_vector(s, self.wrist, vector, direction) {
            true
        } else {
            s.bones[self.wrist].local_rot = previous;
            false
        }
    }
}
