//! No asset files. Equivalent skeletons with unrelated names, bind axes,
//! helper nodes, proportions and scene transforms must move alike.
use super::*;
use crate::hands::{HandPose, Side, DIGITS};

#[path = "recovery.rs"]
mod recovery;

fn generated(
    yaw: f32,
    scale: f32,
    reaxis: bool,
    edit: impl FnOnce(&mut Skeleton, &mut AvatarManifest),
) -> Sample {
    let mut manifest = AvatarManifest::default();
    let mut s = Skeleton {
        bones: vec![],
        node_to_bone: Default::default(),
        name_to_bone: Default::default(),
        joint_bones: vec![],
        eval_order: vec![],
    };
    let mut add = |role: Option<Joint>, parent, value| {
        let id = s.bones.len();
        let name = if reaxis {
            format!("節/{}", 701 - id)
        } else {
            format!("n-{}", id * 19)
        };
        if let Some(j) = role {
            manifest.rig.humanoid.insert(j, name.clone());
        }
        insert_joint(&mut s, name, parent, value)
    };
    let root = add(None, None, Vec3::ZERO);
    let hips = add(Some(Hips), Some(root), Vec3::Y);
    let spine = add(Some(Spine), Some(hips), Vec3::Y * 0.16);
    let chest = add(Some(Chest), Some(spine), Vec3::Y * 0.22);
    let neck = add(Some(Neck), Some(chest), Vec3::Y * 0.18);
    add(Some(Head), Some(neck), Vec3::Y * 0.10);
    for (side, [shoulder, arm, elbow, hand, thigh, shin, foot, toes, middle, mid_tip, ring]) in [
        (
            1.,
            [
                LeftShoulder,
                LeftUpperArm,
                LeftLowerArm,
                LeftHand,
                LeftUpperLeg,
                LeftLowerLeg,
                LeftFoot,
                LeftToes,
                LeftMiddleProximal,
                LeftMiddleDistal,
                LeftRingProximal,
            ],
        ),
        (
            -1.,
            [
                RightShoulder,
                RightUpperArm,
                RightLowerArm,
                RightHand,
                RightUpperLeg,
                RightLowerLeg,
                RightFoot,
                RightToes,
                RightMiddleProximal,
                RightMiddleDistal,
                RightRingProximal,
            ],
        ),
    ] {
        let out = Vec3::X * side;
        let clavicle = add(Some(shoulder), Some(chest), out * 0.04 + Vec3::Y * 0.1);
        let u = add(Some(arm), Some(clavicle), out * 0.14);
        let helper = add(None, Some(u), out * 0.10);
        let l = add(Some(elbow), Some(helper), out * 0.16);
        let wrist = add(Some(hand), Some(l), out * 0.27);
        // A sparse, two-digit hand. Neither index nor little finger is mapped.
        let base = add(Some(middle), Some(wrist), out * 0.08 + Vec3::Z * 0.015);
        let phalanx = add(None, Some(base), out * 0.02);
        add(Some(mid_tip), Some(phalanx), out * 0.025);
        add(Some(ring), Some(wrist), out * 0.08 - Vec3::Z * 0.015);
        let upper = add(Some(thigh), Some(hips), out * 0.10);
        let twist = add(None, Some(upper), Vec3::NEG_Y * 0.12);
        let knee = add(Some(shin), Some(twist), Vec3::new(0., -0.35, 0.016));
        let ankle = add(Some(foot), Some(knee), Vec3::new(0., -0.43, -0.016));
        add(Some(toes), Some(ankle), Vec3::new(0., -0.075, 0.13));
    }
    edit(&mut s, &mut manifest);
    if reaxis {
        // Change the basis at every pivot and compensate in each child,
        // keeping all rest joint positions exactly the same in model space.
        let basis = |id: usize| {
            Quat::from_euler(
                glam::EulerRot::XYZ,
                id as f32 * 0.49,
                id as f32 * -1.22,
                id as f32 * 0.83,
            )
        };
        for (id, b) in s.bones.iter_mut().enumerate() {
            let parent = b.parent.map_or(Quat::IDENTITY, basis).inverse();
            b.rest_local_pos = parent * b.rest_local_pos;
            b.rest_local_rot = (parent * b.rest_local_rot * basis(id)).normalize();
        }
    }
    s.bones[root].rest_local_rot = Quat::from_rotation_y(yaw);
    s.bones[root].rest_local_scale = Vec3::splat(scale);
    from_parts(
        LoadedModel {
            skeleton: s,
            primitives: vec![],
            materials: Default::default(),
            textures: Default::default(),
            images: Default::default(),
            morph_name_to_idx: Default::default(),
            bounds_min: Vec3::ZERO,
            bounds_max: Vec3::ONE,
        },
        manifest,
    )
}

