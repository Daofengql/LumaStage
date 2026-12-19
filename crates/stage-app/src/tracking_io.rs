use crate::body_input::{BodyFrame, BodyInput};
use serde::Deserialize;
use stage_core::{parse_osc_packet, FaceFrame, FaceSignals, OneEuro};
use std::{
    collections::HashMap,
    io::{ErrorKind, Read},
    net::{TcpListener, TcpStream, UdpSocket},
    time::{Duration, Instant},
};
const MAX: usize = 16384;

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Control {
    pub expression: Option<String>,
    pub toggles: HashMap<String, bool>,
    pub camera: Option<String>,
    pub action: Option<String>,
}

#[derive(Default)]
pub struct ExternalInput {
    udp: Option<UdpSocket>,
    osc: Option<UdpSocket>,
    tcp: Option<TcpListener>,
    clients: Vec<(TcpStream, Vec<u8>)>,
    pub body: BodyInput,
    raw: FaceFrame,
    last: Option<Instant>,
    source: &'static str,
    count: u64,
    pub errors: Vec<String>,
    calibration: FaceFrame,
    filters: Vec<OneEuro>,
}
impl Control {
    fn valid(&self) -> bool {
        (self.expression.is_some()
            || self.camera.is_some()
            || self.action.is_some()
            || !self.toggles.is_empty())
            && self.toggles.len() <= 256
            && self
                .toggles
                .keys()
                .all(|v| stage_core::actions::valid_id(v))
    }
}

fn valid_face(f: &FaceFrame) -> bool {
    let name = |s: &String| !s.trim().is_empty() && s.len() <= 160;
    f.bones.len() <= 256
        && f.morphs.len() <= 512
        && [f.yaw, f.pitch, f.roll].iter().all(|v| v.abs() <= 100.)
        && [f.gaze_x, f.gaze_y].iter().all(|v| v.abs() <= 1.)
        && [
            f.eye_blink_l,
            f.eye_blink_r,
            f.jaw_open,
            f.smile,
            f.brow_up,
            f.brow_angry,
            f.snarl,
            f.conf,
        ]
        .iter()
        .chain(f.brow_sides.iter().flatten())
        .all(|v| (0.0..=1.).contains(v))
        && f.morphs
            .iter()
            .all(|(n, v)| name(n) && (0.0..=1.).contains(v))
        && f.bones.iter().all(|(n, q)| {
            name(n) && (0.0001..=100.).contains(&glam::Quat::from_array(*q).length_squared())
        })
}

impl ExternalInput {
    pub fn listen() -> Self {
        if std::env::var("LUMASTAGE_ISOLATED_INPUT").as_deref() != Ok("1") {
            return Self::bind(11574, 39539);
        }
        // Desktop tests must never inject motion into an existing stage. Bind
        // directly to OS-assigned loopback ports, with no check-then-bind race.
        let input = Self::bind(0, 0);
        if let Some(udp) = input.udp.as_ref().and_then(|s| s.local_addr().ok()) {
            crate::settings_window::log_line(&format!("Isolated input UDP {}", udp.port()));
        }
        input
    }

