//! Tray icon and its menu.

use anyhow::Result;
use bo_core::settings::Settings;
use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::{CreateBitmap, DeleteObject},
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
                NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu,
                GetCursorPos, HICON, ICONINFO, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING,
                SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
                WM_APP,
            },
        },
    },
    core::{HSTRING, w},
};

pub const WM_TRAY: u32 = WM_APP + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    ToggleTurn,
    ToggleApm,
    ToggleBackground,
    OpenSettings,
    Quit,
}

const COMMANDS: [Command; 5] = [
    Command::ToggleTurn,
    Command::ToggleApm,
    Command::ToggleBackground,
    Command::OpenSettings,
    Command::Quit,
];

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
}

impl Tray {
    pub fn new(hwnd: HWND, accent: [f32; 3]) -> Result<Self> {
        let tray = Self {
            hwnd,
            icon: draw_icon(accent)?,
        };
        tray.add();
        Ok(tray)
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            ..Default::default()
        }
    }

    /// Also called when Explorer restarts and forgets its icons.
    pub fn add(&self) {
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = self.icon;
        copy(&mut data.szTip, "BeneduceOverlay");
        // SAFETY: `data` is fully initialised.
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    }

    pub fn notify(&self, message: &str) {
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        copy(&mut data.szInfoTitle, "BeneduceOverlay");
        copy(&mut data.szInfo, message);
        // SAFETY: `data` is fully initialised.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: removes the icon added in `new` and frees its handle once.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}

/// Shows the menu and waits for a choice. Runs a nested message loop.
pub fn menu(hwnd: HWND, settings: &Settings, status: &str) -> Result<Option<Command>> {
    // SAFETY: the menu is created, used and destroyed here on the window's own thread.
    unsafe {
        let menu = CreatePopupMenu()?;
        AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(status))?;
        AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
        for (index, command) in COMMANDS.into_iter().enumerate() {
            let (label, checked) = match command {
                Command::ToggleTurn => (w!("Turn counter"), settings.panels.turn),
                Command::ToggleApm => (w!("Actions per minute"), settings.panels.apm),
                Command::ToggleBackground => (
                    w!("Hide when Hearthstone is in the background"),
                    settings.hide_in_background,
                ),
                Command::OpenSettings => (w!("Open settings folder"), false),
                Command::Quit => (w!("Quit"), false),
            };
            if command == Command::OpenSettings {
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
            }
            let check = if checked { MF_CHECKED } else { MF_STRING };
            AppendMenuW(menu, MF_STRING | check, index + 1, label)?;
        }
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor)?;
        // Without this the menu would stay open after clicking elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            cursor.x,
            cursor.y,
            None,
            hwnd,
            None,
        );
        DestroyMenu(menu)?;
        Ok(usize::try_from(choice.0 - 1)
            .ok()
            .and_then(|index| COMMANDS.get(index).copied()))
    }
}

fn copy(target: &mut [u16], text: &str) {
    let limit = target.len() - 1;
    for (slot, unit) in target[..limit].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
}

/// A dark disc with an accent ring.
fn draw_icon(accent: [f32; 3]) -> Result<HICON> {
    const SIZE: i32 = 32;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
            let distance = dx.hypot(dy);
            let alpha = (15.5 - distance).clamp(0.0, 1.0);
            let ring = (distance - 9.5)
                .clamp(0.0, 1.0)
                .max(4.5 - distance)
                .clamp(0.0, 1.0);
            let [r, g, b] = accent.map(|c| ((0.08 + (c - 0.08) * ring) * 255.0) as u8);
            pixels.extend([b, g, r, (alpha * 255.0) as u8]);
        }
    }
    let mask = [0u8; (SIZE * SIZE / 8) as usize];
    // SAFETY: both buffers match the given sizes; the bitmaps are freed after the icon copied them.
    unsafe {
        let color = CreateBitmap(SIZE, SIZE, 1, 32, Some(pixels.as_ptr().cast()));
        let mask = CreateBitmap(SIZE, SIZE, 1, 1, Some(mask.as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        Ok(icon?)
    }
}
