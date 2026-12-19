//! Two-link stance with independently solved knees and fixed ankle transforms.
use super::{overrides, smooth, Frame, Pivot};
use crate::{
    body::{
        BodyRig,
        Joint::{self, *},
    },
    skeleton::{bend, rigid_rotation, swing_arc},
    Skeleton,
};
use glam::{Mat4, Quat, Vec3};

struct Leg {
    thigh: Pivot,
    shin: Pivot,
    foot: Pivot,
    start: Vec3,
    upper: Vec3,
    lower: Vec3,
    ankle: Vec3,
    pole: Vec3,
    a: f32,
    b: f32,
}

impl Leg {
    // All geometry is in the pelvis's bind space. A rotated or scaled
    // armature above the pelvis is common to the entire solution.
    fn new(
        s: &Skeleton,
        rig: &BodyRig,
        space: Mat4,
        hips: usize,
        roles: [Joint; 3],
        up: Vec3,
    ) -> Option<Self> {
        let [Some(u), Some(k), Some(f)] = roles.map(|r| rig.indices.get(&r).copied()) else {
            return None;
        };
        if !s.is_ancestor(hips, u) || !s.is_ancestor(u, k) || !s.is_ancestor(k, f) {
            return None;
        }
        let [start, knee, ankle] = [u, k, f].map(|i| space.transform_point3(s.rest_pos(i)));
        let upper = knee - start;
        let lower = ankle - knee;
        let (a, b) = (upper.length(), lower.length());
        let axis = (ankle - start).try_normalize()?;
        if a.min(b) < 1e-5 || (start - ankle).dot(up) < (a + b) * 0.72 {
            return None;
        }
        Some(Self {
            thigh: Pivot::new(s, u, space)?,
            shin: Pivot::new(s, k, space)?,
            foot: Pivot::new(s, f, space)?,
            start,
            upper,
            lower,
            ankle,
            pole: upper.reject_from_normalized(axis),
            a,
            b,
        })
    }

    fn reach_drop(&self, offset: Vec3, turn: Quat, up: Vec3) -> f32 {
        let delta = turn * self.start + offset - self.ankle;
        let lateral = delta.reject_from_normalized(up);
        let reach = self.a + self.b;
        delta.dot(up) - (reach * reach - lateral.length_squared()).max(0.).sqrt()
    }

    fn plant(&self, s: &mut Skeleton, offset: Vec3, turn: Quat, forward: Vec3, weight: f32) {
        let start = turn * self.start + offset;
        // A nearly straight bind pose has an ambiguous bend plane. Gently
        // favour a forward knee, retaining an existing bend and its handedness.
        let reach = self.a + self.b;
        let bias = (0.055 * reach - self.pole.length()).max(0.);
        // A slightly reverse-bent leg must not flip through a straight
        // knee as the idle weight changes. Ignore numerical noise at bind.
        let pole = if self.pole.length() < 1e-5 * reach {
            forward
        } else {
            let direction = if self.pole.dot(forward) < 0. { -1. } else { 1. };
            self.pole + forward * (direction * bias * weight)
        };
        let knee = bend(start, self.ankle, pole, forward, self.a, self.b);
        let upper = swing_arc(self.upper / self.a, (knee - start).normalize());
        let lower = swing_arc(self.lower / self.b, (self.ankle - knee).normalize());
        self.thigh.turn(s, turn.inverse() * upper);
        self.shin.turn(s, upper.inverse() * lower);
        self.foot.turn(s, lower.inverse());
    }
}

const LEG_ROLES: [Joint; 9] = [
    Hips,
    LeftUpperLeg,
    LeftLowerLeg,
    LeftFoot,
    LeftToes,
    RightUpperLeg,
    RightLowerLeg,
    RightFoot,
    RightToes,
];

pub(super) struct Stance {
    hips: usize,
    legs: [Leg; 2],
    up: Vec3,
    side: Vec3,
    forward: Vec3,
    length: f32,
    stride: f32,
    recovery: f32,
}

