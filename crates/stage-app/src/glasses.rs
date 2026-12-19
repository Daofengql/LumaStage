//! Opaque borderless output for optical see-through displays. This owns its
//! own swapchain; entering it never moves/resizes the user's stage or desktop pet.
use crate::{
    body_input::BodyInput,
    scene::Scene,
    settings_window::{app_data_dir, log_line},
    video::{FrameClock, Resolution},
    window_win32,
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use stage_core::fitting::{BodyFit, Wearer};
use stage_render::{EyeLens, Viewpoint};
use std::{sync::Arc, time::Instant};
use winit::{
    dpi::PhysicalSize,
    event_loop::ActiveEventLoop,
    monitor::MonitorHandle,
    platform::windows::WindowAttributesExtWindows,
    window::{Fullscreen, Window, WindowAttributes, WindowLevel},
};

#[derive(Default, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calibration {
    pub body: Wearer,
    pub lens: EyeLens,
}
impl Calibration {
    fn valid(self) -> bool {
        self.body.valid() && self.lens.valid()
    }
}

pub struct Glasses {
    pub output: Option<Output>,
    pub calibration: Calibration,
    message: &'static str,
    save_failed: bool,
    revision: u64,
    pending: Option<Instant>,
}

impl Glasses {
    pub fn load() -> Self {
        let path = app_data_dir().join("glasses.json");
        let saved = std::fs::read(&path)
            .ok()
            .and_then(|v| serde_json::from_slice::<Calibration>(&v).ok())
            .filter(|v| v.valid());
        let message = if saved.is_some() {
            "已保存到本机"
        } else if path.exists() {
            "上次的设置无法读取，请重新校准"
        } else {
            ""
        };
        Self {
            output: None,
            calibration: saved.unwrap_or_default(),
            message,
            save_failed: false,
            revision: 0,
            pending: None,
        }
    }
    pub fn flush(&mut self, force: bool) -> bool {
        if self
            .pending
            .is_some_and(|t| force || t.elapsed().as_millis() >= 300)
            || (force && self.save_failed)
        {
            self.save(self.calibration, "已保存到本机", false);
            self.revision += 1;
            return true;
        }
        false
    }
    pub fn unsaved(&self) -> bool {
        self.save_failed || self.pending.is_some()
    }
    fn save(&mut self, settings: Calibration, success: &'static str, defer: bool) {
        if !settings.valid() {
            self.message = "请检查眼高、肩高和胯高是否依次降低，以及各项长度是否合理。";
            return;
        }
        self.calibration = settings;
        if defer {
            self.pending = Some(Instant::now());
            self.message = "正在自动保存…";
            self.save_failed = false;
            return;
        }
        self.pending = None;
        let result = (|| -> Result<()> {
            let path = app_data_dir().join("glasses.json");
            let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
            std::fs::write(&tmp, serde_json::to_vec_pretty(&settings)?)?;
            std::fs::rename(tmp, path)?;
            Ok(())
        })();
        self.save_failed = result.is_err();
        if let Err(e) = result {
            log_line(&format!("Saving first-person settings failed: {e:#}"));
            self.message = "本次更改已生效，但没有保存。";
        } else {
            self.message = success;
        }
    }
    pub fn configure(&mut self, v: &Value, input: &BodyInput) {
        self.revision += 1;
        let mut next = self.calibration;
        let mut defer = false;
        let mut message = "已保存到本机";
        match v["action"].as_str() {
            Some("height") => {
                let Some(h) = v["value"].as_f64().filter(|h| (90.0..=240.).contains(h)) else {
                    return;
                };
                next.body = Wearer::from_height(h as f32);
                message = "已按身高估算并保存";
            }
            Some("measure") => {
                let Some(body) = input.measure(next.body) else {
                    self.message = "请站直、目视前方，保持半秒后重试。";
                    return;
                };
                next.body = body;
                message = "已保存能测到的尺寸，其余保持原值";
            }
            Some("resetLens") => next.lens = EyeLens::default(),
            Some("retry") => {}
            Some("edit") => {
                let (Some(key), Some(value)) = (v["key"].as_str(), v["value"].as_f64()) else {
                    return;
                };
                let mut data = json!(next);
                let section = if data["lens"].get(key).is_some() {
                    "lens"
                } else {
                    "body"
                };
                if data[section].get(key).is_none() || key == "height" {
                    return;
                }
                data[section][key] = json!(value);
                let Ok(updated) = serde_json::from_value(data) else {
                    return;
                };
                next = updated;
                defer = section == "lens" || key == "depth_percent";
            }
            _ => return,
        }
        self.save(next, message, defer);
    }

