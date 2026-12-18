use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FaceFrame {
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub eye_blink_l: f32,
    pub eye_blink_r: f32,
    pub gaze_x: f32,
    pub gaze_y: f32,
    pub jaw_open: f32,
    pub smile: f32,
    pub brow_up: f32,
    pub brow_angry: f32,
    pub snarl: f32,
    pub conf: f32,
    pub morphs: std::collections::HashMap<String, f32>,
    pub bones: std::collections::HashMap<String, [f32; 4]>,
}

#[derive(Clone)]
pub struct OneEuro {
    min_cutoff: f32,
    beta: f32,
    x_prev: f32,
    dx_prev: f32,
    init: bool,
}

impl OneEuro {
    pub fn new(min_cutoff: f32, beta: f32) -> Self {
        Self {
            min_cutoff,
            beta,
            x_prev: 0.0,
            dx_prev: 0.0,
            init: false,
        }
    }

    fn alpha(cutoff: f32, dt: f32) -> f32 {
        let tau = 1.0 / (2.0 * std::f32::consts::PI * cutoff.max(0.05));
        1.0 / (1.0 + tau / dt.max(1e-4))
    }

    pub fn filter(&mut self, x: f32, dt: f32, smoothing_scale: f32) -> f32 {
        if !self.init {
            self.x_prev = x;
            self.dx_prev = 0.0;
            self.init = true;
            return x;
        }
        let dt = dt.max(1e-4);
        let dx = (x - self.x_prev) / dt;
        let a_d = Self::alpha(1.0, dt);
        let edx = a_d * dx + (1.0 - a_d) * self.dx_prev;
        let cutoff = (self.min_cutoff / smoothing_scale.max(0.25)) + self.beta * edx.abs();
        let a = Self::alpha(cutoff, dt);
        let fx = a * x + (1.0 - a) * self.x_prev;
        self.x_prev = fx;
        self.dx_prev = edx;
        fx
    }
}

fn read_osc_str(buf: &[u8], pos: &mut usize) -> Option<String> {
    let start = *pos;
    let end = buf.get(start..)?.iter().position(|&b| b == 0)? + start;
    let s = std::str::from_utf8(&buf[start..end]).ok()?.to_string();
    *pos = (end + 4) & !3;
    Some(s)
}

fn read_osc_f32(buf: &[u8], pos: &mut usize) -> Option<f32> {
    if *pos + 4 > buf.len() {
        return None;
    }
    let v = f32::from_be_bytes([buf[*pos], buf[*pos + 1], buf[*pos + 2], buf[*pos + 3]]);
    *pos += 4;
    v.is_finite().then_some(v)
}

/// Pure VMC/OSC packet decoder (handles `#bundle`, `/VMC/Ext/Blend/Val`, `/VMC/Ext/Bone/Pos`).
pub fn parse_osc_packet(buf: &[u8], frame: &mut FaceFrame) -> bool {
    decode_osc(buf, frame, 0)
}
fn decode_osc(buf: &[u8], frame: &mut FaceFrame, depth: u8) -> bool {
    if depth > 8 {
        return false;
    }
    let mut pos = 0usize;
    let Some(addr) = read_osc_str(buf, &mut pos) else {
        return false;
    };
    if addr == "#bundle" {
        if buf.len() < 16 {
            return false;
        }
        let mut p = 16;
        let mut any = false;
        while p + 4 <= buf.len() {
            let sz = u32::from_be_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]]) as usize;
            p += 4;
            if p + sz > buf.len() {
                break;
            }
            any |= decode_osc(&buf[p..p + sz], frame, depth + 1);
            p += sz;
        }
        return any;
    }
    let Some(tags) = read_osc_str(buf, &mut pos) else {
        return false;
    };
    if addr == "/VMC/Ext/Blend/Val" && tags.starts_with(",sf") {
        let (Some(name), Some(val)) = (read_osc_str(buf, &mut pos), read_osc_f32(buf, &mut pos))
        else {
            return false;
        };
        match name.as_str() {
            "Blink_L" | "EyeBlinkLeft" => frame.eye_blink_l = val,
            "Blink_R" | "EyeBlinkRight" => frame.eye_blink_r = val,
            "Blink" => {
                frame.eye_blink_l = val;
                frame.eye_blink_r = val;
            }
            "A" | "aa" | "JawOpen" => frame.jaw_open = val,
            "Joy" | "Fun" | "Happy" => frame.smile = val,
            "Angry" => frame.brow_angry = val,
            "Sorrow" => frame.brow_up = val,
            _ => {}
        }
        frame.conf = 1.0;
        return true;
    }
    if addr == "/VMC/Ext/Bone/Pos" && tags.starts_with(",sfffffff") {
        let Some(bone) = read_osc_str(buf, &mut pos) else {
            return false;
        };
        if bone != "Head" {
            return false;
        }
        let (_px, _py, _pz) = (
            read_osc_f32(buf, &mut pos),
            read_osc_f32(buf, &mut pos),
            read_osc_f32(buf, &mut pos),
        );
        let (Some(qx), Some(qy), Some(qz), Some(qw)) = (
            read_osc_f32(buf, &mut pos),
            read_osc_f32(buf, &mut pos),
            read_osc_f32(buf, &mut pos),
            read_osc_f32(buf, &mut pos),
        ) else {
            return false;
        };
        let rotation = glam::Quat::from_xyzw(qx, qy, qz, qw);
        if !(0.0001..=10.).contains(&rotation.length_squared()) {
            return false;
        }
        let (yaw, pitch, roll) = rotation.normalize().to_euler(glam::EulerRot::YXZ);
        frame.yaw = yaw;
        frame.pitch = pitch;
        frame.roll = roll;
        frame.conf = 1.0;
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_euro_tracks_and_smooths() {
        let mut f = OneEuro::new(1.5, 0.1);
        assert_eq!(f.filter(0.0, 1.0 / 60.0, 1.0), 0.0);
        let v1 = f.filter(1.0, 1.0 / 60.0, 1.0);
        assert!(v1 > 0.0 && v1 < 1.0);
    }

    #[test]
    fn osc_blend_val_parses_jaw() {
        let mut pkt = Vec::new();
        pkt.extend_from_slice(b"/VMC/Ext/Blend/Val\0\0");
        pkt.extend_from_slice(b",sf\0");
        pkt.extend_from_slice(b"JawOpen\0");
        pkt.extend_from_slice(&0.75_f32.to_be_bytes());
        let mut frame = FaceFrame::default();
        assert!(parse_osc_packet(&pkt, &mut frame));
        assert!((frame.jaw_open - 0.75).abs() < 1e-5);
    }

    #[test]
    fn osc_rejects_truncated_packets() {
        for data in [b"/\0".as_slice(), b"#bundle\0", b"/VMC/Ext/Bone/Pos\0"] {
            assert!(!parse_osc_packet(data, &mut FaceFrame::default()));
        }
    }
    #[test]
    fn physics_config_roundtrip() {
        let cfg = crate::physics_config::PhysicsConfig::default();
        assert!(cfg.colliders.is_empty());
        assert!(cfg.phys_bones.is_empty());
        assert!(cfg.constraints.is_empty());
        let json = serde_json::to_string(&cfg).unwrap();
        let back: crate::physics_config::PhysicsConfig = serde_json::from_str(&json).unwrap();
        assert!(back.phys_bones.is_empty());
    }
}
