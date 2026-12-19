//! Canonical, anatomical roles. No model names or capture SDK conventions belong here.
use crate::{
    hands::{HandPose, HandRig, Side},
    skeleton::rigid_rotation,
    RigMapping, Skeleton, TrackingView,
};
use anyhow::{ensure, Context, Result};
use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// Declaration order is for stable reporting only. Evaluation follows Skeleton::eval_order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Joint {
    Hips,
    Spine,
    Chest,
    Neck,
    Head,
    LeftShoulder,
    LeftUpperArm,
    LeftLowerArm,
    LeftHand,
    RightShoulder,
    RightUpperArm,
    RightLowerArm,
    RightHand,
    LeftUpperLeg,
    LeftLowerLeg,
    LeftFoot,
    LeftToes,
    RightUpperLeg,
    RightLowerLeg,
    RightFoot,
    RightToes,
    Jaw,
    LeftEye,
    RightEye,
    Tail,
    LeftThumbProximal,
    LeftThumbIntermediate,
    LeftThumbDistal,
    LeftIndexProximal,
    LeftIndexIntermediate,
    LeftIndexDistal,
    LeftMiddleProximal,
    LeftMiddleIntermediate,
    LeftMiddleDistal,
    LeftRingProximal,
    LeftRingIntermediate,
    LeftRingDistal,
    LeftLittleProximal,
    LeftLittleIntermediate,
    LeftLittleDistal,
    RightThumbProximal,
    RightThumbIntermediate,
    RightThumbDistal,
    RightIndexProximal,
    RightIndexIntermediate,
    RightIndexDistal,
    RightMiddleProximal,
    RightMiddleIntermediate,
    RightMiddleDistal,
    RightRingProximal,
    RightRingIntermediate,
    RightRingDistal,
    RightLittleProximal,
    RightLittleIntermediate,
    RightLittleDistal,
}

impl Joint {
    // Only reject inversions on the same anatomical chain. Unrelated branches
    // may be nested in either order by the artist, or have independent roots.
    fn upstream(self) -> Option<Self> {
        use Joint::*;
        Some(match self {
            Hips => return None,
            Spine => Hips,
            Chest => Spine,
            Neck => Chest,
            Head => Neck,
            Jaw | LeftEye | RightEye => Head,
            Tail => Hips,
            LeftShoulder => Chest,
            LeftUpperArm => LeftShoulder,
            LeftLowerArm => LeftUpperArm,
            LeftHand => LeftLowerArm,
            LeftUpperLeg => Hips,
            LeftLowerLeg => LeftUpperLeg,
            LeftFoot => LeftLowerLeg,
            LeftToes => LeftFoot,
            LeftThumbProximal => LeftHand,
            LeftThumbIntermediate => LeftThumbProximal,
            LeftThumbDistal => LeftThumbIntermediate,
            LeftIndexProximal => LeftHand,
            LeftIndexIntermediate => LeftIndexProximal,
            LeftIndexDistal => LeftIndexIntermediate,
            LeftMiddleProximal => LeftHand,
            LeftMiddleIntermediate => LeftMiddleProximal,
            LeftMiddleDistal => LeftMiddleIntermediate,
            LeftRingProximal => LeftHand,
            LeftRingIntermediate => LeftRingProximal,
            LeftRingDistal => LeftRingIntermediate,
            LeftLittleProximal => LeftHand,
            LeftLittleIntermediate => LeftLittleProximal,
            LeftLittleDistal => LeftLittleIntermediate,
            RightShoulder => Chest,
            RightUpperArm => RightShoulder,
            RightLowerArm => RightUpperArm,
            RightHand => RightLowerArm,
            RightUpperLeg => Hips,
            RightLowerLeg => RightUpperLeg,
            RightFoot => RightLowerLeg,
            RightToes => RightFoot,
            RightThumbProximal => RightHand,
            RightThumbIntermediate => RightThumbProximal,
            RightThumbDistal => RightThumbIntermediate,
            RightIndexProximal => RightHand,
            RightIndexIntermediate => RightIndexProximal,
            RightIndexDistal => RightIndexIntermediate,
            RightMiddleProximal => RightHand,
            RightMiddleIntermediate => RightMiddleProximal,
            RightMiddleDistal => RightMiddleIntermediate,
            RightRingProximal => RightHand,
            RightRingIntermediate => RightRingProximal,
            RightRingDistal => RightRingIntermediate,
            RightLittleProximal => RightHand,
            RightLittleIntermediate => RightLittleProximal,
            RightLittleDistal => RightLittleIntermediate,
        })
    }