impl Stance {
    pub(super) fn reset(&mut self) {
        self.recovery = 1.;
    }

    pub(super) fn allows_balance(&self, s: &Skeleton, id: usize) -> bool {
        s.is_ancestor(self.hips, id) && self.legs.iter().all(|l| !s.is_ancestor(id, l.foot.id))
    }

    pub(super) fn new(s: &Skeleton, rig: &BodyRig) -> Option<Self> {
        let hips = *rig.indices.get(&Hips)?;
        // A turn under non-uniform scale would change segment lengths.
        rigid_rotation(s.bones[hips].rest_world_mat)?;
        let space = s.bones[hips].rest_world_mat.inverse();
        let up = space.transform_vector3(Vec3::Y).try_normalize()?;
        let left = Leg::new(
            s,
            rig,
            space,
            hips,
            [LeftUpperLeg, LeftLowerLeg, LeftFoot],
            up,
        )?;
        let right = Leg::new(
            s,
            rig,
            space,
            hips,
            [RightUpperLeg, RightLowerLeg, RightFoot],
            up,
        )?;
        if s.is_ancestor(left.thigh.id, right.foot.id)
            || s.is_ancestor(right.thigh.id, left.foot.id)
        {
            return None;
        }
        let side = (left.start - right.start)
            .reject_from_normalized(up)
            .try_normalize()?;
        let forward = side.cross(up);
        let length = (left.a + left.b).min(right.a + right.b);
        let width = (left.ankle - right.ankle).dot(side);
        if width < length * 0.04 {
            return None;
        }
        Some(Self {
            hips,
            legs: [left, right],
            up,
            side,
            forward,
            length,
            stride: (length * 0.055).min(width * 0.18),
            recovery: 1.,
        })
    }

    pub(super) fn apply(&mut self, s: &mut Skeleton, frame: &Frame) -> f32 {
        let affects = |id| {
            self.legs
                .iter()
                .any(|leg| id == leg.foot.id || s.is_ancestor(id, leg.foot.id))
        };
        if frame
            .input
            .is_some_and(|f| f.pose.root.is_some() || f.pose.screen_root.is_some())
            || frame.driven(&LEG_ROLES)
            || overrides(frame.input, s, affects)
        {
            self.recovery = 0.;
            return 0.;
        }
        self.recovery = (self.recovery + frame.dt * 2.).min(1.);
        let amount = frame.amount
            * smooth(self.recovery)
            * (1. - frame.player.rotation_weight(s, frame.dt, affects));
        if amount <= 0. {
            return 0.;
        }
        let shift = frame.shift * amount;
        let turn = Quat::from_axis_angle(self.forward, 0.019 * shift)
            * Quat::from_axis_angle(self.up, -0.028 * shift);
        let mut offset = self.side * (self.stride * shift)
            + self.forward * (self.length * amount * 0.009 * (0.84 * frame.t - 0.7).sin());
        // Lower just enough to keep both ankles reachable. The supporting
        // leg straightens as the opposite knee softens. No animated scale.
        let [l, r] = self
            .legs
            .each_ref()
            .map(|leg| leg.reach_drop(offset, turn, self.up));
        let softness = self.length * 0.0015 * amount;
        let required = 0.5 * (l + r + ((l - r).powi(2) + softness.powi(2)).sqrt());
        let settle = self.length * (0.0026 - 0.0011 * frame.breath) * amount;
        offset -= self.up * (required.max(0.) + settle);
        let hip = &mut s.bones[self.hips];
        hip.local_pos += hip.rest_local_rot * (hip.rest_local_scale * offset);
        hip.local_rot = (hip.rest_local_rot * turn).normalize();
        for leg in &self.legs {
            leg.plant(s, offset, turn, self.forward, amount);
        }
        shift
    }
}
