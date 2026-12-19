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
