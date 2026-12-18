use crate::{
    app_preset::AppPreset,
    library::{self, Entry},
    tracking_io::Control,
};
use anyhow::{ensure, Result};
use stage_core::{AvatarPackage, PhysicsSystem, RigAnimState};
use stage_render::{CameraState, LightSettings, Renderer};
use std::path::PathBuf;
pub struct Scene {
    pub entry: Entry,
    pub avatar: AvatarPackage,
    pub renderer: Renderer,
    pub rig: RigAnimState,
    pub physics: PhysicsSystem,
    pub preset: AppPreset,
    pub lighting: LightSettings,
}
impl Scene {
    pub fn prepare(
        path: PathBuf,
        import: bool,
        device: wgpu::Device,
        queue: wgpu::Queue,
        config: wgpu::SurfaceConfiguration,
    ) -> Result<Self> {
        let mut entry = Entry::read(path)?;
        let mut avatar = AvatarPackage::load(&entry.path)?;
        ensure!(entry.id == avatar.manifest.id, "包内容发生变化");
        let model = &mut avatar.model;
        let video = AppPreset::load_or_default(&library::profile(&entry.id));
        let (width, height) = video
            .resolution
            .dimensions(video.win_w.clamp(320, 3840), video.win_h.clamp(320, 3840));
        let renderer = Renderer::new(device, queue, config.format, width, height, model);
        model.textures.clear();
        model.images.clear();
        let rig = RigAnimState::new(model, avatar.manifest.rig.clone());
        let physics = PhysicsSystem::from_config(&model.skeleton, &avatar.physics);
        if import {
            entry.install()?;
        }
        Ok(Self {
            avatar,
            renderer,
            rig,
            physics,
            entry,
            preset: AppPreset::default(),
            lighting: LightSettings::default(),
        })
    }
    pub fn restore(&mut self) {
        let file = library::profile(&self.entry.id);
        self.preset = AppPreset::load_or_default(&file);
        if !crate::video::valid_limit(self.preset.fps_limit) {
            self.preset.fps_limit = 60;
        }
        self.resize(
            self.preset.win_w.clamp(320, 3840),
            self.preset.win_h.clamp(320, 3840),
        );
        if !file.exists() {
            self.camera("");
        }
        let m = &self.avatar.manifest;
        self.preset
            .toggle_states
            .retain(|k, _| m.toggles.iter().any(|t| t.id == *k));
        for t in &m.toggles {
            self.preset
                .toggle_states
                .entry(t.id.clone())
                .or_insert(t.default);
        }
        if !m
            .expressions
            .iter()
            .any(|e| Some(&e.id) == self.preset.active_expr_id.as_ref())
        {
            self.preset.active_expr_id = None;
        }
        self.apply();
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        let (rw, rh) = self.preset.resolution.dimensions(w, h);
        self.renderer.output_size = (w, h);
        self.renderer.resize(rw, rh);
    }
    pub fn save(&self) -> Result<()> {
        self.preset.save(&library::profile(&self.entry.id))
    }
    pub fn camera(&mut self, id: &str) {
        let list = &self.avatar.manifest.camera_presets;
        let (w, h) = self.renderer.output_size;
        let c = if id.is_empty() {
            list.first()
        } else {
            list.iter().find(|c| c.id == id)
        };
        if let Some(c) = c {
            self.preset.set_camera(CameraState::preset(c));
        } else if id.is_empty() || id == "@fit" {
            self.preset.set_camera(CameraState::fit(
                &self.avatar.model,
                w as f32 / h.max(1) as f32,
            ));
        }
    }
    pub fn control(&mut self, c: Control) {
        if let Some(id) = c.camera {
            self.camera(&id);
        }
        if let Some(id) = c.expression {
            if id.is_empty() {
                self.preset.active_expr_id = None;
            } else if self.avatar.manifest.expressions.iter().any(|e| e.id == id) {
                self.preset.active_expr_id = Some(id);
            }
        }
        for (k, on) in c.toggles {
            if let Some(v) = self.preset.toggle_states.get_mut(&k) {
                *v = on;
            }
        }
        self.apply();
    }
    pub fn apply(&mut self) {
        let p = &self.preset;
        self.rig.idle_enabled = p.idle_enabled;
        self.rig
            .blink
            .configure(p.blink_rate, p.blink_ms, p.blink_jitter);
        self.rig.cursor_follow = p.cursor_follow;
        self.rig.active_expr_id = p.active_expr_id.clone();
        self.rig.wind_strength = p.wind_strength;
        self.rig.physics_enabled = p.physics_enabled;
        self.lighting = p.to_light_settings();
        for prim in &self.avatar.model.primitives {
            if self
                .avatar
                .manifest
                .is_mesh_hidden(&prim.mesh_name, &p.toggle_states)
            {
                self.lighting.hidden_meshes.insert(prim.mesh_name.clone());
            }
        }
    }
}
