#[cfg(windows)]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

#[cfg(windows)]
fn hwnd_of(window: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as _),
        _ => None,
    }
}

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

// A window-bound registration lives only for the duration of first person.
// Windows routes this hotkey even while the console or another app has focus.
const EXIT_GLASS_KEY: i32 = 0x4c53;
unsafe extern "system" fn glasses_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // A button in this display never starts a drag. Do not capture the
    // desktop pointer or trigger a context menu during a right-click exit.
    if msg == WM_RBUTTONDOWN {
        return 0;
    }
    if msg == WM_RBUTTONUP || (msg == WM_HOTKEY && wp == EXIT_GLASS_KEY as usize) {
        // Use the same exit path as Alt+F4. Defer destruction until winit
        // processes the close request on the event loop.
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
        return 0;
    }
    if msg == WM_NCDESTROY {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(hwnd, EXIT_GLASS_KEY);
        RemoveWindowSubclass(hwnd, Some(glasses_proc), id);
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

pub fn register_glasses_exit(window: &Window) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, MOD_NOREPEAT, MOD_SHIFT, VK_ESCAPE,
    };
    let Some(h) = hwnd_of(window) else {
        return false;
    };
    // SAFETY: window creation and teardown both occur on the UI thread.
    // No pointers or references to Rust state are passed to the subclass.
    unsafe {
        if SetWindowSubclass(h, Some(glasses_proc), 1, 0) == 0 {
            return false;
        }
        if RegisterHotKey(
            h,
            EXIT_GLASS_KEY,
            MOD_SHIFT | MOD_NOREPEAT,
            VK_ESCAPE as u32,
        ) == 0
        {
            // Keep the local right-click exit even if the global shortcut
            // is in use by another application.
            return false;
        }
    }
    true
}

pub fn unregister_glasses_exit(window: &Window) {
    if let Some(h) = hwnd_of(window) {
        unsafe {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(h, EXIT_GLASS_KEY);
            RemoveWindowSubclass(h, Some(glasses_proc), 1);
        }
    }
}

fn stage_style(style: u32) -> u32 {
    let frame = WS_CAPTION
        | WS_THICKFRAME
        | WS_BORDER
        | WS_DLGFRAME
        | WS_SYSMENU
        | WS_MINIMIZEBOX
        | WS_MAXIMIZEBOX;
    (style & !frame) | WS_POPUP
}
fn stage_ex_style(style: u32) -> u32 {
    (style & !(WS_EX_APPWINDOW | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE))
        | WS_EX_TOOLWINDOW
}

