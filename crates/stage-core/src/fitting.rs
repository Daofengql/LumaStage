//! Metric first-person retargeting. A uniform change of scale about the
//! camera leaves its image unchanged, so fit the eye-to-shoulder baseline
//! and each limb independently. All edits last for this skinning pass only.
use crate::{
    body::{
        BodyRig,
        Joint::{self, *},
        Pose,
    },
    first_person::EyePose,
    Skeleton,
};
use glam::{Mat3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Centimetres in the console and on disk. Capture and skinning use metres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wearer {
    pub height: f32,
    pub eye_height: f32,
    pub shoulder_height: f32,
    pub hip_height: f32,
    /// Ankle joint above the ground when standing, including footwear.
    pub ankle_height: f32,
    pub shoulder_width: f32,
    /// Depth of the chest relative to its width, percentage of the original.
    pub depth_percent: f32,
    pub hip_width: f32,
    pub upper_arm: f32,
    pub forearm: f32,
    pub thigh: f32,
    pub shin: f32,
    pub eye_forward: f32,
    pub eye_rise: f32,
}

impl Default for Wearer {
    fn default() -> Self {
        Self::from_height(170.)
    }
}

const CHAINS: [[Joint; 3]; 4] = [
    [LeftUpperArm, LeftLowerArm, LeftHand],
    [RightUpperArm, RightLowerArm, RightHand],
    [LeftUpperLeg, LeftLowerLeg, LeftFoot],
    [RightUpperLeg, RightLowerLeg, RightFoot],
];

fn measured(pose: &Pose, j: Joint) -> Option<Vec3> {
    pose.positions.get(&j).copied().map(Vec3::from)
}
fn midpoint(pose: &Pose, a: Joint, b: Joint) -> Option<Vec3> {
    Some((measured(pose, a)? + measured(pose, b)?) * 0.5)
}
fn optical_center(pose: &Pose) -> Option<Vec3> {
    pose.eye_center
        .map(Vec3::from)
        .or_else(|| midpoint(pose, LeftEye, RightEye))
}
fn pelvis(pose: &Pose) -> Option<Vec3> {
    measured(pose, Hips).or_else(|| midpoint(pose, LeftUpperLeg, RightUpperLeg))
}

impl Wearer {
    /// Initial estimates only. Independently editable or replaced by measurements.
    pub fn from_height(height: f32) -> Self {
        let height = height.clamp(90., 240.);
        let cm = |fraction: f32| (height * fraction * 10.).round() * 0.1;
        Self {
            height,
            depth_percent: 80.,
            eye_height: cm(0.936),
            shoulder_height: cm(0.818),
            hip_height: cm(0.53),
            ankle_height: cm(0.04),
            shoulder_width: cm(0.215),
            hip_width: cm(0.112),
            upper_arm: cm(0.186),
            forearm: cm(0.146),
            thigh: cm(0.245),
            shin: cm(0.245),
            eye_forward: cm(0.055),
            eye_rise: cm(0.04),
        }
    }
    pub fn valid(self) -> bool {
        (90.0..=240.).contains(&self.height)
            && (40.0..=150.).contains(&self.depth_percent)
            && (self.height * 0.7..=self.height).contains(&self.eye_height)
            && (self.height * 0.5..=self.eye_height - 3.).contains(&self.shoulder_height)
            && (self.height * 0.3..=self.shoulder_height - 8.).contains(&self.hip_height)
            && (0.0..=25.).contains(&self.eye_forward)
            && (-15.0..=20.).contains(&self.eye_rise)
            && (0.0..=25.).contains(&self.ankle_height)
            && self.ankle_height < self.hip_height
            && self.eye_rise < self.eye_height - self.shoulder_height
            && (8.0..=85.).contains(&self.shoulder_width)
            && (5.0..=60.).contains(&self.hip_width)
            && [self.upper_arm, self.forearm, self.thigh, self.shin]
                .iter()
                .all(|n| (5.0..=90.).contains(n))
    }

    /// A neutral, standing sample. No absolute floor origin is assumed.
    /// Average both sides. A partial sample must not erase manual dimensions.
    pub fn measured(self, pose: &Pose) -> Option<Self> {
        if !pose.is_head_tracked_3d() {
            return None;
        }
        let mut out = self;
        let p = |j| measured(pose, j);
        let length = |a, b| Some(100. * p(a)?.distance(p(b)?));
        let mean = |a, b, c, d| Some((length(a, b)? + length(c, d)?) * 0.5);
        let s = midpoint(pose, LeftUpperArm, RightUpperArm)?;
        let h = pelvis(pose)?;
        // A slouch, a tilted shoulder line or a lowered head shortens the
        // apparent standing baselines. Test only what is actually observed.
        if (s - h).normalize_or_zero().y < 0.98
            || (p(LeftUpperArm)? - p(RightUpperArm)?)
                .normalize_or_zero()
                .y
                .abs()
                > 0.15
        {
            return None;
        }
        let head_is_world_delta = pose.space == crate::body::Space::WorldDelta
            || (pose.space == crate::body::Space::LocalDelta
                && ![Hips, Spine, Chest, Neck]
                    .iter()
                    .any(|j| pose.joints.contains_key(j)));
        if head_is_world_delta
            && (Quat::from_array(pose.joints[&Head]).normalize() * Vec3::Y).y < 0.97
        {
            return None;
        }
        if let Some(head) = p(Head) {
            let d = head - s;
            if d.y < 0.015 || d.with_y(0.).length() > 0.15 {
                return None;
            }
        }
        out.shoulder_width = length(LeftUpperArm, RightUpperArm)?;
        out.hip_width = length(LeftUpperLeg, RightUpperLeg).unwrap_or(self.hip_width);
        out.upper_arm = mean(LeftUpperArm, LeftLowerArm, RightUpperArm, RightLowerArm)
            .unwrap_or(self.upper_arm);
        out.forearm =
            mean(LeftLowerArm, LeftHand, RightLowerArm, RightHand).unwrap_or(self.forearm);
        if let (Some(thigh), Some(shin)) = (
            mean(LeftUpperLeg, LeftLowerLeg, RightUpperLeg, RightLowerLeg),
            mean(LeftLowerLeg, LeftFoot, RightLowerLeg, RightFoot),
        ) {
            let feet = midpoint(pose, LeftFoot, RightFoot)?;
            if (h.y - feet.y) * 100. < 0.9 * (thigh + shin) {
                return None;
            }
            out.thigh = thigh;
            out.shin = shin;
            out.hip_height = (h.y - feet.y) * 100. + self.ankle_height;
        }
        out.shoulder_height = out.hip_height + (s.y - h.y) * 100.;
        if let Some(eyes) = optical_center(pose) {
            out.eye_height = out.hip_height + (eyes.y - h.y) * 100.;
            if let Some(head) = p(Head) {
                let d = (eyes - head) * 100.;
                out.eye_forward = d.with_y(0.).length();
                out.eye_rise = d.y;
            }
        }
        // Reject scale/unit errors, crossed landmarks and severely mismatched
        // left/right measurements before they can overwrite the profile.
        let plausible = |v: f32, ratio: f32| (0.60..=1.55).contains(&(v / (ratio * self.height)));
        if !plausible(out.shoulder_width, 0.215)
            || !plausible(out.shoulder_height - out.hip_height, 0.288)
        {
            return None;
        }
        for (left, right, ratio) in [
            (
                (LeftUpperArm, LeftLowerArm),
                (RightUpperArm, RightLowerArm),
                0.186,
            ),
            ((LeftLowerArm, LeftHand), (RightLowerArm, RightHand), 0.146),
            (
                (LeftUpperLeg, LeftLowerLeg),
                (RightUpperLeg, RightLowerLeg),
                0.245,
            ),
            ((LeftLowerLeg, LeftFoot), (RightLowerLeg, RightFoot), 0.245),
        ] {
            if let (Some(a), Some(b)) = (length(left.0, left.1), length(right.0, right.1)) {
                if !(0.75..=1.33).contains(&(a / b)) || !plausible((a + b) * 0.5, ratio) {
                    return None;
                }
            }
        }
        out.valid().then_some(out)
    }

    /// Use several *different packets* for the reference dimensions. This
    /// never buffers the live camera, which always uses the newest sample.
    pub fn standing<'a>(self, poses: impl IntoIterator<Item = &'a Pose>) -> Option<Self> {
        let mut poses = poses.into_iter();
        let newest = self.measured(poses.next()?)?;
        let samples: Vec<_> = std::iter::once(newest)
            .chain(poses.filter_map(|p| self.measured(p)))
            .collect();
        if samples.len() < 5 {
            return None;
        }
        let middle = |get: fn(&Self) -> f32| {
            let mut values = samples.iter().map(get).collect::<Vec<_>>();
            values.sort_unstable_by(f32::total_cmp);
            let n = values.len();
            (values[(n - 1) / 2] + values[n / 2]) * 0.5
        };
        let out = Self {
            shoulder_width: middle(|v| v.shoulder_width),
            hip_width: middle(|v| v.hip_width),
            eye_height: middle(|v| v.eye_height),
            shoulder_height: middle(|v| v.shoulder_height),
            hip_height: middle(|v| v.hip_height),
            upper_arm: middle(|v| v.upper_arm),
            forearm: middle(|v| v.forearm),
            thigh: middle(|v| v.thigh),
            shin: middle(|v| v.shin),
            eye_forward: middle(|v| v.eye_forward),
            eye_rise: middle(|v| v.eye_rise),
            ..self
        };
        out.valid().then_some(out)
    }
}