fn node(s: &Skeleton, m: &AvatarManifest, joint: Joint) -> usize {
    s.find(&m.rig.humanoid[&joint]).unwrap()
}

fn delta(a: &Sample, role: Joint) -> Quat {
    let rest = a
        .bone(role)
        .rest_world_mat
        .to_scale_rotation_translation()
        .1
        .normalize();
    a.model.skeleton.world_rot(a.id(role)) * rest.inverse()
}

#[test]
fn independent_bind_axes_units_and_yaw_preserve_motion_and_actions() {
    for (yaw, scale) in [
        (0., 1.),
        (std::f32::consts::FRAC_PI_2, 0.22),
        (-0.91, 3.8),
        (std::f32::consts::PI, 1.23),
    ] {
        let mut a = generated(0., 1., false, |_, _| {});
        let mut b = generated(yaw, scale, true, |_, _| {});
        let turn = Quat::from_rotation_y(yaw);
        assert!(b.caps.idle_stance && b.caps.idle_arms && b.caps.idle_fingers && b.caps.relax_arms);
        for step in 0..260 {
            let action = match step {
                60 => "@nod",
                100 => "@tilt",
                170 => "@wave",
                _ => "",
            };
            if !action.is_empty() {
                assert!(a.rig.actions.play(action) && b.rig.actions.play(action));
            }
            a.tick(1. / 30., None);
            b.tick(1. / 30., None);
            b.feet_planted();
            for &role in a.rig.body.indices.keys() {
                let normalized = (turn.inverse() * b.pos(role)) / scale;
                let err = normalized.distance(a.pos(role));
                assert!(
                    err < 5e-5,
                    "position {role:?} step {step} yaw {yaw} error {err}"
                );
                let d = turn.inverse() * delta(&b, role) * turn;
                assert!(
                    delta(&a, role).dot(d).abs() > 0.99999,
                    "rotation {role:?} step {step} yaw {yaw}"
                );
            }
        }
    }
}

#[test]
fn sparse_palm_works_without_arm_and_only_mapped_channels_take_over() {
    let mut a = generated(-0.5, 1., true, |_, m| {
        m.rig.humanoid.retain(|role, _| {
            matches!(
                role,
                LeftHand | LeftMiddleProximal | LeftMiddleDistal | LeftRingProximal
            )
        });
    });
    assert!(a.caps.idle && a.caps.idle_fingers && !a.caps.idle_arms && !a.caps.relax_arms);
    assert!(!a.rig.actions.play("@wave"));
    a.rig.configure_idle(0., true);
    let mut input = FaceFrame::default();
    input
        .pose
        .joints
        .insert(LeftMiddleIntermediate, Quat::IDENTITY.to_array());
    a.tick(0.02, Some(&input));
    for j in [LeftMiddleProximal, LeftMiddleDistal, LeftRingProximal] {
        assert!(a.local(j).angle_between(a.bone(j).rest_local_rot) > 0.09);
    }
    let ring = a.local(LeftRingProximal);
    let middle = a.local(LeftMiddleProximal);
    input
        .pose
        .joints
        .insert(LeftMiddleDistal, Quat::IDENTITY.to_array());
    a.tick(0.02, Some(&input));
    assert!(a
        .local(LeftMiddleProximal)
        .abs_diff_eq(a.bone(LeftMiddleProximal).rest_local_rot, 1e-6));
    assert!(a.local(LeftRingProximal).abs_diff_eq(ring, 1e-6));
    a.tick(0.42, None);
    assert!(a.local(LeftMiddleProximal).abs_diff_eq(middle, 1e-5));
    a.rig.configure_idle(0., false);
    a.tick(0.4, None);
    for b in &a.model.skeleton.bones {
        assert!(b.world_mat.abs_diff_eq(b.rest_world_mat, 1e-5));
    }
}

