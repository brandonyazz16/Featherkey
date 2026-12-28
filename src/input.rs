//! Play keys, read straight from Windows on their own thread and stamped the moment they arrive. A slow frame can't
//! delay them.
use crossbeam_channel::{unbounded, Receiver, Sender};
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub at: Instant,
    pub code: u16,
    pub down: bool,
}

/// Physical keys, named like the site names them so saved settings carry over. The number is the keyboard's own scan
/// code.
pub const KEYS: &[(&str, u16)] = &[
    ("Escape", 1),
    ("Digit1", 2),
    ("Digit2", 3),
    ("Digit3", 4),
    ("Digit4", 5),
    ("Digit5", 6),
    ("Digit6", 7),
    ("Digit7", 8),
    ("Digit8", 9),
    ("Digit9", 10),
    ("Digit0", 11),
    ("Minus", 12),
    ("Equal", 13),
    ("Backspace", 14),
    ("Tab", 15),
    ("KeyQ", 16),
    ("KeyW", 17),
    ("KeyE", 18),
    ("KeyR", 19),
    ("KeyT", 20),
    ("KeyY", 21),
    ("KeyU", 22),
    ("KeyI", 23),
    ("KeyO", 24),
    ("KeyP", 25),
    ("BracketLeft", 26),
    ("BracketRight", 27),
    ("Enter", 28),
    ("ControlLeft", 29),
    ("KeyA", 30),
    ("KeyS", 31),
    ("KeyD", 32),
    ("KeyF", 33),
    ("KeyG", 34),
    ("KeyH", 35),
    ("KeyJ", 36),
    ("KeyK", 37),
    ("KeyL", 38),
    ("Semicolon", 39),
    ("Quote", 40),
    ("Backquote", 41),
    ("ShiftLeft", 42),
    ("Backslash", 43),
    ("KeyZ", 44),
    ("KeyX", 45),
    ("KeyC", 46),
    ("KeyV", 47),
    ("KeyB", 48),
    ("KeyN", 49),
    ("KeyM", 50),
    ("Comma", 51),
    ("Period", 52),
    ("Slash", 53),
    ("ShiftRight", 54),
    ("NumpadMultiply", 55),
    ("AltLeft", 56),
    ("Space", 57),
    ("CapsLock", 58),
    ("F1", 59),
    ("F2", 60),
    ("F3", 61),
    ("F4", 62),
    ("F5", 63),
    ("F6", 64),
    ("F7", 65),
    ("F8", 66),
    ("F9", 67),
    ("F10", 68),
    ("Numpad7", 71),
    ("Numpad8", 72),
    ("Numpad9", 73),
    ("NumpadSubtract", 74),
    ("Numpad4", 75),
    ("Numpad5", 76),
    ("Numpad6", 77),
    ("NumpadAdd", 78),
    ("Numpad1", 79),
    ("Numpad2", 80),
    ("Numpad3", 81),
    ("Numpad0", 82),
    ("NumpadDecimal", 83),
    ("F11", 87),
    ("F12", 88),
    ("NumpadEnter", 0x11c),
    ("ControlRight", 0x11d),
    ("NumpadDivide", 0x135),
    ("AltRight", 0x138),
    ("Home", 0x147),
    ("ArrowUp", 0x148),
    ("PageUp", 0x149),
    ("ArrowLeft", 0x14b),
    ("ArrowRight", 0x14d),
    ("End", 0x14f),
    ("ArrowDown", 0x150),
    ("PageDown", 0x151),
    ("Insert", 0x152),
    ("Delete", 0x153),
];

pub fn code_of(name: &str) -> u16 {
    KEYS.iter().find(|k| k.0 == name).map_or(0, |k| k.1)
}

pub fn name_of(code: u16) -> &'static str {
    KEYS.iter().find(|k| k.1 == code).map_or("", |k| k.0)
}

/// How a key reads on screen.
pub fn label(name: &str) -> String {
    let n = name.trim_start_matches("Key").trim_start_matches("Digit");
    match n {
        "Semicolon" => ";",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Quote" => "'",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "Minus" => "-",
        "Equal" => "=",
        "Backquote" => "`",
        _ => n,
    }
    .to_string()
}

pub struct Input {
    pub keys: Receiver<Key>,
    #[allow(dead_code)]
    pub send: Sender<Key>,
    pub raw: bool,
}

