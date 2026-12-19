use crate::avatar_manifest::{AvatarExpressionDef, RigMapping};
use crate::body::{BodyRig, Joint};
use crate::mesh::LoadedModel;
use crate::physics_solver::PhysicsSystem;
use crate::tracking_types::FaceFrame;
use crate::TrackingView;
use glam::{Quat, Vec3};
use std::collections::HashMap;

pub struct Blink {
    rate: f32,
    duration: f32,
    jitter: f32,
    remaining: f32,
    elapsed: f32,
    seed: u32,
}
impl Default for Blink {
    fn default() -> Self {
        Self {
            rate: 13.,
            duration: 0.16,
            jitter: 0.25,
            remaining: 2.8,
            elapsed: 1.,
            seed: 3811,
        }
    }
}
impl Blink {
    pub fn configure(&mut self, rate: f32, duration_ms: f32, jitter_percent: f32) {
        let rate = rate.clamp(0., 60.);
        if rate != self.rate {
            self.remaining = if rate == 0. {
                0.
            } else if self.rate == 0. {
                60. / rate
            } else {
                self.remaining * self.rate / rate
            };
            self.rate = rate;
        }
        self.duration = duration_ms.clamp(80., 500.) / 1000.;
        self.jitter = jitter_percent.clamp(0., 45.) / 100.;
    }
    fn tick(&mut self, dt: f32, active: bool) -> f32 {
        if self.rate == 0. || !active {
            self.elapsed = 1.;
            return 0.;
        }
        self.remaining -= dt;
        self.elapsed += dt;
        if self.remaining <= 0. {
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = self.seed as f32 / u32::MAX as f32 * 2. - 1.;
            self.elapsed = -self.remaining;
            self.remaining += 60. / self.rate * (1. + self.jitter * noise);
        }
        if self.elapsed >= self.duration {
            return 0.;
        }
        (self.elapsed / self.duration * std::f32::consts::PI).sin()
    }
}

pub(crate) fn torso_bindings(
    s: &crate::Skeleton,
    mapping: &RigMapping,
) -> anyhow::Result<Vec<(usize, f32)>> {
    use anyhow::ensure;
    let mut links = Vec::new();
    let mut sum = 0.;
    ensure!(mapping.torso.len() <= 32, "rig.torso 最多 32 节");
    for link in &mapping.torso {
        let id = crate::body::unique_bone(s, &link.bone)?;
        ensure!(
            (0.0001..=1000.).contains(&link.weight),
            "躯干骨骼权重无效 {}",
            link.bone
        );
        if let Some(&(parent, _)) = links.last() {
            ensure!(
                s.is_ancestor(parent, id),
                "躯干绑定应按父到子排列，检查 {}",
                link.bone
            );
        }
        for (role, name) in &mapping.humanoid {
            if !matches!(role, Joint::Spine | Joint::Chest) {
                ensure!(name != &link.bone, "躯干与 {role:?} 绑定冲突 {name}");
                if matches!(role, Joint::Head | Joint::Neck) {
                    ensure!(
                        !s.find(name).is_some_and(|h| s.is_ancestor(h, id)),
                        "躯干位于头颈下方 {}",
                        link.bone
                    );
                }
            }
        }
        links.push((id, link.weight));
        sum += link.weight;
    }
    for (_, weight) in &mut links {
        *weight /= sum;
    }
    Ok(links)
}

fn apply_torso(s: &mut crate::Skeleton, chain: &[(usize, f32)], rotation: Quat) {
    for &(id, weight) in chain {
        let delta = Quat::IDENTITY.slerp(rotation, weight);
        s.set_world_rot(id, (delta * s.world_rot(id)).normalize());
    }
}

