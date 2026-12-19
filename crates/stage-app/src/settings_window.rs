use crate::tray::{load_winit_icon, UserEvent};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use winit::dpi::LogicalSize;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::{Window, WindowAttributes, WindowId};
use wry::http::Response;
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

const SETTINGS_HTML: &[u8] = include_bytes!("../../../ui/dist/index.html");

fn resource(path: &str) -> Option<(&'static str, &'static [u8])> {
    macro_rules! media {
        ($file:literal) => {
            include_bytes!(concat!("../../../ui/public/mediapipe/", $file))
        };
    }
    Some(match path {
        "/index.html" => ("text/html; charset=utf-8", SETTINGS_HTML),
        "/mediapipe/vision_wasm_module_internal.js" => {
            ("text/javascript", media!("vision_wasm_module_internal.js"))
        }
        "/mediapipe/vision_wasm_module_internal.wasm" => (
            "application/wasm",
            media!("vision_wasm_module_internal.wasm"),
        ),
        "/mediapipe/pose_landmarker_lite.task" => (
            "application/octet-stream",
            media!("pose_landmarker_lite.task"),
        ),
        "/mediapipe/hand_landmarker.task" => {
            ("application/octet-stream", media!("hand_landmarker.task"))
        }
        "/mediapipe/face_landmarker.task" => {
            ("application/octet-stream", media!("face_landmarker.task"))
        }
        "/mediapipe/LICENSE.txt" => ("text/plain; charset=utf-8", media!("LICENSE.txt")),
        "/mediapipe/NOTICE.txt" => ("text/plain; charset=utf-8", media!("NOTICE.txt")),
        _ => return None,
    })
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("LumaStage");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn log_line(msg: &str) {
    let path = app_data_dir().join("LumaStage.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{msg}");
    }
    eprintln!("{msg}");
}

pub struct SettingsWindow {
    pub window: Arc<Window>,
    pub webview: WebView,
    _web_ctx: WebContext,
}

impl SettingsWindow {
    pub fn open_or_focus(
        slot: &mut Option<SettingsWindow>,
        event_loop: &ActiveEventLoop,
        proxy: EventLoopProxy<UserEvent>,
        preview: bool,
    ) {
        if let Some(sw) = slot.as_ref() {
            crate::window_win32::activate(&sw.window);
            let _ = sw.webview.focus();
            return;
        }
        let (title, size, min_size) = if preview {
            ("LumaStage · 面捕预览", (800., 522.), (610., 410.))
        } else {
            ("LumaStage · 控制台", (892., 652.), (720., 530.))
        };
        let mut attrs = WindowAttributes::default()
            .with_title(title)
            .with_inner_size(LogicalSize::<f64>::from(size))
            .with_min_inner_size(LogicalSize::<f64>::from(min_size))
            .with_decorations(true)
            .with_resizable(true);
        if let Some(ic) = load_winit_icon() {
            attrs = attrs.with_window_icon(Some(ic));
        }
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log_line(&format!("[Settings] create_window failed: {e}"));
                return;
            }
        };

        // Writable WebView2 user-data directory + custom protocol (bypasses NavigateToString 2MB limit!).
        let data_dir = app_data_dir().join("webview");
        let _ = std::fs::create_dir_all(&data_dir);
        let mut web_ctx = WebContext::new(Some(data_dir));

        let url = format!(
            "lumastage://localhost/index.html?instance={}{}",
            std::process::id(),
            if preview { "&preview" } else { "" }
        );
        let p = proxy.clone();
        let built = WebViewBuilder::with_web_context(&mut web_ctx)
            .with_https_scheme(true)
            .with_browser_accelerator_keys(false)
            .with_drag_drop_handler(move |event| {
                // The WebView occupies the client area. Do not navigate to dropped files.
                if !preview {
                    if let wry::DragDropEvent::Drop { paths, .. } = event {
                        let _ = proxy.send_event(UserEvent::Import(paths));
                    }
                }
                true
            })
            .with_custom_protocol("lumastage".into(), |_id, req| {
                let asset = resource(req.uri().path());
                let (mime, bytes) = asset.unwrap_or(("text/plain", b"Missing asset"));
                Response::builder()
                    .status(if asset.is_some() { 200 } else { 404 })
                    .header("Content-Type", mime)
                    .header("Cache-Control", "no-store")
                    .header("Content-Security-Policy", "default-src 'self'; script-src 'self' blob: 'unsafe-inline' 'wasm-unsafe-eval'; worker-src 'self' blob:; connect-src 'self' blob:; img-src 'self' data:; style-src 'self' 'unsafe-inline'; media-src 'self' blob:")
                    .body(std::borrow::Cow::Borrowed(bytes))
                    .unwrap()
            })
            .with_url(url)
            .with_navigation_handler(|url| {
                url.starts_with("https://lumastage.localhost/")
                    || url.starts_with("lumastage://localhost/")
                    || url == "about:blank"
            })
            .with_ipc_handler(move |req| {
                let _ = p.send_event(UserEvent::UiIpc(req.into_body()));
            })
            .build(&*window);

        match built {
            Ok(webview) => {
                log_line(&format!("[Settings] Opened {title}"));
                crate::window_win32::activate(&window);
                *slot = Some(SettingsWindow {
                    window,
                    webview,
                    _web_ctx: web_ctx,
                });
            }
            Err(e) => {
                log_line(&format!("[Settings] WebView2 build failed: {e}"));
            }
        }
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn toggle_camera(&self) {
        let _ = self.webview.evaluate_script("window.__toggleCamera()");
    }

    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    pub fn sync_json(&self, json: &str) {
        let js = format!("window.__stageSync && window.__stageSync({json});");
        let _ = self.webview.evaluate_script(&js);
    }
}
