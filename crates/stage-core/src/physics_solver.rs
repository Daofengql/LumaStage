use crate::physics_config::{ColliderKind, PhysicsConfig};
use crate::skeleton::Skeleton;
use glam::{Quat, Vec3};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
pub enum ColliderShape {
    Sphere { radius: f32 },
    Capsule { radius: f32, half_height: f32 },
    Plane,
}

#[derive(Clone)]
pub struct PhysCollider {
    pub id: String,
    pub bone_idx: Option<usize>,
    pub shape: ColliderShape,
    pub axis_local: Vec3,
    pub offset_local: Vec3,
}

struct ChainNode {
    bone_idx: usize,
    parent_bone_idx: Option<usize>,
    rest_local_rot: Quat,
    rest_child_dir_parent: Vec3,
    length: f32,
    pos: Vec3,
    prev_pos: Vec3,
    radius: f32,
    immobile: f32,
}

struct PhysChain {
    #[allow(dead_code)]
    name: String,
    nodes: Vec<ChainNode>,
    pull: f32,
    spring: f32,
    gravity: f32,
    stiffness: f32,
    max_angle_rad: f32,
    collider_indices: Vec<usize>,
}

struct RotConstraint {
    target_idx: usize,
    source_idx: usize,
    weight: f32,
    source_rest_world: Quat,
    target_rest_world: Quat,
}

pub struct PhysicsSystem {
    pub colliders: Vec<PhysCollider>,
    chains: Vec<PhysChain>,
    constraints: Vec<RotConstraint>,
    initialized: bool,
    accumulator: f64,
    solved: Vec<(usize, Quat)>,
}

fn closest_point_on_segment(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = b - a;
    let denom = ab.length_squared();
    if denom < 1e-8 {
        return a;
    }
    let t = ((p - a).dot(ab) / denom).clamp(0.0, 1.0);
    a + ab * t
}

fn clamp_angle_from(dir: Vec3, rest_dir: Vec3, max_rad: f32) -> Vec3 {
    let d = dir.normalize_or_zero();
    let r = rest_dir.normalize_or_zero();
    if d.length_squared() < 1e-6 || r.length_squared() < 1e-6 {
        return r;
    }
    let ang = d.dot(r).clamp(-1.0, 1.0).acos();
    if ang <= max_rad {
        return d;
    }
    let axis = r.cross(d);
    if axis.length_squared() < 1e-8 {
        return r;
    }
    Quat::from_axis_angle(axis.normalize(), max_rad) * r
}

