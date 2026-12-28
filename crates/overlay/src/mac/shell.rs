//! The event loop, message boxes and other services of macOS.

use super::window::main_thread;
use crate::app::{self, Event};
use anyhow::{Context, Result};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSApplicationActivationPolicy,
    NSEvent, NSEventModifierFlags, NSEventSubtype, NSEventType,
};
use objc2_foundation::{
    NSActivityOptions, NSPoint, NSProcessInfo, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer,
};
use std::{
    cell::{Cell, RefCell},
    ffi::{OsStr, c_void},
    fmt,
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
    process::Command,
    ptr::{self, NonNull},
    sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// Called first, before any window exists.
pub fn prepare() {
    let Ok(mtm) = main_thread() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    // Only an icon in the menu bar, and none in the Dock.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.finishLaunching();
    // Otherwise macOS slows down programs whose windows nobody uses. The Mac may still sleep.
    let reason = NSString::from_str("Follows a running match");
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &reason,
    );
    // It lasts until the program ends.
    std::mem::forget(activity);
}

/// Whether no other program holds `name`. This one then holds it until it ends.
pub fn first_instance(name: &str) -> Result<bool> {
    let folder = bo_core::folders::data().context("no home folder")?;
    fs::create_dir_all(&folder)?;
    let file = File::create(folder.join(format!("{name}.lock")))?;
    match file.try_lock() {
        Ok(()) => {
            // Closing the file would give it back.
            std::mem::forget(file);
            Ok(true)
        }
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(error).context("cannot look for another start"),
    }
}

/// Whether the overlay may read the memory of the game.
///
/// macOS may want a password before a program looks into another one. The game is therefore opened
/// as soon as it runs, and not in the middle of a match. The overlay goes on meanwhile.
pub fn allow_reading(allowed: bool) {
    static ALLOWED: AtomicBool = AtomicBool::new(false);
    static WATCH: Once = Once::new();
    if !ALLOWED.swap(allowed, Ordering::Relaxed) && allowed {
        bo_mem::ask_again();
    }
    if allowed {
        WATCH.call_once(|| {
            thread::spawn(|| {
                loop {
                    if ALLOWED.load(Ordering::Relaxed) && !bo_mem::open_game() {
                        eprintln!("macOS does not allow reading the game's memory");
                    }
                    thread::sleep(Duration::from_secs(1));
                }
            });
        });
    }
}

type EventHandler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[repr(C)]
struct EventKind {
    class: u32,
    kind: u32,
}

#[repr(C)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: EventHandler,
        count: usize,
        kinds: *const EventKind,
        data: *mut c_void,
        installed: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        key: u32,
        modifiers: u32,
        id: HotKeyId,
        target: *mut c_void,
        options: u32,
        registered: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(registered: *mut c_void) -> i32;
}

const fn code(text: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*text)
}

extern "C" fn hot_key(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 {
    app::handle(Event::SearchKey);
    0
}

/// The timer and the search key.
pub struct Main {
    timer: RefCell<Option<objc2::rc::Retained<NSTimer>>>,
    key: Cell<*mut c_void>,
}

/// Reaches the main thread from any other one.
#[derive(Clone, Copy)]
pub struct Waker(());

impl Waker {
    pub fn wake(self) {
        static WAITING: AtomicBool = AtomicBool::new(false);
        if !WAITING.swap(true, Ordering::AcqRel) {
            DispatchQueue::main().exec_async(|| {
                WAITING.store(false, Ordering::Release);
                app::handle(Event::Tick);
            });
        }
    }

    pub fn quit(self) {
        DispatchQueue::main().exec_async(quit);
    }
}

impl Main {
    pub fn new() -> Result<Self> {
        main_thread()?;
        let pressed = EventKind {
            class: code(b"keyb"),
            kind: 5,
        };
        // SAFETY: the handler stays valid for the whole process, and the kinds are copied.
        let result = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                hot_key,
                1,
                &pressed,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        anyhow::ensure!(result == 0, "cannot listen for keys ({result})");
        Ok(Self {
            timer: RefCell::new(None),
            key: Cell::new(ptr::null_mut()),
        })
    }

    pub fn waker(&self) -> Waker {
        Waker(())
    }

    /// Calls [`app::handle`] every so many milliseconds, instead of what was set before.
    pub fn set_timer(&self, milliseconds: u32) {
        let block = RcBlock::new(|_: NonNull<NSTimer>| app::handle(Event::Tick));
        let seconds = f64::from(milliseconds) / 1000.0;
        // SAFETY: the block runs on this thread. The constant belongs to the system.
        let timer = unsafe {
            let timer = NSTimer::timerWithTimeInterval_repeats_block(seconds, true, &block);
            // Also while a menu or a message box is open.
            NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
            timer
        };
        if let Some(old) = self.timer.replace(Some(timer)) {
            old.invalidate();
        }
    }

    /// Takes Ctrl+F from all other programs or gives it back. Returns whether that worked.
    pub fn search_key(&self, wanted: bool) -> bool {
        const F: u32 = 3;
        const CONTROL: u32 = 1 << 12;
        let id = HotKeyId {
            signature: code(b"BnOv"),
            id: 1,
        };
        // SAFETY: a registered key is given back once, and `key` outlives the call that fills it.
        unsafe {
            if !wanted {
                let key = self.key.replace(ptr::null_mut());
                return key.is_null() || UnregisterEventHotKey(key) == 0;
            }
            let mut key = ptr::null_mut();
            let target = GetApplicationEventTarget();
            let result = RegisterEventHotKey(F, CONTROL, id, target, 0, &mut key);
            self.key.set(key);
            result == 0
        }
    }
}

impl Drop for Main {
    fn drop(&mut self) {
        self.search_key(false);
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
    }
}

/// Handles events until [`quit`].
pub fn run() {
    if let Ok(mtm) = main_thread() {
        NSApplication::sharedApplication(mtm).run();
    }
}

pub fn quit() {
    let Ok(mtm) = main_thread() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    app.stop(None);
    // It only looks whether it should stop after an event.
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::new(0.0, 0.0),
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        NSEventSubtype::ApplicationActivated.0,
        0,
        0,
    );
    if let Some(event) = event {
        app.postEvent_atStart(&event, true);
    }
}

