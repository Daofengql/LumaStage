//! Check the complete solve against the same clip transform used by wgpu.
use glam::{Quat, Vec2, Vec3};
use stage_core::{
    body::{Joint::*, Space},
    gltf_loader::load_glb_model,
    hands::{Anchor, ArmTarget, HandPose, Side},
    AvatarManifest, FaceFrame, LoadedModel, PhysicsSystem, RigAnimState,
};
use stage_render::CameraState;

fn sample(second: bool) -> (LoadedModel, RigAnimState, PhysicsSystem) {
    let (glb, json): (&[u8], &str) = if second {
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
    let model = load_glb_model(glb).unwrap();
    let m: AvatarManifest = serde_json::from_str(json).unwrap();
    let mut rig = RigAnimState::new(&model, &m).unwrap();
    rig.idle_enabled = false;
    let physics = PhysicsSystem::from_config(&model.skeleton, &Default::default());
    (model, rig, physics)
}

fn pixel(camera: &CameraState, (w, h): (u32, u32), p: Vec3) -> Vec2 {
    let (_, vp, _) = camera.view_proj(w as f32 / h as f32);
    let clip = vp * p.extend(1.);
    assert!(clip.is_finite() && clip.w > 0. && clip.z >= 0.);
    clip.truncate().truncate() * Vec2::new(w as f32, h as f32) * 0.5 / clip.w
}

#[test]
fn screen_directions_follow_orbit_pan_and_lens_without_drift() {
    for second in [true, false] {
        let (mut model, mut rig, mut physics) = sample(second);
        let mut f = FaceFrame {
            body_only: true,
            body_roll: 0.19,
            body_yaw: -0.27,
            ..Default::default()
        };
        f.pose.screen_root = Some([0.31, -0.16]);
        for (i, role) in rig.body.segments().into_iter().enumerate() {
            f.pose
                .directions
                .insert(role, Vec2::from_angle(0.38 + 1.71 * i as f32).to_array());
        }
        let ids = rig.body.indices.clone();
        let rest = |j| model.skeleton.world_pos(ids[&j]);
        let center = rest(Hips);
        let torso = center.distance((rest(LeftUpperArm) + rest(RightUpperArm)) * 0.5);
        let mut segments: Vec<_> = f
            .pose
            .directions
            .iter()
            .map(|(&role, &dir)| {
                let end = role.tip().unwrap();
                (
                    role,
                    end,
                    Vec2::from_array(dir),
                    rest(role).distance(rest(end)),
                )
            })
            .collect();
        for (side, wrist, tip, direction) in [
            (Side::Left, LeftHand, LeftMiddleProximal, [0.6, 0.8]),
            (Side::Right, RightHand, RightMiddleProximal, [-0.8, 0.6]),
        ] {
            f.pose.hands.insert(
                side,
                HandPose {
                    direction: Some(direction),
                    bend: [[0.7; 3]; 5],
                    ..Default::default()
                },
            );
            if ids.contains_key(&tip) {
                segments.push((
                    wrist,
                    tip,
                    direction.into(),
                    rest(wrist).distance(rest(tip)),
                ));
            }
        }
        let mut worst = 0_f32;
        for orthographic in [false, true] {
            for size in [(1920, 1080), (1080, 1920), (320, 3840), (512, 512)] {
                for i in 0..=36 {
                    let yaw = std::f32::consts::TAU * i as f32 / 36.;
                    let mut cam = CameraState {
                        yaw,
                        pitch: 0.52 * (2. * yaw + 0.2).sin(),
                        orthographic,
                        distance: 2.3,
                        fov_y_deg: 44. + 25. * yaw.cos(),
                        ..Default::default()
                    };
                    cam.pan(75., -101., 720);
                    let view = cam.tracking_view(size);
                    rig.update_pose(&mut model, &mut physics, 1. / 60., Some(&f), &[], &view);
                    let pos = |j| model.skeleton.world_pos(ids[&j]);
                    let project = |p| pixel(&cam, size, p);
                    for &(a, b, d, length) in &segments {
                        assert!((pos(a).distance(pos(b)) - length).abs() < 2e-5);
                        let actual = (project(pos(b)) - project(pos(a))).normalize();
                        let error = d.perp_dot(actual).atan2(d.dot(actual)).to_degrees().abs();
                        assert!(error < 0.005, "{a:?} {cam:?} {size:?} {error}°");
                        worst = worst.max(error);
                    }
                    let movement = cam.view_proj(1.).0.transform_vector3(pos(Hips) - center);
                    assert!(movement.abs_diff_eq(Vec3::new(0.31, -0.16, 0.) * torso, 2e-5));
                    let delta = project(pos(Hips)) - project(center);
                    assert!(delta
                        .normalize()
                        .abs_diff_eq(Vec2::new(0.31, -0.16).normalize(), 1e-4));
                }
            }
        }
        println!("{} segments, max angle error {worst}°", segments.len());
        rig.update_pose(
            &mut model,
            &mut physics,
            1. / 60.,
            None,
            &[],
            &CameraState::default().tracking_view((720, 960)),
        );
        assert!(model
            .skeleton
            .world_pos(ids[&Hips])
            .abs_diff_eq(center, 1e-6));
    }
}

#[test]
fn palms_and_ik_targets_follow_the_rendered_view() {
    let (mut model, mut rig, mut physics) = sample(true);
    let ids = rig.body.indices.clone();
    let rest = |j| model.skeleton.world_pos(ids[&j]);
    let length = rest(LeftUpperArm).distance(rest(LeftLowerArm))
        + rest(LeftLowerArm).distance(rest(LeftHand));
    let mut f = FaceFrame {
        body_only: true,
        ..Default::default()
    };
    f.pose.screen_root = Some([0.13, -0.10]);
    let direction = Vec2::new(-0.6, 0.8);
    let offset = Vec2::new(0.5, 0.33);
    let mut worst = 0f32;
    for orthographic in [true, false] {
        for size in [(1920, 1080), (720, 1136), (480, 480)] {
            for i in 0..24 {
                let yaw = std::f32::consts::TAU * i as f32 / 24.;
                let mut camera = CameraState {
                    yaw,
                    pitch: 0.38 * yaw.cos(),
                    orthographic,
                    distance: 2.15,
                    ..Default::default()
                };
                camera.pan(70., -35., 720);
                let view = camera.tracking_view(size);
                let axes = camera
                    .view_proj(size.0 as f32 / size.1 as f32)
                    .0
                    .transpose();
                for sign in [1., -1.] {
                    f.pose.hands.insert(
                        Side::Left,
                        HandPose {
                            palm: Some(if sign > 0. {
                                [0., 0., 0., 1.]
                            } else {
                                [0., 1., 0., 0.]
                            }),
                            direction: Some(direction.to_array()),
                            target: Some(ArmTarget {
                                anchor: Anchor::Shoulder,
                                offset: [offset.x, offset.y, 0.23],
                                pole: None,
                            }),
                            ..Default::default()
                        },
                    );
                    rig.update_pose(&mut model, &mut physics, 1. / 60., Some(&f), &[], &view);
                    let pos = |j| model.skeleton.world_pos(ids[&j]);
                    let wrist = pos(LeftHand);
                    let aim =
                        pos(LeftUpperArm) + axes.transform_vector3(offset.extend(0.)) * length;
                    let p = pixel(&camera, size, wrist);
                    let err = p.distance(pixel(&camera, size, aim));
                    worst = worst.max(err);
                    assert!(err < 0.01, "{err}px {camera:?}");
                    let actual = (pixel(&camera, size, pos(LeftMiddleProximal)) - p).normalize();
                    assert!(direction.dot(actual) > 0.99999);
                    let normal = (pos(LeftMiddleProximal) - wrist)
                        .cross(pos(LeftIndexProximal) - pos(LeftLittleProximal))
                        .normalize();
                    let toward = if orthographic {
                        axes.z_axis.truncate()
                    } else {
                        (camera.pos() - wrist).normalize()
                    };
                    assert!(
                        normal.dot(toward) * sign > 0.999,
                        "wrong side {normal:?} {toward:?}"
                    );
                }
            }
        }
    }
    println!("Maximum projected wrist error {worst} pixels");
}

#[test]
fn mixed_device_rotations_and_world_position_are_camera_independent() {
    let (mut model, mut rig, mut physics) = sample(true);
    let mut f = FaceFrame {
        body_only: true,
        ..Default::default()
    };
    let q = Quat::from_rotation_x(0.71) * Quat::from_rotation_y(-0.32);
    let delta = Vec3::new(0.23, -0.15, 0.37);
    f.pose.space = Space::WorldAbsolute;
    f.pose.joints.insert(LeftUpperArm, q.to_array());
    f.pose.directions.insert(LeftLowerArm, [0.6, 0.8]);
    f.pose.root = Some(delta.to_array());
    let ids = rig.body.indices.clone();
    let origin = model.skeleton.world_pos(ids[&Hips]);
    for (yaw, pitch, orthographic) in [(0., 0., false), (1.48, -0.44, true), (-1.21, 0.2, false)] {
        let cam = CameraState {
            yaw,
            pitch,
            orthographic,
            ..Default::default()
        };
        let size = (1920, 1080);
        rig.update_pose(
            &mut model,
            &mut physics,
            1. / 60.,
            Some(&f),
            &[],
            &cam.tracking_view(size),
        );
        let pos = |j| model.skeleton.world_pos(ids[&j]);
        assert!(pos(Hips).abs_diff_eq(origin + delta, 1e-5));
        assert!(model.skeleton.world_rot(ids[&LeftUpperArm]).dot(q).abs() > 0.99999);
        let forearm = pixel(&cam, size, pos(LeftHand)) - pixel(&cam, size, pos(LeftLowerArm));
        assert!(forearm.normalize().abs_diff_eq(Vec2::new(0.6, 0.8), 1e-5));
    }
}

#[test]
fn tilted_camera_rolls_the_torso_in_the_image() {
    let (mut model, mut rig, mut physics) = sample(false);
    let f = FaceFrame {
        body_roll: 0.24,
        body_only: true,
        ..Default::default()
    };
    let id = rig.body.indices[&Chest];
    for yaw in [0., 1.53, -2.2] {
        let camera = CameraState {
            yaw,
            pitch: 0.36,
            ..Default::default()
        };
        let view = camera.tracking_view((720, 1280));
        rig.update_pose(&mut model, &mut physics, 1. / 60., Some(&f), &[], &view);
        let axis = (camera.pos() - camera.target).normalize();
        let expected = Quat::from_axis_angle(axis, f.body_roll);
        assert!(model.skeleton.world_rot(id).dot(expected).abs() > 0.99999);
    }
}

#[test]
fn foreshortening_near_clip_and_scaled_parent_are_well_defined() {
    let (model, rig, _) = sample(true);
    let mut sk = model.skeleton;
    let ids = &rig.body.indices;
    let (arm, elbow) = (ids[&LeftUpperArm], ids[&LeftLowerArm]);
    let parent = sk.bones[arm].parent.unwrap();
    sk.bones[parent].local_scale = Vec3::new(0.75, 1.34, 1.9);
    sk.bones[parent].local_rot = Quat::from_rotation_y(0.43);
    sk.update_subtree(parent);
    let before = sk.bones.clone();
    let pivot = sk.world_pos(arm);
    let line = (sk.world_pos(elbow) - pivot).normalize();
    let size = (480, 720);
    let mut pose = stage_core::body::Pose::default();
    pose.directions.insert(LeftUpperArm, [1., 0.]);
    for orthographic in [true, false] {
        for distance in [3., 0.05] {
            sk.bones.clone_from(&before);
            let cam = CameraState {
                target: pivot,
                distance,
                orthographic,
                yaw: line.x.atan2(line.z),
                pitch: line.y.asin(),
                ..Default::default()
            };
            rig.body
                .apply_joints(&mut sk, &pose, &cam.tracking_view(size));
            let dir = pixel(&cam, size, sk.world_pos(elbow)) - pixel(&cam, size, pivot);
            assert!(
                dir.x > 1. && dir.normalize().abs_diff_eq(Vec2::X, 1e-5),
                "{dir:?}"
            );
            assert!(sk.bones[arm].local_rot.is_normalized());
            assert_eq!(sk.bones[elbow].local_pos, before[elbow].local_pos);
        }
    }
    sk.bones.clone_from(&before);
    let cam = CameraState {
        target: pivot - Vec3::Z * 2.,
        distance: 1.,
        pitch: 0.,
        ..Default::default()
    };
    rig.body
        .apply_joints(&mut sk, &pose, &cam.tracking_view(size));
    assert_eq!(
        sk.world_pos(elbow),
        before[elbow].world_mat.w_axis.truncate()
    );
}

#[test]
fn looking_along_a_bone_does_not_spin_its_descendants() {
    let (model, rig, _) = sample(true);
    let mut s = model.skeleton;
    let foot = rig.body.indices[&LeftFoot];
    let toes = rig.body.indices[&LeftToes];
    let mut pose = stage_core::body::Pose::default();
    pose.directions.insert(LeftFoot, [0.94, -0.34]);
    let camera = CameraState {
        pitch: 0.,
        orthographic: true,
        ..Default::default()
    };
    let view = camera.tracking_view((720, 960));
    let mut last: Option<Quat> = None;
    for i in -80..=80 {
        s.reset_to_rest();
        let x = i as f32 * 0.006;
        s.bones[toes].local_pos = Vec3::new(x, 0., (1. - x * x).sqrt()) * 0.2;
        s.update_world_matrices();
        rig.body.apply_joints(&mut s, &pose, &view);
        let correction = s.bones[foot].local_rot;
        if let Some(q) = last {
            assert!(q.dot(correction).abs() > 0.9999, "rotation popped near {x}");
        }
        last = Some(correction);
        assert!(
            (correction * Vec3::Y).y > 0.8,
            "unobserved foot roll near {x}"
        );
        let segment = s.world_pos(toes) - s.world_pos(foot);
        assert!((segment.length() - 0.2).abs() < 1e-5);
        assert!(
            segment
                .truncate()
                .normalize()
                .dot(Vec2::new(0.94, -0.34).normalize())
                > 0.99999
        );
    }
}

#[test]
fn partial_rigs_use_the_first_usable_torso_reference() {
    use stage_core::body::BodyRig;
    let (mut model, rig, _) = sample(false);
    let sk = &mut model.skeleton;
    let mut mapping = rig.mapping.clone();
    let index = |role| rig.body.indices[&role];
    let hips = sk.world_pos(index(Hips));
    let neck = hips.distance(sk.world_pos(index(Neck)));
    let chest = hips.distance(sk.world_pos(index(Chest)));
    for role in [LeftUpperArm, RightUpperArm] {
        sk.bones[index(role)].rest_world_mat.w_axis = hips.extend(1.);
    }
    let unit = |m: &stage_core::RigMapping| BodyRig::resolve(sk, m).unwrap().screen_root_unit_m();
    assert_eq!(unit(&mapping), Some(neck));
    mapping.humanoid.remove(&LeftUpperArm);
    mapping.humanoid.remove(&Neck);
    assert_eq!(unit(&mapping), Some(chest));
    mapping.humanoid.remove(&Chest);
    assert_eq!(unit(&mapping), Some(0.5));
    mapping.humanoid.remove(&Hips);
    assert_eq!(unit(&mapping), None);
}

#[test]
fn metric_targets_survive_both_body_shapes_and_a_shifted_origin() {
    use stage_core::fitting::{BodyFit, Wearer};
    use stage_render::{EyeLens, Viewpoint};
    for second in [true, false] {
        let (mut model, mut rig, mut physics) = sample(second);
        let mut fit = BodyFit::default();
        let mut pose = crate::verify_suite::measured_pose(0.57, true);
        let original = model.skeleton.world_pos(rig.body.indices[&LeftHand]);
        let mut last = None;
        for offset in [
            Vec3::ZERO,
            Vec3::new(0.3, -0.2, 1.5),
            Vec3::new(2., 1., -0.1),
        ] {
            for p in pose
                .positions
                .values_mut()
                .chain(pose.eye_center.iter_mut())
            {
                *p = (Vec3::from(*p) + offset).to_array();
            }
            let raw = rig.update_first_person(&mut model, &pose).unwrap();
            let eyes = fit
                .apply(
                    &mut model.skeleton,
                    &rig.body,
                    &pose,
                    raw,
                    Wearer::default(),
                )
                .unwrap();
            assert!(eyes
                .position
                .abs_diff_eq(pose.eye_center.unwrap().into(), 1e-5));
            for (&j, &goal) in &pose.positions {
                let actual = model.skeleton.world_pos(rig.body.indices[&j]);
                assert!(
                    actual.abs_diff_eq(goal.into(), 1e-5),
                    "{j:?}: {actual:?} != {goal:?}"
                );
            }
            let (_, clip, _) = Viewpoint::FirstPerson {
                eyes,
                lens: EyeLens::default(),
            }
            .matrices(16. / 9.);
            let pixel = |j| {
                clip.project_point3(model.skeleton.world_pos(rig.body.indices[&j]))
                    .truncate()
            };
            let left = pixel(LeftHand);
            let right = pixel(RightHand);
            assert!(left.x < 0. && right.x > 0. && right.x < 1. && left.abs().max_element() < 1.);
            if let Some(last) = last {
                assert!(left.abs_diff_eq(last, 1e-4));
            }
            last = Some(left);
        }
        rig.update_pose(
            &mut model,
            &mut physics,
            0.02,
            None,
            &[],
            &CameraState::default().tracking_view((720, 960)),
        );
        assert!(model
            .skeleton
            .world_pos(rig.body.indices[&LeftHand])
            .abs_diff_eq(original, 1e-5));
    }
}

#[test]
fn real_lengths_and_sparse_tracker_ik_are_preserved() {
    use stage_core::fitting::{BodyFit, Wearer};
    for second in [true, false] {
        let (mut model, mut rig, _) = sample(second);
        let mut fit = BodyFit::default();
        let measured = crate::verify_suite::measured_pose(0., false);
        let person = Wearer::default().measured(&measured).unwrap();
        assert!((person.upper_arm - 31.).abs() < 0.01);
        assert!((person.shin - 41.52).abs() < 0.02);
        assert!((person.eye_forward - 9.).abs() < 0.01);
        for height in [90., 145., 170., 188., 240.] {
            let person = Wearer::from_height(height);
            assert!(person.valid());
            let mut pose = stage_core::body::Pose::default();
            pose.joints.insert(Head, Quat::IDENTITY.to_array());
            let raw = rig.update_first_person(&mut model, &pose).unwrap();
            let eye = fit
                .apply(&mut model.skeleton, &rig.body, &pose, raw, person)
                .unwrap();
            let pos = |j| model.skeleton.world_pos(rig.body.indices[&j]);
            assert!((eye.position.y * 100. - person.eye_height).abs() < 0.5);
            for (a, b, cm) in [
                (LeftUpperArm, RightUpperArm, person.shoulder_width),
                (RightUpperArm, RightLowerArm, person.upper_arm),
                (LeftLowerArm, LeftHand, person.forearm),
                (RightUpperLeg, RightLowerLeg, person.thigh),
                (LeftLowerLeg, LeftFoot, person.shin),
            ] {
                assert!((pos(a).distance(pos(b)) * 100. - cm).abs() < 0.01);
            }
        }
        let mut pose = crate::verify_suite::measured_pose(0.5, true);
        pose.positions.remove(&LeftLowerArm);
        let raw = rig.update_first_person(&mut model, &pose).unwrap();
        fit.apply(&mut model.skeleton, &rig.body, &pose, raw, person)
            .unwrap();
        let pos = |j| model.skeleton.world_pos(rig.body.indices[&j]);
        assert!(pos(LeftHand).abs_diff_eq(pose.positions[&LeftHand].into(), 1e-5));
        assert!((pos(LeftLowerArm).distance(pos(LeftHand)) * 100. - person.forearm).abs() < 0.01);
        assert!(
            (pos(LeftUpperArm).distance(pos(LeftLowerArm)) * 100. - person.upper_arm).abs() < 0.01
        );
        pose.positions.insert(LeftHand, [0., 10., 10.]);
        let raw = rig.update_first_person(&mut model, &pose).unwrap();
        assert!(fit
            .apply(&mut model.skeleton, &rig.body, &pose, raw, person)
            .is_none());
    }
}

#[test]
fn unmeasured_neck_stays_continuous_looking_past_vertical() {
    use stage_core::fitting::{BodyFit, Wearer};
    for second in [true, false] {
        let (mut model, mut rig, _) = sample(second);
        let mut fit = BodyFit::default();
        for yaw in [0., 0.64, -1.1] {
            let mut previous: Option<Vec3> = None;
            for step in 0..=100 {
                let angle = (85. + step as f32 * 0.1).to_radians();
                let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(angle);
                let mut pose = stage_core::body::Pose::default();
                pose.joints.insert(Head, turn.to_array());
                let raw = rig.update_first_person(&mut model, &pose).unwrap();
                let eye = fit
                    .apply(
                        &mut model.skeleton,
                        &rig.body,
                        &pose,
                        raw,
                        Wearer::default(),
                    )
                    .unwrap();
                if let Some(last) = previous {
                    assert!(
                        last.distance(eye.position) < 0.001,
                        "sudden jump at {angle}"
                    );
                }
                assert!(eye.forward.abs_diff_eq(turn * Vec3::Z, 1e-5));
                let optical = rig
                    .first_person
                    .as_ref()
                    .unwrap()
                    .eyes(&model.skeleton)
                    .unwrap();
                assert!(optical.position.abs_diff_eq(eye.position, 1e-5));
                previous = Some(eye.position);
            }
        }
    }
}

#[test]
fn standing_sample_rejects_bad_posture_and_filters_outliers() {
    use stage_core::fitting::Wearer;
    let base = Wearer::default();
    let pose = crate::verify_suite::measured_pose(0., false);
    let expected = base.measured(&pose).unwrap();
    let mut noisy = pose.clone();
    noisy.positions.get_mut(&LeftUpperArm).unwrap()[0] += 0.04;
    assert_ne!(base.measured(&noisy).unwrap(), expected);
    assert!(base.standing([&pose]).is_none());
    assert_eq!(
        base.standing([&noisy, &pose, &pose, &pose, &pose]),
        Some(expected)
    );
    assert!(base
        .measured(&crate::verify_suite::measured_pose(0.9, false))
        .is_none());
    for (joint, target) in [
        (LeftHand, [0., 1.39, 1.]),
        (LeftFoot, [0., 0.8, 0.]),
        (LeftUpperArm, [0.2, 1.64, 0.]),
    ] {
        let mut bad = pose.clone();
        bad.positions.insert(joint, target);
        assert!(base
            .standing([&bad, &pose, &pose, &pose, &pose, &pose])
            .is_none());
    }
    let mut partial = pose.clone();
    partial
        .positions
        .retain(|j, _| matches!(j, Hips | LeftUpperArm | RightUpperArm));
    partial.eye_center = None;
    let manual = Wearer {
        forearm: 29.,
        ..base
    };
    let measured = manual.measured(&partial).unwrap();
    assert_eq!(measured.forearm, manual.forearm);
    assert_eq!(measured.eye_height, manual.eye_height);
    assert_eq!(measured.shoulder_width, expected.shoulder_width);
}

#[test]
fn toe_targets_and_yawed_torso_follow_metric_frame() {
    use stage_core::fitting::{BodyFit, Wearer};
    let (mut model, mut rig, _) = sample(true);
    let mut fit = BodyFit::default();
    for yaw in [0., 0.5, 2.5] {
        let rot = Quat::from_rotation_y(yaw);
        let mut pose = crate::verify_suite::measured_pose(1.5, false);
        pose.positions.insert(LeftToes, [0.105, 0.034, 0.147]);
        pose.positions.remove(&RightUpperLeg);
        for point in pose
            .positions
            .values_mut()
            .chain(pose.eye_center.iter_mut())
        {
            *point = (rot * Vec3::from(*point)).to_array();
        }
        pose.joints
            .insert(Head, (rot * Quat::from_rotation_x(1.5)).to_array());
        let raw = rig.update_first_person(&mut model, &pose).unwrap();
        let eyes = fit
            .apply(
                &mut model.skeleton,
                &rig.body,
                &pose,
                raw,
                Wearer::default(),
            )
            .unwrap();
        let pos = |j| model.skeleton.world_pos(rig.body.indices[&j]);
        assert!(pos(LeftToes).abs_diff_eq(pose.positions[&LeftToes].into(), 1e-5));
        assert!(
            (pos(RightUpperLeg) - pos(Hips))
                .normalize()
                .dot(rot * Vec3::NEG_X)
                > 0.99
        );
        assert!(eyes
            .position
            .abs_diff_eq(pose.eye_center.unwrap().into(), 1e-5));
    }
}

#[test]
fn tracked_shoulders_drive_the_missing_neck_without_rotating_world_head_twice() {
    use stage_core::fitting::{BodyFit, Wearer};
    for second in [true, false] {
        let (mut model, mut rig, _) = sample(second);
        let mut fit = BodyFit::default();
        let standing = crate::verify_suite::measured_pose(0., false);
        let person = Wearer::default().measured(&standing).unwrap();
        let roll = Quat::from_rotation_z(0.35) * Quat::from_rotation_y(0.51);
        let nod = Quat::from_rotation_x(0.58);
        let offset = Vec3::new(1.1, 0.7, -2.);
        let mut pose = crate::verify_suite::measured_pose(0.58, true);
        let expected = roll * Vec3::from(pose.eye_center.take().unwrap()) + offset;
        pose.positions.remove(&Head);
        for p in pose.positions.values_mut() {
            *p = (roll * Vec3::from(*p) + offset).to_array();
        }
        for (space, q) in [(Space::LocalDelta, nod), (Space::WorldDelta, roll * nod)] {
            pose.space = space;
            pose.joints.insert(Head, q.to_array());
            let raw = rig.update_first_person(&mut model, &pose).unwrap();
            let eyes = fit
                .apply(&mut model.skeleton, &rig.body, &pose, raw, person)
                .unwrap();
            assert!(
                eyes.position.abs_diff_eq(expected, 1e-5),
                "{space:?} {:?} expected {:?}",
                eyes.position,
                expected
            );
            assert!(eyes.forward.abs_diff_eq(roll * nod * Vec3::Z, 1e-5));
            assert!(eyes.up.abs_diff_eq(roll * nod * Vec3::Y, 1e-5));
        }
    }
}
