//! Exercise the public pose pipeline, including the capture and action layers.
use crate::{
    body::{
        Joint::{self, *},
        Pose, Space,
    },
    gltf_loader::load_glb_model,
    AvatarManifest, FaceFrame, LoadedModel, PhysicsSystem, RigAnimState, Skeleton, TrackingView,
};
use glam::{Mat4, Quat, Vec3};

mod generic;

struct Sample {
    model: LoadedModel,
    rig: RigAnimState,
    physics: PhysicsSystem,
    caps: crate::rig_anim::Capabilities,
}

fn sample(orbit: bool, edit: impl FnOnce(&mut Skeleton, &mut AvatarManifest)) -> Sample {
    let (glb, json): (&[u8], &str) = if orbit {
        (
            include_bytes!("../../../examples/avatars/orbit-step/model.glb"),
            include_str!("../../../examples/avatars/orbit-step/manifest.json"),
        )
    } else {
        (
            include_bytes!("../../../examples/avatars/nova-motion/model.glb"),
            include_str!("../../../examples/avatars/nova-motion/manifest.json"),
        )
    };
    let mut model = load_glb_model(glb).unwrap();
    let mut manifest = serde_json::from_str(json).unwrap();
    edit(&mut model.skeleton, &mut manifest);
    from_parts(model, manifest)
}

fn from_parts(mut model: LoadedModel, manifest: AvatarManifest) -> Sample {
    model.skeleton.reset_to_rest();
    model.skeleton.update_world_matrices();
    for b in &mut model.skeleton.bones {
        b.rest_world_mat = b.world_mat;
    }
    let rig = RigAnimState::new(&model, &manifest).unwrap();
    let physics = PhysicsSystem::from_config(&model.skeleton, &Default::default());
    let package = crate::AvatarPackage {
        model,
        manifest,
        physics: Default::default(),
    };
    Sample {
        caps: rig.capabilities(&package),
        model: package.model,
        rig,
        physics,
    }
}

impl Sample {
    fn tick(&mut self, dt: f32, f: Option<&FaceFrame>) {
        self.rig.update_pose(
            &mut self.model,
            &mut self.physics,
            dt,
            f,
            &[],
            &TrackingView::default(),
        );
    }
    fn id(&self, j: Joint) -> usize {
        self.rig.body.indices[&j]
    }
    fn bone(&self, j: Joint) -> &crate::Bone {
        &self.model.skeleton.bones[self.id(j)]
    }
    fn rest(&self, j: Joint) -> Vec3 {
        self.bone(j).rest_world_mat.w_axis.truncate()
    }
    fn pos(&self, j: Joint) -> Vec3 {
        self.model.skeleton.world_pos(self.id(j))
    }
    fn local(&self, j: Joint) -> Quat {
        self.bone(j).local_rot
    }
    fn feet_planted(&self) {
        for j in [LeftFoot, RightFoot, LeftToes, RightToes] {
            if self.rig.body.indices.contains_key(&j) {
                let b = self.bone(j);
                assert!(
                    b.world_mat.abs_diff_eq(b.rest_world_mat, 2e-5),
                    "{j:?} @ {}: {:?}",
                    self.rig.time,
                    self.pos(j) - self.rest(j)
                );
            }
        }
    }
}