// winit recomputes the complete style when visibility or z-order changes.
// Filter its proposed styles before Windows draws any non-client area.
unsafe extern "system" fn stage_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_STYLECHANGING if lp != 0 => {
            // Win32 provides a writable STYLESTRUCT for this message only.
            let proposal = &mut *(lp as *mut STYLESTRUCT);
            proposal.styleNew = match wp as i32 {
                GWL_STYLE => stage_style(proposal.styleNew),
                GWL_EXSTYLE => stage_ex_style(proposal.styleNew),
                _ => proposal.styleNew,
            };
        }
        // Preserve winit's activation events but suppress DefWindowProc's frame repaint.
        WM_NCACTIVATE => return DefSubclassProc(hwnd, msg, wp, -1),
        WM_NCPAINT => return 0,
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(stage_proc), id);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}
pub fn init_stage(window: &Window) {
    use windows_sys::Win32::Graphics::Dwm::*;
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    unsafe {
        if SetWindowSubclass(hwnd, Some(stage_proc), 1, 0) == 0 {
            crate::settings_window::log_line("Stage style guard unavailable");
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongW(hwnd, GWL_STYLE, stage_style(style) as i32);
        SetWindowLongW(hwnd, GWL_EXSTYLE, stage_ex_style(ex) as i32);
        for (attr, value) in [
            (DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED as u32),
            (DWMWA_TRANSITIONS_FORCEDISABLED, 1),
            (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND as u32),
            (DWMWA_BORDER_COLOR, 0xffff_fffe),
        ] {
            DwmSetWindowAttribute(hwnd, attr as u32, &value as *const u32 as _, 4);
        }
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub fn pin_stage(window: &Window, top: bool) {
    if let Some(h) = hwnd_of(window) {
        unsafe {
            let pinned = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            if top != pinned {
                SetWindowPos(
                    h,
                    if top { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
}
pub fn has_capture(window: &Window) -> bool {
    hwnd_of(window).is_some_and(|h| unsafe {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() == h
    })
}

/// Enable Windows DWM full-frame transparency for wgpu PreMultiplied alpha swapchains.
#[cfg(windows)]
pub fn enable_dwm_transparency(window: &Window, enable: bool) {
    use windows_sys::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
    use windows_sys::Win32::UI::Controls::MARGINS;
    let Some(hwnd) = hwnd_of(window) else { return };
    let margins = if enable {
        MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        }
    } else {
        MARGINS {
            cxLeftWidth: 0,
            cxRightWidth: 0,
            cyTopHeight: 0,
            cyBottomHeight: 0,
        }
    };
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

#[cfg(not(windows))]
pub fn enable_dwm_transparency(_window: &Window, _enable: bool) {}

/// Toggle click-through (`WS_EX_TRANSPARENT | WS_EX_LAYERED`) so desktop icons/apps remain clickable.
#[cfg(windows)]
pub fn set_click_through(window: &Window, through: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };
    let Some(hwnd) = hwnd_of(window) else { return };
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_style = if through {
            style | (WS_EX_LAYERED | WS_EX_TRANSPARENT) as isize
        } else {
            style & !(WS_EX_TRANSPARENT as isize)
        };
        if new_style != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style);
        }
        // winit captured the mouse on the lock button's down event.
        if through && has_capture(window) {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        }
    }
}

#[cfg(not(windows))]
pub fn set_click_through(_window: &Window, _through: bool) {}

#[cfg(windows)]
pub fn cursor_client_pos(window: &Window) -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let hwnd = hwnd_of(window)?;
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut pt) == 0 || ScreenToClient(hwnd, &mut pt) == 0 {
            return None;
        }
    }
    Some((pt.x, pt.y))
}

#[cfg(not(windows))]
pub fn cursor_client_pos(_window: &Window) -> Option<(i32, i32)> {
    None
}

#[cfg(windows)]
pub fn cursor_screen_pos() -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut pt) == 0 {
            return None;
        }
    }
    Some((pt.x, pt.y))
}

#[cfg(not(windows))]
pub fn cursor_screen_pos() -> Option<(i32, i32)> {
    None
}

pub fn open_folder(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}

pub fn activate(window: &Window) {
    if window.is_visible() != Some(true) {
        window.set_visible(true);
    }
    if window.is_minimized() == Some(true) {
        window.set_minimized(false);
    }
    if !window.has_focus() {
        if let Some(h) = hwnd_of(window) {
            unsafe {
                SetForegroundWindow(h);
            }
        }
        window.focus_window();
    }
}

