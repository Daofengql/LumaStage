//! Head-mounted view for 3D motion capture. All authored directions are in
//! model bind space, independent of bone rolls and artist-specific local axes.
use crate::body::{BodyRig, Joint, Pose};
use crate::{LoadedModel, PrimitiveData, Skeleton};
use anyhow::{ensure, Context, Result};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FirstPersonDef {
    /// Relative to the bind head origin in model coordinates, in metres.
    pub eye_offset_m: Option<[f32; 3]>,
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub hide_meshes: Vec<String>,
    pub keep_meshes: Vec<String>,
}

impl Default for FirstPersonDef {
    fn default() -> Self {
        Self {
            eye_offset_m: None,
            forward: Vec3::Z.to_array(),
            up: Vec3::Y.to_array(),
            hide_meshes: vec![],
            keep_meshes: vec![],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EyePose {
    pub position: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
}

#[derive(Debug)]
pub struct FirstPersonRig {
    head: usize,
    inverse_bind: Mat4,
    pub rest: EyePose,
    hide_joints: Vec<bool>,
    hide_meshes: HashSet<String>,
    keep_meshes: HashSet<String>,
}

pub enum EyeIndices {
    All,
    Hidden,
    Subset(Vec<u32>),
}

impl FirstPersonRig {
    /// No first-person declaration and no eye pair is a normal third-person rig.
    /// A declaration, on the other hand, must be usable at import time.
    pub fn resolve(
        model: &LoadedModel,
        rig: &BodyRig,
        def: Option<&FirstPersonDef>,
    ) -> Result<Option<Self>> {
        let sk = &model.skeleton;
        let bone = |j| rig.indices.get(&j).copied();
        let pair = bone(Joint::LeftEye).zip(bone(Joint::RightEye));
        let head = bone(Joint::Head);
        if def.is_none() && (pair.is_none() || head.is_none()) {
            return Ok(None);
        }
        let head = head.context("第一人称需要绑定 head")?;
        let default = FirstPersonDef::default();
        let d = def.unwrap_or(&default);
        let pos = |id: usize| sk.bones[id].rest_world_mat.w_axis.truncate();
        let position = if let Some(offset) = d.eye_offset_m {
            ensure!(
                offset.iter().all(|n| n.abs() <= 10.),
                "第一人称眼位偏移超限"
            );
            pos(head) + Vec3::from(offset)
        } else {
            let (left, right) = pair.context("需要双眼绑定或 first_person.eye_offset_m")?;
            (pos(left) + pos(right)) * 0.5
        };
        let forward = Vec3::from(d.forward)
            .try_normalize()
            .context("第一人称前方无效")?;
        let up = Vec3::from(d.up)
            .try_normalize()
            .context("第一人称上方无效")?;
        let inverse_bind = sk.bones[head].rest_world_mat.inverse();
        ensure!(
            position.is_finite() && inverse_bind.is_finite() && forward.dot(up).abs() < 0.999,
            "第一人称视线和上方不能平行，头部变换必须可逆"
        );
        ensure!(
            d.hide_meshes.len() <= 256 && d.keep_meshes.len() <= 256,
            "第一人称网格数量超限"
        );
        let mut seen = HashSet::new();
        for name in d.hide_meshes.iter().chain(&d.keep_meshes) {
            ensure!(
                !name.trim().is_empty()
                    && seen.insert(name)
                    && model.primitives.iter().any(|p| &p.mesh_name == name),
                "第一人称网格不存在、重复或冲突 {name}"
            );
        }
        // Face joints can be on independent roots. For a single skinned body
        // classify *triangles*, never discard a whole mesh based on its name.
        let face = [
            Some(head),
            bone(Joint::LeftEye),
            bone(Joint::RightEye),
            bone(Joint::Jaw),
        ];
        let hide_joints = sk
            .joint_bones
            .iter()
            .map(|&i| {
                face.iter()
                    .flatten()
                    .any(|&root| root == i || sk.is_ancestor(root, i))
            })
            .collect();
        Ok(Some(Self {
            head,
            inverse_bind,
            rest: EyePose {
                position,
                forward,
                up,
            },
            hide_joints,
            hide_meshes: d.hide_meshes.iter().cloned().collect(),
            keep_meshes: d.keep_meshes.iter().cloned().collect(),
        }))
    }

    pub fn eyes(&self, sk: &Skeleton) -> Option<EyePose> {
        // Track the eye midpoint rigidly with the skull. Eyeball rotations,
        // blinking and the normal stage camera must never steer this view.
        let delta = sk.bones[self.head].world_mat * self.inverse_bind;
        let position = delta.transform_point3(self.rest.position);
        let forward = delta.transform_vector3(self.rest.forward).try_normalize()?;
        let right = forward
            .cross(delta.transform_vector3(self.rest.up))
            .try_normalize()?;
        position.is_finite().then_some(EyePose {
            position,
            forward,
            up: right.cross(forward),
        })
    }

    pub fn indices(&self, p: &PrimitiveData) -> EyeIndices {
        if self.hide_meshes.contains(&p.mesh_name) {
            return EyeIndices::Hidden;
        }
        if self.keep_meshes.contains(&p.mesh_name) {
            return EyeIndices::All;
        }
        let hidden: Vec<bool> = p
            .vertices
            .iter()
            .map(|v| {
                v.joints
                    .iter()
                    .zip(v.weights)
                    .filter_map(|(&j, w)| (w > 0. && self.hide_joints[j as usize]).then_some(w))
                    .sum::<f32>()
                    >= 0.5
            })
            .collect();
        if hidden.iter().all(|&x| x) {
            return EyeIndices::Hidden;
        }
        if hidden.iter().all(|&x| !x) {
            return EyeIndices::All;
        }
        let indices: Vec<_> = p
            .indices
            .chunks_exact(3)
            .filter(|tri| tri.iter().all(|&i| !hidden[i as usize]))
            .flatten()
            .copied()
            .collect();
        match indices.len() {
            0 => EyeIndices::Hidden,
            n if n == p.indices.len() => EyeIndices::All,
            _ => EyeIndices::Subset(indices),
        }
    }
}

impl Pose {
    /// This is deliberately stricter than normal camera/device fusion.
    pub fn is_head_tracked_3d(&self) -> bool {
        self.joints.contains_key(&Joint::Head)
            && self.directions.is_empty()
            && self.hands.is_empty()
            && self.screen_root.is_none()
            && self.valid()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AvatarManifest, RigAnimState};
    use glam::Quat;

    fn sample() -> (LoadedModel, AvatarManifest) {
        let model = crate::gltf_loader::load_glb_model(include_bytes!(
            "../../../examples/avatars/nova-motion/model.glb"
        ))
        .unwrap();
        let m = serde_json::from_str(include_str!(
            "../../../examples/avatars/nova-motion/manifest.json"
        ))
        .unwrap();
        (model, m)
    }

    #[test]
    fn eyes_track_head_with_roll_and_root_and_ignore_idle() {
        let (mut model, m) = sample();
        let mut rig = RigAnimState::new(&model, &m).unwrap();
        let head = rig.body.indices[&Joint::Head];
        let base = model.skeleton.world_pos(head);
        let rest = rig.first_person.as_ref().unwrap().rest;
        let delta = Vec3::new(0.45, -0.1, -1.);
        let rot = Quat::from_euler(glam::EulerRot::YXZ, 0.7, 1.2, -0.5);
        let mut pose = Pose {
            root: Some(delta.to_array()),
            ..Default::default()
        };
        assert!(rig.update_first_person(&mut model, &pose).is_none());
        pose.joints.insert(Joint::Head, rot.to_array());
        rig.cursor_ndc = (0.5, 0.7);
        rig.actions.play("@nod");
        for _ in 0..3 {
            let eye = rig.update_first_person(&mut model, &pose).unwrap();
            assert!(eye
                .position
                .abs_diff_eq(base + delta + rot * (rest.position - base), 1e-5));
            assert!(eye.forward.abs_diff_eq(rot * Vec3::Z, 1e-5));
            assert!(eye.up.abs_diff_eq(rot * Vec3::Y, 1e-5));
        }
        pose.screen_root = Some([0., 0.]);
        pose.root = None;
        assert!(rig.update_first_person(&mut model, &pose).is_none());
        pose.screen_root = None;
        pose.directions.insert(Joint::LeftUpperArm, [1., 0.]);
        assert!(rig.update_first_person(&mut model, &pose).is_none());
    }

    #[test]
    fn automatic_midpoint_and_rotated_bind_axes() {
        let (mut model, mut m) = sample();
        let sk = &mut model.skeleton;
        let head = sk.find(&m.rig.humanoid[&Joint::Head]).unwrap();
        let spin = Quat::from_rotation_z(1.);
        sk.bones[head].rest_world_mat *= Mat4::from_quat(spin);
        sk.bones[head].world_mat = sk.bones[head].rest_world_mat;
        // Reuse two independent joints as eye pivots in this fixture.
        let left = m.rig.humanoid.remove(&Joint::LeftHand).unwrap();
        let right = m.rig.humanoid.remove(&Joint::RightHand).unwrap();
        let expected =
            (sk.world_pos(sk.find(&left).unwrap()) + sk.world_pos(sk.find(&right).unwrap())) / 2.;
        m.rig.humanoid.insert(Joint::LeftEye, left);
        m.rig.humanoid.insert(Joint::RightEye, right);
        m.first_person = None;
        let rig = RigAnimState::new(&model, &m).unwrap();
        let fp = rig.first_person.as_ref().unwrap();
        let eye = fp.eyes(&model.skeleton).unwrap();
        assert!(eye.position.abs_diff_eq(expected, 1e-5));
        assert!(eye.up.abs_diff_eq(Vec3::Y, 1e-5));
        assert!(eye.forward.abs_diff_eq(Vec3::Z, 1e-5));
    }

    #[test]
    fn skinned_body_keeps_only_non_head_triangles() {
        let (mut model, m) = sample();
        let rig = RigAnimState::new(&model, &m).unwrap();
        let fp = rig.first_person.as_ref().unwrap();
        let head = model
            .skeleton
            .joint_bones
            .iter()
            .position(|&id| id == fp.head)
            .unwrap() as u32;
        let p = &mut model.primitives[0];
        assert!(matches!(fp.indices(p), EyeIndices::All));
        p.vertices[0].joints[0] = head;
        p.indices = vec![0, 1, 2, 2, 3, 4];
        let EyeIndices::Subset(kept) = fp.indices(p) else {
            panic!()
        };
        assert_eq!(kept, [2, 3, 4]);
        assert_eq!(p.indices.len(), 6);
        assert!(model
            .primitives
            .iter()
            .any(|p| matches!(fp.indices(p), EyeIndices::Hidden)));
    }
}