pub struct RigAnimState {
    pub first_person: Option<crate::first_person::FirstPersonRig>,
    pub body: BodyRig,
    pub actions: crate::actions::Player,
    torso: Vec<(usize, f32)>,
    pub time: f32,
    pub blink: Blink,
    pub active_expr_id: Option<String>,
    pub idle_enabled: bool,
    pub physics_enabled: bool,
    pub cursor_follow: bool,
    pub cursor_ndc: (f32, f32),
    pub wind_strength: f32,
    pub mapping: RigMapping,
    b_spine: Option<usize>,
    b_chest: Option<usize>,
    b_neck: Option<usize>,
    b_head: Option<usize>,
    b_jaw: Option<usize>,
    b_eye_l: Option<usize>,
    b_eye_r: Option<usize>,
    b_tail1: Option<usize>,
    morph_scratch: HashMap<String, f32>,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Capabilities {
    pub first_person: bool,
    pub blink: bool,
    pub follow_cursor: bool,
    pub idle: bool,
    pub face: bool,
    pub body: bool,
    pub lean: bool,
    pub arms: bool,
    pub legs: bool,
    pub position: bool,
    pub sway: bool,
    pub emission: bool,
}

impl RigAnimState {
    // Read once before releasing image data. UI and validation reports use the
    // same resolved capabilities, independent of names and author conventions.
    pub fn capabilities(&self, avatar: &crate::AvatarPackage) -> Capabilities {
        use Joint::*;
        let rig = &self.body;
        let model = &avatar.model;
        let segments = rig.segments();
        let has = |roles: &[Joint]| roles.iter().any(|r| segments.contains(r));
        let lean = !self.torso.is_empty();
        let face = self.can_follow()
            || (self.b_jaw.is_some() && self.mapping.jaw_max_deg > 0.)
            || self.mapping.face.iter().any(|binding| binding.gain > 0.);
        Capabilities {
            first_person: self.first_person.is_some()
                && crate::fitting::BodyFit::supported(&self.body),
            blink: self.can_blink(),
            follow_cursor: self.can_follow(),
            idle: self.can_idle(),
            face,
            body: lean || !rig.indices.is_empty(),
            lean,
            arms: has(&[LeftUpperArm, LeftLowerArm, RightUpperArm, RightLowerArm]),
            legs: has(&[
                LeftUpperLeg,
                LeftLowerLeg,
                LeftFoot,
                RightUpperLeg,
                RightLowerLeg,
                RightFoot,
            ]),
            position: rig.indices.contains_key(&Hips),
            sway: !avatar.physics.phys_bones.is_empty(),
            emission: model.materials.values().any(|m| m.has_emission(model)),
        }
    }
    fn can_blink(&self) -> bool {
        use crate::avatar_manifest::Channel::*;
        self.mapping
            .face
            .iter()
            .any(|b| b.gain > 0. && matches!(b.channel, Blink | BlinkLeft | BlinkRight))
    }
    fn can_turn(&self) -> bool {
        use crate::avatar_manifest::Channel::*;
        self.b_head.is_some()
            || self.b_neck.is_some()
            || self
                .mapping
                .face
                .iter()
                .any(|b| b.gain > 0. && matches!(b.channel, TurnLeft | TurnRight))
    }
    fn can_follow(&self) -> bool {
        use crate::avatar_manifest::Channel::*;
        self.can_turn()
            || (self.b_eye_l.is_some() || self.b_eye_r.is_some())
            || self.mapping.face.iter().any(|b| {
                b.gain > 0. && matches!(b.channel, LookLeft | LookRight | LookUp | LookDown)
            })
    }
    fn can_idle(&self) -> bool {
        self.can_blink()
            || self.can_turn()
            || self.b_tail1.is_some()
            || (self.b_spine.is_some() || self.b_chest.is_some())
    }
    pub fn torso_joints(&self) -> usize {
        self.torso.len()
    }

    pub fn new(model: &LoadedModel, manifest: &crate::AvatarManifest) -> anyhow::Result<Self> {
        let mapping = manifest.rig.clone();
        let body = BodyRig::resolve(&model.skeleton, &mapping)?;
        let actions = crate::actions::Player::new(model, &body, &manifest.actions);
        let s = &model.skeleton;
        let find = |role| body.indices.get(&role).copied();
        Ok(Self {
            first_person: crate::first_person::FirstPersonRig::resolve(
                model,
                &body,
                manifest.first_person.as_ref(),
            )?,
            actions,
            time: 0.0,
            blink: Blink::default(),
            active_expr_id: None,
            idle_enabled: true,
            physics_enabled: true,
            cursor_follow: true,
            cursor_ndc: (0.0, 0.0),
            wind_strength: 0.0,
            torso: torso_bindings(s, &mapping)?,
            b_spine: find(Joint::Spine),
            b_chest: find(Joint::Chest),
            b_neck: find(Joint::Neck),
            b_head: find(Joint::Head),
            b_jaw: find(Joint::Jaw),
            b_eye_l: find(Joint::LeftEye),
            b_eye_r: find(Joint::RightEye),
            b_tail1: find(Joint::Tail),
            body,
            mapping,
            morph_scratch: HashMap::new(),
        })
    }

