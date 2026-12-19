//! Test the full retargeting pipeline with generated asymmetric rigs.
use super::*;
use crate::body::ARM_ROLES;
use crate::hands::{Anchor, ArmTarget};
use std::f32::consts::PI;

fn target(anchor: Anchor, offset: [f32; 3], palm: Quat) -> HandPose {
    HandPose {
        palm: Some(palm.to_array()),
        direction: (palm * Vec3::Y)
            .truncate()
            .try_normalize()
            .map(|v| v.to_array()),
        target: Some(ArmTarget {
            anchor,
            offset,
            pole: None,
        }),
        ..Default::default()
    }
}

fn assert_reach(a: &Sample, side: Side) {
    let [_, u, l, w] = ARM_ROLES[side as usize];
    for (start, end) in [(u, l), (l, w)] {
        assert!(
            (a.pos(start).distance(a.pos(end)) - a.rest(start).distance(a.rest(end))).abs() < 2e-5
        );
    }
    assert!(a
        .model
        .skeleton
        .bones
        .iter()
        .all(|b| b.world_mat.is_finite()));
}

fn palm_center(a: &Sample, side: Side) -> Vec3 {
    (a.pos(side.wrist()) + a.pos(DIGITS[side as usize][2][0])) * 0.5
}

fn palm_normal(a: &Sample, side: Side) -> Vec3 {
    let mid = a.pos(DIGITS[side as usize][2][0]);
    let ring = a.pos(DIGITS[side as usize][3][0]);
    (mid - a.pos(side.wrist())).cross(mid - ring).normalize() * side.sign()
}

#[test]
fn face_contact_follows_head_rotation_and_translation_on_arbitrary_rigs() {
    for (yaw, scale, reaxis) in [(0., 1., false), (-0.44, 0.27, true), (0.89, 2.3, true)] {
        let mut a = generated(yaw, scale, reaxis, |s, m| {
            let head = node(s, m, Head);
            for (j, x) in [(LeftEye, 0.034), (RightEye, -0.034)] {
                let name = format!("ref-{}", s.bones.len());
                insert_joint(s, name.clone(), Some(head), Vec3::new(x, 0.05, 0.085));
                m.rig.humanoid.insert(j, name);
            }
        });
        assert!(a.caps.palm_rotation && a.caps.arm_ik && a.caps.face_hand);
        a.rig.idle_enabled = false;
        for i in 0..18 {
            let mut f = FaceFrame {
                yaw: 0.4 * (i as f32 * 0.22).cos(),
                roll: 0.1,
                pitch: -0.06,
                ..Default::default()
            };
            f.pose.screen_root = Some([i as f32 * 0.012, -0.15]);
            for side in Side::ALL {
                let palm = Quat::from_rotation_y(i as f32 * 0.15 * side.sign());
                f.pose.hands.insert(
                    side,
                    target(Anchor::Face, [side.sign() * 0.43, -0.18, 0.10], palm),
                );
            }
            assert!(f.pose.valid());
            a.tick(1. / 60., Some(&f));
            let eyes = (a.pos(LeftEye) + a.pos(RightEye)) * 0.5;
            let width = a.rest(LeftEye).distance(a.rest(RightEye)) * 2.2;
            for side in Side::ALL {
                let measured = (palm_center(&a, side) - eyes) / width;
                let expected = Vec3::new(side.sign() * 0.43, -0.18, 0.10);
                assert!(
                    measured.distance(expected) < 0.0001,
                    "{side:?} yaw {yaw} scale {scale}: {measured:?}"
                );
                let normal = Quat::from_rotation_y(i as f32 * 0.15 * side.sign()) * Vec3::Z;
                assert!(palm_normal(&a, side).dot(normal) > 0.9999);
                assert_reach(&a, side);
            }
        }
    }
}

#[test]
fn hand_only_can_aim_using_head_without_eyes_and_devices_keep_precedence() {
    let mut a = generated(0., 1., true, |_, m| {
        m.rig.humanoid.retain(|j, _| {
            matches!(
                j,
                Head | RightUpperArm
                    | RightLowerArm
                    | RightHand
                    | RightMiddleProximal
                    | RightRingProximal
                    | RightMiddleDistal
            )
        });
    });
    assert!(a.caps.face_hand && !a.caps.first_person);
    // Check device ownership without the independent arm relaxation layer.
    a.rig.idle_enabled = false;
    let mut f = FaceFrame::default();
    let mut data = target(Anchor::Face, [-0.45, 0.04, 0.12], Quat::IDENTITY);
    data.bend[2] = [0.5, 0., 0.2];
    f.pose.hands.insert(Side::Right, data);
    f.pose.space = Space::WorldAbsolute;
    let finger = Quat::from_rotation_z(0.76);
    f.pose.joints.insert(RightMiddleDistal, finger.to_array());
    a.tick(0.02, Some(&f));
    let width = (a.rest(RightUpperArm).distance(a.rest(RightLowerArm))
        + a.rest(RightLowerArm).distance(a.rest(RightHand)))
        * 0.26;
    let want = a.pos(Head) + Vec3::new(-0.45, 0.40, 0.54) * width;
    assert!(want.distance(palm_center(&a, Side::Right)) < 2e-5);
    assert!(
        a.model
            .skeleton
            .world_rot(a.id(RightMiddleDistal))
            .dot(finger)
            .abs()
            > 0.99999
    );
    for joint in [RightUpperArm, RightLowerArm, RightHand] {
        let q = Quat::from_rotation_x(0.83);
        f.pose.joints.insert(joint, q.to_array());
        a.tick(0.01, Some(&f));
        assert!(a.model.skeleton.world_rot(a.id(joint)).dot(q).abs() > 0.99999);
        for other in [RightUpperArm, RightLowerArm] {
            if other != joint {
                assert!(a.local(other).dot(a.bone(other).rest_local_rot).abs() > 0.99999);
            }
        }
        f.pose.joints.remove(&joint);
    }
}

