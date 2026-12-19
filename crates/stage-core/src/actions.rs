//! Short additive clips. Packs carry data only. A single player combines a clip
//! with tracking, then physics and constraints run on the resulting pose.
use crate::{
    body::{unique_bone, ArmChain, BodyRig, Joint},
    LoadedModel, Skeleton,
};
use anyhow::{ensure, Result};
use glam::{EulerRot, Quat};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub id: String,
    pub label: String,
    pub duration: f32,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Track {
    Rotation {
        bone: String,
        keys: Vec<RotationKey>,
    },
    Morph {
        morph: String,
        keys: Vec<MorphKey>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RotationKey {
    pub t: f32,
    pub degrees: [f32; 3],
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MorphKey {
    pub t: f32,
    pub weight: f32,
}

pub fn valid_id(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 64
        && v.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

pub fn validate(clips: &[Clip], model: &LoadedModel) -> Result<()> {
    let mut ids = HashSet::new();
    ensure!(clips.len() <= 64, "动作数量超过 64");
    let mut count = 0;
    for clip in clips {
        ensure!(
            valid_id(&clip.id)
                && ids.insert(&clip.id)
                && !clip.label.trim().is_empty()
                && clip.label.len() <= 160,
            "动作 ID 重复或名称无效 {}",
            clip.id
        );
        ensure!(
            (0.1..=30.).contains(&clip.duration) && (1..=64).contains(&clip.tracks.len()),
            "动作时长或轨道数量无效 {}",
            clip.id
        );
        let mut targets = HashSet::new();
        for track in &clip.tracks {
            let (name, kind, times) = match track {
                Track::Rotation { bone, keys } => {
                    unique_bone(&model.skeleton, bone)?;
                    ensure!(
                        keys.iter()
                            .all(|k| k.degrees.iter().all(|n| n.abs() <= 180.)),
                        "旋转角度超出范围 {bone}"
                    );
                    (bone, 0, keys.iter().map(|k| k.t).collect::<Vec<_>>())
                }
                Track::Morph { morph, keys } => {
                    ensure!(
                        model.morph_name_to_idx.contains_key(morph),
                        "未知动作形变 {morph}"
                    );
                    ensure!(
                        keys.iter().all(|k| (0.0..=1.).contains(&k.weight)),
                        "动作形变权重无效 {morph}"
                    );
                    (morph, 1, keys.iter().map(|k| k.t).collect())
                }
            };
            ensure!(targets.insert((kind, name)), "重复动作轨道 {name}");
            count += times.len();
            ensure!(
                (2..=512).contains(&times.len())
                    && count <= 16384
                    && times[0] == 0.
                    && *times.last().unwrap() == clip.duration
                    && times.windows(2).all(|w| w[0] < w[1]),
                "动作 {} 的 {name} 关键帧应从 0 严格递增至 duration",
                clip.id
            );
        }
    }
    Ok(())
}

fn rotation(d: [f32; 3]) -> Quat {
    Quat::from_euler(
        EulerRot::YXZ,
        d[1].to_radians(),
        d[0].to_radians(),
        d[2].to_radians(),
    )
}
fn sample<T>(keys: &[T], t: f32, time: impl Fn(&T) -> f32) -> (&T, &T, f32) {
    let i = keys
        .partition_point(|k| time(k) <= t)
        .clamp(1, keys.len() - 1);
    let (a, b) = (&keys[i - 1], &keys[i]);
    let u = ((t - time(a)) / (time(b) - time(a))).clamp(0., 1.);
    (a, b, u * u * (3. - 2. * u))
}

impl Clip {
    fn weight(&self, t: f32) -> f32 {
        (t.min(self.duration - t) / (self.duration * 0.2).min(0.12)).clamp(0., 1.)
    }
}

// A wave targets the current upper arm and forearm directly. A fixed additive
// angle would double the lift if tracking already has the arm raised.
struct Wave {
    arm: ArmChain,
}
impl Wave {
    fn weight(phase: f32) -> f32 {
        let ramp = (phase.min(1. - phase) * 7.).clamp(0., 1.);
        ramp * ramp * (3. - 2. * ramp)
    }
    fn apply(&self, s: &mut Skeleton, phase: f32, facing: Quat) {
        let arm = self.arm;
        let weight = Self::weight(phase);
        let swing = ((phase * 7. - 1.) * std::f32::consts::PI).cos() * 20.;
        let aim = |s: &mut Skeleton, joint: usize, tip: usize, degrees: f32| {
            let Some(current) = (s.world_pos(tip) - s.world_pos(joint)).try_normalize() else {
                return;
            };
            let goal = Quat::from_rotation_z(-degrees.to_radians()) * glam::Vec3::Y;
            let delta = Quat::from_rotation_arc(facing.inverse() * current, goal);
            let turn = facing * Quat::IDENTITY.slerp(delta, weight) * facing.inverse();
            s.set_world_rot(joint, (turn * s.world_rot(joint)).normalize());
        };
        aim(s, arm.upper, arm.lower, 75. * arm.sign);
        if let Some(sh) = arm.shoulder {
            if crate::body::lift_clavicle(s, sh, arm.upper, arm.lower, weight) {
                aim(s, arm.upper, arm.lower, 75. * arm.sign);
            }
        }
        aim(s, arm.lower, arm.hand, -swing * arm.sign);
    }
}

#[derive(Default)]
pub struct Player {
    facing: Quat,
    wave: Option<Wave>,
    pub clips: Vec<Clip>,
    active: Option<usize>,
    elapsed: f32,
    builtin_count: usize,
}
impl Player {
    pub fn new(model: &LoadedModel, rig: &BodyRig, custom: &[Clip]) -> Self {
        let mut clips = vec![];
        let s = &model.skeleton;
        let track = |id: usize, values: &[[f32; 3]], duration: f32| Track::Rotation {
            bone: s.bones[id].name.clone(),
            keys: values
                .iter()
                .enumerate()
                .map(|(i, &degrees)| RotationKey {
                    t: duration * (i as f32 / (values.len() - 1) as f32),
                    degrees,
                })
                .collect(),
        };
        let zero = [0.; 3];
        if let Some(&id) = rig
            .indices
            .get(&Joint::Head)
            .or_else(|| rig.indices.get(&Joint::Neck))
        {
            let tilt = [0., 0., 13.];
            let nod = [14., 0., 0.];
            clips.push(Clip {
                id: "@nod".into(),
                label: "点头".into(),
                duration: 0.9,
                tracks: vec![track(id, &[zero, nod, zero, nod, zero], 0.9)],
            });
            clips.push(Clip {
                id: "@tilt".into(),
                label: "歪头".into(),
                duration: 1.6,
                tracks: vec![track(id, &[zero, tilt, tilt, zero], 1.6)],
            });
        }
        let wave = rig.arms[1].or(rig.arms[0]).map(|arm| Wave { arm });
        if wave.is_some() {
            clips.push(Clip {
                id: "@wave".into(),
                label: "挥手".into(),
                duration: 1.8,
                tracks: vec![],
            });
        }
        let builtin_count = clips.len();
        clips.extend_from_slice(custom);
        Self {
            facing: rig.facing,
            clips,
            wave,
            builtin_count,
            ..Self::default()
        }
    }
    pub fn active(&self) -> Option<&str> {
        self.active.map(|i| self.clips[i].id.as_str())
    }
    pub fn play(&mut self, id: &str) -> bool {
        if id.is_empty() {
            self.active = None;
            return true;
        }
        if let Some(i) = self.clips.iter().position(|c| c.id == id) {
            self.active = Some(i);
            self.elapsed = 0.;
            return true;
        }
        false
    }
    // Fade out only the parts of the idle pose keyed by an authored clip.
    pub(crate) fn rotation_weight(
        &self,
        s: &Skeleton,
        dt: f32,
        affects: impl Fn(usize) -> bool,
    ) -> f32 {
        let Some(i) = self.active.filter(|&i| i >= self.builtin_count) else {
            return 0.;
        };
        let clip = &self.clips[i];
        if clip.tracks.iter().any(|track| matches!(track, Track::Rotation { bone, .. } if s.find(bone).is_some_and(&affects))) {
            clip.weight(self.elapsed + dt)
        } else {
            0.
        }
    }

    // Idle evaluates before tick. Use the same envelope so the waving hand
    // opens during the lift and relaxes again as the arm comes down.
    pub(crate) fn wave_weight(&self, hand: usize, dt: f32) -> f32 {
        if let Some(i) = self.active {
            if self.clips[i].id == "@wave" && self.wave.as_ref().is_some_and(|w| w.arm.hand == hand)
            {
                return Wave::weight((self.elapsed + dt) / self.clips[i].duration);
            }
        }
        0.
    }
    pub fn tick(&mut self, s: &mut Skeleton, weights: &mut HashMap<String, f32>, dt: f32) {
        let Some(i) = self.active else { return };
        let c = &self.clips[i];
        self.elapsed += dt;
        let t = self.elapsed;
        if t >= c.duration {
            self.active = None;
            return;
        }
        if c.id == "@wave" {
            if let Some(wave) = &self.wave {
                wave.apply(s, t / c.duration, self.facing);
            }
            return;
        }
        let blend = c.weight(t);
        for track in &c.tracks {
            match track {
                Track::Rotation { bone, keys } => {
                    let Some(id) = s.find(bone) else { continue };
                    let (a, b, u) = sample(keys, t, |k| k.t);
                    let q = rotation(a.degrees).slerp(rotation(b.degrees), u);
                    let delta = Quat::IDENTITY.slerp(q, blend);
                    if i < self.builtin_count {
                        let world = self.facing * delta * self.facing.inverse();
                        s.set_world_rot(id, (world * s.world_rot(id)).normalize());
                    } else {
                        s.bones[id].local_rot = (s.bones[id].local_rot * delta).normalize();
                        s.update_subtree(id);
                    }
                }
                Track::Morph { morph, keys } => {
                    let (a, b, u) = sample(keys, t, |k| k.t);
                    let weight = weights.entry(morph.clone()).or_default();
                    *weight += (a.weight + (b.weight - a.weight) * u - *weight) * blend;
                }
            }
        }
    }
}