    /// Only the most recent 3D skeleton can move a first-person camera.
    /// Skip the ordinary face, projected direction, animation and cursor layers.
    pub fn update_first_person(
        &mut self,
        model: &mut LoadedModel,
        pose: &crate::body::Pose,
    ) -> Option<crate::first_person::EyePose> {
        let fp = self.first_person.as_ref()?;
        if !pose.is_head_tracked_3d() {
            return None;
        }
        let sk = &mut model.skeleton;
        sk.reset_to_rest();
        sk.update_world_matrices();
        self.body.apply_spatial(sk, pose);
        let eyes = fp.eyes(sk)?;
        self.morph_scratch.clear();
        model.apply_morphs(&self.morph_scratch);
        Some(eyes)
    }

    pub fn update_pose(
        &mut self,
        model: &mut LoadedModel,
        physics: &mut PhysicsSystem,
        dt: f32,
        face: Option<&FaceFrame>,
        expressions: &[AvatarExpressionDef],
        view: &TrackingView,
    ) {
        let input = face;
        let face = input.filter(|f| !f.body_only);
        self.time += dt;
        model.skeleton.reset_to_rest();
        model.skeleton.update_world_matrices();

        let (mut head_yaw, mut head_pitch, mut head_roll) = (0.0_f32, 0.0_f32, 0.0_f32);
        let (mut gaze_x, mut gaze_y, mut jaw_deg) = (0.0_f32, 0.0_f32, 0.0_f32);
        let head_input = face.is_some_and(|f| f.signals.head);
        let blink_input = face.is_some_and(|f| f.signals.blink);
        let blink = self.blink.tick(dt, self.idle_enabled && !blink_input);
        let (mut blink_l, mut blink_r) = (blink, blink);
        self.morph_scratch.clear();

        if self.idle_enabled {
            let breath = (self.time * 1.45).sin();
            if let Some(sp) = self.b_spine {
                let r = model.skeleton.bones[sp].rest_local_rot;
                model.skeleton.bones[sp].local_rot =
                    (Quat::from_rotation_x(breath * 0.012) * r).normalize();
            }
            if let Some(ch) = self.b_chest {
                let r = model.skeleton.bones[ch].rest_local_rot;
                model.skeleton.bones[ch].local_rot =
                    (Quat::from_rotation_x(breath * 0.018) * r).normalize();
            }
            if let Some(tl) = self.b_tail1 {
                let sway = (self.time * 0.95).sin() * 0.08;
                model.skeleton.update_world_matrices();
                let wr = model.skeleton.world_rot(tl);
                model
                    .skeleton
                    .set_world_rot(tl, (Quat::from_rotation_y(sway) * wr).normalize());
            }
            head_yaw += (self.time * 0.42).sin() * 0.035;
            head_pitch += (self.time * 0.65).sin() * 0.018;
        }

        if let Some(f) = face {
            if head_input {
                head_yaw = f.yaw.clamp(-0.65, 0.65);
                head_pitch = f.pitch.clamp(-0.45, 0.45);
                head_roll = f.roll.clamp(-0.45, 0.45);
            }
            gaze_x = f.gaze_x.clamp(-1.0, 1.0);
            gaze_y = f.gaze_y.clamp(-1.0, 1.0);
            jaw_deg = f.jaw_open.clamp(0.0, 1.0) * self.mapping.jaw_max_deg;
            if blink_input {
                blink_l = f.eye_blink_l.clamp(0.0, 1.0);
                blink_r = f.eye_blink_r.clamp(0.0, 1.0);
            }
        } else if self.cursor_follow {
            let (nx, ny) = self.cursor_ndc;
            head_yaw += (nx * 0.24).clamp(-0.28, 0.28);
            head_pitch += (-ny * 0.16).clamp(-0.20, 0.20);
            gaze_x = nx.clamp(-1.0, 1.0);
            gaze_y = (-ny).clamp(-1.0, 1.0);
        }

        // A channel may drive several targets. Multiple drivers on a target use max.
        let neutral = FaceFrame::default();
        let f = face.unwrap_or(&neutral);
        let brows = f
            .brow_sides
            .unwrap_or([f.brow_up, f.brow_up, f.brow_angry, f.brow_angry]);
        for binding in &self.mapping.face {
            use crate::avatar_manifest::Channel::*;
            let value = match binding.channel {
                Blink => (blink_l + blink_r) * 0.5,
                BlinkLeft => blink_l,
                BlinkRight => blink_r,
                JawOpen => f.jaw_open,
                Smile => f.smile,
                Snarl => f.snarl,
                BrowUp => (brows[0] + brows[1]) * 0.5,
                BrowUpLeft => brows[0],
                BrowUpRight => brows[1],
                BrowDown => (brows[2] + brows[3]) * 0.5,
                BrowDownLeft => brows[2],
                BrowDownRight => brows[3],
                LookLeft => -gaze_x,
                LookRight => gaze_x,
                LookUp => gaze_y,
                LookDown => -gaze_y,
                TurnLeft => -head_yaw / 0.65,
                TurnRight => head_yaw / 0.65,
            };
            let entry = self.morph_scratch.entry(binding.morph.clone()).or_default();
            *entry = entry.max((value * binding.gain).clamp(0., 1.));
        }
        if let Some(expr) = expressions
            .iter()
            .find(|e| Some(&e.id) == self.active_expr_id.as_ref())
        {
            for (name, weight) in &expr.morphs {
                self.morph_scratch.insert(name.clone(), *weight);
            }
            jaw_deg = expr.jaw_deg.unwrap_or(jaw_deg);
        }

        model.skeleton.update_world_matrices();

        // Measure actual inheritance, including partial chains and separate head roots.
        let sk = &mut model.skeleton;
        let head = self.b_head.or(self.b_neck);
        let before = head.map(|id| sk.world_rot(id));
        if let Some(f) = input {
            self.body.apply_root(sk, &f.pose, view);
            let torso = view.roll(f.body_roll.clamp(-0.45, 0.45))
                * Quat::from_rotation_y(f.body_yaw.clamp(-0.6, 0.6));
            if torso != Quat::IDENTITY {
                apply_torso(sk, &self.torso, torso);
            }
            self.body.apply_joints(sk, &f.pose, view);
        }
        // With no face signal keep the parent's motion. A tracked face has priority
        // over device head data, while independent expressions remain available.
        if let (Some(id), Some(base)) = (head, before.filter(|_| input.is_none() || head_input)) {
            let target =
                Quat::from_euler(glam::EulerRot::YXZ, head_yaw, -head_pitch, head_roll) * base;
            if let Some(neck) = self.b_neck.filter(|&n| sk.is_ancestor(n, id)) {
                let correction = target * sk.world_rot(id).inverse();
                sk.set_world_rot(
                    neck,
                    (Quat::IDENTITY.slerp(correction, 0.4) * sk.world_rot(neck)).normalize(),
                );
            }
            sk.set_world_rot(id, target.normalize());
        }
        if let Some(jw) = self.b_jaw {
            if jaw_deg.abs() > 0.05 {
                let wr = model.skeleton.world_rot(jw);
                model.skeleton.set_world_rot(
                    jw,
                    (Quat::from_rotation_x(jaw_deg.to_radians()) * wr).normalize(),
                );
            }
        }
        for eye in [self.b_eye_l, self.b_eye_r].into_iter().flatten() {
            if gaze_x.abs() > 0.01 || gaze_y.abs() > 0.01 {
                let wr = model.skeleton.world_rot(eye);
                let dq = Quat::from_euler(glam::EulerRot::YXZ, gaze_x * 0.24, -gaze_y * 0.22, 0.0);
                model.skeleton.set_world_rot(eye, (dq * wr).normalize());
            }
        }

        if let Some(f) = face {
            for (k, v) in &f.morphs {
                self.morph_scratch.insert(k.clone(), *v);
            }
            for (name, rotation) in &f.bones {
                if let Some(i) = model.skeleton.find(name) {
                    let q = Quat::from_array(*rotation);
                    if (0.0001..=100.).contains(&q.length_squared()) {
                        let bone = &mut model.skeleton.bones[i];
                        let q = q.normalize();
                        bone.local_rot = (bone.rest_local_rot * q).normalize();
                    }
                }
            }
            if !f.bones.is_empty() {
                model.skeleton.update_world_matrices();
            }
        }
        self.actions
            .tick(&mut model.skeleton, &mut self.morph_scratch, dt);
        model.apply_morphs(&self.morph_scratch);
        let wind = if self.wind_strength > 0.001 {
            Vec3::new(
                (self.time * 1.1).sin() * self.wind_strength * 0.08,
                0.0,
                (self.time * 0.7).cos() * self.wind_strength * 0.05,
            )
        } else {
            Vec3::ZERO
        };
        physics.step(&mut model.skeleton, dt, wind, self.physics_enabled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Skeleton};
    use glam::Mat4;
    use serde_json::json;

    fn skeleton(nodes: &[(&str, Option<usize>, bool)]) -> Skeleton {
        let mut s = Skeleton {
            bones: vec![],
            node_to_bone: HashMap::new(),
            name_to_bone: HashMap::new(),
            joint_bones: vec![],
            eval_order: vec![],
        };
        for (id, &(name, parent, is_joint)) in nodes.iter().enumerate() {
            let rot = Quat::from_rotation_x(0.15);
            s.bones.push(Bone {
                name: name.into(),
                parent,
                children: vec![],
                rest_local_pos: Vec3::Y,
                rest_local_rot: rot,
                rest_local_scale: Vec3::ONE,
                local_pos: Vec3::Y,
                local_rot: rot,
                local_scale: Vec3::ONE,
                world_mat: Mat4::IDENTITY,
                rest_world_mat: Mat4::IDENTITY,
                inv_bind: Mat4::IDENTITY,
                is_joint,
            });
            if let Some(p) = parent {
                s.bones[p].children.push(id);
            }
            if is_joint {
                s.joint_bones.push(id);
            }
            s.name_to_bone.insert(name.into(), id);
            s.eval_order.push(id);
        }
        s.update_world_matrices();
        for b in &mut s.bones {
            b.rest_world_mat = b.world_mat;
        }
        s
    }
    #[test]
    fn solve_unrelated_branches_in_skeleton_order_and_reject_inverted_chains() {
        let mut sk = skeleton(&[
            ("base", None, true),
            ("wrist", Some(0), true),
            ("prop", Some(1), true),
            ("helper", Some(2), false),
            ("tip", Some(3), true),
        ]);
        let mapping =
            serde_json::from_value(json!({"humanoid":{"right_hand":"wrist","left_hand":"tip"}}))
                .unwrap();
        let rig = BodyRig::resolve(&sk, &mapping).unwrap();
        let q = Quat::from_rotation_y(0.28);
        let pose = crate::body::Pose {
            space: crate::body::Space::WorldAbsolute,
            joints: [
                (Joint::RightHand, Quat::from_rotation_z(0.6).to_array()),
                (Joint::LeftHand, q.to_array()),
            ]
            .into(),
            ..Default::default()
        };
        rig.apply_joints(&mut sk, &pose, &TrackingView::default());
        assert!(sk.world_rot(4).dot(q).abs() > 0.99999);
        for roles in [
            json!({"head":"base","hips":"tip"}),
            json!({"left_index_distal":"wrist","left_hand":"tip"}),
        ] {
            let bad = serde_json::from_value(json!({"humanoid":roles})).unwrap();
            assert!(BodyRig::resolve(&sk, &bad).is_err());
        }
    }

    #[test]
    fn explicit_single_and_unmapped_static() {
        let s = skeleton(&[("pivot", None, true)]);
        assert!(torso_bindings(&s, &Default::default()).unwrap().is_empty());
        let mapping =
            serde_json::from_value(json!({"torso":[{"bone":"pivot","weight":8}]})).unwrap();
        assert_eq!(torso_bindings(&s, &mapping).unwrap(), [(0, 1.)]);
        assert!(torso_bindings(&skeleton(&[("pivot", None, false)]), &mapping).is_err());
    }
    #[test]
    fn explicit_invalid_bindings_fail_as_a_unit() {
        let s = skeleton(&[
            ("base", None, true),
            ("top", Some(0), true),
            ("face", Some(1), true),
            ("x", None, true),
            ("x", None, true),
            ("prop", None, false),
            ("arm", None, true),
        ]);
        for names in [
            vec!["base", "missing"],
            vec!["x"],
            vec!["prop"],
            vec!["top", "base"],
            vec!["face"],
            vec!["base", "arm"],
            vec!["base", "base"],
        ] {
            let mapping=serde_json::from_value(json!({"humanoid":{"head":"face"},"torso":names.iter().map(|n|json!({"bone":n,"weight":1})).collect::<Vec<_>>() })).unwrap();
            assert!(torso_bindings(&s, &mapping).is_err(), "{names:?}");
        }
    }
    #[test]
    fn distributed_rotation_preserves_head_target_with_shared_or_independent_roots() {
        for parent in [Some(3), None] {
            let sk = skeleton(&[
                ("root", None, false),
                ("link", Some(0), true),
                ("helper", Some(1), false),
                ("upper", Some(2), true),
                ("n", parent, true),
                ("h", Some(4), true),
            ]);
            let mut model = LoadedModel {
                materials: HashMap::new(),
                textures: HashMap::new(),
                images: HashMap::new(),
                primitives: vec![],
                skeleton: sk,
                morph_name_to_idx: HashMap::new(),
                bounds_min: Vec3::ZERO,
                bounds_max: Vec3::ONE,
            };
            let mapping=serde_json::from_value(json!({"humanoid":{"head":"h","neck":"n"},"torso":[{"bone":"root","weight":1},{"bone":"link","weight":2},{"bone":"upper","weight":1}]})).unwrap();
            let mut rig = RigAnimState::new(
                &model,
                &crate::AvatarManifest {
                    rig: mapping,
                    ..Default::default()
                },
            )
            .unwrap();
            rig.idle_enabled = false;
            let mut physics = PhysicsSystem::from_config(&model.skeleton, &Default::default());
            let frame = FaceFrame {
                body_roll: 0.3,
                body_yaw: 0.2,
                roll: -0.15,
                ..Default::default()
            };
            let before = (0..6)
                .map(|i| model.skeleton.world_rot(i))
                .collect::<Vec<_>>();
            let body = Quat::from_rotation_z(0.3) * Quat::from_rotation_y(0.2);
            for _ in 0..2 {
                rig.update_pose(
                    &mut model,
                    &mut physics,
                    0.016,
                    Some(&frame),
                    &[],
                    &TrackingView::default(),
                );
                for (id, weight) in [(0, 0.25), (1, 0.75), (3, 1.)] {
                    let expected = Quat::IDENTITY.slerp(body, weight) * before[id];
                    assert!(expected.dot(model.skeleton.world_rot(id)).abs() > 0.99999);
                }
                assert!(
                    (Quat::from_rotation_z(-0.15) * before[5])
                        .dot(model.skeleton.world_rot(5))
                        .abs()
                        > 0.99999
                );
            }
        }
    }

    #[test]
    fn expression_jaw_can_be_omitted_closed_or_rotated_either_way() {
        let mut model = LoadedModel {
            materials: HashMap::new(),
            textures: HashMap::new(),
            images: HashMap::new(),
            primitives: vec![],
            skeleton: skeleton(&[("chin", None, true)]),
            morph_name_to_idx: HashMap::new(),
            bounds_min: Vec3::ZERO,
            bounds_max: Vec3::ONE,
        };
        let mut manifest = crate::AvatarManifest::default();
        manifest.rig.humanoid.insert(Joint::Jaw, "chin".into());
        let mut rig = RigAnimState::new(&model, &manifest).unwrap();
        let mut physics = PhysicsSystem::from_config(&model.skeleton, &Default::default());
        let frame = FaceFrame {
            jaw_open: 0.5,
            ..Default::default()
        };
        rig.active_expr_id = Some("talk".into());
        let rest = model.skeleton.world_rot(0);
        for (angle, expected) in [
            (None, 12_f32),
            (Some(0.), 0.),
            (Some(-22.), -22.),
            (Some(4.), 4.),
        ] {
            let mut value = json!({"id":"talk","label":"Talk"});
            if let Some(a) = angle {
                value["jaw_deg"] = json!(a);
            }
            let expr: AvatarExpressionDef = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(
                serde_json::to_value(&expr).unwrap().get("jaw_deg"),
                value.get("jaw_deg")
            );
            rig.update_pose(
                &mut model,
                &mut physics,
                0.016,
                Some(&frame),
                &[expr],
                &TrackingView::default(),
            );
            let want = Quat::from_rotation_x(expected.to_radians()) * rest;
            assert!(model.skeleton.world_rot(0).dot(want).abs() > 0.99999);
        }
        assert!(serde_json::from_value::<AvatarExpressionDef>(
            json!({"id":"talk","label":"Talk","jaw_deg":null})
        )
        .is_err());
    }
    #[test]
    fn blink_rate_matches_elapsed_time_and_can_be_disabled() {
        for fps in [24, 60, 240] {
            let mut blink = Blink::default();
            blink.configure(12., 160., 0.);
            let mut count = 0;
            let mut closed = false;
            for _ in 0..fps * 60 {
                let now = blink.tick(1. / fps as f32, true) > 0.4;
                if now && !closed {
                    count += 1;
                }
                closed = now;
            }
            assert_eq!(count, 12);
            blink.configure(0., 160., 0.);
            assert!((0..fps * 10).all(|_| blink.tick(1. / fps as f32, true) == 0.));
        }
    }
}
