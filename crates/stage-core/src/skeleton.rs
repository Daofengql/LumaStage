use glam::{Mat4, Quat, Vec3};
use std::collections::HashMap;

#[derive(Clone)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub rest_local_pos: Vec3,
    pub rest_local_rot: Quat,
    pub rest_local_scale: Vec3,
    pub local_pos: Vec3,
    pub local_rot: Quat,
    pub local_scale: Vec3,
    pub world_mat: Mat4,
    pub rest_world_mat: Mat4,
    pub inv_bind: Mat4,
    pub is_joint: bool,
}

pub struct Skeleton {
    pub bones: Vec<Bone>,
    pub node_to_bone: HashMap<usize, usize>,
    pub name_to_bone: HashMap<String, usize>,
    pub joint_bones: Vec<usize>,
    pub eval_order: Vec<usize>,
}

impl Skeleton {
    pub fn is_ancestor(&self, ancestor: usize, mut id: usize) -> bool {
        while let Some(parent) = self.bones[id].parent {
            if parent == ancestor {
                return true;
            }
            id = parent;
        }
        false
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.name_to_bone.get(name).copied()
    }

    pub fn reset_to_rest(&mut self) {
        for b in &mut self.bones {
            b.local_pos = b.rest_local_pos;
            b.local_rot = b.rest_local_rot;
            b.local_scale = b.rest_local_scale;
        }
    }

    pub fn update_world_matrices(&mut self) {
        for &idx in &self.eval_order {
            let local = Mat4::from_scale_rotation_translation(
                self.bones[idx].local_scale,
                self.bones[idx].local_rot,
                self.bones[idx].local_pos,
            );
            let wm = match self.bones[idx].parent {
                Some(p) => self.bones[p].world_mat * local,
                None => local,
            };
            self.bones[idx].world_mat = wm;
        }
    }

    pub(crate) fn rest_pos(&self, idx: usize) -> Vec3 {
        self.bones[idx].rest_world_mat.w_axis.truncate()
    }

    pub(crate) fn rest_parent(&self, idx: usize) -> Mat4 {
        self.bones[idx]
            .parent
            .map_or(Mat4::IDENTITY, |p| self.bones[p].rest_world_mat)
    }

    pub fn world_pos(&self, idx: usize) -> Vec3 {
        self.bones[idx].world_mat.transform_point3(Vec3::ZERO)
    }

    pub fn world_rot(&self, idx: usize) -> Quat {
        let (_, r, _) = self.bones[idx].world_mat.to_scale_rotation_translation();
        r.normalize()
    }

    pub fn set_world_rot(&mut self, idx: usize, world_rot: Quat) {
        let parent_rot = match self.bones[idx].parent {
            Some(p) => self.world_rot(p),
            None => Quat::IDENTITY,
        };
        let local_rot = (parent_rot.inverse() * world_rot).normalize();
        self.bones[idx].local_rot = local_rot;
        self.update_subtree(idx);
    }

    pub fn update_subtree(&mut self, root_idx: usize) {
        let mut stack = vec![root_idx];
        while let Some(idx) = stack.pop() {
            let local = Mat4::from_scale_rotation_translation(
                self.bones[idx].local_scale,
                self.bones[idx].local_rot,
                self.bones[idx].local_pos,
            );
            let wm = match self.bones[idx].parent {
                Some(p) => self.bones[p].world_mat * local,
                None => local,
            };
            self.bones[idx].world_mat = wm;
            for i in 0..self.bones[idx].children.len() {
                stack.push(self.bones[idx].children[i]);
            }
        }
    }

    pub fn write_skin_matrices(&self, out: &mut [Mat4]) {
        let n = self.joint_bones.len().min(out.len());
        for (i, slot) in out.iter_mut().take(n).enumerate() {
            let b = &self.bones[self.joint_bones[i]];
            *slot = b.world_mat * b.inv_bind;
        }
        for slot in &mut out[n..] {
            *slot = Mat4::IDENTITY;
        }
    }
}

/// A rotation expressed in a parent frame is only length preserving if that
/// frame is orthogonal and uniformly scaled. Equal axis lengths alone can
/// hide shear from rotated helpers beneath a non-uniform scale.
pub(crate) fn rigid_rotation(m: Mat4) -> Option<Quat> {
    let [x, y, z] = [m.x_axis, m.y_axis, m.z_axis].map(|axis| axis.truncate());
    let scale = x.length().max(y.length()).max(z.length());
    if !m.is_finite() || !scale.is_finite() || scale <= 0. {
        return None;
    }
    let [x, y, z] = [x, y, z].map(|v| v / scale);
    if [x, y, z].iter().any(|v| v.length_squared() < 0.9998)
        || x.dot(y).abs() > 1e-4
        || !x.cross(y).abs_diff_eq(z, 3e-4)
    {
        return None;
    }
    Some(Quat::from_mat3(&glam::Mat3::from_cols(x, y, z)).normalize())
}

// Unlike a thresholded shortest-arc approximation, preserve tiny movements
// close to parallel. Callers split antipodal turns into two unambiguous arcs.
pub(crate) fn swing_arc(from: Vec3, to: Vec3) -> Quat {
    let cross = from.cross(to);
    Quat::from_xyzw(
        cross.x,
        cross.y,
        cross.z,
        (from + to).length_squared() * 0.5,
    )
    .normalize()
}

/// Two-link solution for devices with just a wrist/ankle tracker. Prefer the
/// captured elbow/knee plane. The anatomical fallback handles straight chains.
pub(crate) fn bend(start: Vec3, end: Vec3, pole: Vec3, fallback: Vec3, a: f32, b: f32) -> Vec3 {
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
