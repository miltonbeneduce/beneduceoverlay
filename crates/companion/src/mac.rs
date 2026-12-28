//! The few things this window asks of macOS itself.

use eframe::egui::FontData;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertStyle, NSApplicationActivationOptions, NSRunningApplication};
use objc2_foundation::NSString;
use std::{
    fs::{self, File, TryLockError},
    io::{Read, Write},
};

/// Where the menu of the overlay is.
pub const MENU: &str = "menu in the menu bar";

/// Brings the window of an earlier start to the front. Returns `false` if there is none.
pub fn show_running(_: &str) -> bool {
    let Some(folder) = bo_core::folders::data() else {
        return false;
    };
    let _ = fs::create_dir_all(&folder);
    // Not emptied when it is opened, because it holds the process id of the earlier start.
    let options = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(folder.join("Companion.lock"));
    let Ok(mut file) = options else {
        return false;
    };
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => {
            let mut id = String::new();
            let _ = file.read_to_string(&mut id);
            let running =
                id.trim().parse().ok().and_then(|id| {
                    NSRunningApplication::runningApplicationWithProcessIdentifier(id)
                });
            if let Some(running) = running {
                running.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
            }
            true
        }
        // Better two windows than none.
        Err(TryLockError::Error(_)) => false,
        Ok(()) => {
            let _ = file.set_len(0);
            let _ = write!(file, "{}", std::process::id());
            // Closing the file would give the lock back.
            std::mem::forget(file);
            false
        }
    }
}

/// Shows an error.
pub fn alert(text: &str) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Critical);
    alert.setMessageText(&NSString::from_str("Beneduce Overlay"));
    alert.setInformativeText(&NSString::from_str(text));
    alert.runModal();
}

/// Selawik by Microsoft, whose letters are as wide as those of Windows' own font: normal and bold.
pub fn fonts() -> [Option<FontData>; 2] {
    let files: [&[u8]; 2] = [
        include_bytes!("../../../assets/selawik/selawk.ttf"),
        include_bytes!("../../../assets/selawik/selawkb.ttf"),
    ];
    files.map(|file| Some(FontData::from_static(file)))
}