#[test]
fn shoulder_ik_handles_singularities_asymmetry_and_missing_head() {
    let mut a = generated(0.9, 0.73, true, |s, m| {
        m.rig.humanoid.remove(&Head);
        let id = node(s, m, LeftHand);
        s.bones[id].rest_local_pos *= 0.45;
    });
    assert!(a.caps.arm_ik && !a.caps.face_hand);
    a.rig.idle_enabled = false;
    let mut f = FaceFrame::default();
    for p in [
        [0.5, 0.3, 0.2],
        [0., 0., 0.],
        [2., 2., 1.],
        [0.001, -0.002, 0.],
        [0.6, 0., 0.],
    ] {
        let mut hand = target(Anchor::Shoulder, p, Quat::IDENTITY);
        hand.target.as_mut().unwrap().pole = Some([1., 0.]);
        f.pose.hands.insert(Side::Left, hand);
        a.tick(0.02, Some(&f));
        assert_reach(&a, Side::Left);
        let reach = a.rest(LeftUpperArm).distance(a.rest(LeftLowerArm))
            + a.rest(LeftLowerArm).distance(a.rest(LeftHand));
        let v = (a.pos(LeftHand) - a.pos(LeftUpperArm)) / reach;
        assert!(v.length() < 1.);
        if p[0] == 0.5 || p[0] == 0.6 {
            assert!(v.distance(p.into()) < 1e-4, "{p:?} {v:?}")
        }
        assert!(a.pos(RightHand).distance(a.rest(RightHand)) < 1e-5);
    }
    f.pose.hands.insert(
        Side::Left,
        target(Anchor::Face, [0., 0., 0.1], Quat::IDENTITY),
    );
    a.tick(0.5, Some(&f));
    assert!(a.pos(LeftHand).distance(a.rest(LeftHand)) < 1e-5);
}

#[test]
fn half_turn_shares_roll_without_changing_the_measured_arm_or_reversing_at_pi() {
    for side in Side::ALL {
        let mut a = generated(0., 1., true, |_, _| {});
        a.rig.idle_enabled = false;
        let [_, u, l, w] = ARM_ROLES[side as usize];
        let mut f = FaceFrame::default();
        f.pose
            .directions
            .extend([(u, [side.sign(), 0.]), (l, [side.sign(), 0.])]);
        let wrist = a.rest(w);
        let elbow = a.rest(l);
        let neutral = a.model.skeleton.world_rot(a.id(w));
        let along = (a.rest(DIGITS[side as usize][2][0]) - wrist).normalize();
        let normal = palm_normal(&a, side);
        let base = Quat::from_mat3(&glam::Mat3::from_cols(along.cross(normal), along, normal));
        let mut prev = a.local(l);
        for i in 0..=200 {
            let turn = Quat::from_axis_angle(Vec3::X * side.sign(), i as f32 * PI / 180.);
            let sign = if i % 2 == 0 { 1. } else { -1. };
            f.pose.hands.insert(
                side,
                HandPose {
                    palm: Some(((turn * base) * sign).to_array()),
                    ..Default::default()
                },
            );
            a.tick(1. / 60., Some(&f));
            assert!(a.pos(w).distance(wrist) < 1e-5 && a.pos(l).distance(elbow) < 1e-5);
            assert!(
                a.model
                    .skeleton
                    .world_rot(a.id(w))
                    .dot(turn * neutral)
                    .abs()
                    > 0.99999
            );
            assert!(a.local(l).angle_between(prev) < 0.03, "{i} {side:?}");
            prev = a.local(l);
            if i == 150 {
                assert!(a.local(l).angle_between(a.bone(l).rest_local_rot) > 1.9);
                assert!(a.local(w).angle_between(a.bone(w).rest_local_rot) < 0.6);
            }
        }
    }
}