impl PhysicsSystem {
    pub fn from_config(skel: &Skeleton, cfg: &PhysicsConfig) -> Self {
        let mut colliders = Vec::with_capacity(cfg.colliders.len());
        let mut col_id_map = HashMap::new();

        for cc in &cfg.colliders {
            let built = match cc.shape {
                ColliderKind::Plane => Some(PhysCollider {
                    id: cc.id.clone(),
                    bone_idx: None,
                    shape: ColliderShape::Plane,
                    axis_local: Vec3::Y,
                    offset_local: Vec3::from_array(cc.offset),
                }),
                ColliderKind::Sphere => cc.bone.as_deref().and_then(|bn| skel.find(bn)).map(|bi| {
                    let wrot_inv = skel.world_rot(bi).inverse();
                    PhysCollider {
                        id: cc.id.clone(),
                        bone_idx: Some(bi),
                        shape: ColliderShape::Sphere { radius: cc.radius },
                        axis_local: Vec3::Y,
                        offset_local: wrot_inv * Vec3::from_array(cc.offset),
                    }
                }),
                ColliderKind::Capsule => {
                    cc.bone.as_deref().and_then(|bn| skel.find(bn)).map(|bi| {
                        let bp = skel.world_pos(bi);
                        let wrot_inv = skel.world_rot(bi).inverse();
                        let dir_w = cc
                            .child_bone
                            .as_deref()
                            .and_then(|cb| skel.find(cb))
                            .map(|ci| (skel.world_pos(ci) - bp).normalize_or_zero())
                            .filter(|v| v.length_squared() > 1e-4)
                            .unwrap_or(Vec3::NEG_Y);
                        let half_h = (cc.height * 0.5).max(0.0);
                        PhysCollider {
                            id: cc.id.clone(),
                            bone_idx: Some(bi),
                            shape: ColliderShape::Capsule {
                                radius: cc.radius,
                                half_height: half_h,
                            },
                            axis_local: (wrot_inv * dir_w).normalize_or_zero(),
                            offset_local: wrot_inv * (Vec3::from_array(cc.offset) + dir_w * half_h),
                        }
                    })
                }
            };
            if let Some(c) = built {
                col_id_map.insert(cc.id.clone(), colliders.len());
                colliders.push(c);
            }
        }

        let mut chains = Vec::with_capacity(cfg.phys_bones.len());
        for pbc in &cfg.phys_bones {
            let Some(root_idx) = skel.find(&pbc.root_bone) else {
                continue;
            };
            let ignored: HashSet<usize> = pbc
                .ignore_bones
                .iter()
                .filter_map(|n| skel.find(n))
                .collect();
            let mut order = Vec::new();
            let mut cur = root_idx;
            loop {
                order.push(cur);
                match skel.bones[cur]
                    .children
                    .iter()
                    .copied()
                    .find(|c| !ignored.contains(c))
                {
                    Some(n) => cur = n,
                    None => break,
                }
            }
            let collider_indices: Vec<usize> = pbc
                .colliders
                .iter()
                .filter_map(|id| col_id_map.get(id).copied())
                .collect();
            let rc = pbc.radius_curve;

            let nodes = if order.len() < 2 {
                let p0 = skel.world_pos(root_idx);
                let parent_bi = skel.bones[root_idx].parent;
                let parent_inv = parent_bi
                    .map(|p| skel.world_rot(p).inverse())
                    .unwrap_or(Quat::IDENTITY);
                let tip_dir = Vec3::NEG_Y;
                vec![ChainNode {
                    bone_idx: root_idx,
                    parent_bone_idx: parent_bi,
                    rest_local_rot: skel.bones[root_idx].rest_local_rot,
                    rest_child_dir_parent: (parent_inv * tip_dir).normalize_or_zero(),
                    length: 0.30,
                    pos: p0 + tip_dir * 0.30,
                    prev_pos: p0 + tip_dir * 0.30,
                    radius: rc[2],
                    immobile: pbc.immobile,
                }]
            } else {
                let count = order.len() - 1;
                (0..count)
                    .map(|i| {
                        let (bi, ci) = (order[i], order[i + 1]);
                        let seg = skel.world_pos(ci) - skel.world_pos(bi);
                        let len = seg.length().max(1e-6);
                        let dir_w = seg / len;
                        let parent_bi = skel.bones[bi].parent;
                        let parent_inv = parent_bi
                            .map(|p| skel.world_rot(p).inverse())
                            .unwrap_or(Quat::IDENTITY);
                        let t = if count <= 1 {
                            0.0
                        } else {
                            i as f32 / (count - 1) as f32
                        };
                        let rad = if t < 0.5 {
                            rc[0] + (rc[1] - rc[0]) * (t * 2.0)
                        } else {
                            rc[1] + (rc[2] - rc[1]) * ((t - 0.5) * 2.0)
                        };
                        let p1 = skel.world_pos(ci);
                        ChainNode {
                            bone_idx: bi,
                            parent_bone_idx: parent_bi,
                            rest_local_rot: skel.bones[bi].rest_local_rot,
                            rest_child_dir_parent: (parent_inv * dir_w).normalize_or_zero(),
                            length: len,
                            pos: p1,
                            prev_pos: p1,
                            radius: rad,
                            immobile: pbc.immobile,
                        }
                    })
                    .collect()
            };

            chains.push(PhysChain {
                name: pbc.label.clone(),
                nodes,
                pull: pbc.pull,
                spring: pbc.spring,
                gravity: pbc.gravity,
                stiffness: pbc.stiffness,
                max_angle_rad: pbc.max_angle_deg.to_radians(),
                collider_indices,
            });
        }

        let constraints = cfg
            .constraints
            .iter()
            .filter_map(|rc| {
                let ti = skel.find(&rc.target)?;
                let si = skel.find(&rc.source)?;
                Some(RotConstraint {
                    target_idx: ti,
                    source_idx: si,
                    weight: rc.weight,
                    source_rest_world: skel.world_rot(si),
                    target_rest_world: skel.world_rot(ti),
                })
            })
            .collect();

        Self {
            colliders,
            chains,
            constraints,
            initialized: false,
            accumulator: 0.,
            solved: Vec::new(),
        }
    }

