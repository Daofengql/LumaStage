use crate::{
    app_preset::AppPreset,
    library::{self, Entry},
    tracking_io::Control,
};
use anyhow::{ensure, Result};
use stage_core::{AvatarPackage, PhysicsSystem, RigAnimState};
use stage_render::{CameraState, LightSettings, Renderer};
use std::path::PathBuf;
#[derive(Default)]
struct PetClock {
    quiet: f32,
    index: usize,
    automatic: bool,
}
impl PetClock {
    fn next(&mut self, dt: f32, available: bool, interval: f32, count: usize) -> Option<usize> {
        if !available || count == 0 {
            self.quiet = 0.;
            return None;
        }
        self.quiet += dt;
        if self.quiet < interval {
            return None;
        }
        self.quiet = 0.;
        let i = self.index % count;
        self.index = (i + 1) % count;
        Some(i)
    }
}

pub struct Scene {
    pet: PetClock,
    pub entry: Entry,
    pub avatar: AvatarPackage,
    pub capabilities: stage_core::rig_anim::Capabilities,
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
        let mut renderer = Renderer::new(device, queue, config.format, width, height, model);
        let rig = RigAnimState::new(model, &avatar.manifest)?;
        if let Some(fp) = &rig.first_person {
            renderer.prepare_eyes(model, fp);
        }
        let physics = PhysicsSystem::from_config(&model.skeleton, &avatar.physics);
        let capabilities = rig.capabilities(&avatar);
        avatar.model.textures.clear();
        avatar.model.images.clear();
        if import {
            entry.install()?;
        }
        Ok(Self {
            pet: PetClock::default(),
            capabilities,
            avatar,
            renderer,
            rig,
            physics,
            entry,
            preset: AppPreset::default(),
            lighting: LightSettings::default(),
        })
    }
    pub fn restore(&mut self) -> Option<AppPreset> {
        let file = library::profile(&self.entry.id);
        let saved = AppPreset::load(&file).ok();
        self.preset = saved.clone().unwrap_or_default();
        if !crate::video::valid_limit(self.preset.fps_limit) {
            self.preset.fps_limit = 60;
        }
        self.preset.idle_motion = self.preset.idle_motion.clamp(0., 150.);
        let [w, h] = self.preset.window_size();
        self.resize(w, h);
        if saved.is_none() {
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
        saved
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        let (rw, rh) = self.preset.resolution.dimensions(w, h);
        self.renderer.output_size = (w, h);
        self.renderer.resize(rw, rh);
    }
    pub fn save(&self) -> Result<()> {
        self.preset.save(&library::profile(&self.entry.id))
    }
    fn resolve_camera(&self, id: &str) -> Option<CameraState> {
        let m = &self.avatar.manifest;
        let (w, h) = self.renderer.output_size;
        let name = match id {
            "" => m.camera_presets.first().map(|c| c.id.as_str()),
            "@bust" => m.views.bust.as_deref(),
            "@full_body" => m.views.full_body.as_deref(),
            "@pet" => m.views.pet.as_deref().or(m.views.full_body.as_deref()),
            "@fit" => None,
            name => Some(name),
        };
        let mut cam = if let Some(name) = name {
            CameraState::preset(m.camera_presets.iter().find(|c| c.id == name)?)
        } else {
            CameraState::fit(&self.avatar.model, w as f32 / h.max(1) as f32)
        };
        cam.orthographic = self.preset.orthographic;
        Some(cam)
    }
    pub fn output_camera(&self) -> CameraState {
        if self.preset.pet_mode {
            if let Some(cam) = self.resolve_camera("@pet") {
                return cam;
            }
        }
        self.preset.to_camera()
    }
    pub fn camera(&mut self, id: &str) {
        if let Some(c) = self.resolve_camera(id) {
            self.preset.set_camera(c)
        }
    }
    pub fn play(&mut self, id: &str) {
        if self.rig.actions.play(id) {
            self.pet.automatic = false;
            self.pet.quiet = 0.;
        }
    }
    pub fn tap(&mut self) {
        let id = self
            .avatar
            .manifest
            .pet
            .tap_action
            .clone()
            .or_else(|| self.rig.actions.clips.first().map(|c| c.id.clone()));
        if let Some(id) = id {
            self.play(&id)
        }
    }
    pub fn idle_pet(&mut self, dt: f32, busy: bool) {
        let enabled = self.preset.pet_mode && self.preset.idle_enabled && !busy;
        if self.pet.automatic && (!enabled || self.rig.actions.active().is_none()) {
            self.play("");
        }
        let pet = &self.avatar.manifest.pet;
        let available = enabled && self.rig.actions.active().is_none();
        if let Some(i) = self
            .pet
            .next(dt, available, pet.interval_s, pet.idle_actions.len())
        {
            self.pet.automatic = self.rig.actions.play(&pet.idle_actions[i]);
        }
    }
    pub fn control(&mut self, c: Control) {
        if let Some(id) = c.camera.filter(|_| !self.preset.pet_mode) {
            self.camera(&id);
        }
        if let Some(id) = c.action {
            self.play(&id);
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
        self.rig.configure_idle(p.idle_motion, p.relax_hands);
        self.rig
            .blink
            .configure(p.blink_rate, p.blink_ms, p.blink_jitter);
        self.rig.cursor_follow = p.cursor_follow;
        self.rig.active_expr_id = p.active_expr_id.clone();
        self.rig.wind_strength = p.wind_strength;
        self.rig.physics_enabled = p.physics_enabled;
        self.rig.jaw_locked = self.avatar.manifest.is_jaw_locked(&p.toggle_states);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pet_waits_for_idle_and_cycles_actions() {
        let mut t = PetClock::default();
        assert_eq!(t.next(20., true, 3., 0), None);
        assert_eq!(t.next(2., true, 3., 2), None);
        assert_eq!(t.next(1., false, 3., 2), None);
        assert_eq!(t.next(1., true, 3., 2), None);
        assert_eq!(t.next(2., true, 3., 2), Some(0));
        assert_eq!(t.next(3., true, 3., 2), Some(1));
        assert_eq!(t.next(3., true, 3., 2), Some(0));
    }
}