pub fn choose_avatar(window: &Window) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut filename = vec![0u16; 32768];
    let title: Vec<_> = "导入角色\0".encode_utf16().collect();
    let filter: Vec<_> = "角色文件 (*.avatar)\0*.avatar\0\0".encode_utf16().collect();
    let mut dlg: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dlg.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dlg.hwndOwner = hwnd_of(window)?;
    dlg.lpstrTitle = title.as_ptr();
    dlg.lpstrFilter = filter.as_ptr();
    dlg.lpstrFile = filename.as_mut_ptr();
    dlg.nMaxFile = filename.len() as u32;
    dlg.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
    if unsafe { GetOpenFileNameW(&mut dlg) } == 0 {
        return None;
    }
    let len = filename.iter().position(|v| *v == 0)?;
    Some(std::ffi::OsString::from_wide(&filename[..len]).into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visibility_never_restores_a_frame_or_app_button() {
        for visible in [0, WS_VISIBLE] {
            let s = stage_style(WS_OVERLAPPEDWINDOW | visible);
            assert_eq!(s & (WS_OVERLAPPEDWINDOW | WS_VISIBLE), visible);
            let ex = stage_ex_style(
                WS_EX_WINDOWEDGE | WS_EX_APPWINDOW | WS_EX_TOPMOST | WS_EX_TRANSPARENT,
            );
            assert_eq!(ex, WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_TRANSPARENT);
        }
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn stage_survives_native_style_changes() {
        use winit::{
            dpi::{PhysicalPosition, PhysicalSize},
            event_loop::EventLoop,
            platform::windows::{EventLoopBuilderExtWindows, WindowAttributesExtWindows},
        };
        let el = EventLoop::builder().with_any_thread(true).build().unwrap();
        let attrs = Window::default_attributes()
            .with_title("LumaStage test")
            .with_active(false)
            .with_visible(false)
            .with_position(PhysicalPosition::new(-16000, -16000))
            .with_inner_size(PhysicalSize::new(320, 480))
            .with_transparent(true)
            .with_skip_taskbar(true)
            .with_undecorated_shadow(false)
            .with_decorations(false)
            .with_resizable(false);
        #[allow(deprecated)]
        let stage = el.create_window(attrs).unwrap();
        init_stage(&stage);
        let h = hwnd_of(&stage).unwrap();
        for i in 0..12 {
            let pin = i % 2 == 0;
            let through = i % 3 == 0;
            enable_dwm_transparency(&stage, i % 4 != 0);
            stage.set_visible(true);
            pin_stage(&stage, pin);
            set_click_through(&stage, through);
            stage.set_outer_position(PhysicalPosition::new(-16000 + i * 4, -16000 + i * 3));
            for active in [1, 0] {
                unsafe {
                    SendMessageW(h, WM_NCACTIVATE, active, 0);
                    let s = GetWindowLongW(h, GWL_STYLE) as u32;
                    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
                    assert_eq!(s & WS_OVERLAPPEDWINDOW, 0);
                    assert_eq!(ex & (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW), WS_EX_TOOLWINDOW);
                    assert_eq!(ex & WS_EX_TOPMOST != 0, pin);
                    assert_eq!(ex & WS_EX_TRANSPARENT != 0, through);
                }
                assert_eq!(stage.outer_size(), stage.inner_size());
                assert_eq!(
                    stage.outer_position().unwrap(),
                    PhysicalPosition::new(-16000 + i * 4, -16000 + i * 3)
                );
            }
            stage.set_visible(false);
        }

        // Use two small overlapping test windows. Ask the system which window
        // receives a hit without injecting clicks into the user's desktop.
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetCapture;
        #[allow(deprecated)]
        let behind = el
            .create_window(
                Window::default_attributes()
                    .with_active(false)
                    .with_visible(false)
                    .with_decorations(false)
                    .with_skip_taskbar(true)
                    .with_resizable(false),
            )
            .unwrap();
        let back = hwnd_of(&behind).unwrap();
        unsafe {
            for hwnd in [back, h] {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    50,
                    50,
                    40,
                    40,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }
            // Emulate an opaque model pixel even on a layered window.
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            SetWindowLongW(
                h,
                GWL_EXSTYLE,
                ((ex | WS_EX_LAYERED) & !WS_EX_TRANSPARENT) as i32,
            );
            assert_ne!(SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA), 0);
            let hit = || WindowFromPoint(POINT { x: 70, y: 70 });
            assert_eq!(hit(), h);
            SetCapture(h);
            assert!(has_capture(&stage));
            set_click_through(&stage, true);
            assert!(!has_capture(&stage));
            assert_eq!(hit(), back);
            set_click_through(&stage, false);
            assert_eq!(hit(), h);
        }
    }
}
