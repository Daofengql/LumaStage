use serde::Deserialize;
use stage_core::{parse_osc_packet, FaceFrame, OneEuro};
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
}

#[derive(Default)]
pub struct ExternalInput {
    udp: Option<UdpSocket>,
    osc: Option<UdpSocket>,
    tcp: Option<TcpListener>,
    clients: Vec<(TcpStream, Vec<u8>)>,
    raw: FaceFrame,
    last: Option<Instant>,
    source: &'static str,
    count: u64,
    last_message: Option<Instant>,
    transport: &'static str,
    pub errors: Vec<String>,
    calibration: FaceFrame,
    filters: Vec<OneEuro>,
}
impl ExternalInput {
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
        input
    }
    pub fn status(&self) -> String {
        if self
            .last_message
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            format!("{} · 已收到 {} 条消息", self.transport, self.count)
        } else {
            "等待外部数据".into()
        }
    }
    pub fn calibrate(&mut self) {
        self.calibration = self.raw.clone();
    }
    pub fn reset(&mut self) {
        self.last = None;
        self.last_message = None;
        self.filters.clear();
        self.raw = FaceFrame::default();
        self.calibration = FaceFrame::default();
    }
    fn receive(&mut self, data: &[u8], source: &'static str, out: &mut Vec<Control>) {
        if source == "VMC" {
            let mut frame = if self.source != source || self.last.is_none() {
                FaceFrame::default()
            } else {
                self.raw.clone()
            };
            if !parse_osc_packet(data, &mut frame) {
                return;
            }
            self.raw = frame;
        } else {
            let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(data) else {
                return;
            };
            let Some(o) = v.as_object_mut() else {
                return;
            };
            let command = match o.remove("control") {
                Some(c) => match serde_json::from_value::<Control>(c) {
                    Ok(c) => Some(c),
                    Err(_) => return,
                },
                None => None,
            };
            if !o.is_empty() {
                let Ok(frame) = serde_json::from_value::<FaceFrame>(v) else {
                    return;
                };
                if frame.bones.len() > 256 || frame.morphs.len() > 512 {
                    return;
                }
                self.raw = frame;
            } else if let Some(c) = command {
                self.last_message = Some(Instant::now());
                self.transport = source;
                self.count += 1;
                out.push(c);
                return;
            } else {
                return;
            }
            if let Some(c) = command {
                out.push(c);
            }
        }
        self.last = Some(Instant::now());
        self.source = source;
        self.count += 1;
        self.last_message = self.last;
        self.transport = source;
    }
    // Non-blocking, bounded reads. A partial TCP line cannot stall other clients or rendering.
    pub fn poll(&mut self) -> Vec<Control> {
        let mut out = vec![];
        if self
            .last
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.last = None;
            self.filters.clear();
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
        self.last?;
        if self.filters.is_empty() {
            self.filters = (0..12)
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
            conf: raw.conf,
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