fn message(text: &str, buttons: &[&str], style: NSAlertStyle) -> Option<isize> {
    let mtm = main_thread().ok()?;
    let app = NSApplication::sharedApplication(mtm);
    #[expect(
        deprecated,
        reason = "the new way does not work for programs without a Dock icon"
    )]
    app.activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(style);
    alert.setMessageText(&NSString::from_str("Beneduce Overlay"));
    alert.setInformativeText(&NSString::from_str(text));
    for button in buttons {
        alert.addButtonWithTitle(&NSString::from_str(button));
    }
    Some(alert.runModal() - NSAlertFirstButtonReturn)
}

/// Shows an error.
pub fn alert(text: &str) {
    message(text, &["OK"], NSAlertStyle::Critical);
}

/// Asks a yes or no question. "No" is the default button.
pub fn ask(text: &str) -> bool {
    message(text, &["No", "Yes"], NSAlertStyle::Informational) == Some(1)
}

/// Opens a folder in Finder or a page in the browser.
pub fn open(target: impl AsRef<OsStr>) {
    if let Err(error) = Command::new("/usr/bin/open").arg(target).status() {
        eprintln!("cannot open: {error}");
    }
}

/// The history window is a program of its own inside this one.
pub fn open_companion() -> Result<()> {
    let own = std::env::current_exe()?;
    if let Some(app) = companion_app(&own).filter(|app| app.is_dir()) {
        // Brings the window to the front if it is already open.
        let status = Command::new("/usr/bin/open").arg(&app).status()?;
        anyhow::ensure!(status.success(), "cannot start {}", app.display());
        return Ok(());
    }
    // Started from the build folder.
    let program = own.with_file_name("beneduce-companion");
    Command::new(&program)
        .spawn()
        .with_context(|| format!("cannot start {}", program.display()))?;
    Ok(())
}

/// `Contents/Helpers/…` beside `Contents/MacOS/beneduce-overlay`.
fn companion_app(own: &Path) -> Option<PathBuf> {
    let contents = own.parent()?.parent()?;
    Some(contents.join("Helpers/Beneduce Companion.app"))
}

pub fn pictures_folder() -> Result<PathBuf> {
    let home = std::env::home_dir().context("no home folder")?;
    Ok(home.join("Pictures"))
}

/// Local date and time. As text it is `2026-12-22 23:27:00`.
pub struct Now {
    date: libc::tm,
    milliseconds: u32,
}

pub fn now() -> Now {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = since.as_secs().cast_signed();
    // SAFETY: both pointers refer to locals that outlive the call. All zeros are a valid date.
    let date = unsafe {
        let mut date = std::mem::zeroed();
        libc::localtime_r(&seconds, &mut date);
        date
    };
    Now {
        date,
        milliseconds: since.subsec_millis(),
    }
}

impl Now {
    /// Milliseconds since midnight.
    pub fn milliseconds(&self) -> u32 {
        let date = &self.date;
        let seconds = (date.tm_hour * 60 + date.tm_min) * 60 + date.tm_sec;
        seconds.cast_unsigned() * 1000 + self.milliseconds
    }
}

impl fmt::Display for Now {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let now = &self.date;
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            now.tm_year + 1900,
            now.tm_mon + 1,
            now.tm_mday,
            now.tm_hour,
            now.tm_min,
            now.tm_sec
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_looks_like_the_one_on_windows() {
        let now = now();
        let text = now.to_string();
        assert_eq!(text.len(), 19);
        assert!(text.as_str() > "2026-01-01 00:00:00" && now.milliseconds() < 86_400_000 + 1000);
    }

    #[test]
    fn finds_the_companion_inside_the_app() {
        let own = Path::new("/A/Beneduce Overlay.app/Contents/MacOS/beneduce-overlay");
        let app = "/A/Beneduce Overlay.app/Contents/Helpers/Beneduce Companion.app";
        assert_eq!(companion_app(own), Some(app.into()));
    }
}
