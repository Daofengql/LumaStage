//! Independent body lane. Every packet is a full snapshot, except VMC, which
//! streams one local rotation at a time. Never use remote clocks for liveness.
use serde::{Deserialize, Serialize};
use stage_core::body::{Joint, Pose, Space};
use std::{
    borrow::Cow,
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum BodySource {
    #[default]
    Auto,
    Camera,
    Device,
    Off,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BodyFrame {
    pub pose: Pose,
    pub body_yaw: f32,
    pub body_roll: f32,
}

impl BodyFrame {
    pub fn valid(&self) -> bool {
        self.pose.valid() && self.body_roll.abs() <= 100. && self.body_yaw.abs() <= 100.
    }
}

struct Sample {
    frame: BodyFrame,
    source: &'static str,
    at: Instant,
    seq: Option<u64>,
}

#[derive(Default)]
pub struct BodyInput {
    camera: Option<Sample>,
    // Short, decimated history for standing calibration only.
    standing: VecDeque<(&'static str, Instant, Pose)>,
    devices: BTreeMap<&'static str, Sample>,
    vmc: BTreeMap<Joint, ([f32; 4], Instant)>,
    last: Option<Sample>,
    pub mode: BodySource,
}

impl BodyInput {
    pub fn camera(&mut self, frame: Option<BodyFrame>) {
        self.camera = frame.filter(BodyFrame::valid).map(|frame| Sample {
            frame,
            source: "MediaPipe",
            at: Instant::now(),
            seq: None,
        });
    }

    pub fn device(
        &mut self,
        source: &'static str,
        frame: Option<BodyFrame>,
        seq: Option<u64>,
    ) -> bool {
        if self.devices.get(source).is_some_and(|old| {
            old.at.elapsed() < TTL && matches!((old.seq, seq), (Some(a), Some(b)) if b <= a)
        }) {
            return false;
        }
        if let Some(frame) = frame {
            if !frame.valid() {
                return false;
            }
            let now = Instant::now();
            if !frame.pose.positions.is_empty() {
                if self
                    .standing
                    .front()
                    .is_some_and(|(src, t, _)| *src != source || t.elapsed() >= TTL)
                {
                    self.standing.clear();
                }
                if self
                    .standing
                    .front()
                    .is_none_or(|(_, t, _)| t.elapsed() >= Duration::from_millis(25))
                {
                    self.standing.push_front((source, now, frame.pose.clone()));
                    self.standing.truncate(24);
                }
            } else {
                self.clear_samples(source);
            }
            self.devices.insert(
                source,
                Sample {
                    frame,
                    source,
                    at: now,
                    seq,
                },
            );
        } else {
            self.clear_samples(source);
            self.devices.remove(source);
        }
        true
    }

    fn clear_samples(&mut self, source: &str) {
        if self
            .standing
            .front()
            .is_some_and(|(src, _, _)| *src == source)
        {
            self.standing.clear();
        }
    }

    pub fn measure(
        &self,
        person: stage_core::fitting::Wearer,
    ) -> Option<stage_core::fitting::Wearer> {
        let latest = self.spatial_sample()?;
        let (source, at, _) = self.standing.front()?;
        if latest.source != *source || at.elapsed() >= TTL {
            return None;
        }
        let history = self
            .standing
            .iter()
            .take_while(|(_, t, _)| t.elapsed() < Duration::from_millis(700))
            .filter(|(_, t, _)| *t != latest.at)
            .map(|(_, _, p)| p);
        person.standing(std::iter::once(&latest.frame.pose).chain(history))
    }

    fn spatial_sample(&self) -> Option<&Sample> {
        self.devices
            .values()
            .filter(|s| s.at.elapsed() < TTL && s.frame.pose.is_head_tracked_3d())
            .max_by_key(|s| s.at)
    }

    pub fn vmc(&mut self, joints: BTreeMap<Joint, [f32; 4]>) {
        let now = Instant::now();
        self.vmc
            .extend(joints.into_iter().map(|(key, value)| (key, (value, now))));
    }

    // First person is isolated from normal source priority and smoothing.
    // Ignore 2D-only/mixed frames even when they arrive on the device socket.
    pub fn first_person(&self) -> Option<Cow<'_, Pose>> {
        if let Some(s) = self.spatial_sample() {
            return Some(Cow::Borrowed(&s.frame.pose));
        }
        if self
            .vmc
            .get(&Joint::Head)
            .is_some_and(|(_, t)| t.elapsed() < TTL)
        {
            let pose = self.vmc_pose();
            return pose.is_head_tracked_3d().then_some(Cow::Owned(pose));
        }
        None
    }
    fn vmc_pose(&self) -> Pose {
        Pose {
            space: Space::LocalAbsolute,
            joints: self
                .vmc
                .iter()
                .filter(|(_, (_, t))| t.elapsed() < TTL)
                .map(|(&role, &(q, _))| (role, q))
                .collect(),
            ..Default::default()
        }
    }

    fn selected(&self) -> Option<(&'static str, BodyFrame)> {
        if matches!(self.mode, BodySource::Auto | BodySource::Device) {
            if let Some(s) = self
                .devices
                .values()
                .filter(|s| s.at.elapsed() < TTL)
                .max_by_key(|s| s.at)
            {
                return Some((s.source, s.frame.clone()));
            }
            let pose = self.vmc_pose();
            if !pose.is_empty() {
                return Some((
                    "VMC",
                    BodyFrame {
                        pose,
                        ..Default::default()
                    },
                ));
            }
        }
        if matches!(self.mode, BodySource::Auto | BodySource::Camera) {
            if let Some(s) = self.camera.as_ref().filter(|s| s.at.elapsed() < TTL) {
                return Some((s.source, s.frame.clone()));
            }
        }
        None
    }

    pub fn status(&self) -> serde_json::Value {
        let Some((source, f)) = self.selected() else {
            return serde_json::Value::Null;
        };
        serde_json::json!({"source":source,"joints":f.pose.joints.len(),"hands":f.pose.hands.len(),"segments":f.pose.directions.len(),"root":f.pose.root.is_some() || f.pose.screen_root.is_some()})
    }

    pub fn sample(&mut self, dt: f32, smoothing: f32) -> Option<BodyFrame> {
        let Some((source, mut frame)) = self.selected() else {
            self.last = None;
            return None;
        };
        if let Some(last) = self
            .last
            .as_ref()
            .filter(|s| s.source == source && s.at.elapsed() < TTL)
        {
            let alpha = 1. - (-dt.max(0.) / (0.045 * smoothing.clamp(0.25, 4.))).exp();
            frame.pose.smooth_from(&last.frame.pose, alpha);
            frame.body_yaw = last.frame.body_yaw + (frame.body_yaw - last.frame.body_yaw) * alpha;
            frame.body_roll =
                last.frame.body_roll + (frame.body_roll - last.frame.body_roll) * alpha;
        }
        self.last = Some(Sample {
            source,
            frame: frame.clone(),
            at: Instant::now(),
            seq: None,
        });
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_person_uses_only_fresh_3d_with_a_head() {
        let mut input = BodyInput::default();
        let mut f = BodyFrame::default();
        f.pose.joints.insert(Joint::Head, [0., 0., 0., 1.]);
        input.camera(Some(f.clone()));
        assert!(input.first_person().is_none());
        input.mode = BodySource::Off;
        input.device("UDP", Some(f.clone()), None);
        assert!(input.first_person().is_some());
        f.pose.directions.insert(Joint::LeftLowerArm, [1., 0.]);
        input.device("UDP", Some(f), None);
        assert!(input.first_person().is_none());
        input.vmc(BTreeMap::from([(Joint::Head, [0., 0., 0., 1.])]));
        assert_eq!(input.first_person().unwrap().space, Space::LocalAbsolute);
        input.vmc.get_mut(&Joint::Head).unwrap().1 -= TTL;
        assert!(input.first_person().is_none());
        input.mode = BodySource::Camera;
        assert!(input.selected().is_some());
    }
    #[test]
    fn udp_and_tcp_keep_independent_sequence_numbers_and_release() {
        let mut input = BodyInput::default();
        assert!(input.device("UDP", Some(BodyFrame::default()), Some(20)));
        input.devices.get_mut("UDP").unwrap().at -= Duration::from_millis(30);
        assert!(input.device("TCP", Some(BodyFrame::default()), Some(1)));
        assert!(!input.device("UDP", Some(BodyFrame::default()), Some(19)));
        assert_eq!(input.status()["source"], "TCP");
        assert!(input.device("TCP", None, None));
        assert_eq!(input.status()["source"], "UDP");
        assert!(input.device("UDP", None, None));
        assert!(input.status().is_null());
    }
    #[test]
    fn independent_expiry_and_source_selection() {
        let mut input = BodyInput::default();
        input.camera(Some(BodyFrame {
            body_roll: 0.2,
            ..Default::default()
        }));
        let q = [0., 0., 0., 1.];
        input.vmc(BTreeMap::from([(Joint::Hips, q), (Joint::Chest, q)]));
        input.vmc.get_mut(&Joint::Chest).unwrap().1 -= TTL;
        assert_eq!(input.sample(0.016, 1.).unwrap().pose.joints.len(), 1);
        assert!(input.device("UDP", Some(BodyFrame::default()), Some(42)));
        assert!(!input.device("UDP", Some(BodyFrame::default()), Some(41)));
        assert_eq!(input.status()["source"], "UDP");
        input.devices.get_mut("UDP").unwrap().at -= TTL;
        assert_eq!(input.status()["source"], "VMC");
        input.mode = BodySource::Camera;
        assert_eq!(input.sample(0.01, 1.).unwrap().body_roll, 0.2);
        input.mode = BodySource::Off;
        assert!(input.sample(0.01, 1.).is_none());
        input.mode = BodySource::Device;
        input.vmc.get_mut(&Joint::Hips).unwrap().1 -= TTL;
        assert!(input.sample(0.01, 1.).is_none());
        input.mode = BodySource::Auto;
        assert_eq!(input.status()["source"], "MediaPipe");
        input.camera.as_mut().unwrap().at -= TTL;
        assert!(input.sample(0.01, 1.).is_none());
    }
}
