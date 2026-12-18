use std::mem::size_of;

use pet_platform::SystemInput;
use windows::Win32::Foundation::POINT;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO, VK_CONTROL, VK_LBUTTON, VK_MBUTTON,
    VK_RBUTTON, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos};

pub struct WinSystemInput;

impl SystemInput for WinSystemInput {
    fn cursor_pos(&self) -> (i32, i32) {
        let mut pt = POINT::default();
        unsafe {
            if GetCursorPos(&mut pt).is_ok() {
                return (pt.x, pt.y);
            }
        }
        (0, 0)
    }

    fn idle_seconds(&self) -> f32 {
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        unsafe {
            if GetLastInputInfo(&mut info).as_bool() {
                let elapsed_ms = GetTickCount().wrapping_sub(info.dwTime);
                return elapsed_ms as f32 / 1000.0;
            }
        }
        0.0
    }

    fn is_laser_hotkey_down(&self) -> bool {
        unsafe {
            let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let l_key = (GetAsyncKeyState(0x4C) as u16 & 0x8000) != 0;
            ctrl && shift && l_key
        }
    }

    fn any_mouse_button_down(&self) -> bool {
        unsafe {
            [VK_LBUTTON.0, VK_RBUTTON.0, VK_MBUTTON.0]
                .iter()
                .any(|&vk| (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0)
        }
    }

    fn nudge_cursor(&self, x: i32, y: i32) {
        unsafe {
            let _ = SetCursorPos(x, y);
        }
    }
}
