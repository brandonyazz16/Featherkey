//! The clipboard, for text.

/// The text you copied last, here or anywhere else.
#[cfg(windows)]
pub fn get() -> Option<String> {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    let _open = Open::now()?;
    unsafe {
        let data = GetClipboardData(TEXT);
        if data.is_null() {
            return None;
        }
        let at = GlobalLock(data) as *const u16;
        if at.is_null() {
            return None;
        }
        let most = GlobalSize(data) / 2;
        let all = std::slice::from_raw_parts(at, most);
        let end = all.iter().position(|c| *c == 0).unwrap_or(most);
        let text = String::from_utf16_lossy(&all[..end]);
        GlobalUnlock(data);
        Some(text)
    }
}

/// Copies text. False if another program is using the clipboard.
#[cfg(windows)]
pub fn set(text: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{DataExchange::*, Memory::*},
    };
    let wide: Vec<u16> = text
        .replace("\r\n", "\n")
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .collect();
    let Some(_open) = Open::now() else { return false };
    unsafe {
        let data = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if data.is_null() {
            return false;
        }
        let to = GlobalLock(data) as *mut u16;
        if to.is_null() {
            GlobalFree(data);
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), to, wide.len());
        GlobalUnlock(data);
        EmptyClipboard();
        // from here on it belongs to Windows
        if SetClipboardData(TEXT, data).is_null() {
            GlobalFree(data);
            return false;
        }
        true
    }
}

/// Unicode text.
#[cfg(windows)]
const TEXT: u32 = 13;

/// The clipboard while it is open. Only one program can have it at a time.
#[cfg(windows)]
struct Open;

#[cfg(windows)]
impl Open {
    fn now() -> Option<Open> {
        use windows_sys::Win32::{System::DataExchange::OpenClipboard, UI::Input::KeyboardAndMouse::GetActiveWindow};
        for _ in 0..5 {
            if unsafe { OpenClipboard(GetActiveWindow()) } != 0 {
                return Some(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(4))
        }
        None
    }
}

#[cfg(windows)]
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::System::DataExchange::CloseClipboard();
        }
    }
}

// anywhere else it only works inside the game, for tests
#[cfg(not(windows))]
static KEPT: parking_lot::Mutex<Option<String>> = parking_lot::Mutex::new(None);

#[cfg(not(windows))]
pub fn get() -> Option<String> {
    KEPT.lock().clone()
}

#[cfg(not(windows))]
pub fn set(text: &str) -> bool {
    *KEPT.lock() = Some(text.into());
    true
}