#[test]
fn single_arm_bust_greets_to_its_own_side_with_no_lower_body() {
    let mut a = generated(1.31, 0.4, true, |_, m| {
        m.rig
            .humanoid
            .retain(|role, _| matches!(role, Chest | LeftUpperArm | LeftLowerArm | LeftHand));
    });
    assert!(!a.caps.idle_stance && a.caps.idle_arms && !a.caps.idle_fingers);
    a.tick(1., None);
    assert!(a.pos(LeftHand).y < a.pos(LeftUpperArm).y - 0.16);
    assert!(a.rig.actions.play("@wave"));
    a.tick(0.9, None);
    let direction = (a.pos(LeftLowerArm) - a.pos(LeftUpperArm)).normalize();
    assert!(direction.dot(Quat::from_rotation_y(1.31) * Vec3::X) > 0.96);
    assert!(a.pos(LeftHand).y > a.pos(LeftLowerArm).y + 0.10);
}

#[test]
fn removing_binding_takes_precedence_over_familiar_names() {
    let mut a = generated(0., 1., false, |s, m| {
        // Even exact standard role names on a live skeleton are not a mapping.
        for (&role, name) in &m.rig.humanoid {
            let i = s.name_to_bone.remove(name).unwrap();
            let plain = serde_json::to_value(role)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned();
            s.bones[i].name.clone_from(&plain);
            s.name_to_bone.insert(plain, i);
        }
        m.rig.humanoid.clear();
    });
    assert!(!a.caps.idle && !a.caps.body && !a.caps.idle_fingers);
    assert!(a.rig.actions.clips.is_empty());
    a.tick(2., None);
    for b in &a.model.skeleton.bones {
        assert_eq!(b.world_mat, b.rest_world_mat);
    }
}

#[test]
fn asymmetric_proportions_keep_lengths_and_planted_feet() {
    for factor in [0.48, 1.75] {
        let mut a = generated(0.71, 1., true, |s, m| {
            for j in [
                LeftHand,
                RightLowerArm,
                LeftUpperLeg,
                RightUpperLeg,
                LeftLowerLeg,
                RightFoot,
            ] {
                let i = node(s, m, j);
                s.bones[i].rest_local_pos *= factor;
            }
        });
        assert!(a.caps.idle_stance && a.caps.relax_arms);
        a.rig.configure_idle(150., true);
        for _ in 0..320 {
            a.tick(0.025, None);
            a.feet_planted();
            for j in a.rig.body.segments() {
                let tip = j.tip().unwrap();
                let error = a.pos(j).distance(a.pos(tip)) - a.rest(j).distance(a.rest(tip));
                assert!(error.abs() < 1e-5, "{j:?} changed length by {error}");
            }
        }
    }
}

#[test]
fn scaled_helper_disables_only_affected_solutions() {
    let mut a = generated(0., 1., false, |s, m| {
        for role in [RightLowerArm, LeftLowerLeg] {
            let id = node(s, m, role);
            let parent = s.bones[id].parent.unwrap();
            s.bones[parent].rest_local_scale = Vec3::new(1., 1.25, 1.);
        }
    });
    assert!(!a.caps.idle_stance && a.caps.idle_arms && a.caps.arms && a.caps.legs);
    assert!(a.rig.actions.play("@wave"));
    a.tick(0.9, None);
    assert!(a.pos(LeftHand).y > a.pos(LeftLowerArm).y);
    a.feet_planted();
    for j in [RightUpperArm, RightLowerArm, RightHand] {
        assert_eq!(a.local(j), a.bone(j).rest_local_rot);
    }
    let mut b = generated(0., 1., false, |s, m| {
        let id = node(s, m, Hips);
        s.bones[id].rest_local_scale = Vec3::new(1., 1., 0.8);
    });
    assert!(!b.caps.idle_stance && !b.caps.idle_arms && !b.caps.idle_fingers);
    assert!(!b.rig.actions.play("@wave"));
    b.tick(0.81, None);
    assert!(b
        .model
        .skeleton
        .bones
        .iter()
        .all(|bone| bone.world_mat.is_finite()));
}

