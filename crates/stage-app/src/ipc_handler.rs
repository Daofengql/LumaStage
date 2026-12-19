use crate::{app_preset::AppPreset, scene::Scene, tracking_io::Control};
use serde_json::Value;
use stage_render::BgMode;
use std::collections::HashMap;
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    window::Window,
};
pub fn center(w: &Window) {
    if let Some(m) = w.current_monitor().or_else(|| w.primary_monitor()) {
        let (o, screen, sz) = (m.position(), m.size(), w.outer_size());
        w.set_outer_position(PhysicalPosition::new(
            o.x + screen.width.saturating_sub(sz.width) as i32 / 2,
            o.y + screen.height.saturating_sub(sz.height) as i32 / 2,
        ));
    }
}
pub fn handle(s: &mut Scene, w: &Window, v: &Value) {
    let id = v["id"].as_str().unwrap_or_default();
    match v["type"].as_str().unwrap_or_default() {
        "set" => {
            let p = &mut s.preset;
            let val = &v["value"];
            let b = val.as_bool().unwrap_or(false);
            let n = val.as_f64().unwrap_or(0.) as f32;
            match v["key"].as_str().unwrap_or_default() {
                "bg_mode" => p.bg_mode = BgMode::parse(val.as_str().unwrap_or_default()),
                "always_on_top" => p.always_on_top = b,
                "smart_click_through" => p.smart_click_through = b,
                "physics_enabled" => p.physics_enabled = b,
                "orthographic" => p.orthographic = b,
                "cam_fov" => p.cam_fov = n.clamp(1., 150.),
                "ortho_height" => {
                    let mut cam = p.to_camera();
                    cam.set_height(n.clamp(0.01, 10000.));
                    p.set_camera(cam);
                }
                "blink_rate" => p.blink_rate = n.clamp(0., 60.),
                "blink_ms" => p.blink_ms = n.clamp(80., 500.),
                "blink_jitter" => p.blink_jitter = n.clamp(0., 45.),
                "idle_enabled" => p.idle_enabled = b,
                "idle_motion" => p.idle_motion = n.clamp(0., 150.),
                "relax_hands" => p.relax_hands = b,
                "cursor_follow" => p.cursor_follow = b,
                "body_source" => {
                    if let Ok(mode) = serde_json::from_value(val.clone()) {
                        p.body_source = mode;
                    }
                }
                "tracking_smoothing" => p.tracking_smoothing = n.clamp(0.25, 4.),
                "key_intensity" => p.key_intensity = n.clamp(0., 5.),
                "fill_intensity" => p.fill_intensity = n.clamp(0., 3.),
                "rim_intensity" => p.rim_intensity = n.clamp(0., 3.),
                "ibl_intensity" => p.ibl_intensity = n.clamp(0., 3.),
                "emission_mult" => p.emission_mult = n.clamp(0., 4.),
                "bloom_strength" => p.bloom_strength = n.clamp(0., 2.),
                "bloom_threshold" => p.bloom_threshold = n.clamp(0., 4.),
                "exposure" => p.exposure = n.clamp(0.1, 3.),
                "wind_strength" => p.wind_strength = n.clamp(0., 3.),
                _ => {}
            }
        }
        "resolution" => {
            if let Ok(mode) = serde_json::from_value(v["value"].clone()) {
                s.preset.resolution = mode;
            }
        }
        "fps_limit" => {
            if let Some(rate) = v["value"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|&n| crate::video::valid_limit(n))
            {
                s.preset.fps_limit = rate;
            }
        }
        "expression" => s.control(Control {
            expression: Some(id.into()),
            ..Default::default()
        }),
        "toggle" => s.control(Control {
            toggles: HashMap::from([(id.into(), v["value"].as_bool().unwrap_or(false))]),
            ..Default::default()
        }),
        "action" => {
            s.play(id);
        }
        "camera" if !s.preset.pet_mode => s.camera(id),
        "center" => center(w),
        "nudge" => {
            if let Ok(pos) = w.outer_position() {
                let delta = |k: &str| v[k].as_i64().unwrap_or(0).clamp(-100, 100) as i32;
                w.set_outer_position(PhysicalPosition::new(
                    pos.x + delta("x"),
                    pos.y + delta("y"),
                ));
            }
        }
        "resize" => {
            let (min, max) = if s.preset.pet_mode {
                (160, 1536)
            } else {
                (320, 3840)
            };
            let dim = |k: &str| v[k].as_u64().unwrap_or(720).clamp(min, max) as u32;
            let _ = w.request_inner_size(PhysicalSize::new(dim("w"), dim("h")));
        }
        "reset_lighting" => {
            let d = AppPreset::default();
            let p = &mut s.preset;
            p.key_intensity = d.key_intensity;
            p.fill_intensity = d.fill_intensity;
            p.rim_intensity = d.rim_intensity;
            p.ibl_intensity = d.ibl_intensity;
            p.emission_mult = d.emission_mult;
            p.bloom_strength = d.bloom_strength;
            p.bloom_threshold = d.bloom_threshold;
            p.exposure = d.exposure;
        }
        "reset_physics" => {
            let m = &mut s.avatar.model;
            m.skeleton.reset_to_rest();
            m.skeleton.update_world_matrices();
            s.physics = stage_core::PhysicsSystem::from_config(&m.skeleton, &s.avatar.physics);
        }
        _ => {}
    }
    s.apply();
}
