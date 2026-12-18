use crate::avatar_manifest::{AvatarExpressionDef, RigMapping};
use crate::mesh::LoadedModel;
use crate::physics_solver::PhysicsSystem;
use crate::tracking_types::FaceFrame;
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
pub struct RigAnimState {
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

impl RigAnimState {
    pub fn new(model: &LoadedModel, mapping: RigMapping) -> Self {
        let s = &model.skeleton;
        let find_opt = |o: &Option<String>| o.as_deref().and_then(|n| s.find(n));
        Self {
            time: 0.0,
            blink: Blink::default(),
            active_expr_id: None,
            idle_enabled: true,
            physics_enabled: true,
            cursor_follow: true,
            cursor_ndc: (0.0, 0.0),
            wind_strength: 0.0,
            b_spine: find_opt(&mapping.spine_bone),
            b_chest: find_opt(&mapping.chest_bone),
            b_neck: find_opt(&mapping.neck_bone),
            b_head: find_opt(&mapping.head_bone),
            b_jaw: find_opt(&mapping.jaw_bone),
            b_eye_l: find_opt(&mapping.eye_l_bone),
            b_eye_r: find_opt(&mapping.eye_r_bone),
            b_tail1: find_opt(&mapping.tail_bone),
            mapping,
            morph_scratch: HashMap::new(),
        }
    }

    pub fn update_pose(
        &mut self,
        model: &mut LoadedModel,
        physics: &mut PhysicsSystem,
        dt: f32,
        face: Option<&FaceFrame>,
        expressions: &[AvatarExpressionDef],
    ) {
        self.time += dt;
        model.skeleton.reset_to_rest();
        model.skeleton.update_world_matrices();

        let (mut head_yaw, mut head_pitch, mut head_roll) = (0.0_f32, 0.0_f32, 0.0_f32);
        let (mut gaze_x, mut gaze_y, mut jaw_deg) = (0.0_f32, 0.0_f32, 0.0_f32);
        let blink = self.blink.tick(dt, self.idle_enabled && face.is_none());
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
            head_yaw = f.yaw.clamp(-0.65, 0.65);
            head_pitch = f.pitch.clamp(-0.45, 0.45);
            head_roll = f.roll.clamp(-0.45, 0.45);
            gaze_x = f.gaze_x.clamp(-1.0, 1.0);
            gaze_y = f.gaze_y.clamp(-1.0, 1.0);
            jaw_deg = f.jaw_open.clamp(0.0, 1.0) * self.mapping.jaw_max_deg;
            blink_l = f.eye_blink_l.clamp(0.0, 1.0);
            blink_r = f.eye_blink_r.clamp(0.0, 1.0);
            self.morph_scratch
                .insert(self.mapping.morph_smile.clone(), f.smile.clamp(0.0, 1.0));
            self.morph_scratch.insert(
                self.mapping.morph_brow_up.clone(),
                f.brow_up.clamp(0.0, 1.0),
            );
            self.morph_scratch.insert(
                self.mapping.morph_brow_angry.clone(),
                f.brow_angry.clamp(0.0, 1.0),
            );
            self.morph_scratch
                .insert(self.mapping.morph_snarl.clone(), f.snarl.clamp(0.0, 1.0));
        } else if self.cursor_follow {
            let (nx, ny) = self.cursor_ndc;
            head_yaw += (nx * 0.24).clamp(-0.28, 0.28);
            head_pitch += (-ny * 0.16).clamp(-0.20, 0.20);
            gaze_x = nx.clamp(-1.0, 1.0);
            gaze_y = (-ny).clamp(-1.0, 1.0);
        }

        if let Some(eid) = self.active_expr_id.as_deref() {
            if let Some(ex) = expressions.iter().find(|e| e.id == eid) {
                for (mk, mv) in &ex.morphs {
                    if mk == &self.mapping.morph_blink_l {
                        blink_l = blink_l.max(*mv);
                    } else if mk == &self.mapping.morph_blink_r {
                        blink_r = blink_r.max(*mv);
                    } else {
                        self.morph_scratch.insert(mk.clone(), *mv);
                    }
                }
                if ex.jaw_deg > 0.01 {
                    jaw_deg = jaw_deg.max(ex.jaw_deg);
                }
            }
        }

        if (blink_l - blink_r).abs() < 0.15 && !self.mapping.morph_blink.is_empty() {
            self.morph_scratch
                .insert(self.mapping.morph_blink.clone(), blink_l.min(blink_r));
        } else {
            self.morph_scratch
                .insert(self.mapping.morph_blink_l.clone(), blink_l);
            self.morph_scratch
                .insert(self.mapping.morph_blink_r.clone(), blink_r);
        }

        model.skeleton.update_world_matrices();

        if let Some(nk) = self.b_neck {
            let dq = Quat::from_euler(
                glam::EulerRot::YXZ,
                head_yaw * 0.40,
                -head_pitch * 0.40,
                head_roll * 0.40,
            );
            let wr = model.skeleton.world_rot(nk);
            model.skeleton.set_world_rot(nk, (dq * wr).normalize());
        }
        if let Some(hd) = self.b_head {
            let dq = Quat::from_euler(
                glam::EulerRot::YXZ,
                head_yaw * 0.60,
                -head_pitch * 0.60,
                head_roll * 0.60,
            );
            let wr = model.skeleton.world_rot(hd);
            model.skeleton.set_world_rot(hd, (dq * wr).normalize());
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
                    if (0.0001..10.).contains(&q.length_squared()) {
                        let bone = &mut model.skeleton.bones[i];
                        bone.local_rot = (bone.rest_local_rot * q.normalize()).normalize();
                    }
                }
            }
            if !f.bones.is_empty() {
                model.skeleton.update_world_matrices();
            }
        }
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
    use super::Blink;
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