    pub fn stats(&self) -> (usize, usize, usize) {
        (
            self.chains.len(),
            self.colliders.len(),
            self.constraints.len(),
        )
    }

    pub fn step(&mut self, skel: &mut Skeleton, dt: f32, wind: Vec3, enabled: bool) {
        for rc in &self.constraints {
            let src_cur = skel.world_rot(rc.source_idx);
            let delta = (src_cur * rc.source_rest_world.inverse()).normalize();
            let weighted = Quat::IDENTITY.slerp(delta, rc.weight);
            skel.set_world_rot(rc.target_idx, (weighted * rc.target_rest_world).normalize());
        }
        if !enabled || self.chains.is_empty() {
            self.initialized = false;
            self.solved.clear();
            self.accumulator = 0.;
            return;
        }
        // Verlet damping and gravity were tuned at 60 Hz. Reapply cached local
        // rotations on intermediate frames after the rig resets to its rest pose.
        const TICK: f64 = 1. / 60.;
        self.accumulator += f64::from(dt.clamp(0., 0.1));
        if self.accumulator < TICK && self.initialized {
            for &(i, rotation) in &self.solved {
                skel.bones[i].local_rot = rotation;
            }
            skel.update_world_matrices();
            return;
        }
        while self.accumulator >= TICK {
            self.accumulator -= TICK;
            self.integrate(skel, TICK as f32, wind);
        }
        self.solved.clear();
        for node in self.chains.iter().flat_map(|c| &c.nodes) {
            self.solved
                .push((node.bone_idx, skel.bones[node.bone_idx].local_rot));
        }
    }
    fn integrate(&mut self, skel: &mut Skeleton, dt: f32, wind: Vec3) {
        if !self.initialized {
            for ch in &mut self.chains {
                for nd in &mut ch.nodes {
                    let root_p = skel.world_pos(nd.bone_idx);
                    let parent_rot = nd
                        .parent_bone_idx
                        .map(|p| skel.world_rot(p))
                        .unwrap_or(Quat::IDENTITY);
                    let tip = root_p
                        + (parent_rot * nd.rest_child_dir_parent).normalize_or_zero() * nd.length;
                    nd.pos = tip;
                    nd.prev_pos = tip;
                }
            }
            self.initialized = true;
            return;
        }

        enum WorldCol {
            Sphere(Vec3, f32),
            Capsule(Vec3, Vec3, f32),
            PlaneY(f32),
        }
        let world_cols: Vec<WorldCol> = self
            .colliders
            .iter()
            .map(|c| match (c.bone_idx, c.shape) {
                (None, ColliderShape::Plane) => WorldCol::PlaneY(c.offset_local.y),
                (Some(bi), ColliderShape::Sphere { radius }) => WorldCol::Sphere(
                    skel.world_pos(bi) + skel.world_rot(bi) * c.offset_local,
                    radius,
                ),
                (
                    Some(bi),
                    ColliderShape::Capsule {
                        radius,
                        half_height,
                    },
                ) => {
                    let wrot = skel.world_rot(bi);
                    let center = skel.world_pos(bi) + wrot * c.offset_local;
                    let axis = (wrot * c.axis_local).normalize_or_zero();
                    WorldCol::Capsule(
                        center - axis * half_height,
                        center + axis * half_height,
                        radius,
                    )
                }
                _ => WorldCol::PlaneY(-100.0),
            })
            .collect();

        for ch in &mut self.chains {
            let drag = (1.0 - ch.spring * 0.45).clamp(0.55, 0.96);
            let stiffness_pull = (ch.pull + ch.stiffness * 0.14).clamp(0.05, 0.95);
            for nd in &mut ch.nodes {
                let head = skel.world_pos(nd.bone_idx);
                let parent_rot = nd
                    .parent_bone_idx
                    .map(|p| skel.world_rot(p))
                    .unwrap_or(Quat::IDENTITY);
                let rest_dir_w = (parent_rot * nd.rest_child_dir_parent).normalize_or_zero();
                let target_tip = head + rest_dir_w * nd.length;
                let vel = (nd.pos - nd.prev_pos) * drag * (1.0 - nd.immobile * 0.45);
                nd.prev_pos = nd.pos;
                let grav_acc = Vec3::new(0.0, -9.81 * ch.gravity * 0.14, 0.0)
                    + wind * (1.0 - ch.stiffness * 0.65);
                let mut next = nd.pos + vel + grav_acc * (dt * dt * 60.0);
                next = next.lerp(target_tip, (stiffness_pull * dt * 16.0).clamp(0.0, 0.85));
                next =
                    head + clamp_angle_from(next - head, rest_dir_w, ch.max_angle_rad) * nd.length;

                for &ci in &ch.collider_indices {
                    match world_cols[ci] {
                        WorldCol::PlaneY(y0) => {
                            if next.y < y0 + nd.radius {
                                next.y = y0 + nd.radius;
                            }
                        }
                        WorldCol::Sphere(c, r) => {
                            let d = next - c;
                            let dist = d.length();
                            if dist < r + nd.radius {
                                let n = if dist > 1e-5 { d / dist } else { Vec3::Z };
                                next = c + n * (r + nd.radius);
                            }
                        }
                        WorldCol::Capsule(a, b, r) => {
                            let cp = closest_point_on_segment(next, a, b);
                            let d = next - cp;
                            let dist = d.length();
                            if dist < r + nd.radius {
                                let n = if dist > 1e-5 { d / dist } else { Vec3::Z };
                                next = cp + n * (r + nd.radius);
                            }
                        }
                    }
                }
                let final_dir = (next - head).normalize_or_zero();
                let final_dir = if final_dir.length_squared() < 1e-5 {
                    rest_dir_w
                } else {
                    final_dir
                };
                nd.pos = head + final_dir * nd.length;
                let swing = Quat::from_rotation_arc(rest_dir_w, final_dir);
                skel.set_world_rot(
                    nd.bone_idx,
                    (swing * parent_rot * nd.rest_local_rot).normalize(),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antenna_preserves_length_limits_and_fixed_time_step() {
        let config = serde_json::from_str::<PhysicsConfig>(include_str!(
            "../../../examples/avatars/nova-motion/physics.json"
        ))
        .unwrap();
        let mut sk = crate::gltf_loader::load_glb_model(include_bytes!(
            "../../../examples/avatars/nova-motion/model.glb"
        ))
        .unwrap()
        .skeleton;
        let chain = &config.phys_bones[0];
        let root = sk.find(&chain.root_bone).unwrap();
        let tip = sk.bones[root].children[0];
        let neutral = sk.world_pos(tip) - sk.world_pos(root);
        let mut reference = None;
        for fps in [30, 60, 120, 240] {
            sk.reset_to_rest();
            sk.update_world_matrices();
            let mut solver = PhysicsSystem::from_config(&sk, &config);
            assert_eq!(solver.stats(), (1, 1, 0));
            for _ in 0..fps {
                sk.reset_to_rest();
                sk.update_world_matrices();
                solver.step(&mut sk, 1. / fps as f32, Vec3::X * 0.12, true);
                let v = sk.world_pos(tip) - sk.world_pos(root);
                assert!((v.length() - neutral.length()).abs() < 1e-5);
                assert!(v.angle_between(neutral) < chain.max_angle_deg.to_radians() + 1e-4);
            }
            let final_point = sk.world_pos(tip);
            assert!(final_point.x > 0.002);
            assert!(
                final_point.abs_diff_eq(*reference.get_or_insert(final_point), 1e-5),
                "{fps}"
            );
            sk.reset_to_rest();
            sk.update_world_matrices();
            solver.step(&mut sk, 0.016, Vec3::X, false);
            assert!((sk.world_pos(tip) - sk.world_pos(root)).abs_diff_eq(neutral, 1e-6));
        }
    }
}
