//! Capture and idle share a single hand rig. Only the blend history and
//! the neutral finger angles belong to the idle layer.
use super::{overrides, Frame, Release};
use crate::{
    body::BodyRig,
    hands::{Side, DIGITS},
    Skeleton,
};

pub(super) struct Hand {
    side: Side,
    wrist: Release,
    digits: Vec<Release>,
    can_relax: bool,
}

impl Hand {
    pub(super) fn new(rig: &BodyRig, side: Side) -> Option<Self> {
        let hand = rig.hands[side as usize].as_ref()?;
        Some(Self {
            side,
            wrist: Release::new([hand.wrist]),
            digits: hand
                .digits
                .iter()
                .map(|d| Release::new(d.joints.iter().map(|p| p.id)))
                .collect(),
            can_relax: hand.digits.iter().any(|d| d.openness > 0.),
        })
    }

    pub(super) fn can_relax(&self) -> bool {
        self.can_relax
    }

    pub(super) fn releases(&mut self) -> impl Iterator<Item = &mut Release> {
        std::iter::once(&mut self.wrist).chain(&mut self.digits)
    }

    pub(super) fn apply(&mut self, s: &mut Skeleton, frame: &Frame) {
        let side = self.side as usize;
        let Some(hand) = &frame.rig.hands[side] else {
            return;
        };
        let wrist = hand.wrist;
        let wave = frame.player.wave_weight(wrist, frame.dt);
        let tracked =
            frame.driven(&[self.side.wrist()]) || overrides(frame.input, s, |id| id == wrist);
        let free = 1. - frame.player.rotation_weight(s, frame.dt, |id| id == wrist);
        self.wrist.blend(s, tracked, frame.dt, free * (1. - wave));

        let capture = frame
            .input
            .is_some_and(|f| f.pose.hands.contains_key(&self.side));
        let trail = (1.19 * frame.t + self.side.sign() * 0.81).sin();
        let curl = frame.relax * (1. - wave) * (1. + 0.12 * frame.amount * trail);
        for (digit, release) in hand.digits.iter().zip(&mut self.digits) {
            let i = digit.index;
            let affected =
                |id| id == digit.tip || (s.is_ancestor(wrist, id) && s.is_ancestor(id, digit.tip));
            let tracked =
                capture || frame.driven(&DIGITS[side][i]) || overrides(frame.input, s, affected);
            let free = 1. - frame.player.rotation_weight(s, frame.dt, affected);
            if !tracked && curl > 0. && free > 0. && digit.openness > 0. {
                let angles = if i == 0 {
                    [0.13, 0.10, 0.04]
                } else {
                    [0.24, 0.34, 0.12].map(|a| a * (0.72 + 0.17 * i as f32))
                };
                for p in &digit.joints {
                    p.rotate(s, angles[p.segment] * digit.openness * curl * free, 0.);
                }
            }
            release.blend(s, tracked, frame.dt, free * (1. - wave));
        }
    }
}