    pub fn status(&self, window: &Window, input: &BodyInput) -> Value {
        use stage_core::body::Joint::*;
        let pose = input.first_person();
        let pose = pose.as_deref();
        let both = |a, b| {
            pose.is_some_and(|p| p.positions.contains_key(&a) && p.positions.contains_key(&b))
        };
        let primary = window.primary_monitor();
        let displays:Vec<_>=monitors(window).into_iter().enumerate().map(|(i,m)|{
            let sz=m.size();
            json!({"key":display_key(&m),
                "label":format!("屏幕 {} · {} × {}{}",i+1,sz.width,sz.height,if Some(&m)==primary.as_ref(){" · 主屏"}else{""})})
        }).collect();
        let signal = if let Some(p) = pose {
            if p.positions.is_empty() && p.eye_center.is_none() {
                "rotation"
            } else {
                "position"
            }
        } else {
            "none"
        };
        json!({
            "screens":displays,"display":self.output.as_ref().map(|o|&o.display),
            "calibration":self.calibration, "message":self.message,"save_failed":self.save_failed,
            "revision":self.revision, "signal":signal,
            "shortcut":self.output.as_ref().is_some_and(|o|o.shortcut),
            "invalid":self.output.as_ref().is_some_and(|o|o.invalid),
            "can_measure":input.measure(self.calibration.body).is_some(),
            "measured":{
                "eyes":pose.is_some_and(|p|p.eye_center.is_some()) || both(LeftEye,RightEye),
                "hands":both(LeftHand,RightHand),
                "feet":both(LeftFoot,RightFoot)
            }
        })
    }
}
fn display_key(m: &MonitorHandle) -> String {
    let p = m.position();
    format!("{}@{},{}", m.name().unwrap_or_default(), p.x, p.y)
}
fn monitors(window: &Window) -> Vec<MonitorHandle> {
    let mut monitors: Vec<_> = window.available_monitors().collect();
    monitors.sort_by_key(|m| (m.position().x, m.position().y));
    monitors
}
pub struct Output {
    pub window: Arc<Window>,
    pub clock: FrameClock,
    display: String,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    fit: BodyFit,
    refresh: u32,
    invalid: bool,
    pub shortcut: bool,
}

impl Output {
    pub fn open(
        el: &ActiveEventLoop,
        display: &str,
        stage: &Window,
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        scene: &mut Scene,
    ) -> Result<Self> {
        ensure!(
            scene.capabilities.first_person,
            "missing eye or torso binding"
        );
        let monitor = monitors(stage)
            .into_iter()
            .find(|m| display_key(m) == display)
            .context("display disconnected")?;
        let refresh = monitor
            .refresh_rate_millihertz()
            .map_or(60, |m| (m + 500) / 1000)
            .clamp(24, 360);
        let size = monitor.size();
        let attrs = WindowAttributes::default()
            .with_title("LumaStage · 第一视角")
            .with_position(monitor.position())
            .with_inner_size(size)
            .with_visible(false)
            .with_skip_taskbar(true)
            .with_drag_and_drop(false)
            .with_undecorated_shadow(false)
            .with_transparent(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_fullscreen(Some(Fullscreen::Borderless(Some(monitor))));
        let window = Arc::new(el.create_window(attrs)?);
        let surface = instance.create_surface(window.clone())?;
        let caps = surface.get_capabilities(adapter);
        ensure!(
            caps.formats.contains(&scene.renderer.surface_format),
            "incompatible display format"
        );
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: scene.renderer.surface_format,
            width: size.width,
            height: size.height,
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        let mut output = Self {
            window,
            surface,
            config,
            display: display.into(),
            clock: FrameClock::new(Instant::now()),
            refresh,
            fit: BodyFit::default(),
            invalid: false,
            shortcut: false,
        };
        output.resize(scene, size);
        scene.renderer.reset_hit();
        scene.play("");
        output.shortcut = window_win32::register_glasses_exit(&output.window);
        if !output.shortcut {
            log_line("Shift+Esc unavailable for first-person output");
        }
        output.window.set_cursor_visible(false);
        output.window.set_visible(true);
        window_win32::activate(&output.window);
        output.window.request_redraw();
        Ok(output)
    }

    pub fn connected(&self, stage: &Window) -> bool {
        stage
            .available_monitors()
            .any(|m| display_key(&m) == self.display)
    }

    pub fn resize(&mut self, scene: &mut Scene, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        let (w, h) = (size.width, size.height);
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&scene.renderer.device, &self.config);
        scene.renderer.output_size = (w, h);
        let (rw, rh) = Resolution::Window.dimensions(w, h);
        scene.renderer.resize(rw, rh);
    }

    pub fn render(
        &mut self,
        scene: &mut Scene,
        input: &mut crate::tracking_io::ExternalInput,
        calibration: Calibration,
    ) {
        let now = Instant::now();
        if !self.clock.begin(now, self.refresh) {
            return;
        }
        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.resize(scene, self.window.inner_size());
                return;
            }
            Err(_) => return,
        };
        // Acquiring a vsynced surface can block for a refresh. Consume
        // packets received while waiting before evaluating the head pose.
        let _ = input.poll();
        let pose = input.body.first_person();
        let model = &mut scene.avatar.model;
        let eyes = pose.as_deref().and_then(|p| {
            let eyes = scene.rig.update_first_person(model, p)?;
            self.fit.apply(
                &mut model.skeleton,
                &scene.rig.body,
                p,
                eyes,
                calibration.body,
            )
        });
        self.invalid = pose.is_some() && eyes.is_none();
        let r = &mut scene.renderer;
        let view = frame.texture.create_view(&Default::default());
        let mut enc = r
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("first person"),
            });
        if let Some(eyes) = eyes {
            r.upload_dirty_morphs(model);
            let camera = Viewpoint::FirstPerson {
                eyes,
                lens: calibration.lens,
            };
            r.render_scene_to_view(
                &mut enc,
                &view,
                r.surface_format.is_srgb(),
                false,
                model,
                camera,
                &scene.lighting,
            );
        } else {
            // A lost tracker must never leave a stale body in the wearer's view.
            let _clear = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("no motion data"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        }
        r.submit(enc);
        frame.present();
        self.clock.presented(Instant::now());
    }
}