    pub fn bind(json: u16, vmc: u16) -> Self {
        let mut input = Self::default();
        let host = "127.0.0.1";
        for (slot, port, kind) in [(&mut input.udp, json, "UDP"), (&mut input.osc, vmc, "OSC")] {
            match UdpSocket::bind((host, port)).and_then(|s| {
                s.set_nonblocking(true)?;
                Ok(s)
            }) {
                Ok(s) => *slot = Some(s),
                Err(e) => input.errors.push(format!("{kind} {port} · {e}")),
            }
        }
        match TcpListener::bind((host, json)).and_then(|s| {
            s.set_nonblocking(true)?;
            Ok(s)
        }) {
            Ok(s) => input.tcp = Some(s),
            Err(e) => input.errors.push(format!("TCP {json} · {e}")),
        }
        for error in &input.errors {
            crate::settings_window::log_line(&format!("External input: {error}"));
        }
        input
    }
    pub fn device_face(&self) -> bool {
        self.source != "MediaPipe"
            && self
                .last
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
    }
    pub fn calibrate(&mut self) -> bool {
        // Camera centering is applied to raw landmarks before the channel curves.
        if !self.device_face() || !self.raw.signals.head {
            return false;
        }
        self.calibration = self.raw.clone();
        if !self.filters.is_empty() {
            self.filters[..3].fill(OneEuro::new(1.5, 0.08));
        }
        true
    }
    fn clear_face(&mut self) {
        self.source = "";
        self.last = None;
        self.filters.clear();
        self.raw = FaceFrame::default();
        self.calibration = FaceFrame::default();
    }
    fn face(&mut self, source: &'static str, frame: FaceFrame) {
        if self.source != source {
            self.clear_face();
        }
        if !self.filters.is_empty() {
            if frame.signals.head && !self.raw.signals.head {
                self.filters[..3].fill(OneEuro::new(1.5, 0.08));
            }
            if frame.signals.blink && !self.raw.signals.blink {
                self.filters[3..5].fill(OneEuro::new(3.5, 0.25));
            }
        }
        self.raw = frame;
        self.last = Some(Instant::now());
        self.source = source;
    }
    pub fn camera_frame(&mut self, frame: FaceFrame) {
        self.face("MediaPipe", frame);
    }
    pub fn stop_camera(&mut self) {
        self.body.camera(None);
        if self.source == "MediaPipe" {
            self.clear_face()
        }
    }
    fn receive(&mut self, data: &[u8], source: &'static str, out: &mut Vec<Control>) {
        let camera_live = self.source == "MediaPipe" && self.last.is_some();
        if source == "VMC" {
            let mut frame = if self.source == source && self.last.is_some() {
                self.raw.clone()
            } else {
                FaceFrame {
                    signals: FaceSignals {
                        head: false,
                        blink: false,
                    },
                    ..Default::default()
                }
            };
            frame.conf = 0.;
            if !parse_osc_packet(data, &mut frame) {
                return;
            }
            self.body.vmc(std::mem::take(&mut frame.pose.joints));
            if !camera_live && frame.conf > 0. {
                self.face(source, frame);
            }
        } else {
            let Ok(serde_json::Value::Object(mut o)) = stage_core::strict_json::parse(data) else {
                return;
            };
            if o.iter().any(|(key, v)| key != "pose" && v.is_null())
                || o.get("control")
                    .and_then(|c| c.as_object())
                    .is_some_and(|c| c.values().any(|v| v.is_null()))
                || o.get("pose")
                    .and_then(|p| p.as_object())
                    .is_some_and(|p| p.values().any(|v| v.is_null()))
            {
                return;
            }
            if o.get("control")
                .and_then(|v| v.get("toggles"))
                .and_then(serde_json::Value::as_object)
                .is_some_and(|v| v.is_empty())
            {
                return;
            }
            let command = match o.remove("control") {
                Some(v) => match serde_json::from_value::<Control>(v) {
                    Ok(c) if c.valid() => Some(c),
                    _ => return,
                },
                None => None,
            };
            let seq = match o.remove("seq") {
                Some(v) => match v.as_u64() {
                    Some(n) => Some(n),
                    None => return,
                },
                None => None,
            };
            let mut body = serde_json::Map::new();
            for key in ["body_yaw", "body_roll", "pose"] {
                if let Some(v) = o.remove(key) {
                    body.insert(key.into(), v);
                }
            }
            let has_body = !body.is_empty();
            let release = body.get("pose").is_some_and(serde_json::Value::is_null);
            if release && body.len() != 1 || !has_body && seq.is_some() {
                return;
            }
            let has_pose = body.contains_key("pose");
            let body = if has_body && !release {
                match serde_json::from_value::<BodyFrame>(body.into()) {
                    Ok(frame) if frame.valid() && (!has_pose || !frame.pose.is_empty()) => {
                        Some(frame)
                    }
                    _ => return,
                }
            } else {
                None
            };
            let face = if o.is_empty() {
                None
            } else {
                let signals = FaceSignals {
                    head: ["yaw", "pitch", "roll"].iter().any(|k| o.contains_key(*k)),
                    blink: o.contains_key("eye_blink_l") || o.contains_key("eye_blink_r"),
                };
                match serde_json::from_value::<FaceFrame>(o.into()) {
                    Ok(mut f) if valid_face(&f) => {
                        f.signals = signals;
                        Some(f)
                    }
                    _ => return,
                }
            };
            if !has_body && face.is_none() && command.is_none() {
                return;
            }
            if has_body && !self.body.device(source, body, seq) {
                return;
            }
            if let Some(frame) = face.filter(|_| !camera_live) {
                self.face(source, frame);
            }
            out.extend(command);
        }
        self.count += 1;
    }
    // Non-blocking, bounded reads. A partial TCP line cannot stall other clients or rendering.
    pub fn poll(&mut self) -> Vec<Control> {
        let mut out = vec![];
        if self.last.is_some_and(|t| {
            t.elapsed()
                >= if self.source == "MediaPipe" {
                    Duration::from_millis(450)
                } else {
                    Duration::from_secs(2)
                }
        }) {
            self.clear_face();
        }
        let mut buf = [0u8; MAX + 1];
        for source in ["UDP", "VMC"] {
            for _ in 0..64 {
                let socket = if source == "UDP" {
                    &self.udp
                } else {
                    &self.osc
                };
                let Some(n) = socket.as_ref().and_then(|s| s.recv(&mut buf).ok()) else {
                    break;
                };
                if n <= MAX {
                    self.receive(&buf[..n], source, &mut out);
                }
            }
        }
        if let Some(listener) = &self.tcp {
            for _ in 0..4 {
                let Ok((client, _)) = listener.accept() else {
                    break;
                };
                if self.clients.len() < 4 && client.set_nonblocking(true).is_ok() {
                    self.clients.push((client, Vec::new()));
                }
            }
        }
        for (mut stream, mut pending) in std::mem::take(&mut self.clients) {
            match stream.read(&mut buf) {
                Ok(0) => continue,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    let mut start = 0;
                    for (i, b) in pending.iter().enumerate() {
                        if *b == b'\n' {
                            if i - start <= MAX {
                                self.receive(&pending[start..i], "TCP", &mut out);
                            }
                            start = i + 1;
                        }
                    }
                    pending.drain(..start);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(_) => continue,
            }
            if pending.len() <= MAX {
                self.clients.push((stream, pending));
            }
        }
        out
    }
    pub fn sample(&mut self, dt: f32, smoothing: f32) -> Option<FaceFrame> {
        let body = self.body.sample(dt, smoothing);
        if self.last.is_none() {
            return body.map(|b| FaceFrame {
                body_only: true,
                pose: b.pose,
                body_roll: b.body_roll,
                body_yaw: b.body_yaw,
                ..Default::default()
            });
        }
        let body = body.unwrap_or_default();
        if self.filters.is_empty() {
            self.filters = (0..16)
                .map(|i| match i {
                    0..=2 => OneEuro::new(1.5, 0.08),
                    3..=4 => OneEuro::new(3.5, 0.25),
                    _ => OneEuro::new(2.2, 0.12),
                })
                .collect();
        }
        let raw = self.raw.clone();
        let sm = smoothing;
        Some(FaceFrame {
            yaw: self.filters[0].filter(raw.yaw - self.calibration.yaw, dt, sm),
            pitch: self.filters[1].filter(raw.pitch - self.calibration.pitch, dt, sm),
            roll: self.filters[2].filter(raw.roll - self.calibration.roll, dt, sm),
            eye_blink_l: self.filters[3].filter(raw.eye_blink_l.clamp(0.0, 1.0), dt, sm),
            eye_blink_r: self.filters[4].filter(raw.eye_blink_r.clamp(0.0, 1.0), dt, sm),
            gaze_x: self.filters[5].filter(raw.gaze_x.clamp(-1.0, 1.0), dt, sm),
            gaze_y: self.filters[6].filter(raw.gaze_y.clamp(-1.0, 1.0), dt, sm),
            jaw_open: self.filters[7].filter(raw.jaw_open.clamp(0.0, 1.0), dt, sm),
            smile: self.filters[8].filter(raw.smile.clamp(0.0, 1.0), dt, sm),
            brow_up: self.filters[9].filter(raw.brow_up.clamp(0.0, 1.0), dt, sm),
            brow_angry: self.filters[10].filter(raw.brow_angry.clamp(0.0, 1.0), dt, sm),
            snarl: self.filters[11].filter(raw.snarl.clamp(0.0, 1.0), dt, sm),
            brow_sides: raw.brow_sides.map(|values| {
                std::array::from_fn(|i| {
                    self.filters[12 + i].filter(values[i].clamp(0., 1.), dt, sm)
                })
            }),
            body_roll: body.body_roll,
            body_yaw: body.body_yaw,
            conf: raw.conf,
            pose: body.pose,
            body_only: raw.body_only,
            signals: raw.signals,
            morphs: raw.morphs,
            bones: raw.bones,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn torso_json_is_independent_of_head_and_rig_names() {
        let mut input = ExternalInput::default();
        input.receive(br#"{"body_yaw":0.4,"body_roll":-0.3}"#, "UDP", &mut vec![]);
        let f = input.sample(0.016, 1.).unwrap();
        assert_eq!(
            (f.yaw, f.roll, f.body_yaw, f.body_roll),
            (0., 0., 0.4, -0.3)
        );
    }
    #[test]
    fn calibration_only_centers_a_live_angle_stream_and_resets_on_timeout() {
        let mut input = ExternalInput::default();
        assert!(!input.calibrate());
        input.receive(br#"{"smile":0.5}"#, "UDP", &mut vec![]);
        assert!(!input.calibrate());
        let packet = br#"{"roll":-0.3,"yaw":0.2,"jaw_open":0.8}"#;
        input.receive(packet, "UDP", &mut vec![]);
        assert_eq!(input.sample(0.016, 1.).unwrap().yaw, 0.2);
        assert!(input.calibrate());
        let centered = input.sample(0.016, 1.).unwrap();
        assert_eq!(
            (centered.yaw, centered.roll, centered.jaw_open),
            (0., 0., 0.8)
        );
        input.last = Some(Instant::now() - Duration::from_secs(3));
        assert!(!input.calibrate());
        input.poll();
        input.receive(packet, "UDP", &mut vec![]);
        assert_eq!(input.sample(0.016, 1.).unwrap().roll, -0.3);
    }

    #[test]
    fn camera_priority_control_and_release() {
        let mut input = ExternalInput::default();
        let mut out = vec![];
        let packet = br#"{"yaw":0.3,"control":{"expression":"happy"}}"#;
        input.camera_frame(FaceFrame {
            yaw: 0.1,
            ..Default::default()
        });
        input.calibrate();
        input.receive(packet, "UDP", &mut out);
        assert_eq!(out[0].expression.as_deref(), Some("happy"));
        assert_eq!(input.sample(0.016, 1.).unwrap().yaw, 0.1);
        input.stop_camera();
        assert!(input.sample(0.016, 1.).is_none());
        input.receive(packet, "UDP", &mut out);
        assert_eq!(input.sample(0.016, 1.).unwrap().yaw, 0.3);
        input.camera_frame(FaceFrame::default());
        input.last = Some(Instant::now() - Duration::from_secs(3));
        input.poll();
        input.receive(packet, "TCP", &mut out);
        assert_eq!(input.sample(0.016, 1.).unwrap().yaw, 0.3);
        input.stop_camera();
        assert_eq!(input.source, "TCP");
    }

    #[test]
    fn devices_compose_with_camera_and_release_without_stealing_face() {
        let mut input = ExternalInput::default();
        let mut commands = vec![];
        input.camera_frame(FaceFrame {
            smile: 0.6,
            ..Default::default()
        });
        input.body.camera(Some(BodyFrame {
            body_roll: 0.25,
            ..Default::default()
        }));
        let packet=br#"{"seq":7,"pose":{"joints":{"left_hand":[0,0,0,1]},"root":[0.1,0,0]},"control":{"action":"@tilt"}}"#;
        input.receive(packet, "UDP", &mut commands);
        input.receive(packet, "UDP", &mut commands);
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].action.as_deref(), Some("@tilt"));
        let f = input.sample(0.016, 1.).unwrap();
        assert!(!f.body_only);
        assert_eq!(f.smile, 0.6);
        assert_eq!(f.pose.joints.len(), 1);
        assert_eq!(f.body_roll, 0.);
        input.receive(br#"{"pose":null}"#, "UDP", &mut commands);
        assert_eq!(input.sample(0.016, 1.).unwrap().body_roll, 0.25);
        input.receive(packet, "TCP", &mut commands);
        input.stop_camera();
        let f = input.sample(0.016, 1.).unwrap();
        assert!(f.body_only);
        assert_eq!(f.pose.root, Some([0.1, 0., 0.]));
    }
    #[test]
    fn expression_only_does_not_claim_device_head_or_eyelids() {
        let mut input = ExternalInput::default();
        let mut out = vec![];
        input.receive(
            br#"{"smile":0.5,"pose":{"joints":{"head":[0,0,0.25,0.96]}}}"#,
            "UDP",
            &mut out,
        );
        let f = input.sample(0.016, 1.).unwrap();
        assert!(!f.signals.head && !f.signals.blink);
        assert_eq!(f.smile, 0.5);
        assert!(f.pose.joints.contains_key(&stage_core::body::Joint::Head));
        input.receive(br#"{"yaw":0.4,"eye_blink_r":0}"#, "UDP", &mut out);
        let f = input.sample(0.016, 1.).unwrap();
        assert!(f.signals.head && f.signals.blink);
        assert_eq!(f.yaw, 0.4);
        input.receive(
            br#"{"control":{"action":null,"camera":"@fit"}}"#,
            "UDP",
            &mut out,
        );
        assert!(out.is_empty());
    }

    #[test]
    fn screen_motion_replaces_world_motion_without_interpolating_between_spaces() {
        let mut input = ExternalInput::default();
        let mut out = vec![];
        input.receive(br#"{"pose":{"root":[1,2,3]}}"#, "UDP", &mut out);
        let frame = input.sample(0.016, 1.).unwrap();
        assert_eq!(frame.pose.root, Some([1., 2., 3.]));
        input.receive(br#"{"pose":{"screen_root":[0.5,-0.1]}}"#, "UDP", &mut out);
        let frame = input.sample(0.016, 1.).unwrap();
        assert_eq!(frame.pose.screen_root, Some([0.5, -0.1]));
        assert_eq!(frame.pose.root, None);
        input.receive(br#"{"pose":{"screen_root":[0.7,-0.1]}}"#, "UDP", &mut out);
        let frame = input.sample(0.016, 1.).unwrap();
        let movement = frame.pose.screen_root.unwrap();
        assert!(movement[0] > 0.5 && movement[0] < 0.7);
        input.receive(br#"{"pose":null}"#, "UDP", &mut out);
        assert!(input.sample(0.016, 1.).is_none());
    }

    #[test]
    fn hand_snapshots_smooth_release_and_remain_out_of_first_person() {
        use stage_core::hands::Side;
        let mut input = ExternalInput::default();
        let mut commands = vec![];
        let packet = |amount: f32, dir: [f32; 2]| {
            serde_json::to_vec(&serde_json::json!({"pose":{"hands":{"left":{
                "direction":dir,"bend":vec![[amount;3];5],"spread":[0.,amount*0.4,0.,0.,0.],
                "palm":[0.,amount,0.,1.-amount],
                "target":{"anchor":"face","offset":[amount,-0.1,0.1],"pole":dir}
            }}}}))
            .unwrap()
        };
        input.receive(&packet(0., [1., 0.]), "UDP", &mut commands);
        let f = input.sample(0.016, 1.).unwrap();
        assert!(f.body_only && !f.pose.is_empty());
        assert_eq!(input.body.status()["hands"], 1);
        input.receive(&packet(1., [0., 1.]), "UDP", &mut commands);
        let f = input.sample(0.016, 1.).unwrap();
        let hand = &f.pose.hands[&Side::Left];
        let flex = hand.bend[1][1];
        assert!(flex > 0. && flex < 1.);
        assert!((hand.spread[1] - 0.4 * flex).abs() < 1e-5);
        let [x, y] = hand.direction.unwrap();
        assert!(x > 0. && y > 0. && (x * x + y * y - 1.).abs() < 1e-5);
        let palm = glam::Quat::from_array(hand.palm.unwrap());
        assert!(palm.is_normalized() && palm.y > 0. && palm.w > 0.);
        let target = hand.target.unwrap();
        assert!((target.offset[0] - flex).abs() < 1e-5);
        assert_eq!(target.pole, hand.direction);
        let mut full = f.pose;
        full.joints
            .insert(stage_core::body::Joint::Head, [0., 0., 0., 1.]);
        assert!(full.valid() && !full.is_head_tracked_3d());
        input.body.device(
            "TCP",
            Some(BodyFrame {
                pose: full.clone(),
                ..Default::default()
            }),
            None,
        );
        assert!(input.body.first_person().is_none());
        full.eye_center = Some([0., 1.7, 0.]);
        assert!(!full.valid());
        full.hands.clear();
        assert!(full.is_head_tracked_3d());
        input.receive(br#"{"pose":null}"#, "TCP", &mut commands);
        input.receive(br#"{"pose":null}"#, "UDP", &mut commands);
        assert!(input.sample(0.016, 1.).is_none());
    }

    #[test]
    fn reject_malformed_hand_snapshots_with_no_partial_side_effects() {
        use serde_json::json;
        let bend = vec![[0.; 3]; 5];
        let mut input = ExternalInput::default();
        for hands in [
            json!({}),
            json!({"other":{"bend":bend}}),
            json!({"left":{"bend":bend,"bad":0}}),
            json!({"left":{"direction":[0,1]}}),
            json!({"left":{"bend":bend,"direction":[0,0]}}),
            json!({"left":{"bend":bend,"direction":null}}),
            json!({"left":{"bend":bend,"direction":[1,0,1]}}),
            json!({"left":{"bend":bend,"direction":[10,10]}}),
            json!({"left":{"bend":bend,"palm":null}}),
            json!({"left":{"bend":bend,"palm":[0,0,0,0]}}),
            json!({"left":{"bend":bend,"palm":[0,0,0]}}),
            json!({"left":{"bend":bend,"palm":[0,0,0.001,0]}}),
            json!({"left":{"bend":bend,"palm":[6,6,6,6]}}),
            json!({"left":{"bend":bend,"target":null}}),
            json!({"left":{"bend":bend,"target":{"anchor":"head","offset":[0,0,0]}}}),
            json!({"left":{"bend":bend,"target":{"anchor":"face","offset":[0,0,-0.01]}}}),
            json!({"left":{"bend":bend,"target":{"anchor":"face","offset":[0,0,1.01]}}}),
            json!({"left":{"bend":bend,"target":{"anchor":"face","offset":[0,2.01,0]}}}),
            json!({"left":{"bend":bend,"target":{"anchor":"face","offset":[0,0,0],"test":1}}}),
            json!({"left":{"bend":bend,"target":{"anchor":"face","offset":[0,0,0],"pole":null}}}),
            json!({"left":{"bend":bend,"target":{"anchor":"shoulder","offset":[0,0,0],"pole":[0,0]}}}),
            json!({"left":{"bend":bend,"spread":[0,0,0,0]}}),
            json!({"left":{"bend":bend,"spread":[-0.61,0,0,0,0]}}),
            json!({"right":{"bend":vec![[0.;3];4]}}),
            json!({"right":{"bend":vec![[0.;2];5]}}),
            json!({"right":{"bend":vec![[2.2;3];5]}}),
            json!({"left":{"bend":bend},"right":{"bend":vec![[-0.1;3];5]}}),
        ] {
            let mut commands = vec![];
            let packet = json!({"yaw":0.1,"control":{"action":"@nod"},"pose":{"hands":hands}});
            input.receive(&serde_json::to_vec(&packet).unwrap(), "UDP", &mut commands);
            assert!(
                commands.is_empty() && input.sample(0.016, 1.).is_none(),
                "{packet}"
            );
        }
    }

    #[test]
    fn bad_body_rejects_entire_envelope() {
        let mut input = ExternalInput::default();
        let mut out = vec![];
        for invalid in [
            r#"{}"#,
            r#"{"joints":{"hips":[0,0,0,0]}}"#,
            r#"{"joints":{"missing":[0,0,0,1]}}"#,
            r#"{"joints":{"hips":[0,0,0,1],"hips":[0,0,0,1]}}"#,
            r#"{"directions":{"hips":[1,0]}}"#,
            r#"{"root":[0,101,0]}"#,
            r#"{"root":[0,0,0],"screen_root":[0,0]}"#,
            r#"{"screen_root":[0,3]}"#,
            r#"{"screen_root":[1,0,0]}"#,
            r#"{"screen_root":null}"#,
            r#"{"root":null,"directions":{"left_foot":[0,-1]}}"#,
        ] {
            let data = format!(r#"{{"yaw":0.1,"control":{{"action":"@nod"}},"pose":{invalid}}}"#);
            input.receive(data.as_bytes(), "UDP", &mut out);
            assert!(out.is_empty());
            assert!(input.sample(0.016, 1.).is_none());
        }
    }
    #[test]
    fn udp_tcp_and_timeout() {
        let mut input = ExternalInput::bind(0, 0);
        let u = UdpSocket::bind("127.0.0.1:0").unwrap();
        u.send_to(
            br#"{"smile":0.7}"#,
            input.udp.as_ref().unwrap().local_addr().unwrap(),
        )
        .unwrap();
        let mut c = TcpStream::connect(input.tcp.as_ref().unwrap().local_addr().unwrap()).unwrap();
        c.write_all(br#"{"jaw_"#).unwrap();
        for _ in 0..100 {
            input.poll();
            if input.count == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(input.raw.smile, 0.7);
        c.write_all(b"open\":0.8}\n{\"control\":{\"expression\":\"wave\"}}\n")
            .unwrap();
        let mut cmds = vec![];
        for _ in 0..100 {
            cmds.extend(input.poll());
            if !cmds.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(input.raw.jaw_open, 0.8);
        assert_eq!(cmds[0].expression.as_deref(), Some("wave"));
        input.last = Some(Instant::now() - Duration::from_secs(3));
        input.poll();
        assert!(input.sample(0.01, 1.).is_none());
    }
}