#[test]
fn raised_folded_and_reaching_poses_and_degenerate_palms_are_preserved() {
    for (upper, lower) in [(Vec3::Y, Vec3::Y), (Vec3::X, Vec3::Y), (Vec3::Z, Vec3::Z)] {
        let mut a = generated(0.27, 1., true, |s, m| {
            m.rig.humanoid.retain(|role, _| {
                matches!(
                    role,
                    LeftUpperArm
                        | LeftLowerArm
                        | LeftHand
                        | LeftMiddleProximal
                        | LeftMiddleDistal
                        | LeftRingProximal
                )
            });
            let l = node(s, m, LeftLowerArm);
            let helper = s.bones[l].parent.unwrap();
            let hand = node(s, m, LeftHand);
            s.bones[helper].rest_local_pos = upper * 0.10;
            s.bones[l].rest_local_pos = upper * 0.16;
            s.bones[hand].rest_local_pos = lower * 0.27;
            for j in [LeftMiddleProximal, LeftRingProximal] {
                let i = node(s, m, j);
                s.bones[i].rest_local_pos.z = 0.;
            }
        });
        assert!(a.caps.idle_arms && !a.caps.idle_fingers && !a.caps.relax_arms);
        a.rig.configure_idle(0., true);
        a.tick(0.58, None);
        for b in &a.model.skeleton.bones {
            assert!(b.world_mat.abs_diff_eq(b.rest_world_mat, 1e-5));
        }
    }
}

#[test]
fn missing_shoulder_and_toe_channels_do_not_freeze_mapped_limbs() {
    let mut a = generated(0., 1., true, |_, m| {
        m.rig.humanoid.remove(&LeftShoulder);
        m.rig.humanoid.remove(&RightToes);
    });
    let mut input = FaceFrame::default();
    input
        .pose
        .joints
        .insert(LeftShoulder, Quat::IDENTITY.to_array());
    input.pose.directions.insert(RightFoot, [1., 0.]);
    a.tick(1., Some(&input));
    assert!(a.caps.idle_stance && a.pos(Hips).x > 0.01);
    assert!(a.pos(LeftHand).y < a.pos(LeftUpperArm).y - 0.4);
    a.feet_planted();
    // A mapped world-space joint must not be reinterpreted as a bind-space delta.
    input.pose.space = Space::WorldAbsolute;
    let q = Quat::from_rotation_y(0.9);
    input.pose.joints.insert(LeftUpperArm, q.to_array());
    a.tick(0.03, Some(&input));
    assert!(a.model.skeleton.world_rot(a.id(LeftUpperArm)).dot(q).abs() > 0.99999);
}

#[test]
fn helper_skin_sets_hand_clearance_but_accessories_and_outliers_do_not() {
    let build = |width: f32, props: bool| {
        let a = generated(1.41, 1., true, |_, _| {});
        let thigh_helper = a.bone(LeftLowerLeg).parent.unwrap();
        let unrelated = a.id(LeftMiddleProximal);
        let vertex = |id: usize, x| {
            let point = a.rest(Hips) + a.rig.body.facing * Vec3::X * x;
            let position = a.model.skeleton.bones[id]
                .rest_world_mat
                .inverse()
                .transform_point3(point);
            crate::Vertex {
                pos: position.to_array(),
                joints: [id as u32, 0, 0, 0],
                weights: [1., 0., 0., 0.],
                ..bytemuck::Zeroable::zeroed()
            }
        };
        let mut vertices = vec![vertex(thigh_helper, width); 100];
        if props {
            vertices.push(vertex(thigh_helper, 0.49));
            vertices.extend([vertex(unrelated, 0.45); 150]);
        }
        let mut model = a.model;
        model.primitives.push(crate::PrimitiveData {
            mesh_name: "any".into(),
            mat_name: String::new(),
            base_color: [0; 4],
            base_image: None,
            double_sided: false,
            base_positions: vec![],
            base_normals: vec![],
            vertices,
            indices: vec![],
            morph_targets: vec![],
            morph_weights_prev: vec![],
            morph_dirty: false,
        });
        let mut a = from_parts(
            model,
            AvatarManifest {
                rig: a.rig.mapping,
                ..Default::default()
            },
        );
        a.rig.configure_idle(0., true);
        a.tick(0.1, None);
        a
    };
    let small = build(0.15, false);
    let wide = build(0.30, false);
    let extra = build(0.15, true);
    let axis = small.rig.body.facing * Vec3::X;
    assert!((wide.pos(LeftHand) - small.pos(LeftHand)).dot(axis) > 0.03);
    assert!(small.pos(LeftHand).abs_diff_eq(extra.pos(LeftHand), 1e-5));
    assert!(small.pos(RightHand).abs_diff_eq(wide.pos(RightHand), 1e-5));
}

