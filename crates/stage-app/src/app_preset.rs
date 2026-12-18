use glam::Vec3;
use serde::{Deserialize, Serialize};
use stage_render::{BgMode, CameraState, LightSettings};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPreset {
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
    pub fn load_or_default(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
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
            bg_mode: self.bg_mode,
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
    fn old_profiles_and_camera_roundtrip() {
        let mut p: AppPreset =
            serde_json::from_str(r#"{"cam_distance":2.0,"move_window_mode":true}"#).unwrap();
        assert_eq!(p.to_camera().fov_y_deg, 36.);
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
    }
}
