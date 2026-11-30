use windows_sys::Win32::System::DataExchange::{
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, RegisterClipboardFormatW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

/// Explorer file copies.
const CF_HDROP: u32 = 15;
const VK_V: u16 = 0x56;

/// Formats that password managers and other privacy-aware apps add to say
/// "don't record this" (Microsoft's documented convention + the older Ditto one).
const PRIVATE_FORMATS: [&str; 2] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "Clipboard Viewer Ignore",
];

pub fn change_count() -> i64 {
    unsafe { GetClipboardSequenceNumber() as i64 }
}

fn registered_format(name: &str) -> u32 {
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
}

pub fn should_ignore() -> bool {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP) != 0 {
            return true;
        }
        PRIVATE_FORMATS.iter().any(|name| {
            let format = registered_format(name);
            format != 0 && IsClipboardFormatAvailable(format) != 0
        })
    }
}

fn key(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

pub fn send_paste_keystroke() -> Result<(), String> {
    let inputs = [
        key(VK_CONTROL, false),
        key(VK_V, false),
        key(VK_V, true),
        key(VK_CONTROL, true),
    ];
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("Windows blocked the simulated Ctrl+V".into())
    }
}

/// Windows needs no extra permission to send keystrokes.
pub fn accessibility_trusted(_prompt: bool) -> bool {
    true
}

pub fn remember_foreground() -> Option<isize> {
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_null()).then_some(hwnd as isize)
}

pub fn restore_foreground(handle: Option<isize>) {
    if let Some(hwnd) = handle {
        unsafe {
            SetForegroundWindow(hwnd as _);
        }
    }
}
