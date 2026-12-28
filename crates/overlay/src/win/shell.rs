//! The message loop, message boxes and other services of Windows.

use super::tray::WM_TRAY;
use crate::app::{self, Event};
use anyhow::{Context, Result};
use std::{ffi::OsStr, fmt, path::PathBuf, sync::OnceLock};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            Com::CoTaskMemFree, LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime,
            Threading::CreateMutexW,
        },
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::Ime::ImmDisableIME,
            Input::KeyboardAndMouse::{
                MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
            },
            Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, IDC_HAND, IDYES,
                LoadCursorW, MA_NOACTIVATE, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONQUESTION, MB_OK,
                MB_SETFOREGROUND, MB_YESNO, MSG, MessageBoxW, PostMessageW, PostQuitMessage,
                RegisterClassW, RegisterWindowMessageW, SW_SHOWNORMAL, SetTimer, TranslateMessage,
                WINDOW_EX_STYLE, WM_APP, WM_CHAR, WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
                WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_POPUP,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

pub const CLASS: PCWSTR = w!("BeneduceOverlay");
const WM_UPDATE: u32 = WM_APP + 2;
const WM_QUIT_REPLAY: u32 = WM_APP + 3;
const TICK: usize = 1;
const SEARCH_KEY: i32 = 1;

/// Called first, before any window exists.
pub fn prepare() {
    // SAFETY: no arguments that could be invalid.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Otherwise typing into the card search opens helper windows for other scripts.
        let _ = ImmDisableIME(u32::MAX);
    }
}

/// Whether no other program holds `name`. This one then holds it until it ends.
pub fn first_instance(name: &str) -> Result<bool> {
    // SAFETY: the name is null-terminated. The handle is never closed on purpose. The second call
    // reads the error set by the first.
    unsafe {
        CreateMutexW(
            None,
            false,
            &HSTRING::from(format!("BeneduceOverlay.{name}")),
        )?;
        Ok(GetLastError() != ERROR_ALREADY_EXISTS)
    }
}

/// Windows needs no permission to read the memory of the user's own programs.
pub fn allow_reading(_: bool) {}

/// A window that is never shown. It owns the tray icon and receives messages.
pub struct Main(pub HWND);

/// Reaches the window thread from any other one.
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Waker {
    pub fn wake(self) {
        self.post(WM_UPDATE);
    }

    pub fn quit(self) {
        self.post(WM_QUIT_REPLAY);
    }

    fn post(self, message: u32) {
        let hwnd = HWND(self.0 as *mut _);
        // SAFETY: posting to a closed window fails harmlessly.
        let _ = unsafe { PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)) };
    }
}

impl Main {
    pub fn new() -> Result<Self> {
        // SAFETY: the class name and window procedure stay valid for the whole process.
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: CLASS,
                // Only panels that can be clicked ever show it.
                hCursor: LoadCursorW(None, IDC_HAND)?,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows::core::Error::from_thread()).context("cannot register window");
            }
            Ok(Self(CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS,
                w!("Beneduce Overlay"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )?))
        }
    }

    pub fn waker(&self) -> Waker {
        Waker(self.0.0 as isize)
    }

    /// Calls [`app::handle`] every so many milliseconds, instead of what was set before.
    pub fn set_timer(&self, milliseconds: u32) {
        // SAFETY: replaces this window's own timer.
        unsafe { SetTimer(Some(self.0), TICK, milliseconds, None) };
    }

    /// Takes Ctrl+F from all other programs or gives it back. Returns whether that worked.
    pub fn search_key(&self, wanted: bool) -> bool {
        // SAFETY: the window belongs to this thread and outlives the registration.
        unsafe {
            if wanted {
                let keys = MOD_CONTROL | MOD_NOREPEAT;
                RegisterHotKey(Some(self.0), SEARCH_KEY, keys, u32::from(b'F')).is_ok()
            } else {
                UnregisterHotKey(Some(self.0), SEARCH_KEY).is_ok()
            }
        }
    }
}

