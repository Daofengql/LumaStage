use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::event_loop::EventLoopProxy;
const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon/app_icon.png");

pub enum UserEvent {
    Open,
    Visibility,
    ExitGlasses,
    Top,
    Lock,
    Camera,
    Pet,
    Quit,
    Import(Vec<std::path::PathBuf>),
    UiIpc(String),
    Loaded(Box<anyhow::Result<crate::scene::Scene>>),
}
pub struct AppTray {
    _icon: TrayIcon,
    visible: CheckMenuItem,
    exit_glasses: MenuItem,
    top: CheckMenuItem,
    locked: CheckMenuItem,
    camera: CheckMenuItem,
    pet: CheckMenuItem,
}
impl AppTray {
    pub fn camera_state(&self, active: bool) {
        self.camera.set_checked(active);
    }
    pub fn update(&self, visible: bool, top: bool, locked: bool, pet: bool, glasses: bool) {
        self.exit_glasses.set_enabled(glasses);
        self.visible.set_enabled(!glasses);
        self.pet.set_enabled(!glasses);
        self.pet.set_checked(pet);
        self.top.set_enabled(!pet && !glasses);
        self.locked.set_enabled(!pet && !glasses);
        self.visible.set_checked(visible);
        self.top.set_checked(top);
        self.locked.set_checked(locked);
    }
}
pub fn load_rgba_icon() -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some((img.into_raw(), w, h))
}

pub fn load_winit_icon() -> Option<winit::window::Icon> {
    let (rgba, w, h) = load_rgba_icon()?;
    winit::window::Icon::from_rgba(rgba, w, h).ok()
}

pub fn init_tray(proxy: EventLoopProxy<UserEvent>) -> Option<AppTray> {
    let (rgba, w, h) = load_rgba_icon()?;
    let menu = Menu::new();
    let exit_glasses = MenuItem::with_id("exit_glasses", "退出第一视角", false, None);
    let visible = CheckMenuItem::with_id("visible", "显示角色", true, false, None);
    let pet = CheckMenuItem::with_id("pet", "桌宠模式", true, false, None);
    let camera = CheckMenuItem::with_id("camera", "启用面捕", true, false, None);
    let top = CheckMenuItem::with_id("top", "舞台置顶", true, false, None);
    let locked = CheckMenuItem::with_id("locked", "锁定舞台", true, false, None);
    menu.append_items(&[
        &exit_glasses,
        &MenuItem::with_id("open", "打开控制台", true, None),
        &visible,
        &camera,
        &pet,
        &PredefinedMenuItem::separator(),
        &top,
        &locked,
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("quit", "退出程序", true, None),
    ])
    .ok()?;
    let p = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |e| {
        if matches!(
            e,
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } | TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            let _ = p.send_event(UserEvent::Open);
        }
    }));
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        let event = match e.id.0.as_str() {
            "open" => UserEvent::Open,
            "visible" => UserEvent::Visibility,
            "exit_glasses" => UserEvent::ExitGlasses,
            "pet" => UserEvent::Pet,
            "camera" => UserEvent::Camera,
            "top" => UserEvent::Top,
            "locked" => UserEvent::Lock,
            "quit" => UserEvent::Quit,
            _ => return,
        };
        let _ = proxy.send_event(event);
    }));
    let icon = TrayIconBuilder::new()
        .with_tooltip("LumaStage · 打开控制台")
        .with_icon(Icon::from_rgba(rgba, w, h).ok()?)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .ok()?;
    Some(AppTray {
        _icon: icon,
        exit_glasses,
        visible,
        top,
        locked,
        camera,
        pet,
    })
}