fn affine(m: Mat3, t: Vec3) -> Mat4 {
    Mat4::from_cols(
        m.x_axis.extend(0.),
        m.y_axis.extend(0.),
        m.z_axis.extend(0.),
        t.extend(1.),
    )
}

/// Map a source segment onto a measured target, including the skinned surface
/// between pivots. Stretch only along the segment and retain the captured twist.
fn segment(a: Vec3, b: Vec3, x: Vec3, y: Vec3, thickness: f32) -> Mat4 {
    let src = b - a;
    let dst = y - x;
    let mut linear = Mat3::IDENTITY * thickness;
    if src.length_squared() > 1e-10 && dst.length_squared() > 1e-10 {
        let axis = src.normalize();
        let rot = Quat::from_rotation_arc(axis, dst.normalize());
        let rank_one = Mat3::from_cols(axis * axis.x, axis * axis.y, axis * axis.z);
        linear =
            Mat3::from_quat(rot) * (linear + rank_one * (dst.length() / src.length() - thickness));
    }
    affine(linear, x - linear * a)
}

/// Two-link solution for devices with just a wrist/ankle tracker. Prefer the
/// captured elbow/knee plane. The anatomical fallback handles straight chains.
fn bend(start: Vec3, end: Vec3, pole: Vec3, fallback: Vec3, a: f32, b: f32) -> Vec3 {
    let delta = end - start;
    let axis = delta.normalize_or(Vec3::NEG_Y);
    let d = delta.length().max(1e-5);
    let along = ((a * a - b * b + d * d) / (2. * d)).clamp(-a, a);
    let reject = |v: Vec3| v - axis * v.dot(axis);
    let pole = reject(pole)
        .try_normalize()
        .or_else(|| reject(fallback).try_normalize())
        .unwrap_or_else(|| axis.any_orthonormal_vector());
    start + axis * along + pole * (a * a - along * along).max(0.).sqrt()
}