#[test]
fn shift_keeps_soles_level_and_legs_the_same_length() {
    for orbit in [false, true] {
        let mut a = sample(orbit, |_, _| {});
        assert!(a.rig.has_idle_stance());
        let mut min = 0f32;
        let mut max = 0f32;
        let mut last = a.pos(LeftLowerLeg);
        let mut flex = [(1f32, 0f32); 2];
        for i in 0..1800 {
            a.rig
                .configure_idle(if i < 900 { 100. } else { 150. }, true);
            a.tick(1. / 60., None);
            a.feet_planted();
            let shift = a.pos(Hips).x - a.rest(Hips).x;
            min = min.min(shift);
            max = max.max(shift);
            for (j, [u, k, f]) in [
                [LeftUpperLeg, LeftLowerLeg, LeftFoot],
                [RightUpperLeg, RightLowerLeg, RightFoot],
            ]
            .into_iter()
            .enumerate()
            {
                let thigh = a.pos(k) - a.pos(u);
                let shin = a.pos(f) - a.pos(k);
                assert!((thigh.length() - a.rest(k).distance(a.rest(u))).abs() < 1e-5);
                assert!((shin.length() - a.rest(f).distance(a.rest(k))).abs() < 1e-5);
                assert!(thigh.reject_from_normalized((thigh + shin).normalize()).z > 0.);
                let angle = thigh.angle_between(shin);
                flex[j].0 = flex[j].0.min(angle);
                flex[j].1 = flex[j].1.max(angle);
            }
            if i != 0 && i != 900 {
                assert!(last.distance(a.pos(LeftLowerLeg)) < 0.003);
            }
            last = a.pos(LeftLowerLeg);
        }
        assert!(min < -0.02 && max > 0.02 && max - min < 0.15);
        for (min, max) in flex {
            assert!(max - min > 0.03 && max < 0.55, "{min} {max}");
        }
    }
}

#[test]
fn zero_motion_leaves_relaxed_arms_and_can_restore_bind() {
    for orbit in [false, true] {
        let mut a = sample(orbit, |_, _| {});
        a.rig.configure_idle(0., true);
        a.tick(1., None);
        for [u, l, h] in [
            [LeftUpperArm, LeftLowerArm, LeftHand],
            [RightUpperArm, RightLowerArm, RightHand],
        ] {
            let up = (a.pos(l) - a.pos(u)).normalize();
            let fore = (a.pos(h) - a.pos(l)).normalize();
            assert!(up.y < -0.90 && fore.y < -0.88 && fore.z > 0.15 && up.z < 0.);
            assert!((0.3..0.68).contains(&up.angle_between(fore)));
            assert!(a.local(h).dot(a.bone(h).rest_local_rot).abs() < 0.999);
        }
        assert_eq!(a.pos(Hips), a.rest(Hips));
        let wrist = a.local(RightHand);
        a.tick(4., None);
        assert!(wrist.abs_diff_eq(a.local(RightHand), 1e-5));
        a.rig.configure_idle(0., false);
        a.tick(0.5, None);
        for j in [
            LeftUpperArm,
            LeftLowerArm,
            LeftHand,
            RightUpperArm,
            RightLowerArm,
            RightHand,
        ] {
            assert!(a.local(j).abs_diff_eq(a.bone(j).rest_local_rot, 1e-5));
        }
        a.rig.idle_enabled = false;
        a.tick(1., None);
        for b in &a.model.skeleton.bones {
            assert_eq!(b.world_mat, b.rest_world_mat);
        }
    }
}

#[test]
fn face_input_keeps_the_body_alive_and_explicit_zero_rotations_take_priority() {
    let mut a = sample(false, |_, _| {});
    let mut f = FaceFrame {
        yaw: 0.31,
        ..Default::default()
    };
    a.tick(1., Some(&f));
    assert!(a.pos(Hips).x > 0.01);
    a.feet_planted();
    assert!(
        a.model
            .skeleton
            .world_rot(a.id(Head))
            .dot(Quat::from_rotation_y(0.31))
            .abs()
            > 0.99999
    );
    f.pose
        .joints
        .insert(RightUpperArm, Quat::IDENTITY.to_array());
    a.tick(0.01, Some(&f));
    assert_eq!(a.local(RightUpperArm), Quat::IDENTITY);
    assert_eq!(a.local(RightLowerArm), Quat::IDENTITY);
    assert!(a.local(LeftLowerArm).w < 0.99);
    assert!(a.pos(Hips).x > 0.01);
    f.pose
        .joints
        .insert(LeftLowerLeg, Quat::IDENTITY.to_array());
    a.tick(0.01, Some(&f));
    assert_eq!(a.pos(Hips), a.rest(Hips));
    a.feet_planted();
    f.pose.joints.clear();
    f.pose.root = Some([0., 0., 0.]);
    a.tick(0.05, Some(&f));
    assert_eq!(a.pos(Hips), a.rest(Hips));
    f.pose.root = None;
    a.tick(0.01, Some(&f));
    assert!(a.pos(Hips).distance(a.rest(Hips)) < 0.001);
    a.tick(0.55, Some(&f));
    assert!(a.pos(Hips).x > 0.01);
    f.pose.screen_root = Some([0.3, -0.1]);
    f.pose.directions.insert(LeftUpperArm, [0.8, 0.6]);
    f.pose.directions.insert(RightUpperLeg, [-0.6, -0.8]);
    a.tick(0.016, Some(&f));
    let offset = Vec3::new(0.3, -0.1, 0.) * a.rig.body.screen_root_unit_m().unwrap();
    assert!((a.pos(Hips) - a.rest(Hips)).abs_diff_eq(offset, 1e-5));
    for (j, dir) in &f.pose.directions {
        let actual = (a.pos(j.tip().unwrap()) - a.pos(*j)).truncate().normalize();
        assert!(actual.abs_diff_eq((*dir).into(), 1e-5));
    }
}