    pub fn tip(self) -> Option<Self> {
        use Joint::*;
        Some(match self {
            LeftShoulder => LeftUpperArm,
            LeftUpperArm => LeftLowerArm,
            LeftLowerArm => LeftHand,
            RightShoulder => RightUpperArm,
            RightUpperArm => RightLowerArm,
            RightLowerArm => RightHand,
            LeftUpperLeg => LeftLowerLeg,
            LeftLowerLeg => LeftFoot,
            LeftFoot => LeftToes,
            RightUpperLeg => RightLowerLeg,
            RightLowerLeg => RightFoot,
            RightFoot => RightToes,
            _ => return None,
        })
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Space {
    #[default]
    LocalDelta,
    WorldDelta,
    LocalAbsolute,
    WorldAbsolute,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pose {
    pub space: Space,
    pub joints: BTreeMap<Joint, [f32; 4]>,
    /// Measured landmarks in a common metric capture frame, for first-person fitting.
    pub positions: BTreeMap<Joint, [f32; 3]>,
    /// Optical centre in the same frame. Independent of eye gaze.
    pub eye_center: Option<[f32; 3]>,
    /// Desired projected segment directions in X-right, Y-up coordinates.
    pub directions: BTreeMap<Joint, [f32; 2]>,
    pub hands: BTreeMap<Side, HandPose>,
    /// Offset from bind position of hips, in model world units (meters).
    pub root: Option<[f32; 3]>,
    /// Camera right/up displacement in units of the avatar's rest torso length.
    pub screen_root: Option<[f32; 2]>,
}

pub(crate) fn smooth_direction(old: [f32; 2], next: [f32; 2], alpha: f32) -> [f32; 2] {
    let a = Vec2::from_array(old).normalize();
    let b = Vec2::from_array(next).normalize();
    Vec2::from_angle(a.perp_dot(b).atan2(a.dot(b)) * alpha)
        .rotate(a)
        .to_array()
}

impl Pose {
    pub fn is_empty(&self) -> bool {
        self.root.is_none()
            && self.screen_root.is_none()
            && self.directions.is_empty()
            && self.joints.is_empty()
            && self.hands.is_empty()
    }
    pub fn valid(&self) -> bool {
        let metric = self.eye_center.is_some() || !self.positions.is_empty();
        (!metric
            || (self.joints.contains_key(&Joint::Head)
                && self.screen_root.is_none()
                && self.directions.is_empty()
                && self.hands.is_empty()))
            && self.hands.values().all(HandPose::valid)
            && self
                .positions
                .values()
                .chain(self.eye_center.iter())
                .flatten()
                .all(|n| n.abs() <= 100.)
            && !(self.screen_root.is_some() && self.root.is_some())
            && self
                .screen_root
                .is_none_or(|v| v.iter().all(|n| n.abs() <= 2.))
            && self.root.is_none_or(|v| v.iter().all(|n| n.abs() <= 100.))
            && self
                .joints
                .values()
                .all(|v| (0.0001..=100.).contains(&Quat::from_array(*v).length_squared()))
            && self.directions.iter().all(|(j, v)| {
                j.tip().is_some()
                    && !self.joints.contains_key(j)
                    && (0.000001..=100.).contains(&Vec2::from_array(*v).length_squared())
            })
    }
    pub fn smooth_from(&mut self, last: &Self, alpha: f32) {
        if last.space == self.space {
            for (k, q) in &mut self.joints {
                if let Some(old) = last.joints.get(k) {
                    *q = Quat::from_array(*old)
                        .normalize()
                        .slerp(Quat::from_array(*q).normalize(), alpha)
                        .normalize()
                        .to_array();
                }
            }
        }
        for (k, v) in &mut self.directions {
            if let Some(old) = last.directions.get(k) {
                *v = smooth_direction(*old, *v, alpha);
            }
        }
        for (side, hand) in &mut self.hands {
            if let Some(old) = last.hands.get(side) {
                hand.smooth_from(old, alpha);
            }
        }
        if let (Some(a), Some(b)) = (last.screen_root, self.screen_root) {
            self.screen_root = Some(Vec2::from_array(a).lerp(b.into(), alpha).to_array());
        }
        if let (Some(a), Some(b)) = (last.root, self.root) {
            self.root = Some(Vec3::from_array(a).lerp(b.into(), alpha).to_array());
        }
    }
}

/// Idle and built-in actions must agree on the usable arm and its handedness.
/// Unmapped helpers between semantic joints are included in the bind transforms.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ArmChain {
    pub shoulder: Option<usize>,
    pub upper: usize,
    pub lower: usize,
    pub hand: usize,
    pub sign: f32,
}

pub(crate) const ARM_ROLES: [[Joint; 4]; 2] = {
    use Joint::*;
    [
        [LeftShoulder, LeftUpperArm, LeftLowerArm, LeftHand],
        [RightShoulder, RightUpperArm, RightLowerArm, RightHand],
    ]
};

impl ArmChain {
    fn resolve(s: &Skeleton, indices: &BTreeMap<Joint, usize>, side: usize) -> Option<Self> {
        let [shoulder, Some(upper), Some(lower), Some(hand)] =
            ARM_ROLES[side].map(|r| indices.get(&r).copied())
        else {
            return None;
        };
        // BodyRig already validated the ancestry and non-zero link lengths.
        for id in [upper, lower, hand] {
            rigid_rotation(s.rest_parent(id))?;
            rigid_rotation(s.bones[id].rest_world_mat)?;
        }
        Some(Self {
            shoulder: shoulder.filter(|&sh| rigid_rotation(s.rest_parent(sh)).is_some()),
            upper,
            lower,
            hand,
            sign: if side == 0 { 1. } else { -1. },
        })
    }
}

/// Map anatomical +X (the character's left) to the bind pose. Keep the
/// stage's vertical and sensor coordinates unchanged. A single arm may
/// supply a clavicle, but its elbow or hand can be posed in any direction.
fn bind_facing(position: impl Fn(Joint) -> Option<Vec3>) -> Quat {
    use Joint::*;
    for (left, right) in [
        (LeftUpperArm, RightUpperArm),
        (LeftUpperLeg, RightUpperLeg),
        (LeftShoulder, RightShoulder),
        (LeftEye, RightEye),
        (LeftUpperArm, LeftShoulder),
        (RightShoulder, RightUpperArm),
        (LeftUpperArm, Chest),
        (Chest, RightUpperArm),
        (LeftUpperArm, Neck),
        (Neck, RightUpperArm),
    ] {
        let Some((a, b)) = position(left).zip(position(right)) else {
            continue;
        };
        let d = a - b;
        let horizontal = d.reject_from_normalized(Vec3::Y);
        if horizontal.length_squared() > (0.5 * d.length_squared()).max(1e-10) {
            return Quat::from_rotation_y((-d.z).atan2(d.x));
        }
    }
    Quat::IDENTITY
}

#[derive(Default, Debug)]
pub struct BodyRig {
    pub indices: BTreeMap<Joint, usize>,
    evaluation: Vec<(Joint, usize)>,
    torso_length: f32,
    pub(crate) facing: Quat,
    pub(crate) arms: [Option<ArmChain>; 2],
    pub(crate) hands: [Option<HandRig>; 2],
}

pub fn unique_bone(s: &Skeleton, name: &str) -> Result<usize> {
    let id = s.find(name).with_context(|| format!("未知骨骼 {name}"))?;
    ensure!(
        !name.trim().is_empty() && s.bones.iter().filter(|b| b.name == name).count() == 1,
        "骨骼名称为空或不唯一 {name}"
    );
    ensure!(
        s.bones[id].is_joint || s.joint_bones.iter().any(|&j| s.is_ancestor(id, j)),
        "骨骼不影响蒙皮 {name}"
    );
    Ok(id)
}

impl BodyRig {
    pub fn resolve(s: &Skeleton, m: &RigMapping) -> Result<Self> {
        let mut indices = BTreeMap::new();
        let mut bound = BTreeSet::new();
        for (&role, name) in &m.humanoid {
            let id = unique_bone(s, name).with_context(|| format!("rig.humanoid {role:?}"))?;
            ensure!(bound.insert(id), "同一骨骼被多个角色绑定 {name}");
            indices.insert(role, id);
        }
        for (&role, &id) in &indices {
            if let Some((end, tip)) = role.tip().and_then(|r| indices.get(&r).map(|&i| (r, i))) {
                ensure!(s.is_ancestor(id, tip), "{role:?} 必须是 {end:?} 的祖先");
                ensure!(
                    s.rest_pos(id).distance_squared(s.rest_pos(tip)) > 1e-10,
                    "关节重合 {role:?} 与 {end:?}"
                );
            }
            let mut cursor = role.upstream();
            while let Some(parent) = cursor {
                if let Some(&other) = indices.get(&parent) {
                    ensure!(
                        !s.is_ancestor(id, other),
                        "关节层级倒置 {role:?} → {parent:?}"
                    );
                }
                cursor = parent.upstream();
            }
        }
        let by_bone = indices
            .iter()
            .map(|(&role, &id)| (id, role))
            .collect::<BTreeMap<_, _>>();
        let evaluation = s
            .eval_order
            .iter()
            .filter_map(|&id| by_bone.get(&id).map(|&role| (role, id)))
            .collect();
        let position = |j| indices.get(&j).map(|&i| s.rest_pos(i));
        let shoulders = position(Joint::LeftUpperArm)
            .zip(position(Joint::RightUpperArm))
            .map(|(a, b)| (a + b) * 0.5);
        let torso_length = position(Joint::Hips)
            .and_then(|hips| {
                [shoulders, position(Joint::Neck), position(Joint::Chest)]
                    .into_iter()
                    .flatten()
                    .map(|anchor| hips.distance(anchor))
                    .find(|d| d.is_finite() && *d > 1e-5)
            })
            .unwrap_or(0.5);
        Ok(Self {
            facing: bind_facing(position),
            hands: Side::ALL.map(|side| HandRig::resolve(s, &indices, side)),
            arms: [0, 1].map(|side| ArmChain::resolve(s, &indices, side)),
            indices,
            evaluation,
            torso_length,
        })
    }

    pub fn screen_root_unit_m(&self) -> Option<f32> {
        self.indices
            .contains_key(&Joint::Hips)
            .then_some(self.torso_length)
    }

    // A device may send all of its channels to a partially mapped avatar.
    // Only a rotation or projected segment we can apply takes over idle.
    pub(crate) fn drives(&self, pose: &Pose, role: Joint) -> bool {
        self.indices.contains_key(&role)
            && (pose.joints.contains_key(&role)
                || pose.hands.iter().any(|(side, hand)| {
                    let i = *side as usize;
                    let [_, upper, lower, wrist] = ARM_ROLES[i];
                    if role == wrist {
                        return self.hands[i]
                            .as_ref()
                            .is_some_and(|rig| rig.drives_wrist(hand));
                    }
                    (role == upper || role == lower)
                        && self.arms[i].is_some()
                        && hand.target.is_some_and(|t| {
                            t.anchor == crate::hands::Anchor::Shoulder
                                || self.indices.contains_key(&Joint::Head)
                        })
                        && ![upper, lower, wrist]
                            .iter()
                            .any(|j| pose.joints.contains_key(j))
                })
                || (pose.directions.contains_key(&role)
                    && role
                        .tip()
                        .is_some_and(|tip| self.indices.contains_key(&tip))))
    }

    pub fn segments(&self) -> Vec<Joint> {
        self.indices
            .keys()
            .copied()
            .filter(|j| j.tip().is_some_and(|k| self.indices.contains_key(&k)))
            .collect()
    }

    pub fn apply_root(&self, s: &mut Skeleton, pose: &Pose, view: &TrackingView) {
        let Some(&id) = self.indices.get(&Joint::Hips) else {
            return;
        };
        let delta = pose
            .root
            .map(Vec3::from_array)
            .or_else(|| pose.screen_root.map(|v| view.offset(v) * self.torso_length));
        self.apply_hips(s, pose, id, delta);
    }

    fn apply_hips(&self, s: &mut Skeleton, pose: &Pose, id: usize, delta: Option<Vec3>) {
        if let Some(mut delta) = delta {
            if let Some(parent) = s.bones[id].parent {
                delta = s.bones[parent].world_mat.inverse().transform_vector3(delta);
            }
            if delta.is_finite() {
                s.bones[id].local_pos += delta;
                s.update_subtree(id);
            }
        }
        self.apply_rotation(s, pose, Joint::Hips, id);
    }

    pub fn apply_spatial(&self, s: &mut Skeleton, pose: &Pose) {
        if let Some(&id) = self.indices.get(&Joint::Hips) {
            self.apply_hips(s, pose, id, pose.root.map(Vec3::from_array));
        }
        for &(role, id) in &self.evaluation {
            if role != Joint::Hips {
                self.apply_rotation(s, pose, role, id);
            }
        }
    }

    pub fn apply_rotation(&self, s: &mut Skeleton, pose: &Pose, role: Joint, id: usize) {
        let Some(&value) = pose.joints.get(&role) else {
            return;
        };
        let q = Quat::from_array(value).normalize();
        let b = &s.bones[id];
        match pose.space {
            Space::WorldAbsolute => s.set_world_rot(id, q),
            Space::WorldDelta => s.set_world_rot(
                id,
                (q * b.rest_world_mat.to_scale_rotation_translation().1).normalize(),
            ),
            Space::LocalAbsolute | Space::LocalDelta => {
                s.bones[id].local_rot = if pose.space == Space::LocalDelta {
                    (b.rest_local_rot * q).normalize()
                } else {
                    q
                };
                s.update_subtree(id);
            }
        }
    }

    pub fn apply_joints(&self, s: &mut Skeleton, pose: &Pose, view: &TrackingView) {
        let arm_shoulder = |role| match role {
            Joint::LeftUpperArm => Some(Joint::LeftShoulder),
            Joint::RightUpperArm => Some(Joint::RightShoulder),
            _ => None,
        };
        for &(role, id) in &self.evaluation {
            if role == Joint::Hips {
                continue;
            }
            if !pose.hands.is_empty() {
                let hand = match role {
                    Joint::LeftHand => self.hands[0].as_ref(),
                    Joint::RightHand => self.hands[1].as_ref(),
                    _ => None,
                };
                if let Some(hand) = hand {
                    hand.apply(s, pose, view);
                }
            }
            if let Some(dir) = pose.directions.get(&role) {
                if let Some(&tip) = role.tip().and_then(|k| self.indices.get(&k)) {
                    view.align(s, id, tip, *dir);
                    if let Some(sh_role) = arm_shoulder(role) {
                        if !pose.directions.contains_key(&sh_role)
                            && !pose.joints.contains_key(&sh_role)
                        {
                            if let Some(&sh_id) = self
                                .indices
                                .get(&sh_role)
                                .filter(|&&p| s.is_ancestor(p, id))
                            {
                                if lift_clavicle(s, sh_id, id, tip, 1.0) {
                                    view.align(s, id, tip, *dir);
                                }
                            }
                        }
                    }
                }
            } else {
                self.apply_rotation(s, pose, role, id);
                if matches!(pose.space, Space::WorldAbsolute | Space::WorldDelta)
                    && pose.joints.contains_key(&role)
                {
                    if let (Some(sh_role), Some(&tip)) = (
                        arm_shoulder(role),
                        role.tip().and_then(|k| self.indices.get(&k)),
                    ) {
                        if !pose.directions.contains_key(&sh_role)
                            && !pose.joints.contains_key(&sh_role)
                        {
                            if let Some(&sh_id) = self
                                .indices
                                .get(&sh_role)
                                .filter(|&&p| s.is_ancestor(p, id))
                            {
                                if lift_clavicle(s, sh_id, id, tip, 1.0) {
                                    self.apply_rotation(s, pose, role, id);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Scapulohumeral rhythm: when an arm is raised above rest while its clavicle is
/// not explicitly driven, elevate the clavicle smoothly to share elevation past the
/// first 14° (capped at 30°), preventing single-joint LBS shoulder creases.
pub(crate) fn lift_clavicle(
    s: &mut Skeleton,
    sh_id: usize,
    ua_id: usize,
    tip_id: usize,
    weight: f32,
) -> bool {
    let parent_rot = s.bones[sh_id]
        .parent
        .map_or(Quat::IDENTITY, |p| s.world_rot(p));
    let rest_parent_rot = s.bones[sh_id].parent.map_or(Quat::IDENTITY, |p| {
        s.bones[p]
            .rest_world_mat
            .to_scale_rotation_translation()
            .1
            .normalize()
    });
    let delta_torso = (parent_rot * rest_parent_rot.inverse()).normalize();
    let rest_pos = |i: usize| s.bones[i].rest_world_mat.w_axis.truncate();
    let Some(v_rest) = (rest_pos(tip_id) - rest_pos(ua_id)).try_normalize() else {
        return false;
    };
    let Some(v_clav) = (rest_pos(ua_id) - rest_pos(sh_id)).try_normalize() else {
        return false;
    };
    let Some(v_arm) =
        (delta_torso.inverse() * (s.world_pos(tip_id) - s.world_pos(ua_id))).try_normalize()
    else {
        return false;
    };
    let elev_rest = (-v_rest.y).clamp(-1.0, 1.0).acos();
    let elev_now = (-v_arm.y).clamp(-1.0, 1.0).acos();
    let rise = (elev_now - elev_rest).max(0.0);
    let onset = 14.0_f32.to_radians();
    let clav_rad =
        ((rise - onset).max(0.0) * 0.36).min(30.0_f32.to_radians()) * weight.clamp(0.0, 1.0);
    if clav_rad < 1e-4 {
        return false;
    }
    let Some(axis_rest) = v_clav.cross(Vec3::Y).try_normalize() else {
        return false;
    };
    let q_clav_w = Quat::from_axis_angle(delta_torso * axis_rest, clav_rad);
    s.set_world_rot(sh_id, (q_clav_w * s.world_rot(sh_id)).normalize());
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gltf_loader::load_glb_model, AvatarManifest, FaceFrame, PhysicsSystem, RigAnimState,
    };
    const GLB: &[u8] = include_bytes!("../../../examples/avatars/nova-motion/model.glb");
    const MANIFEST: &str = include_str!("../../../examples/avatars/nova-motion/manifest.json");

    #[test]
    fn front_view_segments_do_not_accumulate() {
        let mut model = load_glb_model(GLB).unwrap();
        let m: AvatarManifest = serde_json::from_str(MANIFEST).unwrap();
        let mut rig = RigAnimState::new(&model, &m).unwrap();
        let mut physics = PhysicsSystem::from_config(&model.skeleton, &Default::default());
        rig.idle_enabled = false;
        let idx = |role| rig.body.indices[&role];
        let (u, l, h, hips, head) = (
            idx(Joint::LeftUpperArm),
            idx(Joint::LeftLowerArm),
            idx(Joint::LeftHand),
            idx(Joint::Hips),
            idx(Joint::Head),
        );
        let rest = model.skeleton.world_pos(hips);
        let mut f = FaceFrame {
            body_roll: 0.2,
            body_only: true,
            ..Default::default()
        };
        f.pose.root = Some([0.4, 0., 0.]);
        f.pose.directions.extend([
            (Joint::LeftUpperArm, [1., 0.]),
            (Joint::LeftLowerArm, [0., 1.]),
        ]);
        for _ in 0..4 {
            rig.update_pose(
                &mut model,
                &mut physics,
                1. / 60.,
                Some(&f),
                &[],
                &TrackingView::default(),
            );
            let sk = &model.skeleton;
            assert!((sk.world_pos(l) - sk.world_pos(u)).normalize().dot(Vec3::X) > 0.999);
            assert!((sk.world_pos(h) - sk.world_pos(l)).normalize().dot(Vec3::Y) > 0.999);
            assert!(sk.world_pos(hips).abs_diff_eq(rest + Vec3::X * 0.4, 1e-5));
            assert!(sk.world_rot(head).dot(Quat::from_rotation_z(0.2)).abs() > 0.999);
        }
        rig.update_pose(
            &mut model,
            &mut physics,
            1. / 60.,
            None,
            &[],
            &TrackingView::default(),
        );
        assert!(model.skeleton.world_pos(hips).abs_diff_eq(rest, 1e-5));
    }

    #[test]
    fn raised_arm_direction_shares_elevation_with_untracked_shoulder() {
        let mut model = load_glb_model(GLB).unwrap();
        let mut m: AvatarManifest = serde_json::from_str(MANIFEST).unwrap();
        let chest = model
            .skeleton
            .find(m.rig.humanoid[&Joint::Chest].as_str())
            .unwrap();
        let sh_idx = model.skeleton.bones.len();
        let l_ua = model
            .skeleton
            .find(m.rig.humanoid[&Joint::LeftUpperArm].as_str())
            .unwrap();
        let mut sh = model.skeleton.bones[l_ua].clone();
        sh.name = "SyntheticShoulder_L".into();
        sh.parent = Some(chest);
        sh.children = vec![l_ua];
        sh.rest_local_pos = Vec3::new(0.05, 0.1, 0.0);
        sh.local_pos = sh.rest_local_pos;
        sh.rest_local_rot = Quat::IDENTITY;
        sh.local_rot = Quat::IDENTITY;
        sh.is_joint = true;
        model.skeleton.bones.push(sh);
        model.skeleton.bones[chest].children.retain(|&c| c != l_ua);
        model.skeleton.bones[chest].children.push(sh_idx);
        model.skeleton.bones[l_ua].parent = Some(sh_idx);
        model.skeleton.bones[l_ua].rest_local_pos = Vec3::new(0.15, 0.0, 0.0);
        model.skeleton.bones[l_ua].local_pos = Vec3::new(0.15, 0.0, 0.0);
        model
            .skeleton
            .name_to_bone
            .insert("SyntheticShoulder_L".into(), sh_idx);
        model.skeleton.joint_bones.push(sh_idx);
        let pos_ua = model
            .skeleton
            .eval_order
            .iter()
            .position(|&i| i == l_ua)
            .unwrap();
        model.skeleton.eval_order.insert(pos_ua, sh_idx);
        model.skeleton.update_world_matrices();
        for b in &mut model.skeleton.bones {
            b.rest_world_mat = b.world_mat;
        }
        m.rig
            .humanoid
            .insert(Joint::LeftShoulder, "SyntheticShoulder_L".into());
        let mut rig = RigAnimState::new(&model, &m).unwrap();
        let mut physics = PhysicsSystem::from_config(&model.skeleton, &Default::default());
        rig.idle_enabled = false;
        let rest_sh = model.skeleton.world_rot(sh_idx);
        let mut f = FaceFrame {
            body_only: true,
            ..Default::default()
        };
        f.pose.directions.insert(Joint::LeftUpperArm, [0.9, 0.3]);
        rig.update_pose(
            &mut model,
            &mut physics,
            1. / 60.,
            Some(&f),
            &[],
            &TrackingView::default(),
        );
        let l_el = rig.body.indices[&Joint::LeftLowerArm];
        let dir = (model.skeleton.world_pos(l_el) - model.skeleton.world_pos(l_ua)).normalize();
        let want = Vec3::new(0.9, 0.3, 0.0).normalize();
        assert!(dir.truncate().normalize().dot(want.truncate()) > 0.999);
        assert!(
            model
                .skeleton
                .world_rot(sh_idx)
                .angle_between(rest_sh)
                .to_degrees()
                > 15.0
        );
    }

    #[test]
    fn four_quaternion_spaces_are_distinct_on_rotated_bind_pose() {
        let model = load_glb_model(GLB).unwrap();
        let mut sk = model.skeleton;
        let m: AvatarManifest = serde_json::from_str(MANIFEST).unwrap();
        let rig = BodyRig::resolve(&sk, &m.rig).unwrap();
        let joint = Joint::LeftUpperArm;
        let id = rig.indices[&joint];
        let parent = sk.bones[id].parent.unwrap();
        let bind = Quat::from_rotation_x(0.4);
        let base = Quat::from_rotation_y(-0.35);
        let now = Quat::from_rotation_x(0.5);
        let delta = Quat::from_rotation_z(0.6);
        sk.bones[id].rest_local_rot = bind;
        sk.bones[id].local_rot = bind;
        sk.set_world_rot(parent, base);
        sk.bones[id].rest_world_mat = sk.bones[id].world_mat;
        sk.set_world_rot(parent, now);
        for (space, want) in [
            (Space::LocalDelta, now * bind * delta),
            (Space::WorldDelta, delta * base * bind),
            (Space::LocalAbsolute, now * delta),
            (Space::WorldAbsolute, delta),
        ] {
            let pose = Pose {
                space,
                joints: BTreeMap::from([(joint, delta.to_array())]),
                ..Default::default()
            };
            rig.apply_joints(&mut sk, &pose, &TrackingView::default());
            assert!(sk.world_rot(id).dot(want).abs() > 0.99999, "{space:?}");
        }
    }
    #[test]
    fn wave_aligns_from_a_tracked_pose_and_releases_the_arm() {
        for q in [Quat::from_rotation_z(-1.1), Quat::from_rotation_x(1.4)] {
            let mut model = load_glb_model(GLB).unwrap();
            let m: AvatarManifest = serde_json::from_str(MANIFEST).unwrap();
            let mut rig = RigAnimState::new(&model, &m).unwrap();
            let mut physics = PhysicsSystem::from_config(&model.skeleton, &Default::default());
            rig.idle_enabled = false;
            let u = rig.body.indices[&Joint::RightUpperArm];
            let l = rig.body.indices[&Joint::RightLowerArm];
            let h = rig.body.indices[&Joint::RightHand];
            let mut f = FaceFrame {
                body_only: true,
                ..Default::default()
            };
            f.pose.joints.insert(Joint::RightUpperArm, q.to_array());
            rig.update_pose(
                &mut model,
                &mut physics,
                0.016,
                Some(&f),
                &[],
                &TrackingView::default(),
            );
            let before = model.skeleton.world_pos(h);
            assert!(rig.actions.play("@wave"));
            rig.update_pose(
                &mut model,
                &mut physics,
                0.9,
                Some(&f),
                &[],
                &TrackingView::default(),
            );
            let sk = &model.skeleton;
            assert!(
                (sk.world_pos(l) - sk.world_pos(u))
                    .normalize()
                    .dot(Vec3::NEG_X)
                    > 0.95
            );
            assert!((sk.world_pos(h) - sk.world_pos(l)).normalize().dot(Vec3::Y) > 0.99);
            rig.update_pose(
                &mut model,
                &mut physics,
                1.,
                Some(&f),
                &[],
                &TrackingView::default(),
            );
            assert!(model.skeleton.world_pos(h).abs_diff_eq(before, 1e-5));
        }
    }

    #[test]
    fn expressions_preserve_the_device_head_until_angles_are_supplied() {
        let mut model = load_glb_model(GLB).unwrap();
        let m: AvatarManifest = serde_json::from_str(MANIFEST).unwrap();
        let mut rig = RigAnimState::new(&model, &m).unwrap();
        let mut physics = PhysicsSystem::from_config(&model.skeleton, &Default::default());
        rig.idle_enabled = false;
        let id = rig.body.indices[&Joint::Head];
        let q = Quat::from_rotation_z(0.42);
        let mut f = FaceFrame {
            smile: 0.6,
            ..Default::default()
        };
        f.signals.head = false;
        f.pose.joints.insert(Joint::Head, q.to_array());
        rig.update_pose(
            &mut model,
            &mut physics,
            0.016,
            Some(&f),
            &[],
            &TrackingView::default(),
        );
        assert!(model.skeleton.world_rot(id).dot(q).abs() > 0.99999);
        f.signals.head = true;
        rig.update_pose(
            &mut model,
            &mut physics,
            0.016,
            Some(&f),
            &[],
            &TrackingView::default(),
        );
        assert!(model.skeleton.world_rot(id).dot(Quat::IDENTITY).abs() > 0.99999);
    }

    #[test]
    fn clips_expire_and_do_not_erase_external_expression_channels() {
        let mut model = load_glb_model(GLB).unwrap();
        let m: AvatarManifest = serde_json::from_str(MANIFEST).unwrap();
        let mut rig = RigAnimState::new(&model, &m).unwrap();
        let mut physics = PhysicsSystem::from_config(&model.skeleton, &Default::default());
        assert!(rig.actions.play("greet"));
        assert!(!rig.actions.play("unknown"));
        let f = FaceFrame {
            eye_blink_l: 0.7,
            ..Default::default()
        };
        rig.update_pose(
            &mut model,
            &mut physics,
            0.3,
            Some(&f),
            &[],
            &TrackingView::default(),
        );
        let channel = |model: &crate::LoadedModel, name: &str| {
            model
                .primitives
                .iter()
                .find_map(|p| {
                    p.morph_targets
                        .iter()
                        .position(|t| t.name == name)
                        .map(|i| p.morph_weights_prev[i])
                })
                .unwrap()
        };
        assert_eq!(channel(&model, "lid_left"), 0.7);
        assert_eq!(channel(&model, "lid_right"), 1.);
        rig.update_pose(
            &mut model,
            &mut physics,
            1.2,
            Some(&f),
            &[],
            &TrackingView::default(),
        );
        assert_eq!(rig.actions.active(), None);
        assert_eq!(channel(&model, "lid_right"), 0.);
        assert!(rig.actions.play("@wave"));
        assert!(rig.actions.play(""));
        assert_eq!(rig.actions.active(), None);
    }

    #[test]
    fn control_and_package_schemas_use_the_same_roles_and_segment_tips() {
        let package: serde_json::Value =
            serde_json::from_str(include_str!("../../../schemas/manifest-v2.schema.json")).unwrap();
        let control: serde_json::Value =
            serde_json::from_str(include_str!("../../../schemas/control-v1.schema.json")).unwrap();
        assert_eq!(control["$defs"]["role"], package["$defs"]["role"]);
        let list =
            |v: &serde_json::Value| serde_json::from_value::<BTreeSet<Joint>>(v.clone()).unwrap();
        let joints = list(&control["$defs"]["role"]["enum"]);
        let directions =
            list(&control["$defs"]["pose"]["properties"]["directions"]["propertyNames"]["enum"]);
        assert_eq!(joints.len(), 55);
        assert_eq!(
            joints
                .into_iter()
                .filter(|j| j.tip().is_some())
                .collect::<BTreeSet<_>>(),
            directions
        );
    }
}
