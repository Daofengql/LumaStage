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
            Self::Handle(_) => {}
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
struct Runtime {
    proxy: EventLoopProxy<UserEvent>,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    scene: Option<Scene>,
    catalog: Vec<Entry>,
    console: Option<SettingsWindow>,
    tray: Option<AppTray>,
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
            surface,
            config,
            device,
            queue,
            scene: None,
            catalog,
            console: None,
            tray: init_tray(self.proxy.clone()),
            input: ExternalInput::bind(11574, 39539),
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
            UserEvent::Visibility => {
                if r.scene.is_some() {
                    r.show(!r.visible);
                } else {
                    r.open(el);
                }
            }
            UserEvent::Top => {
                if let Some(s) = &mut r.scene {
                    s.preset.always_on_top = !s.preset.always_on_top;
                    window_win32::pin_stage(&r.window, s.preset.always_on_top);
                }
            }
            UserEvent::Lock => {
                if let Some(s) = &r.scene {
                    r.set_locked(!s.preset.presentation);
                }
            }
            UserEvent::Quit => el.exit(),
            UserEvent::UiIpc(msg) => {
                if let Ok(v) = serde_json::from_str(&msg) {
                    r.command(el, v);
                }
            }
            UserEvent::Loaded(result) => {
                r.loading = false;
                match *result {
                    Ok(mut s) => {
                        r.save();
                        s.restore();
                        if let Some(bg) = r.bg.take() {
                            s.preset.bg_mode = bg;
                            s.apply();
                        }
                        if let Err(e) = std::fs::write(library::active(), &s.entry.id) {
                            log_line(&e.to_string());
                        }
                        let p = &s.preset;
                        let _ = r.window.request_inner_size(PhysicalSize::new(
                            p.win_w.clamp(320, 3840),
                            p.win_h.clamp(320, 3840),
                        ));
                        let pos = PhysicalPosition::new(p.win_x, p.win_y);
                        if r.window.available_monitors().any(|m| {
                            let o = m.position();
                            let b = m.size();
                            pos.x >= o.x
                                && pos.x < o.x + b.width as i32 - 100
                                && pos.y >= o.y
                                && pos.y < o.y + b.height as i32 - 100
                        }) {
                            r.window.set_outer_position(pos);
                        } else {
                            ipc_handler::center(&r.window);
                        }
                        window_win32::enable_dwm_transparency(
                            &r.window,
                            p.bg_mode == BgMode::Transparent,
                        );
                        r.catalog.retain(|x| x.id != s.entry.id);
                        r.catalog.push(s.entry.clone());
                        r.catalog.sort_by(|a, b| a.name.cmp(&b.name));
                        r.notice.clear();
                        r.input.reset();
                        r.gaze = (0., 0.);
                        s.resize(r.config.width, r.config.height);
                        log_line(&format!("Loaded {}", s.entry.id));
                        r.scene = Some(s);
                        r.show(true);
                        r.sync_catalog();
                        if let Some(sw) = &r.console {
                            if sw.window.is_visible() == Some(true)
                                && sw.window.is_minimized() != Some(true)
                            {
                                window_win32::activate(&sw.window);
                            }
                        }
                    }
                    Err(e) => {
                        r.notice = format!("无法加载模型 · {e:#}");
                        log_line(&r.notice);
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
        if let WindowEvent::DroppedFile(path) = e {
            r.load(path, true);
            return;
        }
        if let Some(sw) = r.console.as_ref().filter(|s| s.id() == id) {
            if matches!(e, WindowEvent::CloseRequested) {
                if r.tray.is_some() {
                    sw.hide();
                    r.save();
                } else {
                    el.exit();
                }
            }
            return;
        }
        if r.window.id() != id {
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
            if let Some(s) = &mut r.scene {
                for c in commands {
                    s.control(c);
                }
            }
            if r.last_sync.elapsed() > Duration::from_millis(500) {
                r.sync();
            }
            if r.visible && !r.window.is_minimized().unwrap_or(false) {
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
        if let Some(r) = &mut self.runtime {
            r.save();
        }
    }
}
impl Runtime {
    fn open(&mut self, el: &ActiveEventLoop) {
        SettingsWindow::open_or_focus(&mut self.console, el, self.proxy.clone());
        self.sync_catalog();
        self.sync();
    }
    fn set_locked(&mut self, locked: bool) {
        let Some(s) = &mut self.scene else { return };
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
                window_win32::pin_stage(&self.window, s.preset.always_on_top);
                self.set_locked(s.preset.presentation);
            }
            self.window.request_redraw();
        }
    }
    fn load(&mut self, path: PathBuf, import: bool) {
        if self.loading {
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
    fn save(&mut self) {
        if let Some(s) = &mut self.scene {
            if let Ok(p) = self.window.outer_position() {
                if self.window.is_minimized() != Some(true) {
                    s.preset.win_x = p.x;
                    s.preset.win_y = p.y;
                }
            }
            s.preset.win_w = self.config.width;
            s.preset.win_h = self.config.height;
            if let Err(e) = s.save() {
                self.notice = format!("保存失败 · {e}");
                log_line(&self.notice);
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
        "fps":if self.visible{self.clock.fps.round()}else{0.},"tracker_status":self.input.status(),"errors":self.input.errors});
        if let Some(s) = &self.scene {
            if let Some(t) = &self.tray {
                t.update(self.visible, s.preset.always_on_top, s.preset.presentation);
            }
            let Some(sw) = self
                .console
                .as_ref()
                .filter(|w| w.window.is_visible() != Some(false))
            else {
                return;
            };
            let m = &s.avatar.manifest;
            let mut p = json!(&s.preset);
            p["bg_mode"] = json!(s.preset.bg_mode.as_str());
            p["win_w"] = json!(self.config.width);
            p["win_h"] = json!(self.config.height);
            p["ortho_height"] = json!(s.preset.to_camera().view_height());
            data["render_size"] = json!(s.renderer.size());
            data["preset"] = p;
            data["avatar"] = json!({"name":m.name,"id":m.id,"toggles":m.toggles,"expressions":m.expressions,
            "cameras":m.camera_presets,"stats":s.physics.stats(),"meshes":s.avatar.model.primitives.len()});
            sw.sync_json(&data.to_string());
        } else if let Some(w) = &self.console {
            w.sync_json(&data.to_string());
        }
    }
    fn command(&mut self, el: &ActiveEventLoop, v: Value) {
        let ty = v["type"].as_str().unwrap_or_default();
        match ty {
            "ready" => {
                log_line("Console ready");
                self.sync_catalog();
            }
            "quit" => el.exit(),
            "dismiss" => self.notice.clear(),
            "save" => {
                self.notice = "已保存当前模型预设".into();
                self.save();
            }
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
            "calibrate" => self.input.calibrate(),
            "set" if v["key"] == "presentation" => {
                if let Some(locked) = v["value"].as_bool() {
                    self.set_locked(locked);
                }
            }
            _ => {
                if let Some(s) = &mut self.scene {
                    let old = (s.preset.always_on_top, s.preset.bg_mode);
                    ipc_handler::handle(s, &self.window, &v);
                    if ty == "resolution" {
                        s.resize(self.config.width, self.config.height);
                    }
                    if ty == "fps_limit" {
                        self.clock = FrameClock::new(Instant::now());
                    }
                    if old.0 != s.preset.always_on_top {
                        window_win32::pin_stage(&self.window, s.preset.always_on_top);
                    }
                    if (old.1 == BgMode::Transparent) != (s.preset.bg_mode == BgMode::Transparent) {
                        window_win32::enable_dwm_transparency(
                            &self.window,
                            s.preset.bg_mode == BgMode::Transparent,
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
        if let DragTarget::Handle(anchor) = d.target {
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
        let locked = s.preset.presentation;
        match e {
            WindowEvent::KeyboardInput { event: k, .. } if k.state.is_pressed() => {
                if let PhysicalKey::Code(code) = k.physical_key {
                    match code {
                        KeyCode::F1 => self.open(el),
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
                                s.preset.bg_mode == BgMode::Transparent,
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
                if let Some(target) = DragTarget::stage(button) {
                    self.drag = Some(Drag::begin(button, target, start));
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !locked => {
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
        let cam = s.preset.to_camera();
        if s.rig.cursor_follow && self.drag.is_none() {
            if let (Some((mx, my)), Ok(wp)) = (
                window_win32::cursor_screen_pos(),
                self.window.outer_position(),
            ) {
                let (w, h) = s.renderer.output_size;
                let (_, vp, _) = cam.view_proj(w as f32 / h.max(1) as f32);
                let head_w = s
                    .avatar
                    .manifest
                    .rig
                    .head_bone
                    .as_deref()
                    .and_then(|n| s.avatar.model.skeleton.find(n))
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
        } else if s.preset.presentation || self.drag.is_some() {
            None
        } else {
            cursor.and_then(|p| bar.hit(p))
        };
        s.renderer.toolbar = if !s.preset.presentation && (dragging || cursor.is_some()) {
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
        // Only edit mode uses per-pixel hit testing. Locked stages stay transparent
        // to mouse input over every pixel, including the toolbar and opaque backgrounds.
        if !s.preset.presentation
            && self.drag.is_none()
            && self.last_probe.elapsed() > Duration::from_millis(45)
        {
            self.last_probe = now;
            let want = hover.is_none()
                && s.preset.bg_mode == BgMode::Transparent
                && s.preset.smart_click_through
                && window_win32::cursor_client_pos(&self.window)
                    .is_some_and(|(x, y)| !s.renderer.sample_hit_alpha(x, y));
            if self.through != want {
                self.through = want;
                window_win32::set_click_through(&self.window, want);
            }
        }
        let face = self.input.sample(dt, s.preset.tracking_smoothing);
        s.rig.update_pose(
            &mut s.avatar.model,
            &mut s.physics,
            dt,
            face.as_ref(),
            &s.avatar.manifest.expressions,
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
        s.renderer.queue.submit(Some(encoder.finish()));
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