#[test]
fn partial_bindings_and_first_person_never_inherit_stance() {
    let mut a = sample(false, |_, m| {
        m.rig.humanoid.remove(&LeftFoot);
    });
    assert!(!a.rig.has_idle_stance());
    a.tick(1., None);
    assert_eq!(a.pos(Hips), a.rest(Hips));
    assert!(a.local(LeftLowerArm).w < 0.99);
    let mut b = sample(true, |_, _| {});
    b.tick(1., None);
    let pose = Pose {
        space: Space::WorldDelta,
        joints: [(Head, Quat::IDENTITY.to_array())].into(),
        ..Default::default()
    };
    assert!(b.rig.update_first_person(&mut b.model, &pose).is_some());
    for bone in &b.model.skeleton.bones {
        assert!(bone.world_mat.abs_diff_eq(bone.rest_world_mat, 1e-5));
    }
}

fn insert_joint(s: &mut Skeleton, name: String, parent: Option<usize>, pos: Vec3) -> usize {
    let i = s.bones.len();
    let bone = crate::Bone {
        name: name.clone(),
        parent,
        children: vec![],
        rest_local_pos: pos,
        local_pos: pos,
        rest_local_rot: Quat::IDENTITY,
        local_rot: Quat::IDENTITY,
        rest_local_scale: Vec3::ONE,
        local_scale: Vec3::ONE,
        world_mat: Mat4::IDENTITY,
        rest_world_mat: Mat4::IDENTITY,
        inv_bind: Mat4::IDENTITY,
        is_joint: true,
    };
    if let Some(p) = parent {
        s.bones[p].children.push(i);
    }
    s.bones.push(bone);
    s.name_to_bone.insert(name, i);
    s.joint_bones.push(i);
    s.eval_order.push(i);
    i
}

fn finger_sample() -> Sample {
    sample(false, |s, m| {
        // Construct two straight palms pointing down, thumbs toward +Z.
        for (hand, digits) in [
            (
                LeftHand,
                [
                    [LeftIndexProximal, LeftIndexIntermediate, LeftIndexDistal],
                    [LeftLittleProximal, LeftLittleIntermediate, LeftLittleDistal],
                ],
            ),
            (
                RightHand,
                [
                    [RightIndexProximal, RightIndexIntermediate, RightIndexDistal],
                    [
                        RightLittleProximal,
                        RightLittleIntermediate,
                        RightLittleDistal,
                    ],
                ],
            ),
        ] {
            let wrist = s.find(&m.rig.humanoid[&hand]).unwrap();
            for (roles, z) in digits.into_iter().zip([0.03, -0.03]) {
                let mut parent = wrist;
                for (j, pos) in roles.into_iter().zip([
                    Vec3::new(0., -0.08, z),
                    Vec3::NEG_Y * 0.045,
                    Vec3::NEG_Y * 0.03,
                ]) {
                    let name = format!("phalanx-{}", s.bones.len());
                    parent = insert_joint(s, name.clone(), Some(parent), pos);
                    m.rig.humanoid.insert(j, name);
                }
            }
        }
    })
}