#[test]
fn returning_from_ik_is_continuous_then_measured_directions_win() {
    let mut a = generated(0., 1., true, |_, _| {});
    let mut f = FaceFrame::default();
    f.pose
        .directions
        .extend([(LeftUpperArm, [0., -1.]), (LeftLowerArm, [0., -1.])]);
    a.tick(0.02, Some(&f));
    let initial = a.local(LeftUpperArm);
    f.pose.hands.insert(
        Side::Left,
        target(Anchor::Face, [0.5, 0., 0.12], Quat::IDENTITY),
    );
    a.tick(0.01, Some(&f));
    assert!(a.local(LeftUpperArm).angle_between(initial) < 0.24);
    for _ in 0..20 {
        a.tick(0.01, Some(&f));
    }
    assert!(a.pos(LeftHand).y > a.pos(LeftUpperArm).y);
    let raised = a.local(LeftUpperArm);
    f.pose.hands.clear();
    a.tick(0.01, Some(&f));
    assert!(a.local(LeftUpperArm).angle_between(raised) < 0.24);
    for _ in 0..20 {
        a.tick(0.01, Some(&f));
    }
    for (j, k) in [(LeftUpperArm, LeftLowerArm), (LeftLowerArm, LeftHand)] {
        assert!(
            (a.pos(k) - a.pos(j))
                .truncate()
                .normalize()
                .dot(glam::Vec2::NEG_Y)
                > 0.9999
        );
    }
    assert_reach(&a, Side::Left);
}

#[test]
fn fading_elbow_hint_keeps_the_palm_in_place_without_an_elbow_jump() {
    for side in Side::ALL {
        let mut a = generated(0., 1., true, |_, _| {});
        a.rig.idle_enabled = false;
        let [_, upper, lower, _] = ARM_ROLES[side as usize];
        let mut f = FaceFrame::default();
        let mut data = target(
            Anchor::Face,
            [0.37 * side.sign(), 0.08, 0.12],
            Quat::IDENTITY,
        );
        let hint = Some([side.sign(), 0.28]);
        data.target.as_mut().unwrap().pole = hint;
        f.pose.hands.insert(side, data);
        a.tick(1. / 60., Some(&f));
        let palm = palm_center(&a, side);
        let first = a.pos(lower);
        let arm = a.pos(upper).distance(first);
        let mut prior = first;
        for pole in [None, hint] {
            f.pose
                .hands
                .get_mut(&side)
                .unwrap()
                .target
                .as_mut()
                .unwrap()
                .pole = pole;
            for _ in 0..45 {
                a.tick(1. / 60., Some(&f));
                let step = a.pos(lower).distance(prior) / arm;
                assert!(step < 0.2, "{side:?} jumped {step} upper arm lengths");
                assert!(palm_center(&a, side).distance(palm) < 1e-5);
                assert_reach(&a, side);
                prior = a.pos(lower);
            }
            if pole.is_some() {
                assert!(prior.distance(first) < 1e-5);
            } else {
                assert!(prior.distance(first) > 0.2 * arm);
            }
        }
    }
}

#[test]
fn a_glove_without_fingers_can_follow_the_axis_of_a_foreshortened_palm() {
    let mut a = generated(0., 1., true, |_, m| {
        for j in DIGITS[0].into_iter().flatten() {
            m.rig.humanoid.remove(&j);
        }
    });
    a.rig.idle_enabled = false;
    let mut f = FaceFrame::default();
    let mut data = target(
        Anchor::Face,
        [0.46, 0., 0.22],
        Quat::from_rotation_x(PI * 0.5),
    );
    data.direction = None;
    f.pose.hands.insert(Side::Left, data);
    a.tick(1. / 60., Some(&f));
    let hand = a.id(LeftHand);
    let along = (a.rest(LeftHand) - a.rest(LeftLowerArm)).normalize();
    let local = a
        .bone(LeftHand)
        .rest_world_mat
        .inverse()
        .transform_vector3(along);
    let measured = a.model.skeleton.world_rot(hand) * local;
    assert!(measured.dot(Vec3::Z) > 0.9999, "{measured:?}");
    assert_reach(&a, Side::Left);
}

#[test]
fn short_arms_keep_the_hand_in_front_of_the_face_at_full_reach() {
    for full in [true, false] {
        let mut a = sample(full, |_, _| {});
        assert!(a.caps.face_hand && a.caps.arm_ik);
        assert_eq!(a.caps.palm_rotation, full);
        a.rig.idle_enabled = false;
        let mut f = FaceFrame {
            yaw: -0.13,
            pitch: -0.18,
            roll: 0.45,
            ..Default::default()
        };
        let palm = Quat::from_rotation_z(-PI * 0.5);
        f.pose
            .hands
            .insert(Side::Right, target(Anchor::Face, [0.41, 0.74, 0.1], palm));
        a.tick(0.02, Some(&f));
        let eyes = a
            .rig
            .first_person
            .as_ref()
            .unwrap()
            .eyes(&a.model.skeleton)
            .unwrap()
            .position;
        assert!(
            a.pos(RightHand).z > eyes.z,
            "{full}: {:?} eyes {:?}",
            a.pos(RightHand),
            eyes
        );
        assert!(a.pos(RightHand).y > a.pos(RightUpperArm).y);
        assert_reach(&a, Side::Right);
    }
}
