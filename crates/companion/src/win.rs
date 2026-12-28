//! The few things this window asks of Windows itself.

use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{
            FindWindowW, IsIconic, MB_ICONERROR, MB_OK, MessageBoxW, SW_RESTORE,
            SetForegroundWindow, ShowWindow,
        },
    },
    core::{HSTRING, w},
};

/// Where the menu of the overlay is.
pub const MENU: &str = "tray menu";

/// Brings the window of an earlier start to the front. Returns `false` if there is none.
pub fn show_running(title: &str) -> bool {
    // SAFETY: all strings are valid and null-terminated; the handle stays open until the end.
    unsafe {
        let mutex = CreateMutexW(None, false, w!("BeneduceOverlay.Companion"));
        if mutex.is_err() || GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        if let Ok(hwnd) = FindWindowW(None, &HSTRING::from(title)) {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
        true
    }
}

/// Shows an error.
pub fn alert(text: &str) {
    // SAFETY: both strings are valid and null-terminated.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("Beneduce Overlay"),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Windows' own font, normal and bold: the file, and which font inside it.
pub fn fonts() -> [(String, u32); 2] {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    ["segoeui.ttf", "segoeuib.ttf"].map(|file| (format!("{windows}\\Fonts\\{file}"), 0))
}
