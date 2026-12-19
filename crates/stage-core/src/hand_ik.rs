//! Camera-relative hand targets for the ordinary stage. Determine the
//! anatomical reference once at import. Solve after the head has turned,
//! before user overrides, actions or secondary motion.
use crate::{
    body::{ArmChain, BodyRig, Joint::*, Pose, ARM_ROLES},
    hands::{Anchor, ArmTarget, HandPose, HandRig, Side},
    skeleton::{bend, swing_arc},
    LoadedModel, Skeleton, TrackingView,
};
use glam::{Quat, Vec3};
use std::f32::consts::{PI, TAU};

struct Face {
    head: usize,
    local: Vec3,
    width: f32,
}

impl Face {
    fn resolve(model: &LoadedModel, rig: &BodyRig, authored: Option<[f32; 3]>) -> Option<Self> {
        let s = &model.skeleton;
        let head = *rig.indices.get(&Head)?;
        let origin = s.rest_pos(head);
        let eyes = rig
            .indices
            .get(&LeftEye)
            .zip(rig.indices.get(&RightEye))
            .map(|(&l, &r)| (s.rest_pos(l), s.rest_pos(r)))
            .filter(|(l, r)| l.distance_squared(*r) > 1e-10);
        let arm = rig.arms.iter().flatten().next()?;
        let length = s.rest_pos(arm.upper).distance(s.rest_pos(arm.lower))
            + s.rest_pos(arm.lower).distance(s.rest_pos(arm.hand));
        let axis = rig.facing * Vec3::X;
        // A pair of eyes defines the scale even on characters with enormous
        // ears or hair. Otherwise measure the central head skin, excluding
        // accessories with their own joints. Never inspect vertex/bone names.
        let width = eyes
            .map(|(a, b)| 2.2 * a.distance(b))
            .or_else(|| {
                let skin: Vec<_> = s
                    .joint_bones
                    .iter()
                    .map(|&id| {
                        let b = &s.bones[id];
                        (id == head, b.rest_world_mat * b.inv_bind)
                    })
                    .collect();
                let mut bins = [0usize; 128];
                let mut count = 0usize;
                let extent = length * 1.5;
                for v in model.primitives.iter().flat_map(|p| &p.vertices) {
                    let mut pos = Vec3::ZERO;
                    let mut weight = 0.;
                    for (id, w) in v.joints.into_iter().zip(v.weights) {
                        if w > 0. {
                            let (on_head, m) = skin[id as usize];
                            if on_head {
                                weight += w;
                            }
                            pos += m.transform_point3(v.pos.into()) * w;
                        }
                    }
                    let d = (pos - origin).dot(axis).abs();
                    if weight >= 0.5 && d < extent {
                        bins[(d * 127. / extent) as usize] += 1;
                        count += 1;
                    }
                }
                let mut skip = count / 10;
                for (i, n) in bins.iter().enumerate().rev() {
                    if *n > skip {
                        return (i > 0).then_some(2. * extent * (i as f32 + 0.5) / 127.);
                    }
                    skip -= *n;
                }
                None
            })
            .unwrap_or(length * 0.26);
        let center = authored
            .map(|offset| origin + Vec3::from(offset))
            .or_else(|| eyes.map(|(a, b)| (a + b) * 0.5))
            .unwrap_or(origin + rig.facing * Vec3::new(0., 0.36, 0.42) * width);
        let local = s.bones[head]
            .rest_world_mat
            .inverse()
            .transform_point3(center);
        (local.is_finite() && width.is_finite() && width > 1e-5).then_some(Self {
            head,
            local,
            width,
        })
    }
}

#[derive(Default)]
struct History {
    previous: Option<[Quat; 2]>,
    source: Option<Anchor>,
    bend_plane: Option<Vec3>,
    remaining: f32,
    roll: Option<f32>,
}

