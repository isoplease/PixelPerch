//! Clicks outside a tab that is open beside the dock: they close it, as they
//! close a menu. Raw mouse input tells of them wherever they land, without a
//! hook that would hold up the pointer. Asked for only while such a tab is open.

use windows::Win32::Foundation::{HWND, LPARAM, POINT};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEMOUSE,
    RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, WindowFromPoint};

use crate::log;

/// `RI_MOUSE_..._BUTTON_DOWN` and `_UP` of the left, right and middle button.
const DOWN: u16 = 0x01 | 0x04 | 0x10;
const UP: u16 = 0x02 | 0x08 | 0x20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Down,
    Up,
}

/// Waits for a click that both starts and ends outside, so files can be dragged
/// in from another window, and out again.
#[derive(Default)]
pub struct Outside {
    pressed: bool,
}

impl Outside {
    /// A button went down or up, `out`side or not; true when that was the click.
    pub fn on(&mut self, b: Button, out: bool) -> bool {
        match b {
            Button::Down => {
                self.pressed = out;
                false
            }
            Button::Up => std::mem::take(&mut self.pressed) && out,
        }
    }
}

/// Has every mouse button reported to `hwnd` as `WM_INPUT`, or no longer.
pub fn listen(hwnd: HWND, on: bool) {
    let (flags, target) = if on { (RIDEV_INPUTSINK, hwnd) } else { (RIDEV_REMOVE, HWND::default()) };
    let dev = RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x02, dwFlags: flags, hwndTarget: target };
    if let Err(e) = unsafe { RegisterRawInputDevices(&[dev], size_of::<RAWINPUTDEVICE>() as u32) } {
        log::debug(&format!("mouse input ({on}) failed: {e}"));
    }
}

fn button_of(flags: u16) -> Option<Button> {
    if flags & UP != 0 {
        Some(Button::Up)
    } else {
        (flags & DOWN != 0).then_some(Button::Down)
    }
}

/// From `WM_INPUT`: the mouse button that went down or up, if one did.
pub fn button(lparam: LPARAM) -> Option<Button> {
    unsafe {
        let mut raw = RAWINPUT::default();
        let mut size = size_of::<RAWINPUT>() as u32;
        let into = Some(&mut raw as *mut _ as *mut _);
        let got = GetRawInputData(HRAWINPUT(lparam.0 as *mut _), RID_INPUT, into, &mut size, size_of::<RAWINPUTHEADER>() as u32);
        if got == u32::MAX || raw.header.dwType != RIM_TYPEMOUSE.0 {
            return None;
        }
        button_of(raw.data.mouse.Anonymous.Anonymous.usButtonFlags)
    }
}

/// Whether a dialog of ours is at `pt`, such as the one a tab chooses files
/// with: those run on threads of their own, unlike the dock.
pub fn on_own_dialog(pt: POINT) -> bool {
    let mut pid = 0;
    unsafe {
        let thread = GetWindowThreadProcessId(WindowFromPoint(pt), Some(&mut pid));
        pid == GetCurrentProcessId() && thread != GetCurrentThreadId()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_click_that_starts_and_ends_outside_closes_the_tab() {
        let mut o = Outside::default();
        // Let go of the button that opened it.
        assert!(!o.on(Button::Up, true));
        assert!(!o.on(Button::Down, true));
        assert!(o.on(Button::Up, true));
        // A file dragged in, then one dragged out.
        assert!(!o.on(Button::Down, true) && !o.on(Button::Up, false));
        assert!(!o.on(Button::Down, false) && !o.on(Button::Up, true));
    }

    #[test]
    fn moving_and_the_wheel_are_no_clicks() {
        assert_eq!(button_of(0), None);
        assert_eq!(button_of(0x400), None);
        assert_eq!(button_of(0x04), Some(Button::Down));
        assert_eq!(button_of(0x02), Some(Button::Up));
    }
}