#[test]
fn mirrored_hands_curl_inward_open_on_wave_and_return() {
    let mut a = finger_sample();
    a.rig.configure_idle(0., true);
    a.tick(0., None);
    let resting = a.local(RightIndexProximal);
    for (index, little, sign) in [
        (LeftIndexProximal, LeftLittleProximal, 1.),
        (RightIndexProximal, RightLittleProximal, -1.),
    ] {
        assert!((a.local(index) * Vec3::NEG_Y).x * sign < -0.15);
        assert!(a.local(little).w < a.local(index).w);
    }
    assert!(a.rig.actions.play("@wave"));
    a.tick(0.9, None);
    assert!(a
        .local(RightIndexProximal)
        .abs_diff_eq(Quat::IDENTITY, 1e-5));
    assert!(a.local(LeftIndexProximal).w < 0.999);
    assert!(a.pos(RightHand).y > a.pos(RightLowerArm).y);
    a.tick(0.91, None);
    assert!(a.local(RightIndexProximal).abs_diff_eq(resting, 1e-5));
    let mut f = FaceFrame::default();
    f.pose
        .joints
        .insert(RightIndexIntermediate, Quat::IDENTITY.to_array());
    a.tick(0.01, Some(&f));
    assert_eq!(a.local(RightIndexProximal), Quat::IDENTITY);
    assert!(a.local(RightLittleProximal).w < 0.999);
    a.tick(0.01, None);
    assert!(a.local(RightIndexProximal).w > 0.99999);
    a.tick(0.4, None);
    assert!(a.local(RightIndexProximal).abs_diff_eq(resting, 1e-5));
}

#[test]
fn straight_t_and_a_poses_release_from_last_capture_without_a_flash() {
    for elevation in [0., -0.7_f32] {
        let mut a = sample(false, |s, m| {
            for (j, len) in [(RightLowerArm, 0.22), (RightHand, 0.21)] {
                let i = s.find(&m.rig.humanoid[&j]).unwrap();
                s.bones[i].rest_local_pos = Vec3::new(-elevation.cos(), elevation.sin(), 0.) * len;
            }
        });
        a.rig.configure_idle(0., true);
        a.tick(0.4, None);
        let rest = a.local(RightUpperArm);
        assert!(a.pos(RightHand).y < a.pos(RightUpperArm).y - 0.38);
        // A wrist-only rotation leaves the arm hanging.
        let mut f = FaceFrame::default();
        let wrist = Quat::from_rotation_x(0.38);
        f.pose.joints.insert(RightHand, wrist.to_array());
        a.tick(0.01, Some(&f));
        assert!(a.local(RightHand).abs_diff_eq(wrist, 1e-5));
        assert!(a.local(RightUpperArm).abs_diff_eq(rest, 1e-5));
        let lift = Quat::from_rotation_z(-0.74);
        f.pose.joints.insert(RightUpperArm, lift.to_array());
        a.tick(0.01, Some(&f));
        assert!(a.local(RightUpperArm).abs_diff_eq(lift, 1e-5));
        a.tick(1. / 60., None);
        assert!(a.local(RightUpperArm).angle_between(lift) < 0.02);
        for _ in 0..25 {
            let last = a.local(RightUpperArm);
            a.tick(1. / 60., None);
            assert!(a.local(RightUpperArm).angle_between(last) < 0.16);
        }
        assert!(a.local(RightUpperArm).abs_diff_eq(rest, 1e-5));
    }
}