impl History {
    // Losing or reacquiring the elbow hint can rotate the bend plane by
    // almost half a turn while the palm stays still. Limit only the swivel
    // around the new shoulder-wrist line so we keep accurate palm contact.
    fn swivel(&mut self, axis: Vec3, pole: Vec3, fallback: Vec3, dt: f32) -> Vec3 {
        let projected = |p: Vec3| {
            let v = p.reject_from_normalized(axis);
            (v.length_squared() > 1e-6).then(|| v.normalize())
        };
        let prior = self.bend_plane.and_then(projected);
        let mut next = projected(pole)
            .or(prior)
            .or_else(|| projected(fallback))
            .unwrap_or_else(|| axis.any_orthonormal_vector());
        if let Some(old) = prior {
            let angle = axis.dot(old.cross(next)).atan2(old.dot(next));
            let step = 10. * dt.max(0.);
            if angle.abs() > step {
                next = Quat::from_axis_angle(axis, step.copysign(angle)) * old;
            }
        }
        self.bend_plane = Some(next);
        next
    }

    // Extract the twist around the *actual* elbow-wrist line, in world
    // coordinates. Turning around this line cannot move either endpoint.
    // Unwrap around the prior angle so a crossing of ±π is not a reversal.
    fn turn_forearm(
        &mut self,
        s: &mut Skeleton,
        arm: ArmChain,
        goal: Option<Quat>,
        dt: f32,
    ) -> bool {
        let Some(axis) = (s.world_pos(arm.hand) - s.world_pos(arm.lower)).try_normalize() else {
            return false;
        };
        let prev = self.roll.unwrap_or(0.);
        let desired = if let Some(q) = goal {
            let wrist = &s.bones[arm.hand];
            let neutral = s.world_rot(wrist.parent.unwrap()) * wrist.rest_local_rot;
            let delta = q * neutral.inverse();
            let t = delta.xyz().dot(axis);
            if t.hypot(delta.w) < 0.03 {
                prev // a folded-back wrist has no well-defined twist
            } else {
                let angle = 2. * t.atan2(delta.w);
                let near = prev + (angle - prev + PI).rem_euclid(TAU) - PI;
                // Keep a little twist in the wrist. Beyond the forearm's
                // range take the shorter path back when the palm returns.
                let turn = if near.abs() > PI * 1.18 {
                    (angle + PI).rem_euclid(TAU) - PI
                } else {
                    near
                };
                (turn * 0.80).clamp(-2.10, 2.10)
            }
        } else {
            0.
        };
        let step = dt.max(0.) * if goal.is_some() { 16. } else { 7. };
        let angle = if self.roll.is_some() {
            prev + (desired - prev).clamp(-step, step)
        } else {
            desired
        };
        self.roll = (goal.is_some() || angle.abs() > 1e-5).then_some(angle);
        if angle.abs() < 1e-5 || !angle.is_finite() {
            return false;
        }
        let turn = Quat::from_axis_angle(axis, angle);
        s.set_world_rot(arm.lower, (turn * s.world_rot(arm.lower)).normalize());
        true
    }

    // Blend only the handover between measurements and IK, never the
    // measured arm continuously. A device rotation bypasses this layer.
    fn transition(
        &mut self,
        s: &mut Skeleton,
        arm: ArmChain,
        source: Option<Anchor>,
        dt: f32,
    ) -> bool {
        let ids = [arm.upper, arm.lower];
        let mut changed = false;
        if let Some(previous) = self.previous {
            if self.source != source {
                self.remaining = 0.14;
            }
            if self.remaining > 0. {
                let alpha = (dt.max(0.) / self.remaining).min(1.);
                self.remaining = (self.remaining - dt.max(0.)).max(0.);
                if alpha < 1. {
                    for (id, old) in ids.into_iter().zip(previous) {
                        let local = &mut s.bones[id].local_rot;
                        *local = old.slerp(*local, alpha).normalize();
                    }
                    s.update_subtree(arm.upper);
                    changed = true;
                }
            }
        }
        self.previous = Some(ids.map(|id| s.bones[id].local_rot));
        self.source = source;
        changed
    }
}

pub(crate) struct HandIk {
    face: Option<Face>,
    history: [History; 2],
}

impl HandIk {
    pub fn new(model: &LoadedModel, rig: &BodyRig, eye_offset: Option<[f32; 3]>) -> Self {
        Self {
            face: Face::resolve(model, rig, eye_offset),
            history: Default::default(),
        }
    }
    pub fn has_face(&self) -> bool {
        self.face.is_some()
    }
    pub fn reset(&mut self) {
        self.history = Default::default();
    }