#[derive(Default)]
pub struct BodyFit {
    // Indexed by bone. Reused across frames and inherited by unmapped twists,
    // fingers and accessories without touching the rest or inverse-bind pose.
    corrections: Vec<Option<Mat4>>,
}

impl BodyFit {
    pub fn supported(body: &BodyRig) -> bool {
        Self::torso_mapped(|j| body.indices.contains_key(&j))
    }
    pub fn torso_mapped(has: impl Fn(Joint) -> bool) -> bool {
        [Hips, LeftUpperArm, RightUpperArm, Head]
            .into_iter()
            .all(has)
    }

    pub fn apply(
        &mut self,
        sk: &mut Skeleton,
        body: &BodyRig,
        pose: &Pose,
        mut eye: EyePose,
        person: Wearer,
    ) -> Option<EyePose> {
        if !person.valid() || !Self::supported(body) {
            return None;
        }
        let id = |j| body.indices[&j];
        let position = |j| sk.world_pos(id(j));
        let bind = |j| sk.bones[id(j)].rest_world_mat.w_axis.truncate();
        let center = |l, r| (position(l) + position(r)) * 0.5;
        let shoulder = center(LeftUpperArm, RightUpperArm);
        let hip = position(Hips);
        let head = position(Head);
        let across = position(LeftUpperArm) - position(RightUpperArm);
        // Measure *change* from the bind torso. Some artists place the
        // shoulder line behind the pelvis even in a neutral standing pose.
        // That offset is not a tilt sensor and must not pitch the camera.
        let basis = |y: Vec3, z: Vec3| Mat3::from_cols(y.cross(z), y, z);
        let rest_axis = (bind(LeftUpperArm) + bind(RightUpperArm)) * 0.5 - bind(Hips);
        let rest_torso = rest_axis.length();
        let rest_up = rest_axis.try_normalize()?;
        let rest_forward = (bind(LeftUpperArm) - bind(RightUpperArm))
            .cross(rest_up)
            .try_normalize()?;
        let raw_up = (shoulder - hip).try_normalize()?;
        let raw_forward = across.cross(raw_up).try_normalize()?;
        let motion = basis(raw_up, raw_forward) * basis(rest_up, rest_forward).transpose();
        let up = (motion * Vec3::Y).try_normalize()?;
        let side = across.try_normalize()?;
        let forward = side.cross(up).try_normalize()?;
        let torso = (person.shoulder_height - person.hip_height) * 0.01;
        let scale = (torso / rest_torso.max(0.001)).clamp(0.05, 20.);
        let neck = (person.eye_height - person.shoulder_height - person.eye_rise) * 0.01;
        let measured_shoulders = midpoint(pose, LeftUpperArm, RightUpperArm);
        let measured_hips = pelvis(pose);
        let width = person.shoulder_width * 0.01;
        let target_across = measured(pose, LeftUpperArm)
            .zip(measured(pose, RightUpperArm))
            .map(|(l, r)| l - r)
            .unwrap_or(side * width);
        if !(0.3..=1.8).contains(&(target_across.length() / width)) {
            return None;
        }
        // Fit torso width separately from its height. Do not scale depth by
        // height for stylised short torsos with very large shoulders.
        let torso_basis = Mat3::from_cols(across, shoulder - hip, raw_forward);
        let target_up = match measured_shoulders.zip(measured_hips) {
            Some((s, h)) => (s - h).try_normalize()?,
            None => up,
        };
        let target_side = target_across.try_normalize()?;
        if target_up.dot(target_side).abs() > 0.85 {
            return None;
        }
        let target_forward = target_side.cross(target_up).try_normalize()?;
        // Align untracked segments with the measured torso, even if no
        // pelvis/chest rotation is sent. A captured absolute axis wins.
        let align = basis(target_up, target_forward) * basis(up, forward).transpose();
        let absolute = matches!(
            pose.space,
            crate::body::Space::WorldAbsolute | crate::body::Space::WorldDelta
        );
        let direction = |j, v: Vec3| {
            if absolute && pose.joints.contains_key(&j) {
                v
            } else {
                align * v
            }
        };
        // Local head rotation follows the wearer when a source reports
        // measured shoulders and hips instead of rotating the torso joints.
        // A world-space head rotation already includes this displacement.
        if !absolute {
            eye.forward = (align * eye.forward).try_normalize()?;
            eye.up = (align * eye.up).try_normalize()?;
        }
        let eye_delta = (eye.forward * person.eye_forward + eye.up * person.eye_rise) * 0.01;
        // With a head sensor but no neck sensor, split the nod between neck
        // and skull. The optical centre travels forward as the wearer looks
        // down. Never add a synthetic offset to measured world coordinates.
        let neck_axis = if pose.joints.contains_key(&Neck) && body.indices.contains_key(&Neck) {
            direction(Neck, head - shoulder).normalize_or(target_up)
        } else {
            // The projected gaze changes sign when looking past straight
            // down. Interpolate the skull up axis instead, including roll.
            let tilt = Quat::from_rotation_arc(target_up, eye.up);
            (Quat::IDENTITY.slerp(tilt, 0.55) * target_up).normalize_or(target_up)
        };
        let head_delta = neck_axis * neck;
        let measured_eyes = optical_center(pose);
        let measured_head = measured(pose, Head).or_else(|| measured_eyes.map(|c| c - eye_delta));
        let new_hip = measured_hips
            .or_else(|| measured_shoulders.map(|v| v - target_up * torso))
            .or_else(|| measured_head.map(|v| v - head_delta - target_up * torso))
            .unwrap_or_else(|| {
                Vec3::Y * (person.hip_height * 0.01) + Vec3::from(pose.root.unwrap_or_default())
            });
        let new_shoulder = measured_shoulders.unwrap_or(new_hip + target_up * torso);
        let new_head = measured_head.unwrap_or(new_shoulder + head_delta);
        let original_eye = eye.position;
        eye.position = measured_eyes.unwrap_or(new_head + eye_delta);
        // Drop incoherent frames instead of letting a lost tracker stretch the
        // avatar across the room or place the camera inside the torso.
        if !(0.3..=1.8).contains(&(new_shoulder.distance(new_hip) / torso))
            || !(0.025..=0.65).contains(&eye.position.distance(new_shoulder))
            || new_head.distance(eye.position) > 0.4
        {
            return None;
        }
        self.corrections.clear();
        self.corrections.resize(sk.bones.len(), None);
        let corrections = &mut self.corrections;
        let width_scale = target_across.length() / across.length().max(0.001);
        let thickness = width_scale.min(scale).max(0.05);
        if torso_basis.determinant().abs() < 1e-7 {
            return None;
        }
        let linear = Mat3::from_cols(
            target_across,
            new_shoulder - new_hip,
            target_forward * thickness * (person.depth_percent * 0.01),
        ) * torso_basis.inverse();
        let trunk = affine(linear, new_hip - linear * hip);
        for j in [Hips, Spine, Chest, LeftShoulder, RightShoulder] {
            if let Some(&i) = body.indices.get(&j) {
                corrections[i] = Some(trunk);
            }
        }
        if let Some(&i) = body.indices.get(&Neck) {
            corrections[i] = Some(segment(shoulder, head, new_shoulder, new_head, thickness));
        }
        let translate = |from, to| affine(Mat3::IDENTITY * thickness, to - from * thickness);
        // Fit both the skull pivot and the authored optical centre. Camera
        // orientation comes from the unscaled 3D pose, never from this stretch.
        corrections[id(Head)] = Some(segment(
            head,
            original_eye,
            new_head,
            eye.position,
            thickness,
        ));
        let hips_axis = if body.indices.contains_key(&LeftUpperLeg)
            && body.indices.contains_key(&RightUpperLeg)
        {
            (position(LeftUpperLeg) - position(RightUpperLeg)).normalize_or(side)
        } else {
            side
        };
        for (which, [start, mid, end]) in CHAINS.into_iter().enumerate() {
            let Some(&first) = body.indices.get(&start) else {
                continue;
            };
            let arm = which < 2;
            let sign = if which % 2 == 0 { 1. } else { -1. };
            let (center, lateral, first_cm, second_cm) = if arm {
                (
                    new_shoulder,
                    target_across,
                    person.upper_arm,
                    person.forearm,
                )
            } else {
                (
                    new_hip,
                    direction(Hips, hips_axis) * person.hip_width * 0.01,
                    person.thigh,
                    person.shin,
                )
            };
            let src = position(start);
            let x = measured(pose, start).unwrap_or(center + lateral * (0.5 * sign));
            if x.distance(center) > 0.7 {
                return None;
            }
            corrections[first] = Some(translate(src, x));
            let Some(&second) = body.indices.get(&mid) else {
                continue;
            };
            let elbow = position(mid);
            let a = first_cm * 0.01;
            let b = second_cm * 0.01;
            let target = measured(pose, end);
            let mut y = measured(pose, mid)
                .unwrap_or_else(|| x + direction(start, elbow - src).normalize_or(-target_up) * a);
            if let Some(z) = target.filter(|_| measured(pose, mid).is_none()) {
                let fallback = if arm {
                    target_side * sign - target_forward
                } else {
                    target_forward
                };
                let pole = if pose.joints.contains_key(&start) {
                    direction(start, elbow - src)
                } else {
                    fallback
                };
                y = bend(x, z, pole, fallback, a, b);
            }
            if !(0.3..=1.8).contains(&(x.distance(y) / a)) {
                return None;
            }
            corrections[first] = Some(segment(src, elbow, x, y, thickness));
            corrections[second] = Some(translate(elbow, y));
            let Some(&last) = body.indices.get(&end) else {
                continue;
            };
            let wrist = position(end);
            let z = target
                .unwrap_or_else(|| y + direction(mid, wrist - elbow).normalize_or(-target_up) * b);
            if !(0.3..=1.8).contains(&(y.distance(z) / b)) {
                return None;
            }
            corrections[second] = Some(segment(elbow, wrist, y, z, thickness));
            // A supplied toe or middle knuckle fixes the direction and
            // length of the foot or palm. Otherwise honour the rotation, or
            // let an untracked hand follow its forearm.
            let tip = [LeftMiddleProximal, RightMiddleProximal, LeftToes, RightToes][which];
            if let (Some(&joint), Some(goal)) = (body.indices.get(&tip), measured(pose, tip)) {
                if !(0.005..=0.45).contains(&goal.distance(z)) {
                    return None;
                }
                corrections[last] = Some(segment(wrist, sk.world_pos(joint), z, goal, thickness));
            } else {
                let rotation = if pose.joints.contains_key(&end) && absolute {
                    Mat3::IDENTITY
                } else if pose.joints.contains_key(&end) || !arm {
                    align
                } else {
                    Mat3::from_quat(Quat::from_rotation_arc(
                        (wrist - elbow).normalize_or(-up),
                        (z - y).normalize_or(-target_up),
                    ))
                };
                let m = rotation * thickness;
                corrections[last] = Some(affine(m, z - m * wrist));
            }
        }
        for &i in &sk.eval_order {
            let bone = &mut sk.bones[i];
            let correction = corrections[i]
                .or_else(|| bone.parent.and_then(|p| corrections[p]))
                .unwrap_or(trunk);
            corrections[i] = Some(correction);
            bone.world_mat = correction * bone.world_mat;
            if !bone.world_mat.is_finite() {
                return None;
            }
        }
        Some(eye)
    }
}