#[test]
fn clavicle_only_capture_keeps_the_elbow_relaxed() {
    let mut a = generated(-0.7, 1., true, |_, _| {});
    a.rig.configure_idle(0., true);
    a.tick(0., None);
    let neutral = a.local(LeftUpperArm);
    let mut input = FaceFrame::default();
    let q = Quat::from_rotation_y(0.28);
    input.pose.joints.insert(LeftShoulder, q.to_array());
    a.tick(0.2, Some(&input));
    assert!(a
        .local(LeftShoulder)
        .abs_diff_eq(a.bone(LeftShoulder).rest_local_rot * q, 1e-5));
    assert!(a.local(LeftUpperArm).abs_diff_eq(neutral, 1e-5));
    let last = a.local(LeftShoulder);
    a.tick(0.01, None);
    assert!(a.local(LeftShoulder).angle_between(last) < 0.01);
    a.tick(0.5, None);
    assert!(a
        .local(LeftShoulder)
        .abs_diff_eq(a.bone(LeftShoulder).rest_local_rot, 1e-5));
}

#[test]
fn sparse_hands_track_both_sides_on_arbitrary_joint_axes_with_idle_off() {
    for (yaw, scale) in [(0., 1.), (0.89, 0.1), (-1.6, 2.5)] {
        let mut a = generated(yaw, scale, false, |_, _| {});
        let mut b = generated(yaw, scale, true, |_, _| {});
        let mut f = FaceFrame {
            body_only: true,
            ..Default::default()
        };
        let directions = [[0.6, 0.8], [-0.8, -0.6]];
        for (i, side) in Side::ALL.into_iter().enumerate() {
            let mut hand = HandPose {
                direction: Some(directions[i]),
                ..Default::default()
            };
            hand.bend[2] = [0.46, 1.4, 0.83];
            hand.bend[3] = [0.59, 0., 0.];
            f.pose.hands.insert(side, hand);
        }
        for actor in [&mut a, &mut b] {
            actor.rig.idle_enabled = false;
            assert!(actor.caps.fingers && actor.caps.wrists);
            actor.tick(0.03, Some(&f));
            for (i, side) in Side::ALL.into_iter().enumerate() {
                let [mid, _, distal] = DIGITS[i][2];
                let ring = DIGITS[i][3][0];
                let dir = (actor.pos(mid) - actor.pos(side.wrist()))
                    .truncate()
                    .normalize();
                assert!(dir.abs_diff_eq(directions[i].into(), 2e-5), "{dir:?}");
                for (j, v) in [(mid, 0.46), (distal, 0.83), (ring, 0.59)] {
                    assert!(
                        (actor.local(j).angle_between(actor.bone(j).rest_local_rot) - v).abs()
                            < 1e-4
                    );
                }
            }
        }
        for &j in a.rig.body.indices.keys() {
            assert!(a.pos(j).distance(b.pos(j)) < 3e-5, "{j:?}");
            assert!(delta(&a, j).dot(delta(&b, j)).abs() > 0.99999, "{j:?}");
        }
    }
}

#[test]
fn fingertip_rotation_override_does_not_erase_flexion_spread_or_other_hand() {
    let mut a = finger_sample();
    a.rig.idle_enabled = false;
    let mut f = FaceFrame::default();
    let explicit = Quat::from_rotation_x(0.6);
    for side in Side::ALL {
        let mut hand = HandPose::default();
        hand.bend[1] = [0.45, 1.1, 0.9];
        hand.spread[1] = 0.32;
        f.pose.hands.insert(side, hand);
    }
    f.pose.hands.get_mut(&Side::Left).unwrap().direction = Some([1., 0.]);
    f.pose.joints.insert(LeftHand, explicit.to_array());
    f.pose.joints.insert(LeftIndexDistal, explicit.to_array());
    assert!(f.pose.valid());
    a.tick(0.02, Some(&f));
    assert!(a.local(LeftHand).abs_diff_eq(explicit, 1e-5));
    assert!(a.local(LeftIndexDistal).abs_diff_eq(explicit, 1e-5));
    assert!((a.local(RightIndexDistal).angle_between(Quat::IDENTITY) - 0.9).abs() < 1e-5);
    for side in Side::ALL {
        let i = side as usize;
        let [prox, mid, _] = DIGITS[i][1];
        let tip = a.local(prox) * Vec3::NEG_Y;
        assert!(tip.x * side.sign() < -0.4 && tip.z > 0.24);
        assert!((a.local(mid).angle_between(Quat::IDENTITY) - 1.1).abs() < 1e-5);
        assert_eq!(a.local(DIGITS[i][4][0]), Quat::IDENTITY);
    }
}