#[test]
fn custom_clips_and_named_overrides_release_only_the_affected_limb() {
    let mut a = sample(false, |_, m| {
        m.actions.push(
            serde_json::from_value(serde_json::json!({
                "id": "test", "label": "test", "duration": 1.0,
                "tracks": [{"kind": "rotation", "bone": m.rig.humanoid[&RightUpperArm],
                            "keys": [{"t":0,"degrees":[0,0,0]}, {"t":1,"degrees":[0,0,0]}]}]
            }))
            .unwrap(),
        );
    });
    a.rig.configure_idle(100., true);
    assert!(a.rig.actions.play("test"));
    a.tick(0.5, None);
    assert_eq!(a.local(RightUpperArm), Quat::IDENTITY);
    assert_eq!(a.local(RightLowerArm), Quat::IDENTITY);
    assert!(a.local(LeftLowerArm).w < 0.99);
    assert!(a.pos(Hips).x > 0.01);
    a.tick(0.51, None);
    assert!(a.local(RightLowerArm).w < 0.99);
    let mut f = FaceFrame::default();
    for j in [LeftUpperArm, RightLowerLeg] {
        f.bones
            .insert(a.bone(j).name.clone(), Quat::IDENTITY.to_array());
    }
    a.tick(0.01, Some(&f));
    assert_eq!(a.local(LeftUpperArm), Quat::IDENTITY);
    assert_eq!(a.local(LeftLowerArm), Quat::IDENTITY);
    assert!(a.local(RightLowerArm).w < 0.99);
    assert_eq!(a.pos(Hips), a.rest(Hips));
}

#[test]
fn rotated_scaled_pelvis_and_hock_keep_feet_level_and_independent_legs_opt_out() {
    let mut a = sample(true, |s, m| {
        let hip = s.find(&m.rig.humanoid[&Hips]).unwrap();
        s.bones[hip].rest_local_scale = Vec3::splat(1.15);
        s.bones[hip].rest_local_rot = Quat::from_rotation_y(0.48);
        let foot = s.find(&m.rig.humanoid[&LeftFoot]).unwrap();
        let knee = s.bones[foot].parent.unwrap();
        let helper = insert_joint(
            s,
            "link".into(),
            Some(knee),
            s.bones[foot].rest_local_pos * 0.4,
        );
        s.bones[knee].children.retain(|&child| child != foot);
        s.bones[helper].children.push(foot);
        s.bones[foot].parent = Some(helper);
        s.bones[foot].rest_local_pos *= 0.6;
        s.eval_order.pop();
        let index = s.eval_order.iter().position(|&i| i == foot).unwrap();
        s.eval_order.insert(index, helper);
    });
    assert!(a.rig.has_idle_stance());
    for _ in 0..180 {
        a.tick(1. / 30., None);
        a.feet_planted();
    }
    assert!(a.pos(Hips).distance(a.rest(Hips)) > 0.02);
    let mut b = sample(false, |s, m| {
        let id = s.find(&m.rig.humanoid[&LeftUpperLeg]).unwrap();
        let old = s.bones[id].parent.take().unwrap();
        s.bones[old].children.retain(|&child| child != id);
        s.bones[id].rest_local_pos = s.world_pos(id);
    });
    assert!(!b.rig.has_idle_stance());
    assert!(b.rig.has_idle_arms());
    b.tick(0.8, None);
    b.feet_planted();
    assert_eq!(b.pos(Hips), b.rest(Hips));
}

#[test]
fn idle_is_time_based_and_hands_clear_the_legs_at_maximum_sway() {
    let run = |hz: usize| {
        let mut a = sample(false, |_, _| {});
        a.rig.configure_idle(150., true);
        for _ in 0..hz * 12 {
            a.tick(1. / hz as f32, None);
            for (hand, leg, sign) in [
                (LeftHand, LeftUpperLeg, 1.),
                (RightHand, RightUpperLeg, -1.),
            ] {
                assert!((a.pos(hand).x - a.pos(leg).x) * sign > 0.175);
            }
        }
        a
    };
    let (a, b) = (run(30), run(144));
    for j in [Hips, LeftLowerLeg, RightHand, LeftHand] {
        assert!(a.pos(j).distance(b.pos(j)) < 0.0001);
    }
}
