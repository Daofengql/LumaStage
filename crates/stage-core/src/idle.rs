//! Procedural standing pose. All offsets are relative to bind, evaluated before
//! capture, additive clips and physics. Never infer roles from bone names.
use crate::{
    actions::Player,
    body::{
        BodyRig,
        Joint::{self, *},
    },
    skeleton::rigid_rotation,
    FaceFrame, LoadedModel, Skeleton,
};
use glam::{Mat4, Quat};

mod arm;
mod hand;
mod stance;
use arm::{hip_width, Arm};
use hand::Hand;
use stance::Stance;

// A named override can target an unmapped twist or hock, too.
fn overrides(input: Option<&FaceFrame>, s: &Skeleton, affects: impl Fn(usize) -> bool) -> bool {
    input.is_some_and(|f| {
        !f.body_only && f.bones.keys().filter_map(|name| s.find(name)).any(affects)
    })
}

/// Cache the parent frame so all changes are local and can be evaluated with
/// one matrix pass, including rigs with intermediate helper bones.
struct Pivot {
    id: usize,
    frame: Quat,
}
impl Pivot {
    fn new(s: &Skeleton, id: usize, space: Mat4) -> Option<Self> {
        Some(Self {
            id,
            frame: rigid_rotation(space * s.rest_parent(id))?,
        })
    }

    fn turn(&self, s: &mut Skeleton, delta: Quat) {
        let local = self.frame.inverse() * delta * self.frame;
        let bone = &mut s.bones[self.id];
        bone.local_rot = (local * bone.rest_local_rot).normalize();
    }
}

/// Hold the last captured *local* pose, before additive clips and physics.
/// On signal loss blend from that pose, never through an exported T-pose.
struct Release {
    joints: Vec<(usize, Quat)>,
    tracked: bool,
    remaining: f32,
}

impl Release {
    fn new(ids: impl IntoIterator<Item = usize>) -> Self {
        Self {
            joints: ids.into_iter().map(|id| (id, Quat::IDENTITY)).collect(),
            tracked: false,
            remaining: 0.,
        }
    }

    fn remember(&mut self, s: &Skeleton) {
        if self.tracked {
            for (id, q) in &mut self.joints {
                *q = s.bones[*id].local_rot;
            }
            self.remaining = 1.;
        }
    }

    fn blend(&mut self, s: &mut Skeleton, tracked: bool, dt: f32, free: f32) {
        self.tracked = tracked;
        if tracked || self.remaining <= 0. {
            return;
        }
        self.remaining = (self.remaining - dt * 2.5).max(0.);
        let weight = smooth(self.remaining) * free;
        for &(id, q) in &self.joints {
            let rot = &mut s.bones[id].local_rot;
            *rot = rot.slerp(q, weight).normalize();
        }
    }
}

fn smooth(v: f32) -> f32 {
    let v = v.clamp(0., 1.);
    v * v * (3. - 2. * v)
}

struct Frame<'a> {
    rig: &'a BodyRig,
    input: Option<&'a FaceFrame>,
    player: &'a Player,
    t: f32,
    dt: f32,
    shift: f32,
    breath: f32,
    amount: f32,
    relax: f32,
}

impl Frame<'_> {
    fn driven(&self, roles: &[Joint]) -> bool {
        self.input
            .is_some_and(|f| roles.iter().any(|&r| self.rig.drives(&f.pose, r)))
    }
}

pub(crate) struct Idle {
    stance: Option<Stance>,
    arms: [Option<Arm>; 2],
    hands: [Option<Hand>; 2],
    breathing: Vec<(Pivot, f32)>,
    torso: Vec<(Pivot, f32)>,
    pub amount: f32,
    pub relax: bool,
    relaxed: Option<f32>,
}