#[test]
fn released_wrist_and_digits_relax_independently_of_captured_arm() {
    let mut a = finger_sample();
    a.rig.configure_idle(0., true);
    a.tick(0., None);
    let neutral = a.local(LeftIndexProximal);
    let mut f = FaceFrame {
        body_only: true,
        ..Default::default()
    };
    f.pose.directions.insert(LeftUpperArm, [0.6, 0.8]);
    f.pose.hands.insert(
        Side::Left,
        HandPose {
            direction: Some([0., 1.]),
            bend: [[1., 1.4, 1.]; 5],
            ..Default::default()
        },
    );
    a.tick(0.03, Some(&f));
    let captured = a.local(LeftIndexProximal);
    let wrist = a.local(LeftHand);
    // Breathing changes the torso's orientation even with sway at zero.
    // Compare against the same time steps without any hand observations.
    let mut baseline = finger_sample();
    baseline.rig.configure_idle(0., true);
    baseline.tick(0., None);
    assert!(captured.angle_between(neutral) > 0.5);
    f.pose.hands.clear();
    a.tick(0.01, Some(&f));
    assert!(a.local(LeftIndexProximal).angle_between(captured) < 0.01);
    assert!(a.local(LeftHand).angle_between(wrist) < 0.01);
    a.tick(0.5, Some(&f));
    assert!(a.local(LeftIndexProximal).abs_diff_eq(neutral, 1e-5));
    for dt in [0.03, 0.01, 0.5] {
        baseline.tick(dt, Some(&f));
    }
    assert!(a
        .local(LeftUpperArm)
        .abs_diff_eq(baseline.local(LeftUpperArm), 1e-5));
    let arm = (a.pos(LeftLowerArm) - a.pos(LeftUpperArm))
        .truncate()
        .normalize();
    assert!(arm.abs_diff_eq(glam::Vec2::new(0.6, 0.8), 1e-5));
    assert_eq!(a.local(LeftHand), a.bone(LeftHand).rest_local_rot);
}

#[test]
fn unbound_digits_have_no_effect_and_gloves_can_turn_without_a_single_finger() {
    let mut a = generated(0.57, 1., true, |_, m| {
        m.rig
            .humanoid
            .retain(|role, _| matches!(role, LeftLowerArm | LeftHand));
    });
    assert!(a.caps.wrists && !a.caps.fingers && !a.caps.idle_fingers);
    let mut f = FaceFrame::default();
    let mut data = HandPose {
        bend: [[1.; 3]; 5],
        ..Default::default()
    };
    f.pose.hands.insert(Side::Left, data.clone());
    a.tick(0.01, Some(&f));
    assert_eq!(a.local(LeftHand), a.bone(LeftHand).rest_local_rot);
    data.direction = Some([0., -1.]);
    f.pose.hands.insert(Side::Left, data);
    a.tick(0.01, Some(&f));
    let direction = delta(&a, LeftHand) * (a.rest(LeftHand) - a.rest(LeftLowerArm));
    assert!(direction
        .truncate()
        .normalize()
        .abs_diff_eq(glam::Vec2::NEG_Y, 1e-5));
    let mut unmapped = generated(0., 1., false, |_, m| m.rig.humanoid.clear());
    assert!(!unmapped.caps.wrists && !unmapped.caps.fingers);
    unmapped.tick(0.3, Some(&f));
    for b in &unmapped.model.skeleton.bones {
        assert_eq!(b.world_mat, b.rest_world_mat);
    }
}

#[test]
fn all_thirty_knuckles_follow_hand_channels_without_stretching() {
    let mut a = sample(true, |_, _| {});
    assert!(a.caps.fingers && a.caps.wrists && a.caps.idle_fingers);
    a.rig.configure_idle(0., true);
    let mut f = FaceFrame {
        body_only: true,
        ..Default::default()
    };
    for side in Side::ALL {
        f.pose.hands.insert(
            side,
            HandPose {
                bend: [[0.56, 0.93, 0.72]; 5],
                ..Default::default()
            },
        );
    }
    a.tick(0.02, Some(&f));
    for roles in DIGITS.into_iter().flatten() {
        for (j, angle) in roles.into_iter().zip([0.56, 0.93, 0.72]) {
            let applied = a.local(j).angle_between(a.bone(j).rest_local_rot);
            assert!((applied - angle).abs() < 1e-4, "{j:?} {applied}");
        }
        for link in roles.windows(2) {
            let (u, v) = (link[0], link[1]);
            assert!((a.pos(u).distance(a.pos(v)) - a.rest(u).distance(a.rest(v))).abs() < 1e-5);
        }
    }
}