/// Handles events until [`quit`].
pub fn run() {
    let mut message = MSG::default();
    // SAFETY: standard message loop; `message` outlives every call.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

pub fn quit() {
    // SAFETY: ends this thread's message loop.
    unsafe { PostQuitMessage(0) };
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

/// Asks a yes or no question. "No" is the default button.
pub fn ask(text: &str) -> bool {
    // SAFETY: both strings are valid and null-terminated.
    let answer = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("Beneduce Overlay"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    };
    answer == IDYES
}

/// Opens a folder in Explorer or a page in the browser.
pub fn open(target: impl AsRef<OsStr>) {
    // SAFETY: all strings are valid and null-terminated.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target.as_ref()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

/// The history window is a program of its own beside this one.
pub fn open_companion() -> Result<()> {
    let program = std::env::current_exe()?.with_file_name("beneduce-companion.exe");
    std::process::Command::new(&program)
        .spawn()
        .with_context(|| format!("cannot start {}", program.display()))?;
    Ok(())
}

/// Where Windows keeps this user's pictures, which may be in OneDrive.
pub fn pictures_folder() -> Result<PathBuf> {
    // SAFETY: the returned string is copied and then freed once.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None)?;
        let folder = path.to_string();
        CoTaskMemFree(Some(path.0.cast_const().cast()));
        Ok(folder?.into())
    }
}

/// Local date and time. As text it is `2026-12-22 23:27:00`.
pub struct Now(windows::Win32::Foundation::SYSTEMTIME);

pub fn now() -> Now {
    // SAFETY: no arguments.
    Now(unsafe { GetLocalTime() })
}

impl Now {
    /// Milliseconds since midnight.
    pub fn milliseconds(&self) -> u32 {
        let [hour, minute, second, rest] = [
            self.0.wHour,
            self.0.wMinute,
            self.0.wSecond,
            self.0.wMilliseconds,
        ]
        .map(u32::from);
        ((hour * 60 + minute) * 60 + second) * 1000 + rest
    }
}

impl fmt::Display for Now {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let now = &self.0;
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
        )
    }
}

/// Sent by Explorer when the taskbar is created again.
fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: the name is a valid null-terminated string.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

/// Mouse position in a message, relative to the window.
fn position(l: LPARAM) -> (i32, i32) {
    let [x, y] = [l.0, l.0 >> 16].map(|value| i32::from(value as i16));
    (x, y)
}

extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_TIMER | WM_UPDATE => app::handle(Event::Tick),
        WM_TRAY if matches!(l.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU) => {
            app::handle(Event::Menu);
        }
        WM_MOUSEMOVE => app::handle(Event::MouseMoved(hwnd, position(l))),
        WM_MOUSELEAVE => app::handle(Event::MouseLeft(hwnd)),
        // The press decides, so dropping a dragged card on the panel does nothing.
        WM_LBUTTONDOWN => app::handle(Event::Clicked(hwnd, position(l))),
        WM_MOUSEWHEEL => {
            let down = ((w.0 >> 16) as u16 as i16) < 0;
            app::handle(Event::Turned(hwnd, down));
        }
        WM_CHAR => {
            // Letters outside the basic plane come in two parts, and no card needs them.
            if let Some(letter) = char::from_u32(w.0 as u32) {
                app::handle(Event::Typed(hwnd, letter));
            }
        }
        WM_HOTKEY => app::handle(Event::SearchKey),
        // The game keeps the focus.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_QUIT_REPLAY => quit(),
        WM_DESTROY => {
            // Panels share this procedure, and only the main window ends the program.
            if app::is_main(hwnd) {
                quit();
            }
        }
        _ if message == taskbar_created() => app::restore_tray(),
        // SAFETY: passes the unchanged arguments on.
        _ => return unsafe { DefWindowProcW(hwnd, message, w, l) },
    }
    LRESULT(0)
}
