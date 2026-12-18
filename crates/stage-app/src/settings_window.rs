use crate::tray::{load_winit_icon, UserEvent};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use winit::dpi::LogicalSize;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::{Window, WindowAttributes, WindowId};
use wry::http::Response;
use wry::{WebContext, WebView, WebViewBuilder};

const SETTINGS_HTML: &[u8] = include_bytes!("../../../ui/dist/index.html");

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
    ) {
        if let Some(sw) = slot.as_ref() {
            crate::window_win32::activate(&sw.window);
            let _ = sw.webview.focus();
            return;
        }
        let mut attrs = WindowAttributes::default()
            .with_title("LumaStage · 控制台")
            .with_inner_size(LogicalSize::new(892.0, 652.0))
            .with_min_inner_size(LogicalSize::new(720.0, 530.0))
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

        let p = proxy;
        let built = WebViewBuilder::with_web_context(&mut web_ctx)
            .with_custom_protocol("lumastage".into(), |_id, _req| {
                Response::builder()
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(SETTINGS_HTML.to_vec().into())
                    .unwrap()
            })
            .with_url("lumastage://localhost/index.html")
            .with_navigation_handler(|url| {
                url.starts_with("http://lumastage.localhost/")
                    || url.starts_with("lumastage://localhost/")
                    || url == "about:blank"
            })
            .with_ipc_handler(move |req| {
                let _ = p.send_event(UserEvent::UiIpc(req.into_body()));
            })
            .build(&*window);

        match built {
            Ok(webview) => {
                log_line("[Settings] WebView2 settings window opened successfully.");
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

    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    pub fn sync_json(&self, json: &str) {
        let js = format!("window.__stageSync && window.__stageSync({json});");
        let _ = self.webview.evaluate_script(&js);
    }
}
