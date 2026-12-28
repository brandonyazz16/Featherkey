//! The Windows key does nothing while it is blocked, works again after that, and other keys are never touched. Only
//! runs on Windows.
#![cfg(windows)]
use featherkey::input::{block_win, blocked};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

fn press(k: u8) -> bool {
    unsafe {
        keybd_event(k, 0, 0, 0);
        std::thread::sleep(std::time::Duration::from_millis(80));
        let down = GetAsyncKeyState(k as i32) as u16 & 0x8000 != 0;
        keybd_event(k, 0, KEYEVENTF_KEYUP, 0);
        std::thread::sleep(std::time::Duration::from_millis(80));
        down
    }
}

#[test]
fn windows_key_is_blocked() {
    let wait = || std::thread::sleep(std::time::Duration::from_millis(400));
    let seen = press(0x87);
    println!("keys can be pressed here: {seen}");
    assert!(seen);
    block_win(true);
    wait();
    assert!(!press(0x5B), "left");
    assert!(!press(0x5C), "right");
    assert_eq!(blocked(), 2);
    assert!(press(0x87), "other keys go through");
    block_win(false);
    wait();
    assert!(press(0x5B), "works again");
    assert_eq!(blocked(), 2);
}
