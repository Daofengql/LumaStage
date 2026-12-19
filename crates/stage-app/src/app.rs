use crate::video::FrameClock;
use crate::{
    ipc_handler,
    library::{self, Entry},
    scene::Scene,
    settings_window::{log_line, SettingsWindow},
    tracking_io::ExternalInput,
    tray::{init_tray, load_winit_icon, AppTray, UserEvent},
    window_win32,
};
use serde_json::{json, Value};
use stage_render::BgMode;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::platform::windows::WindowAttributesExtWindows;
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowAttributes, WindowId},
};

pub struct Launcher {
    proxy: EventLoopProxy<UserEvent>,
    file: Option<PathBuf>,
    bg: Option<BgMode>,
    quiet: bool,
    runtime: Option<Runtime>,
}
impl Launcher {
    pub fn new(
        proxy: EventLoopProxy<UserEvent>,
        file: Option<PathBuf>,
        bg: Option<BgMode>,
        quiet: bool,
    ) -> Self {
        Self {
            proxy,
            file,
            bg,
            quiet,
            runtime: None,
        }
    }
}
// The bar is centered horizontally and scaled independently of scene resolution.
#[derive(Clone, Copy)]
struct Toolbar {
    mid: f32,
    scale: f32,
}
impl Toolbar {
    fn new(width: u32, dpi: f64) -> Self {
        Self {
            mid: width as f32 * 0.5,
            scale: (dpi as f32).min(width as f32 / 220.),
        }
    }
    fn local(self, (x, y): (i32, i32)) -> (f32, f32) {
        ((x as f32 - self.mid) / self.scale, y as f32 / self.scale)
    }
    fn hit(self, pos: (i32, i32)) -> Option<u8> {
        let (x, y) = self.local(pos);
        if (-100.0..100.).contains(&x) && (14.0..58.).contains(&y) {
            Some(((x + 100.) / 40.) as u8)
        } else {
            None
        }
    }
    fn origin(self, cursor: (i32, i32), anchor: (f32, f32)) -> PhysicalPosition<i32> {
        PhysicalPosition::new(
            cursor.0 - (self.mid + anchor.0 * self.scale).round() as i32,
            cursor.1 - (anchor.1 * self.scale).round() as i32,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DragTarget {
    Pan,
    Orbit,
    Handle((f32, f32)),
    Pet((i32, i32)),
}
impl DragTarget {
    fn stage(button: MouseButton) -> Option<Self> {
        match button {
            MouseButton::Left => Some(Self::Pan),
            MouseButton::Right => Some(Self::Orbit),
            _ => None,
        }
    }
    fn apply_camera(self, cam: &mut stage_render::CameraState, dx: f32, dy: f32, height: u32) {
        match self {
            Self::Pan => cam.pan(dx, dy, height),
            Self::Orbit => {
                cam.yaw -= dx * 0.008;
                cam.pitch = (cam.pitch + dy * 0.006).clamp(-1.45, 1.45);
            }
            Self::Handle(_) | Self::Pet(_) => {}
        }
    }
}
struct Drag {
    target: DragTarget,
    button: MouseButton,
    start: (i32, i32),
    last: (i32, i32),
    moved: bool,
}
impl Drag {
    fn begin(button: MouseButton, target: DragTarget, start: (i32, i32)) -> Self {
        Self {
            target,
            button,
            start,
            last: start,
            moved: false,
        }
    }
    fn advance(&mut self, point: (i32, i32)) -> Option<(i32, i32)> {
        if !self.moved && self.start.0.abs_diff(point.0) < 3 && self.start.1.abs_diff(point.1) < 3 {
            return None;
        }
        if self.last == point {
            return None;
        }
        self.moved = true;
        let delta = (point.0 - self.last.0, point.1 - self.last.1);
        self.last = point;
        Some(delta)
    }
}
fn timestamp(time: std::time::SystemTime) -> u64 {
    time.duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
enum PendingChange {
    Switch(Box<Scene>),
    Quit,
}
struct Runtime {
    proxy: EventLoopProxy<UserEvent>,
    window: Arc<Window>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    glasses: crate::glasses::Glasses,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    scene: Option<Scene>,
    catalog: Vec<Entry>,
    console: Option<SettingsWindow>,
    preview: Option<SettingsWindow>,
    tray: Option<AppTray>,
    console_ready: bool,
    pending_camera_toggle: bool,
    saved_preset: Value,
    saved_at: u64,
    save_revision: u64,
    save_error: String,
    pending: Option<PendingChange>,
    quitting: bool,
    input: ExternalInput,
    loading: bool,
    visible: bool,
    over_handle: bool,
    through: bool,
    notice: String,
    bg: Option<BgMode>,
    last_sync: Instant,
    last_frame: Instant,
    last_probe: Instant,
    clock: FrameClock,
    trace: bool,
    gaze: (f32, f32),
    drag: Option<Drag>,
    click_start: Option<(i32, i32)>,
    last_click: Option<(Instant, (i32, i32))>,
}

impl ApplicationHandler<UserEvent> for Launcher {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.runtime.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title("LumaStage · 舞台")
            .with_inner_size(PhysicalSize::new(720u32, 960u32))
            .with_window_icon(load_winit_icon())
            .with_skip_taskbar(true)
            .with_undecorated_shadow(false)
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false);
        let window = Arc::new(el.create_window(attrs).expect("无法创建舞台窗口"));
        window_win32::init_stage(&window);
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
            ..Default::default()
        });
        let surface = instance
            .create_surface(window.clone())
            .expect("create surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .expect("no GPU adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("LumaStage"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .expect("request device");

        let caps = surface.get_capabilities(&adapter);
        let surface_format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let alpha_mode = if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            caps.alpha_modes[0]
        };
        let phys = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: phys.width.max(1),
            height: phys.height.max(1),
            present_mode: wgpu::PresentMode::AutoNoVsync,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let catalog = library::scan();
        let last = std::fs::read_to_string(library::active()).unwrap_or_default();
        let selected = catalog
            .iter()
            .find(|e| e.id == last)
            .or_else(|| catalog.first())
            .map(|e| e.path.clone());
        let now = Instant::now();
        let mut r = Runtime {
            proxy: self.proxy.clone(),
            window,
            instance,
            adapter,
            glasses: crate::glasses::Glasses::load(),
            surface,
            config,
            device,
            queue,
            scene: None,
            catalog,
            console: None,
            preview: None,
            tray: init_tray(self.proxy.clone()),
            console_ready: false,
            pending_camera_toggle: false,
            saved_preset: Value::Null,
            saved_at: 0,
            save_revision: 0,
            save_error: String::new(),
            pending: None,
            quitting: false,
            input: ExternalInput::listen(),
            loading: false,
            visible: false,
            over_handle: false,
            through: false,
            notice: String::new(),
            bg: self.bg,
            last_sync: now,
            last_frame: now,
            last_probe: now,
            clock: FrameClock::new(now),
            trace: std::env::var_os("LUMASTAGE_TRACE_FPS").is_some(),
            gaze: (0., 0.),
            drag: None,
            click_start: None,
            last_click: None,
        };
        if !self.quiet || selected.is_none() || r.tray.is_none() {
            r.open(el);
        }
        if let Some(path) = self.file.take() {
            r.load(path, true);
        } else if let Some(path) = selected {
            r.load(path, false);
        }
        self.runtime = Some(r);
    }
    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        let Some(r) = &mut self.runtime else {
            return;
        };
        match event {
            UserEvent::Open => r.open(el),
            UserEvent::ExitGlasses => r.exit_glasses(),
            UserEvent::Pet | UserEvent::Lock | UserEvent::Top | UserEvent::Visibility
                if r.glasses.output.is_some() =>
            {
                return
            }
            UserEvent::Visibility => {
                if r.scene.is_some() {
                    r.show(!r.visible);
                } else {
                    r.open(el);
                }
            }
            UserEvent::Pet => {
                if let Some(s) = &r.scene {
                    r.set_pet(!s.preset.pet_mode)
                } else {
                    r.open(el)
                }
            }
            UserEvent::Top => {
                if let Some(s) = r.scene.as_mut().filter(|s| !s.preset.pet_mode) {
                    s.preset.always_on_top = !s.preset.always_on_top;
                    window_win32::pin_stage(&r.window, s.preset.always_on_top);
                }
            }
            UserEvent::Lock => {
                if let Some(s) = &r.scene {
                    r.set_locked(!s.preset.presentation);
                }
            }
            UserEvent::Camera => {
                if r.console_ready {
                    if let Some(console) = &r.console {
                        console.toggle_camera();
                    }
                } else {
                    r.pending_camera_toggle = !r.pending_camera_toggle;
                    if r.console.is_none() {
                        r.open(el);
                        if r.console.is_none() {
                            r.pending_camera_toggle = false;
                            if let Some(t) = &r.tray {
                                t.camera_state(false);
                            }
                        }
                    }
                }
            }
            UserEvent::Quit => r.request_quit(el),
            UserEvent::Import(mut paths) => {
                if paths.len() == 1 {
                    r.load(paths.remove(0), true);
                } else if !paths.is_empty() {
                    r.notice = "请每次拖入一个角色文件。".into();
                }
            }
            UserEvent::UiIpc(msg) => {
                if let Ok(mut v) = serde_json::from_str::<Value>(&msg) {
                    // Camera frames arrive up to 30 times/s. Skip full console sync per frame.
                    if v["type"] == "cameraFrame" {
                        r.input
                            .body
                            .camera(serde_json::from_value(v["body"].take()).ok());
                        if let Ok(frame) = serde_json::from_value(v["frame"].take()) {
                            r.input.camera_frame(frame);
                        }
                        return;
                    }
                    r.command(el, v);
                }
            }
            UserEvent::Loaded(result) => {
                r.loading = false;
                if matches!(r.pending, Some(PendingChange::Quit)) || r.quitting {
                    r.sync();
                    return;
                }
                match *result {
                    Ok(s) => {
                        r.pending = Some(PendingChange::Switch(Box::new(s)));
                        r.resolve_change(el, false);
                    }
                    Err(e) => {
                        log_line(&format!("Opening avatar failed: {e:#}"));
                        r.notice = library::open_error(&e);
                        r.open(el);
                    }
                }
            }
        }
        r.sync();
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, e: WindowEvent) {
        let Some(r) = &mut self.runtime else {
            return;
        };
        if let Some(output) = r.glasses.output.as_mut().filter(|o| o.window.id() == id) {
            match e {
                WindowEvent::CloseRequested
                | WindowEvent::MouseInput {
                    button: MouseButton::Right,
                    state: ElementState::Released,
                    ..
                } => {
                    // Leave the native window procedure before destroying its
                    // swapchain or handing focus back to the stage.
                    let _ = r.proxy.send_event(UserEvent::ExitGlasses);
                }
                WindowEvent::KeyboardInput { event: k, .. }
                    if k.state.is_pressed()
                        && !k.repeat
                        && k.physical_key == PhysicalKey::Code(KeyCode::Escape) =>
                {
                    let _ = r.proxy.send_event(UserEvent::ExitGlasses);
                }
                WindowEvent::Resized(size) => {
                    if let Some(scene) = &mut r.scene {
                        output.resize(scene, size);
                    }
                }
                WindowEvent::RedrawRequested => {
                    if let Some(scene) = &mut r.scene {
                        output.render(scene, &mut r.input, r.glasses.calibration);
                        el.set_control_flow(ControlFlow::WaitUntil(output.clock.next));
                    }
                }
                _ => {}
            }
            return;
        }
        if let WindowEvent::DroppedFile(path) = e {
            r.load(path, true);
            return;
        }
        if r.preview.as_ref().is_some_and(|w| w.id() == id) {
            if matches!(e, WindowEvent::CloseRequested) {
                r.preview = None;
                if let Some(console) = &r.console {
                    console.sync_json(r#"{"previewOpen":false}"#);
                }
            }
            return;
        }
        if r.console.as_ref().is_some_and(|s| s.id() == id) {
            if matches!(e, WindowEvent::CloseRequested) {
                if r.tray.is_some() {
                    if r.pending.is_none() {
                        r.save_if_changed();
                        if r.save_error.is_empty() {
                            if let Some(console) = &r.console {
                                console.hide();
                            }
                        } else {
                            r.sync();
                        }
                    }
                } else {
                    r.request_quit(el);
                }
            }
            return;
        }
        if r.window.id() != id || r.glasses.output.is_some() {
            return;
        }
        match e {
            WindowEvent::CloseRequested => {
                r.show(false);
                r.open(el);
                r.sync();
            }
            WindowEvent::Resized(sz)
                if sz.width > 0
                    && sz.height > 0
                    && (sz.width, sz.height) != (r.config.width, r.config.height) =>
            {
                r.config.width = sz.width;
                r.config.height = sz.height;
                r.surface.configure(&r.device, &r.config);
                if let Some(s) = &mut r.scene {
                    s.resize(sz.width, sz.height);
                }
            }
            WindowEvent::Focused(false) => {
                r.drag = None;
                r.click_start = None;
                r.last_click = None;
            }
            WindowEvent::RedrawRequested => {
                if r.visible {
                    r.render();
                    el.set_control_flow(ControlFlow::WaitUntil(r.clock.next));
                }
            }
            other => r.interact(el, other),
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(r) = &mut self.runtime {
            if r.drag.is_some() {
                if window_win32::has_capture(&r.window) {
                    r.update_drag();
                } else {
                    r.drag = None;
                    r.click_start = None;
                    r.last_click = None;
                }
            }
            let commands = r.input.poll();
            if let Some(s) = r.scene.as_mut().filter(|_| r.glasses.output.is_none()) {
                for c in commands {
                    s.control(c);
                }
            }
            if r.glasses.flush(false) || r.last_sync.elapsed() > Duration::from_millis(500) {
                if r.glasses
                    .output
                    .as_ref()
                    .is_some_and(|o| !o.connected(&r.window))
                {
                    r.exit_glasses();
                    r.notice = "屏幕已断开，已退出第一视角。".into();
                }
                r.sync();
            }
            if let Some(output) = &r.glasses.output {
                if Instant::now() >= output.clock.next {
                    output.window.request_redraw();
                }
                el.set_control_flow(ControlFlow::WaitUntil(output.clock.next));
            } else if r.visible && !r.window.is_minimized().unwrap_or(false) {
                if Instant::now() >= r.clock.next {
                    r.window.request_redraw();
                }
                el.set_control_flow(ControlFlow::WaitUntil(r.clock.next));
            } else {
                el.set_control_flow(ControlFlow::WaitUntil(
                    Instant::now() + Duration::from_millis(50),
                ));
            }
        }
    }
    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(r) = self.runtime.as_mut().filter(|r| !r.quitting) {
            r.glasses.flush(true);
            r.save_if_changed();
        }
    }
}
impl Runtime {
    fn enter_glasses(&mut self, el: &ActiveEventLoop, display: &str) {
        if self.glasses.output.is_some() || self.loading || self.pending.is_some() {
            return;
        }
        let Some(scene) = &mut self.scene else { return };
        if self.input.body.first_person().is_none() {
            self.notice = "请先连接能追踪头部的 3D 动捕设备。".into();
            return;
        }
        match crate::glasses::Output::open(
            el,
            display,
            &self.window,
            &self.instance,
            &self.adapter,
            scene,
        ) {
            Ok(output) => {
                self.notice.clear();
                self.drag = None;
                self.click_start = None;
                self.last_click = None;
                self.window.set_visible(false);
                self.glasses.output = Some(output);
                if self.trace {
                    log_line("Activated first-person display");
                }
            }
            Err(e) => {
                log_line(&format!("First-person output failed: {e:#}"));
                self.notice = "无法打开第一视角。请确认屏幕已连接，角色支持第一视角。".into();
            }
        }
    }
    fn exit_glasses(&mut self) {
        let Some(output) = self.glasses.output.take() else {
            return;
        };
        if self.trace {
            log_line("Releasing first-person display");
        }
        window_win32::unregister_glasses_exit(&output.window);
        output.window.set_cursor_visible(true);
        // Let the final presentation finish before destroying the swapchain.
        // Do this once on transition, never in the regular frame loop.
        output.window.set_visible(false);
        self.device.poll(wgpu::Maintain::Wait);
        output.window.set_fullscreen(None);
        drop(output);
        let size = self.window.inner_size();
        if size.width > 0
            && size.height > 0
            && (size.width, size.height) != (self.config.width, self.config.height)
        {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&self.device, &self.config);
        }
        if let Some(scene) = &mut self.scene {
            scene.resize(self.config.width, self.config.height);
            scene.apply();
            // Drop the per-frame first-person transforms before the stage
            // uses head position for its cursor and animation layers.
            let skeleton = &mut scene.avatar.model.skeleton;
            skeleton.reset_to_rest();
            skeleton.update_world_matrices();
        }
        self.last_frame = Instant::now();
        self.show(self.visible);
        if self.trace {
            log_line("Restored stage window");
        }
        if let Some(sw) = &self.console {
            if sw.window.is_visible() == Some(true) && sw.window.is_minimized() != Some(true) {
                window_win32::activate(&sw.window);
            }
        }
    }
    fn open(&mut self, el: &ActiveEventLoop) {
        SettingsWindow::open_or_focus(&mut self.console, el, self.proxy.clone(), false);
        self.sync_catalog();
        self.sync();
    }
    fn snapshot(&self) -> Option<crate::app_preset::AppPreset> {
        let mut p = self.scene.as_ref()?.preset.clone();
        if self.window.is_minimized() != Some(true) {
            let pos = self.window.outer_position().ok().map(|p| [p.x, p.y]);
            let size = self.window.inner_size();
            if size.width > 0 && size.height > 0 {
                p.capture_window(pos, [size.width, size.height]);
            }
        }
        Some(p)
    }
    fn place_stage(&mut self) {
        let Some(s) = &mut self.scene else { return };
        let p = &s.preset;
        let [w, h] = p.window_size();
        let _ = self.window.request_inner_size(PhysicalSize::new(w, h));
        let pos = p.position().filter(|&[x, y]| {
            self.window.available_monitors().any(|m| {
                let o = m.position();
                let b = m.size();
                x >= o.x
                    && x < o.x + b.width as i32 - 100
                    && y >= o.y
                    && y < o.y + b.height as i32 - 100
            })
        });
        if let Some([x, y]) = pos {
            self.window.set_outer_position(PhysicalPosition::new(x, y));
        } else if let Some(m) = self.window.current_monitor().filter(|_| p.pet_mode) {
            let o = m.position();
            self.window.set_outer_position(PhysicalPosition::new(
                o.x + m.size().width.saturating_sub(w + 36) as i32,
                o.y + m.size().height.saturating_sub(h + 88) as i32,
            ));
        } else {
            ipc_handler::center(&self.window);
        }
        window_win32::enable_dwm_transparency(&self.window, p.background() == BgMode::Transparent);
        s.resize(w, h);
    }
    fn set_pet(&mut self, enabled: bool) {
        let Some(mut p) = self.snapshot() else { return };
        if p.pet_mode == enabled {
            return;
        }
        p.pet_mode = enabled;
        if let Some(s) = &mut self.scene {
            s.preset = p;
            s.idle_pet(0., true);
            s.apply();
        }
        self.place_stage();
        self.show(true);
    }
    fn set_locked(&mut self, locked: bool) {
        let Some(s) = &mut self.scene else { return };
        if s.preset.pet_mode {
            return;
        }
        s.preset.presentation = locked;
        self.drag = None;
        self.click_start = None;
        self.last_click = None;
        // Apply synchronously, even when the renderer is paused or rate limited.
        self.through = locked;
        window_win32::set_click_through(&self.window, locked);
        if self.visible {
            self.window.request_redraw();
        }
    }
    fn show(&mut self, visible: bool) {
        self.clock = FrameClock::new(Instant::now());
        self.visible = visible;
        self.drag = None;
        self.click_start = None;
        self.last_click = None;
        self.window.set_visible(visible);
        if visible {
            if self.window.is_minimized() == Some(true) {
                self.window.set_minimized(false);
            }
            if let Some(s) = &self.scene {
                window_win32::pin_stage(&self.window, s.preset.pinned());
                self.through = s.preset.locked();
                window_win32::set_click_through(&self.window, self.through);
            }
            self.window.request_redraw();
        }
    }
    fn load(&mut self, path: PathBuf, import: bool) {
        if self.glasses.output.is_some() {
            self.notice = "请先退出第一视角，再切换角色。".into();
            return;
        }
        if self.loading || self.pending.is_some() {
            return;
        }
        self.loading = true;
        self.notice.clear();
        self.sync();
        let (d, q, c, proxy) = (
            self.device.clone(),
            self.queue.clone(),
            self.config.clone(),
            self.proxy.clone(),
        );
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                Scene::prepare(path, import, d, q, c)
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("资源或 GPU 初始化失败")));
            let _ = proxy.send_event(UserEvent::Loaded(Box::new(result)));
        });
    }
    fn request_quit(&mut self, el: &ActiveEventLoop) {
        self.exit_glasses();
        self.pending = Some(PendingChange::Quit);
        self.resolve_change(el, false);
    }
    // Keep the current scene until its changes are safe or explicitly discarded.
    fn resolve_change(&mut self, el: &ActiveEventLoop, discard: bool) {
        if self.pending.is_none() {
            return;
        }
        if !discard {
            let quitting = matches!(self.pending, Some(PendingChange::Quit));
            if quitting {
                self.glasses.flush(true);
            }
            self.save_if_changed();
            if !self.save_error.is_empty() || (quitting && self.glasses.unsaved()) {
                self.open(el);
                if self.console.is_some() {
                    return;
                }
                if !matches!(self.pending, Some(PendingChange::Quit)) {
                    return;
                }
            }
        }
        self.save_error.clear();
        self.notice.clear();
        match self.pending.take() {
            Some(PendingChange::Quit) => {
                self.quitting = true;
                el.exit();
            }
            Some(PendingChange::Switch(next)) => self.activate_scene(*next),
            None => {}
        }
    }
    fn activate_scene(&mut self, mut s: Scene) {
        let saved = s.restore();
        self.saved_preset = json!(saved.as_ref().unwrap_or(&s.preset));
        let file = library::profile(&s.entry.id);
        self.saved_at = saved
            .and_then(|_| std::fs::metadata(&file).ok()?.modified().ok())
            .map_or(0, timestamp);
        if self.saved_at == 0 && file.exists() {
            self.notice = "无法读取上次的角色设置，已使用默认值。".into();
        }
        if let Some(bg) = self.bg.take() {
            s.preset.bg_mode = bg;
            s.apply();
        }
        if let Err(e) = std::fs::write(library::active(), &s.entry.id) {
            log_line(&e.to_string());
        }
        self.catalog.retain(|x| x.id != s.entry.id);
        self.catalog.push(s.entry.clone());
        self.catalog.sort_by(|a, b| a.name.cmp(&b.name));
        self.input.body.mode = s.preset.body_source;
        self.gaze = (0., 0.);
        log_line(&format!("Loaded {}", s.entry.id));
        self.scene = Some(s);
        self.place_stage();
        self.show(true);
        self.sync_catalog();
        if let Some(sw) = &self.console {
            if sw.window.is_visible() == Some(true) && sw.window.is_minimized() != Some(true) {
                window_win32::activate(&sw.window);
            }
        }
    }
    fn save_if_changed(&mut self) {
        // Avoid replacing an unreadable profile with defaults on close. Keep
        // the actual last save time when the user only looked at a character.
        if !self.save_error.is_empty()
            || self
                .snapshot()
                .is_some_and(|p| json!(p) != self.saved_preset)
        {
            self.save();
        }
    }
    fn save(&mut self) {
        if let Some(preset) = self.snapshot() {
            let s = self.scene.as_mut().unwrap();
            s.preset = preset;
            self.save_revision += 1;
            if let Err(e) = s.save() {
                log_line(&format!("Saving preset for {} failed: {e:#}", s.entry.id));
                self.save_error = match e.downcast_ref::<std::io::Error>().map(|e| e.kind()) {
                    Some(std::io::ErrorKind::PermissionDenied) => {
                        "无法保存角色设置。请确认设置文件夹允许保存文件，再重试。"
                    }
                    Some(std::io::ErrorKind::StorageFull) => "磁盘已满，请腾出一些空间再重试。",
                    _ => "角色设置未保存。请检查磁盘剩余空间，再重试。",
                }
                .into();
            } else {
                self.save_error.clear();
                self.saved_preset = json!(&s.preset);
                self.saved_at = timestamp(std::time::SystemTime::now());
            }
        }
    }
    fn sync_catalog(&self) {
        if let Some(w) = &self.console {
            w.sync_json(&json!({"catalog":self.catalog}).to_string());
        }
    }
    fn sync(&mut self) {
        self.last_sync = Instant::now();
        let mut data = json!({"loading":self.loading,"notice":self.notice,"visible":self.visible,
        "previewOpen":self.preview.is_some(),
        "fps":if self.visible{self.clock.fps.round()}else{0.},"device_face":self.input.device_face(),"connection_issue":!self.input.errors.is_empty()});
        if let Some(s) = &self.scene {
            if let Some(t) = &self.tray {
                t.update(
                    self.visible,
                    s.preset.pinned(),
                    s.preset.locked(),
                    s.preset.pet_mode,
                    self.glasses.output.is_some(),
                );
            }
            let Some(sw) = self
                .console
                .as_ref()
                .filter(|w| w.window.is_visible() != Some(false))
            else {
                return;
            };
            data["glasses"] = self.glasses.status(&self.window, &self.input.body);
            if let Some(output) = &self.glasses.output {
                data["fps"] = json!(output.clock.fps.round());
            }
            let m = &s.avatar.manifest;
            // The native resize can finish before winit reports Resized.
            // Publish the new mode and its window dimensions together.
            let snapshot = self.snapshot();
            let [width, height] = snapshot.as_ref().unwrap_or(&s.preset).window_size();
            let mut p = json!(snapshot);
            data["preset_dirty"] = json!(p != self.saved_preset);
            p["win_w"] = json!(width);
            p["win_h"] = json!(height);
            data["saved_at"] = json!(self.saved_at);
            data["save_error"] = json!(self.save_error);
            data["save_revision"] = json!(self.save_revision);
            data["pending_change"] = match &self.pending {
                Some(PendingChange::Quit) => json!("quit"),
                Some(PendingChange::Switch(_)) => json!("switch"),
                None => Value::Null,
            };
            p["bg_mode"] = json!(s.preset.bg_mode.as_str());
            p["ortho_height"] = json!(s.preset.to_camera().view_height());
            self.input.body.mode = s.preset.body_source;
            data["body_input"] = self.input.body.status();
            data["render_size"] = json!(s.renderer.size());
            data["preset"] = p;
            data["active_action"] = json!(s.rig.actions.active());
            let item = |id: &str, label: &str| json!({"id":id,"label":label});
            data["avatar"] = json!({
                "name":m.name, "id":m.id,
                "capabilities":s.capabilities, "pet":m.pet, "views":m.views,
                "actions":s.rig.actions.clips.iter().map(|a|item(&a.id,&a.label)).collect::<Vec<_>>(),
                "expressions":m.expressions.iter().map(|e|item(&e.id,&e.label)).collect::<Vec<_>>(),
                "toggles":m.toggles.iter().map(|t|item(&t.id,&t.label)).collect::<Vec<_>>(),
                "cameras":m.camera_presets
            });
            sw.sync_json(&data.to_string());
        } else if let Some(w) = &self.console {
            w.sync_json(&data.to_string());
        }
    }
    fn command(&mut self, el: &ActiveEventLoop, v: Value) {
        let ty = v["type"].as_str().unwrap_or_default();
        match ty {
            "enterGlasses" => self.enter_glasses(el, v["screen"].as_str().unwrap_or_default()),
            "exitGlasses" => self.exit_glasses(),
            "calibrateGlasses" => self.glasses.configure(&v, &self.input.body),
            "set" | "visibility" | "import" | "switch" | "camera" | "center" | "nudge"
            | "resize" | "action" | "expression" | "toggle" | "resolution" | "fps_limit"
            | "reset_physics" | "reset_lighting"
                if self.glasses.output.is_some() => {}
            "openTracking" => {
                self.open(el);
                if let Some(console) = &self.console {
                    let _ = console
                        .webview
                        .evaluate_script("window.dispatchEvent(new Event('show-tracking'))");
                }
            }
            "openPreview" => {
                SettingsWindow::open_or_focus(&mut self.preview, el, self.proxy.clone(), true);
                if let Some(console) = &self.console {
                    console.sync_json(&json!({"previewOpen": self.preview.is_some()}).to_string());
                }
                if self.preview.is_none() {
                    self.notice = "无法打开面捕预览窗口".into();
                }
            }
            "cameraState" => {
                if let Some(t) = &self.tray {
                    t.camera_state(v["active"].as_bool().unwrap_or(false));
                }
                if v["error"].as_bool() == Some(true) {
                    self.open(el);
                }
            }
            "cameraStop" => self.input.stop_camera(),
            "ready" => {
                self.input.stop_camera();
                self.console_ready = true;
                if let Some(t) = &self.tray {
                    t.camera_state(false);
                }
                if std::mem::take(&mut self.pending_camera_toggle) {
                    if let Some(w) = &self.console {
                        w.toggle_camera();
                    }
                }
                log_line("Console ready");
                self.sync_catalog();
            }
            "quit" => self.request_quit(el),
            "discardChange" => self.resolve_change(el, true),
            "cancelChange" => self.pending = None,
            "save" if self.pending.is_some() => self.resolve_change(el, false),
            "dismiss" => self.notice.clear(),
            "save" => self.save(),
            "visibility" => {
                if self.scene.is_some() {
                    self.show(!self.visible);
                }
            }
            "import" => {
                if let Some(path) = self
                    .console
                    .as_ref()
                    .and_then(|w| window_win32::choose_avatar(&w.window))
                {
                    self.load(path, true);
                }
            }
            "models" => window_win32::open_folder(&library::user_models()),
            "refresh" => {
                self.catalog = library::scan();
                self.sync_catalog();
            }
            "switch" => {
                if let Some(e) = self
                    .catalog
                    .iter()
                    .find(|e| Some(e.id.as_str()) == v["id"].as_str())
                {
                    self.load(e.path.clone(), false);
                }
            }
            "calibrate" => {
                let ok = self.input.calibrate();
                if let Some(w) = &self.console {
                    w.sync_json(&json!({"centerReply":{"ok":ok}}).to_string());
                }
            }
            "set" if v["key"] == "pet_mode" => {
                if let Some(enabled) = v["value"].as_bool() {
                    self.set_pet(enabled)
                }
            }
            "set" if v["key"] == "presentation" => {
                if let Some(locked) = v["value"].as_bool() {
                    self.set_locked(locked);
                }
            }
            _ => {
                if let Some(s) = &mut self.scene {
                    let old = (s.preset.pinned(), s.preset.background());
                    ipc_handler::handle(s, &self.window, &v);
                    if ty == "resolution" {
                        s.resize(self.config.width, self.config.height);
                    }
                    if ty == "fps_limit" {
                        self.clock = FrameClock::new(Instant::now());
                    }
                    if old.0 != s.preset.pinned() {
                        window_win32::pin_stage(&self.window, s.preset.pinned());
                    }
                    if (old.1 == BgMode::Transparent)
                        != (s.preset.background() == BgMode::Transparent)
                    {
                        window_win32::enable_dwm_transparency(
                            &self.window,
                            s.preset.background() == BgMode::Transparent,
                        );
                    }
                }
            }
        }
    }
    fn update_drag(&mut self) {
        let (Some(d), Some(s), Some(point)) = (
            &mut self.drag,
            &mut self.scene,
            window_win32::cursor_screen_pos(),
        ) else {
            return;
        };
        let Some((dx, dy)) = d.advance(point) else {
            return;
        };
        self.click_start = None;
        self.last_click = None;
        if let DragTarget::Pet((x, y)) = d.target {
            self.window
                .set_outer_position(PhysicalPosition::new(point.0 - x, point.1 - y));
        } else if let DragTarget::Handle(anchor) = d.target {
            let bar = Toolbar::new(self.config.width, self.window.scale_factor());
            self.window.set_outer_position(bar.origin(point, anchor));
        } else {
            let mut cam = s.preset.to_camera();
            d.target
                .apply_camera(&mut cam, dx as f32, dy as f32, self.config.height);
            s.preset.set_camera(cam);
        }
    }
    fn interact(&mut self, el: &ActiveEventLoop, e: WindowEvent) {
        let Some(s) = &mut self.scene else {
            return;
        };
        let locked = s.preset.locked();
        let pet = s.preset.pet_mode;
        match e {
            WindowEvent::KeyboardInput { event: k, .. } if k.state.is_pressed() => {
                if let PhysicalKey::Code(code) = k.physical_key {
                    match code {
                        KeyCode::F1 => self.open(el),
                        KeyCode::Escape if pet && !k.repeat => {
                            self.set_pet(false);
                            self.sync();
                        }
                        _ if pet => {}
                        KeyCode::Space if !k.repeat => {
                            self.set_locked(!locked);
                            self.sync();
                        }
                        KeyCode::Numpad5 if !locked && !k.repeat => {
                            s.preset.orthographic = !s.preset.orthographic;
                            self.sync();
                        }
                        KeyCode::Home if !locked => s.camera(""),
                        KeyCode::KeyF if !locked => s.camera("@fit"),
                        KeyCode::F2 if !k.repeat => {
                            s.preset.bg_mode = match s.preset.bg_mode {
                                BgMode::Transparent => BgMode::GreenScreen,
                                BgMode::GreenScreen => BgMode::BlueScreen,
                                BgMode::BlueScreen => BgMode::StudioDark,
                                BgMode::StudioDark => BgMode::Transparent,
                            };
                            window_win32::enable_dwm_transparency(
                                &self.window,
                                s.preset.background() == BgMode::Transparent,
                            );
                            s.apply();
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::CursorMoved { .. } if self.drag.is_some() => self.update_drag(),
            WindowEvent::MouseInput { button, state, .. } if !locked => {
                if state == ElementState::Released {
                    if self.drag.as_ref().is_some_and(|d| d.button == button) {
                        self.update_drag();
                        self.drag = None;
                    }
                    // Decide on release so the second press can still start a pan.
                    if button == MouseButton::Left {
                        if let (Some(start), Some(pos)) =
                            (self.click_start.take(), window_win32::cursor_screen_pos())
                        {
                            if start.0.abs_diff(pos.0) < 3 && start.1.abs_diff(pos.1) < 3 {
                                if pet {
                                    if let Some(scene) = &mut self.scene {
                                        scene.tap();
                                    }
                                    return;
                                }
                                if self.last_click.take().is_some_and(|(t, p)| {
                                    t.elapsed().as_millis() < 420
                                        && p.0.abs_diff(pos.0) < 5
                                        && p.1.abs_diff(pos.1) < 5
                                }) {
                                    self.open(el);
                                } else {
                                    self.last_click = Some((Instant::now(), pos));
                                }
                            }
                        }
                    }
                    return;
                }
                if self.drag.is_some() {
                    return;
                }
                let Some(start) = window_win32::cursor_screen_pos() else {
                    return;
                };
                if button == MouseButton::Left {
                    let bar = Toolbar::new(self.config.width, self.window.scale_factor());
                    let Ok(origin) = self.window.inner_position() else {
                        return;
                    };
                    let pos = (start.0 - origin.x, start.1 - origin.y);
                    if pet {
                        self.click_start = Some(start);
                        self.drag = Some(Drag::begin(button, DragTarget::Pet(pos), start));
                        return;
                    }
                    if let Some(i) = bar.hit(pos) {
                        self.click_start = None;
                        self.last_click = None;
                        match i {
                            0 => {
                                self.drag = Some(Drag::begin(
                                    button,
                                    DragTarget::Handle(bar.local(pos)),
                                    start,
                                ));
                            }
                            1 => s.camera("@fit"),
                            2 => s.camera(""),
                            3 => self.open(el),
                            _ => {
                                self.set_locked(true);
                                self.sync();
                            }
                        }
                        return;
                    }
                    self.click_start = Some(start);
                }
                if pet {
                    return;
                }
                if let Some(target) = DragTarget::stage(button) {
                    self.drag = Some(Drag::begin(button, target, start));
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !locked && !pet => {
                let n = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.02,
                };
                let zoom = (-0.095 * n).exp();
                if s.preset.orthographic {
                    let mut c = s.preset.to_camera();
                    c.set_height((c.view_height() * zoom).clamp(0.01, 10000.));
                    s.preset.set_camera(c);
                } else {
                    s.preset.cam_distance = (s.preset.cam_distance * zoom).clamp(0.02, 10000.);
                }
            }
            _ => {}
        }
    }
    fn render(&mut self) {
        let Some(s) = &mut self.scene else {
            return;
        };
        let now = Instant::now();
        if !self.clock.begin(now, s.preset.fps_limit) {
            return;
        }
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.00001, 0.1);
        self.last_frame = now;
        let cam = s.output_camera();
        if s.rig.cursor_follow && self.drag.is_none() {
            if let (Some((mx, my)), Ok(wp)) = (
                window_win32::cursor_screen_pos(),
                self.window.outer_position(),
            ) {
                let (w, h) = s.renderer.output_size;
                let (_, vp, _) = cam.view_proj(w as f32 / h.max(1) as f32);
                let head_w = s
                    .rig
                    .body
                    .indices
                    .get(&stage_core::body::Joint::Head)
                    .copied()
                    .map(|i| s.avatar.model.skeleton.world_pos(i))
                    .unwrap_or(cam.target);
                let clip = vp * head_w.extend(1.0);
                let (hx, hy) = if clip.w.abs() > 1e-4 {
                    (
                        wp.x as f32 + (clip.x / clip.w * 0.5 + 0.5) * w as f32,
                        wp.y as f32 + (0.5 - clip.y / clip.w * 0.5) * h as f32,
                    )
                } else {
                    (wp.x as f32 + w as f32 * 0.5, wp.y as f32 + h as f32 * 0.25)
                };
                let a = (dt * 8.0).min(1.0);
                self.gaze.0 += (((mx as f32 - hx) / 520.0).clamp(-1.0, 1.0) - self.gaze.0) * a;
                self.gaze.1 += (((my as f32 - hy) / 420.0).clamp(-1.0, 1.0) - self.gaze.1) * a;
                s.rig.cursor_ndc = self.gaze;
            }
        }

        let bar = Toolbar::new(self.config.width, self.window.scale_factor());
        let cursor = window_win32::cursor_client_pos(&self.window).filter(|&(x, y)| {
            x >= 0 && y >= 0 && x < self.config.width as i32 && y < self.config.height as i32
        });
        let dragging = matches!(
            self.drag.as_ref().map(|d| d.target),
            Some(DragTarget::Handle(_))
        );
        let hover = if dragging {
            Some(0)
        } else if s.preset.presentation || s.preset.pet_mode || self.drag.is_some() {
            None
        } else {
            cursor.and_then(|p| bar.hit(p))
        };
        s.renderer.toolbar =
            if !s.preset.pet_mode && !s.preset.presentation && (dragging || cursor.is_some()) {
                [bar.scale, bar.mid, hover.map_or(-1., |i| i as f32), 0.]
            } else {
                [0.; 4]
            };
        if self.over_handle != (hover == Some(0)) {
            self.over_handle = hover == Some(0);
            use winit::window::CursorIcon;
            self.window.set_cursor(if self.over_handle {
                CursorIcon::Move
            } else {
                CursorIcon::Default
            });
        }
        // Only a recent result at the current pointer may change hit testing.
        // The copy is encoded with the scene, never waited on by the UI thread.
        let probe = !s.preset.locked()
            && self.drag.is_none()
            && hover.is_none()
            && s.preset.background() == BgMode::Transparent
            && (s.preset.pet_mode || s.preset.smart_click_through);
        let mut want = s.preset.locked();
        if let (true, Some(point)) = (probe, cursor) {
            want = s
                .renderer
                .hit_result(cursor)
                .map_or(self.through, |hit| !hit);
            if self.last_probe.elapsed() >= Duration::from_millis(32) {
                self.last_probe = now;
                s.renderer.request_hit(point);
            }
        } else {
            s.renderer.reset_hit();
        }
        if self.through != want {
            self.through = want;
            window_win32::set_click_through(&self.window, want);
        }
        self.input.body.mode = s.preset.body_source;
        let face = self.input.sample(dt, s.preset.tracking_smoothing);
        s.idle_pet(dt, face.is_some() || self.drag.is_some());
        s.rig.update_pose(
            &mut s.avatar.model,
            &mut s.physics,
            dt,
            face.as_ref(),
            &s.avatar.manifest.expressions,
            &cam.tracking_view(s.renderer.output_size),
        );
        s.renderer.upload_dirty_morphs(&mut s.avatar.model);
        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Outdated | wgpu::SurfaceError::Lost) => {
                self.surface.configure(&s.renderer.device, &self.config);
                return;
            }
            Err(_) => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder =
            s.renderer
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("frame"),
                });
        s.renderer.render_scene_to_view(
            &mut encoder,
            &view,
            s.renderer.surface_format.is_srgb(),
            false,
            &s.avatar.model,
            &cam,
            &s.lighting,
        );
        s.renderer.submit(encoder);
        frame.present();
        if self.clock.presented(Instant::now()) && self.trace {
            log_line(&format!(
                "fps={:.1} limit={} window={:?} render={:?}",
                self.clock.fps,
                s.preset.fps_limit,
                s.renderer.output_size,
                s.renderer.size()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn left_drag_pans_in_both_projections_even_with_legacy_window_mode() {
        let mut preset: crate::app_preset::AppPreset =
            serde_json::from_str(r#"{"drag_window":true,"move_window_mode":true}"#).unwrap();
        let left = DragTarget::stage(MouseButton::Left).unwrap();
        assert_eq!(left, DragTarget::Pan);
        assert_eq!(DragTarget::stage(MouseButton::Middle), None);
        assert_eq!(
            DragTarget::stage(MouseButton::Right),
            Some(DragTarget::Orbit)
        );
        for ortho in [false, true] {
            preset.orthographic = ortho;
            let mut cam = preset.to_camera();
            let start = cam.target;
            let window = (preset.win_x, preset.win_y);
            left.apply_camera(&mut cam, 80., -45., 720);
            preset.set_camera(cam);
            let projected = preset
                .to_camera()
                .view_proj(1280. / 720.)
                .1
                .project_point3(start);
            assert!((projected.x * 640. - 80.).abs() < 0.001);
            assert!((projected.y * 360. - 45.).abs() < 0.001);
            assert_eq!(window, (preset.win_x, preset.win_y));
        }
    }
    #[test]
    fn window_drag_stays_on_the_pressed_point_of_the_handle() {
        let bar = Toolbar::new(1280, 1.);
        let pos = (550, 42);
        assert_eq!(bar.hit(pos), Some(0));
        assert_eq!(bar.hit((640, 360)), None);
        assert_eq!(bar.hit((600, 36)), Some(1));
        let anchor = bar.local(pos);
        assert_eq!(
            bar.origin((500, 100), anchor),
            PhysicalPosition::new(-50, 58)
        );
        assert_eq!(
            bar.origin((580, 180), anchor),
            PhysicalPosition::new(30, 138)
        );
        let other = Toolbar::new(1280, 1.5);
        let origin = other.origin((-900, 180), anchor);
        let local = (-900 - origin.x, 180 - origin.y);
        assert_eq!(other.hit(local), Some(0));
        assert_eq!(other.local(local), anchor);
    }
    #[test]
    fn drag_ignores_jitter_and_uses_screen_coordinates() {
        let mut drag = Drag::begin(MouseButton::Left, DragTarget::Pan, (-100, 10));
        assert_eq!(drag.advance((-99, 11)), None);
        assert_eq!(drag.advance((-95, 15)), Some((5, 5)));
        assert_eq!(drag.advance((-95, 15)), None);
        assert_eq!(drag.advance((-105, 10)), Some((-10, -5)));
    }
}