impl Idle {
    pub fn new(model: &LoadedModel, rig: &BodyRig, torso: &[(usize, f32)]) -> Self {
        let s = &model.skeleton;
        let widths = if rig.arms.iter().any(Option::is_some) {
            hip_width(model, rig)
        } else {
            [0.; 2]
        };
        let to_body = Mat4::from_quat(rig.facing.inverse());
        let mut balance = torso.to_vec();
        if balance.is_empty() {
            for j in [Spine, Chest] {
                if let Some(&id) = rig.indices.get(&j) {
                    balance.push((id, 1.));
                }
            }
            if balance.len() == 2 {
                for (_, w) in &mut balance {
                    *w = 0.5;
                }
            }
        }
        let stance = Stance::new(s, rig);
        let torso = balance
            .into_iter()
            .filter(|&(id, _)| stance.as_ref().is_some_and(|p| p.allows_balance(s, id)))
            .filter_map(|(i, w)| Some((Pivot::new(s, i, to_body)?, w)))
            .collect();
        Self {
            stance,
            arms: [0, 1].map(|i| Arm::new(s, rig, i, widths[i])),
            hands: crate::hands::Side::ALL.map(|side| Hand::new(rig, side)),
            breathing: [(Spine, 0.012), (Chest, 0.018)]
                .into_iter()
                .filter_map(|(role, angle)| {
                    let id = *rig.indices.get(&role)?;
                    Some((Pivot::new(s, id, to_body)?, angle))
                })
                .collect(),
            torso,
            amount: 1.,
            relax: true,
            relaxed: None,
        }
    }

    fn releases(&mut self) -> impl Iterator<Item = &mut Release> {
        let arms = self.arms.iter_mut().flatten().flat_map(Arm::releases);
        let fingers = self.hands.iter_mut().flatten().flat_map(Hand::releases);
        arms.chain(fingers)
    }

    pub fn remember_input(&mut self, s: &Skeleton) {
        for release in self.releases() {
            release.remember(s);
        }
    }

    pub fn reset(&mut self) {
        if self.relaxed.take().is_none() {
            return;
        }
        if let Some(stance) = &mut self.stance {
            stance.reset();
        }
        for release in self.releases() {
            release.tracked = false;
            release.remaining = 0.;
        }
    }

    pub fn arms(&self) -> bool {
        self.arms.iter().any(Option::is_some)
    }
    pub fn fingers(&self) -> bool {
        self.hands.iter().flatten().any(Hand::can_relax)
    }
    pub fn relax_arms(&self) -> bool {
        self.arms.iter().flatten().any(Arm::can_relax)
    }
    pub fn breathing(&self) -> bool {
        !self.breathing.is_empty()
    }
    pub fn stance(&self) -> bool {
        self.stance.is_some()
    }

    pub fn apply(
        &mut self,
        s: &mut Skeleton,
        player: &Player,
        rig: &BodyRig,
        input: Option<&FaceFrame>,
        t: f32,
        dt: f32,
    ) {
        let target = if self.relax { 1. } else { 0. };
        let ramp = self.relaxed.get_or_insert(target);
        *ramp += (target - *ramp).clamp(-dt * 3., dt * 3.);
        let frame = Frame {
            rig,
            input,
            player,
            dt,
            t,
            amount: self.amount.clamp(0., 1.5),
            relax: smooth(*ramp),
            // Two slow rhythms with a soft dwell at either side. Feet stay
            // planted, while arms trail the change of support independently.
            shift: (1.3 * (0.78 * t + 0.38 * (0.41 * t).sin()).sin() + 0.36 * (0.47 * t).sin())
                .tanh(),
            breath: (1.45 * t).sin(),
        };
        for (pivot, angle) in &self.breathing {
            let free = 1. - player.rotation_weight(s, dt, |id| id == pivot.id);
            pivot.turn(s, Quat::from_rotation_x(frame.breath * angle * free));
        }
        if let Some(stance) = &mut self.stance {
            let shift = stance.apply(s, &frame);
            if shift != 0. && !frame.driven(&[Spine, Chest]) {
                for (pivot, weight) in &self.torso {
                    let free = 1. - player.rotation_weight(s, dt, |id| id == pivot.id);
                    let delta = Quat::from_rotation_y(0.048 * shift * weight * free)
                        * Quat::from_rotation_z(-0.027 * shift * weight * free);
                    let bone = &mut s.bones[pivot.id];
                    bone.local_rot =
                        (pivot.frame.inverse() * delta * pivot.frame * bone.local_rot).normalize();
                }
            }
        }
        for arm in self.arms.iter_mut().flatten() {
            arm.apply(s, &frame);
        }
        for hand in self.hands.iter_mut().flatten() {
            hand.apply(s, &frame);
        }
    }
}
