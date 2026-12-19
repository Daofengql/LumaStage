//! Bind-relative arm relaxation, shoulder motion and hip clearance.
use super::{overrides, smooth, Frame, Pivot, Release};
use crate::hands::DIGITS;
use crate::{
    body::{
        BodyRig,
        Joint::{self, *},
        ARM_ROLES,
    },
    LoadedModel, Skeleton,
};
use glam::{Mat4, Quat, Vec3};

/// Measure the silhouette near the pelvis once in character coordinates.
/// Include helper joints along the thigh, excluding unrelated branches.
/// The outer 2% of samples are ignored so a stray vertex cannot push an
/// entire arm out. A fixed histogram bounds temporary memory on dense meshes.
pub(super) fn hip_width(model: &LoadedModel, rig: &BodyRig) -> [f32; 2] {
    let Some(&hips) = rig.indices.get(&Hips) else {
        return [0.; 2];
    };
    let s = &model.skeleton;
    let centre = s.rest_pos(hips);
    let side = rig.facing * Vec3::X;
    let forward = rig.facing * Vec3::Z;
    let span = rig
        .arms
        .iter()
        .flatten()
        .map(|arm| {
            s.rest_pos(arm.upper).distance(s.rest_pos(arm.lower))
                + s.rest_pos(arm.lower).distance(s.rest_pos(arm.hand))
        })
        .fold(0f32, f32::max);
    if !span.is_finite() || span <= 0. {
        return [0.; 2];
    }
    let extent = 0.5 * rig.screen_root_unit_m().unwrap_or(span).min(span);
    let legs = [[LeftUpperLeg, LeftLowerLeg], [RightUpperLeg, RightLowerLeg]];
    let skin: Vec<_> = s
        .joint_bones
        .iter()
        .map(|&id| {
            let b = &s.bones[id];
            let body = id == hips
                || legs.iter().any(|[thigh, knee]| {
                    rig.indices.get(thigh).is_some_and(|&u| {
                        id == u
                            || (s.is_ancestor(hips, id) && s.is_ancestor(id, u))
                            || (s.is_ancestor(u, id)
                                && rig.indices.get(knee).is_some_and(|&k| s.is_ancestor(id, k)))
                    })
                });
            (body, b.rest_world_mat * b.inv_bind)
        })
        .collect();
    const BINS: usize = 128;
    let mut samples = [[0usize; BINS]; 2];
    for v in model.primitives.iter().flat_map(|prim| &prim.vertices) {
        let mut weight = 0.;
        let mut pos = Vec3::ZERO;
        for (joint, w) in v.joints.into_iter().zip(v.weights) {
            if w > 0. {
                let (body, transform) = skin[joint as usize];
                if body {
                    weight += w;
                }
                pos += transform.transform_point3(v.pos.into()) * w;
            }
        }
        let p = pos - centre;
        if weight >= 0.5 && p.y.abs() < extent && p.dot(forward).abs() < extent {
            let x = p.dot(side);
            if x != 0. && x.abs() <= span {
                let bin = (x.abs() / span * (BINS - 1) as f32).round() as usize;
                samples[usize::from(x < 0.)][bin] += 1;
            }
        }
    }
    samples.map(|histogram| {
        let mut skip = histogram.iter().sum::<usize>() / 50;
        for (bin, n) in histogram.into_iter().enumerate().rev() {
            if n > skip {
                return span * bin as f32 / (BINS - 1) as f32;
            }
            skip -= n;
        }
        0.
    })
}

pub(super) struct Arm {
    roles: [Joint; 4],
    shoulder: Option<Pivot>,
    upper: Pivot,
    lower: Pivot,
    hand: Pivot,
    sign: f32,
    upper_link: Vec3,
    lower_link: Vec3,
    hang: Quat,
    bend: Quat,
    clearance: f32,
    length: f32,
    relax: f32,
    release: Release,
    shoulder_release: Release,
}

impl Arm {
    pub(super) fn new(s: &Skeleton, rig: &BodyRig, side: usize, hip_width: f32) -> Option<Self> {
        let roles = ARM_ROLES[side];
        let chain = rig.arms[side]?;
        let (sh, u, l, h, sign) = (
            chain.shoulder,
            chain.upper,
            chain.lower,
            chain.hand,
            chain.sign,
        );
        let to_body = rig.facing.inverse();
        let upper_link = to_body * (s.rest_pos(l) - s.rest_pos(u));
        let lower_link = to_body * (s.rest_pos(h) - s.rest_pos(l));
        let length = upper_link.length() + lower_link.length();
        let upper_rest = upper_link.try_normalize()?;
        let lower_rest = lower_link.try_normalize()?;
        let outward = (upper_rest.x * sign).clamp(0.18, 0.30) + 0.018 * sign;
        let hang = Quat::from_rotation_arc(
            upper_rest,
            Vec3::new(sign * outward, -1., -0.14).normalize(),
        );
        let forearm = Vec3::new(sign * 0.055, -1., 0.33 + sign * 0.045).normalize();
        let bend = Quat::from_rotation_arc(hang * lower_rest, forearm);
        // Reserve room for curled fingertips, or a glove if fingers are
        // unmapped. Limit the influence of bulky outfits and unusual rigs.
        let hand_length = DIGITS[side]
            .iter()
            .flatten()
            .filter_map(|role| rig.indices.get(role))
            .filter(|&&id| s.is_ancestor(h, id))
            .map(|&id| s.rest_pos(h).distance(s.rest_pos(id)))
            .fold(0., f32::max);
        let shoulder = rig.indices.get(&Hips).map_or(0., |&id| {
            (to_body * (s.rest_pos(u) - s.rest_pos(id))).x * sign
        });
        let gap = if hand_length > 0. {
            hand_length * 0.30 + length * 0.035
        } else {
            length * 0.225
        };
        let clearance = if hip_width > 0. {
            (hip_width - shoulder + gap).clamp(0.06 * length, 0.26 * length)
        } else {
            length * 0.09
        };
        let pivot = |id| Pivot::new(s, id, Mat4::from_quat(to_body));
        // Keep intentionally folded or raised poses. Straight A/T poses, and
        // slightly flexed arms near the sides, can settle to a neutral hang.
        let relax = smooth((upper_rest.dot(lower_rest) - 0.50) / 0.33)
            * smooth((0.55 - upper_rest.y) / 0.5)
            // A straight arm reaching ahead or across the body is also an
            // authored pose, unlike an exported A or T pose.
            * smooth((0.80 - upper_rest.z.abs()) / 0.35)
            * smooth((upper_rest.x * sign + 0.30) / 0.25);
        Some(Self {
            roles,
            sign,
            shoulder: sh.and_then(pivot),
            upper: pivot(u)?,
            lower: pivot(l)?,
            hand: pivot(h)?,
            upper_link,
            lower_link,
            hang,
            bend,
            length,
            clearance,
            relax,
            release: Release::new([u, l]),
            shoulder_release: Release::new(sh),
        })
    }