    pub fn apply(
        &mut self,
        s: &mut Skeleton,
        rig: &BodyRig,
        pose: &Pose,
        view: &TrackingView,
        dt: f32,
    ) {
        for side in Side::ALL {
            let i = side as usize;
            let Some(arm) = rig.arms[i] else { continue };
            let Some(hand) = &rig.hands[i] else { continue };
            let [_, u, l, w] = ARM_ROLES[i];
            let history = &mut self.history[i];
            if [u, l, w].iter().any(|j| pose.joints.contains_key(j)) {
                *history = History::default();
                continue;
            }
            let observed = pose.directions.contains_key(&u) && pose.directions.contains_key(&l);
            let data = pose.hands.get(&side);
            let solved = data.and_then(|data| {
                let target = data.target?;
                if observed && target.anchor == Anchor::Shoulder {
                    return None;
                }
                let goal = goal(s, view, arm, hand, data, target, self.face.as_ref())?;
                if observed {
                    // Directions already put the palm in the right place.
                    // Correct only substantial misses on a different rig.
                    let palm = s.world_pos(arm.hand);
                    let delta = palm - goal;
                    let front = view.toward_eye(goal);
                    let width = self.face.as_ref()?.width;
                    // Require a closer match before releasing a correction.
                    // This prevents chatter on the edge of the threshold.
                    let tolerance = if history.source == Some(Anchor::Face) {
                        0.14
                    } else {
                        0.20
                    };
                    if delta.reject_from_normalized(front).length() < width * tolerance
                        && delta.dot(front) > -width * tolerance * 0.6
                    {
                        return None;
                    }
                }
                solve(s, view, arm, target, goal, history, dt).then_some(target.anchor)
            });
            if solved.is_none() {
                history.bend_plane = None;
            }
            let tracked = solved.is_some()
                || pose.directions.contains_key(&u)
                || pose.directions.contains_key(&l);
            if !tracked {
                // The idle release already blends from the last solved pose,
                // including forearm twist. Don't add that rotation twice.
                *history = History {
                    previous: Some([arm.upper, arm.lower].map(|id| s.bones[id].local_rot)),
                    ..Default::default()
                };
                continue;
            }
            let blended = history.transition(s, arm, solved, dt);
            let rotation =
                data.and_then(|data| hand.palm_rotation(data, view, s.world_pos(arm.hand)));
            let rolled = (rotation.is_some() || history.roll.is_some())
                && history.turn_forearm(s, arm, rotation, dt);
            if solved.is_some() || blended || rolled {
                if let Some(rotation) = rotation {
                    s.set_world_rot(arm.hand, rotation);
                } else if let Some(data) = data {
                    // Wrist and fingers were evaluated during the parent-first
                    // traversal. Only the world-space aim needs recomputing.
                    hand.aim(s, data, view);
                }
                if !pose.joints.is_empty()
                    && matches!(
                        pose.space,
                        crate::body::Space::WorldAbsolute | crate::body::Space::WorldDelta
                    )
                {
                    for joint in crate::hands::DIGITS[i].into_iter().flatten() {
                        if let Some(&id) = rig.indices.get(&joint) {
                            rig.apply_rotation(s, pose, joint, id);
                        }
                    }
                }
            }
        }
    }
}

