use glam::Vec3;
use serde::{Deserialize, Serialize};
use stage_render::{BgMode, CameraState, LightSettings};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPreset {
    pub pet_mode: bool,
    pub pet_position: Option<[i32; 2]>,
    pub pet_size: [u32; 2],
    pub bg_mode: BgMode,
    pub always_on_top: bool,
    pub smart_click_through: bool,
    pub presentation: bool,
    pub win_x: i32,
    pub win_y: i32,
    pub resolution: crate::video::Resolution,
    pub fps_limit: u32,
    pub win_w: u32,
    pub win_h: u32,
    pub physics_enabled: bool,
    pub idle_enabled: bool,
    pub idle_motion: f32,
    pub relax_hands: bool,
    pub cursor_follow: bool,
    pub active_expr_id: Option<String>,
    pub toggle_states: HashMap<String, bool>,
    pub key_intensity: f32,
    pub fill_intensity: f32,
    pub rim_intensity: f32,
    pub ibl_intensity: f32,
    pub emission_mult: f32,
    pub bloom_strength: f32,
    pub bloom_threshold: f32,
    pub exposure: f32,
    pub wind_strength: f32,
    pub body_source: crate::body_input::BodySource,
    pub tracking_smoothing: f32,
    pub cam_target: [f32; 3],
    pub cam_yaw: f32,
    pub cam_pitch: f32,
    pub cam_distance: f32,
    pub cam_fov: f32,
    pub orthographic: bool,
    pub blink_rate: f32,
    pub blink_ms: f32,
    pub blink_jitter: f32,
}

impl Default for AppPreset {
    fn default() -> Self {
        let l = LightSettings::default();
        let c = CameraState::default();
        Self {
            pet_mode: false,
            pet_position: None,
            pet_size: [300, 400],
            bg_mode: l.bg_mode,
            always_on_top: true,
            smart_click_through: false,
            presentation: false,
            win_x: 100,
            win_y: 40,
            resolution: Default::default(),
            fps_limit: 60,
            win_w: 720,
            win_h: 960,
            physics_enabled: true,
            idle_enabled: true,
            idle_motion: 100.,
            relax_hands: true,
            cursor_follow: true,
            active_expr_id: None,
            toggle_states: HashMap::new(),
            key_intensity: l.key_intensity,
            fill_intensity: l.fill_intensity,
            rim_intensity: l.rim_intensity,
            ibl_intensity: l.ibl_intensity,
            emission_mult: l.emission_mult,
            bloom_strength: l.bloom_strength,
            bloom_threshold: l.bloom_threshold,
            exposure: l.exposure,
            wind_strength: 0.0,
            body_source: Default::default(),
            tracking_smoothing: 1.0,
            cam_target: c.target.to_array(),
            cam_yaw: c.yaw,
            cam_pitch: c.pitch,
            cam_distance: c.distance,
            cam_fov: c.fov_y_deg,
            orthographic: false,
            blink_rate: 13.,
            blink_ms: 160.,
            blink_jitter: 25.,
        }
    }
}

impl AppPreset {
    pub fn locked(&self) -> bool {
        self.presentation && !self.pet_mode
    }
    pub fn pinned(&self) -> bool {
        self.always_on_top || self.pet_mode
    }
    pub fn background(&self) -> BgMode {
        if self.pet_mode {
            BgMode::Transparent
        } else {
            self.bg_mode
        }
    }
    pub fn window_size(&self) -> [u32; 2] {
        if self.pet_mode {
            self.pet_size.map(|n| n.clamp(160, 1536))
        } else {
            [self.win_w, self.win_h].map(|n| n.clamp(320, 3840))
        }
    }
    pub fn position(&self) -> Option<[i32; 2]> {
        if self.pet_mode {
            self.pet_position
        } else {
            Some([self.win_x, self.win_y])
        }
    }
    pub fn capture_window(&mut self, pos: Option<[i32; 2]>, size: [u32; 2]) {
        if self.pet_mode {
            self.pet_position = pos.or(self.pet_position);
            self.pet_size = size;
        } else {
            if let Some([x, y]) = pos {
                self.win_x = x;
                self.win_y = y;
            }
            [self.win_w, self.win_h] = size;
        }
    }
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        Ok(serde_json::from_slice(&std::fs::read(path)?)?)
    }

    pub fn load_or_default(path: &Path) -> Self {
        Self::load(path).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn to_light_settings(&self) -> LightSettings {
        LightSettings {
            key_intensity: self.key_intensity,
            fill_intensity: self.fill_intensity,
            rim_intensity: self.rim_intensity,
            ibl_intensity: self.ibl_intensity,
            emission_mult: self.emission_mult,
            exposure: self.exposure,
            bloom_strength: self.bloom_strength,
            bloom_threshold: self.bloom_threshold,
            bg_mode: self.background(),
            hidden_meshes: std::collections::HashSet::new(),
        }
    }

    // Camera presets change the framing without resetting the chosen projection.
    pub fn set_camera(&mut self, c: CameraState) {
        self.cam_target = c.target.to_array();
        self.cam_yaw = c.yaw;
        self.cam_pitch = c.pitch;
        self.cam_distance = c.distance;
        self.cam_fov = c.fov_y_deg;
    }
    pub fn to_camera(&self) -> CameraState {
        CameraState {
            target: Vec3::from_array(self.cam_target),
            yaw: self.cam_yaw,
            pitch: self.cam_pitch,
            distance: self.cam_distance,
            fov_y_deg: self.cam_fov.clamp(1., 150.),
            orthographic: self.orthographic,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pet_does_not_overwrite_stage() {
        let mut p = AppPreset {
            presentation: true,
            bg_mode: BgMode::GreenScreen,
            always_on_top: false,
            ..Default::default()
        };
        p.capture_window(Some([-340, 80]), [1280, 720]);
        p.pet_mode = true;
        assert!(!p.locked() && p.pinned());
        assert_eq!(p.background(), BgMode::Transparent);
        p.capture_window(Some([82, 116]), [240, 320]);
        let mut p: AppPreset = serde_json::from_value(serde_json::to_value(p).unwrap()).unwrap();
        assert_eq!(p.window_size(), [240, 320]);
        assert_eq!(p.position(), Some([82, 116]));
        p.pet_mode = false;
        assert!(p.locked() && !p.pinned());
        assert_eq!(p.background(), BgMode::GreenScreen);
        assert_eq!(p.position(), Some([-340, 80]));
        assert_eq!(p.window_size(), [1280, 720]);
    }
    #[test]
    fn old_profiles_and_camera_roundtrip() {
        let mut p: AppPreset =
            serde_json::from_str(r#"{"cam_distance":2.0,"move_window_mode":true}"#).unwrap();
        assert_eq!(p.to_camera().fov_y_deg, 36.);
        assert!(p.idle_enabled && p.relax_hands);
        assert_eq!(p.idle_motion, 100.);
        p.idle_motion = 65.;
        p.relax_hands = false;
        let mut cam = p.to_camera();
        cam.fov_y_deg = 32.;
        p.orthographic = true;
        p.blink_rate = 8.;
        p.set_camera(cam);
        let loaded: AppPreset = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(loaded.to_camera().fov_y_deg, 32.);
        assert_eq!(loaded.to_camera().distance, 2.);
        assert!(loaded.to_camera().orthographic);
        assert_eq!(loaded.blink_rate, 8.);
        assert_eq!(loaded.idle_motion, 65.);
        assert!(loaded.idle_enabled && !loaded.relax_hands);
    }
}