    pub(super) fn can_relax(&self) -> bool {
        self.relax > 0.
    }

    pub(super) fn releases(&mut self) -> [&mut Release; 2] {
        [&mut self.shoulder_release, &mut self.release]
    }

    pub(super) fn apply(&mut self, s: &mut Skeleton, frame: &Frame) {
        let distal = self.hand.id;
        let top = self.upper.id;
        let affects = |id| id == top || (s.is_ancestor(top, id) && s.is_ancestor(id, distal));
        let tracked = frame.driven(&self.roles[1..3]) || overrides(frame.input, s, affects);
        // Clavicle-only tracking is common on bust rigs. It can carry the
        // hanging arm without forcing the elbow back to an exported T-pose.
        let at_shoulder = |id| {
            self.shoulder.as_ref().is_some_and(|sh| {
                id == sh.id || (s.is_ancestor(sh.id, id) && s.is_ancestor(id, top))
            })
        };
        let sh_tracked =
            tracked || frame.driven(&self.roles[..1]) || overrides(frame.input, s, at_shoulder);
        let sh_free = 1. - frame.player.rotation_weight(s, frame.dt, at_shoulder);
        let wrist_tracked = tracked
            || frame.driven(&self.roles[3..])
            || overrides(frame.input, s, |id| id == distal);
        let wave = frame.player.wave_weight(distal, frame.dt);
        let free = 1. - frame.player.rotation_weight(s, frame.dt, affects);
        let wrist_free =
            (1. - wave) * (1. - frame.player.rotation_weight(s, frame.dt, |id| id == distal));
        let side = self.sign;
        let t = frame.t;
        let trail = (1.19 * t + side * 0.81).sin();
        let swing = 0.64 * (0.78 * t - side * 0.9).sin() + 0.36 * trail;
        if free > 0. && !tracked {
            let rest = self.relax * free * frame.relax;
            let motion = free * frame.amount * (1. - wave);
            let shoulder = if let Some(sh) = self.shoulder.as_ref().filter(|_| !sh_tracked) {
                let q = Quat::from_rotation_z(
                    sh_free * motion * (side * frame.breath * 0.019 - frame.shift * 0.013),
                );
                sh.turn(s, q);
                q
            } else {
                Quat::IDENTITY
            };
            // Aim each segment from its own bind vector, carrying roll through
            // the elbow. This works with arbitrary local axes and twist bones.
            let upper =
                Quat::from_rotation_z(motion * (side * 0.036 * trail - frame.shift * 0.033))
                    * Quat::from_rotation_x(motion * 0.090 * swing)
                    * Quat::IDENTITY.slerp(self.hang, rest);
            let elbow = Quat::from_rotation_x(-motion * (0.055 * trail + 0.038 * frame.breath))
                * Quat::from_rotation_z(side * motion * 0.034 * (1.04 * t + side).sin())
                * Quat::IDENTITY.slerp(self.bend, rest);
            // Soften the inward part of the arc near the thigh. Correct only
            // the upper pivot, preserving arm lengths and the elbow angle.
            let reach = shoulder * (upper * self.upper_link + elbow * upper * self.lower_link);
            let gap = (self.clearance - side * reach.x) / self.length;
            let lift = 0.5 * (gap + gap.hypot(0.048)) * rest;
            self.upper
                .turn(s, Quat::from_rotation_z(side * lift) * upper);
            self.lower.turn(s, upper.inverse() * elbow * upper);
            if !wrist_tracked {
                let wrist = Quat::from_euler(
                    glam::EulerRot::YXZ,
                    side * (-0.14 * rest + 0.055 * motion * trail),
                    0.12 * rest + motion * 0.078 * (1.19 * t + side * 0.81 - 0.55).sin(),
                    side * (-0.055 * rest + motion * 0.040 * swing),
                );
                let parent = elbow * upper;
                self.hand.turn(
                    s,
                    parent.inverse() * Quat::IDENTITY.slerp(wrist, wrist_free) * parent,
                );
            }
        }
        self.shoulder_release
            .blend(s, sh_tracked, frame.dt, sh_free * free);
        self.release.blend(s, tracked, frame.dt, free);
    }
}