impl Input {
    pub fn new() -> Input {
        let (send, keys) = unbounded();
        let raw = cfg!(windows);
        #[cfg(windows)]
        {
            let s = send.clone();
            std::thread::Builder::new()
                .name("keys".into())
                .spawn(move || unsafe { win::listen(s) })
                .ok();
        }
        Input { keys, send, raw }
    }
}

/// Keeps the Windows key from doing anything, for as long as it is on. Nothing is installed until it is used.
pub fn block_win(_on: bool) {
    #[cfg(windows)]
    win::block(_on)
}

/// How many presses of the Windows key were kept back.
#[cfg(windows)]
pub fn blocked() -> u32 {
    win::KEPT.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows_sys::Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{Input::*, WindowsAndMessaging::*},
    };
    static mut SEND: Option<Sender<Key>> = None;
    unsafe extern "system" fn heard(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
        if m == WM_INPUT {
            let at = Instant::now();
            let mut r: RAWINPUT = std::mem::zeroed();
            let mut n = std::mem::size_of::<RAWINPUT>() as u32;
            if GetRawInputData(
                b as HRAWINPUT,
                RID_INPUT,
                &mut r as *mut _ as *mut _,
                &mut n,
                std::mem::size_of::<RAWINPUTHEADER>() as u32,
            ) != u32::MAX
                && r.header.dwType == RIM_TYPEKEYBOARD
            {
                let k = r.data.keyboard;
                let flags = k.Flags as u32;
                if k.MakeCode != 0 && k.VKey != 255 {
                    let code = (k.MakeCode & 0x7f) | if flags & 2 != 0 { 0x100 } else { 0 };
                    #[allow(static_mut_refs)]
                    if let Some(s) = &SEND {
                        let _ = s.send(Key {
                            at,
                            code,
                            down: flags & 1 == 0,
                        });
                    }
                }
            }
        }
        DefWindowProcW(w, m, a, b)
    }
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
    static BLOCK: AtomicBool = AtomicBool::new(false);
    static BORN: AtomicBool = AtomicBool::new(false);
    static DOWN: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
    pub static KEPT: AtomicU32 = AtomicU32::new(0);

    pub fn block(on: bool) {
        if BLOCK.swap(on, Relaxed) != on && on && !BORN.swap(true, Relaxed) {
            std::thread::Builder::new()
                .name("windows key".into())
                .spawn(|| unsafe { guard() })
                .ok();
        }
    }

    unsafe extern "system" fn gate(n: i32, a: WPARAM, b: LPARAM) -> LRESULT {
        if n == HC_ACTION as i32 {
            let k = (*(b as *const KBDLLHOOKSTRUCT)).vkCode;
            if k == 0x5B || k == 0x5C {
                // left and right Windows key
                let i = (k - 0x5B) as usize;
                if a as u32 == WM_KEYUP || a as u32 == WM_SYSKEYUP {
                    if DOWN[i].swap(false, Relaxed) {
                        return 1;
                    }
                } else if BLOCK.load(Relaxed) {
                    if !DOWN[i].swap(true, Relaxed) {
                        KEPT.fetch_add(1, Relaxed);
                    }
                    return 1;
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), n, a, b)
    }

    /// Listens in only while blocking is on, and lets go of the keyboard after that.
    unsafe fn guard() {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let mut hook: HHOOK = std::ptr::null_mut();
        let mut m: MSG = std::mem::zeroed();
        SetTimer(std::ptr::null_mut(), 0, 30, None);
        loop {
            let on = BLOCK.load(Relaxed);
            if on && hook.is_null() {
                hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(gate), GetModuleHandleW(std::ptr::null()), 0)
            } else if !on && !hook.is_null() && !DOWN[0].load(Relaxed) && !DOWN[1].load(Relaxed) {
                UnhookWindowsHookEx(hook);
                hook = std::ptr::null_mut()
            }
            if GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) <= 0 {
                return;
            }
            DispatchMessageW(&m);
        }
    }

    pub unsafe fn listen(s: Sender<Key>) {
        SEND = Some(s);
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let class: Vec<u16> = "FeatherkeyKeys\0".encode_utf16().collect();
        let inst = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(heard);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let w = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        );
        if w.is_null() {
            return;
        }
        // No RIDEV_INPUTSINK on purpose: Windows then only sends keys while Featherkey is the active window.
        let d = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 6,
            dwFlags: 0,
            hwndTarget: w,
        };
        RegisterRawInputDevices(&d, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    }
}