fn goal(
    s: &Skeleton,
    view: &TrackingView,
    arm: ArmChain,
    hand: &HandRig,
    data: &HandPose,
    target: ArmTarget,
    face: Option<&Face>,
) -> Option<Vec3> {
    let [x, y, z] = target.offset;
    let (origin, unit) = match target.anchor {
        Anchor::Shoulder => {
            let start = s.world_pos(arm.upper);
            let elbow = s.world_pos(arm.lower);
            (
                start,
                start.distance(elbow) + elbow.distance(s.world_pos(arm.hand)),
            )
        }
        Anchor::Face => {
            let face = face?;
            let eyes = s.bones[face.head].world_mat.transform_point3(face.local);
            (eyes, face.width)
        }
    };
    let center = view.at_depth(origin + view.offset([x, y]) * unit, z * unit);
    if !view.in_front(center) {
        return None;
    }
    let mut wrist = center;
    if target.anchor == Anchor::Face {
        // The palm in a photograph can be much bigger than the avatar's.
        // Place the palm itself, then subtract the *avatar* wrist offset.
        // A second pass accounts for the changing perspective ray.
        for _ in 0..2 {
            let shift = data
                .palm
                .and_then(|q| {
                    view.palm_rotation(wrist, Quat::from_array(q).normalize(), data.direction)
                })
                .map(|rot| rot * Vec3::Y * hand.center_length)
                .or_else(|| {
                    data.direction
                        .and_then(|d| view.offset(d).try_normalize())
                        .map(|v| v * hand.center_length)
                })
                .unwrap_or(Vec3::ZERO);
            wrist = center - shift;
        }
    }
    (wrist.is_finite() && view.in_front(wrist)).then_some(wrist)
}

fn solve(
    s: &mut Skeleton,
    view: &TrackingView,
    arm: ArmChain,
    target: ArmTarget,
    goal: Vec3,
    history: &mut History,
    dt: f32,
) -> bool {
    let [start, mid, end] = [arm.upper, arm.lower, arm.hand].map(|i| s.world_pos(i));
    let a = (mid - start).length();
    let b = (end - mid).length();
    if !a.is_finite() || !b.is_finite() || a.min(b) < 1e-5 || !view.in_front(start) {
        return false;
    }
    let length = a + b;
    let ray = view.toward_eye(goal);
    let mut delta = goal - start;
    // Keep a small elbow bend at full reach. Near the shoulder, move
    // along the same pixel ray rather than folding through the upper arm.
    let min = ((a - b).abs() + 0.025 * a.min(b)).max(0.23 * length);
    let max = length - 0.003 * a.min(b);
    if delta.length() < min {
        let t = delta.dot(ray);
        delta += ray * ((t * t + min * min - delta.length_squared()).sqrt() - t);
    }
    let face = target.anchor == Anchor::Face;
    // On large-headed or short-armed rigs, radial clamping places the
    // hand INSIDE the head. Reserve reach for clearance in camera depth
    // and use the remaining radius to get as close as possible on screen.
    if face && delta.length_squared() > max * max {
        let front = view.toward_camera();
        let depth = delta.dot(front).clamp(-max * 0.84, max * 0.84);
        let radius = (max * max - depth * depth).sqrt();
        delta = front * depth + delta.reject_from_normalized(front).clamp_length_max(radius);
    }
    let wrist = start + delta.clamp_length_max(max);
    // Bias the elbow outwards and down. A measured, recent bend plane
    // takes precedence. A small depth component prevents a singular flip.
    let fallback = if face {
        view.offset([arm.sign * 0.85, -1.]) + ray * 0.22
    } else {
        view.offset([arm.sign * 0.52, -1.]) - ray * 0.36
    };
    let pole = target
        .pole
        .and_then(|p| view.offset(p).try_normalize())
        .map_or(fallback, |p| p - ray * 0.18);
    let Some(axis) = (wrist - start).try_normalize() else {
        return false;
    };
    let pole = history.swivel(axis, pole, fallback, dt);
    let elbow = bend(start, wrist, pole, fallback, a, b);
    if !view.in_front(wrist) || !view.in_front(elbow) {
        return false;
    }
    let swing = |v: Vec3, w: Vec3| {
        let (v, w) = (v.normalize(), w.normalize());
        if v.dot(w) > -0.9999 {
            swing_arc(v, w)
        } else {
            let turn = v
                .cross(ray)
                .try_normalize()
                .unwrap_or_else(|| v.any_orthonormal_vector());
            swing_arc(turn, w) * swing_arc(v, turn)
        }
    };
    let upper = swing(mid - start, elbow - start);
    let lower = swing(upper * (end - mid), wrist - elbow) * upper;
    let q = (upper * s.world_rot(arm.upper)).normalize();
    let r = (lower * s.world_rot(arm.lower)).normalize();
    if !q.is_finite() || !r.is_finite() {
        return false;
    }
    s.set_world_rot(arm.upper, q);
    s.set_world_rot(arm.lower, r);
    true
}
