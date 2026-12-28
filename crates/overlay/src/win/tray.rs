//! The tray icon, and showing its menu.

use super::shell::Main;
use crate::tray::{Command, Item};
use anyhow::Result;
use bo_core::logo;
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
                GetCursorPos, GetSystemMetrics, HICON, HMENU, ICONINFO, MF_CHECKED, MF_GRAYED,
                MF_POPUP, MF_SEPARATOR, MF_STRING, SM_CXSMICON, SetForegroundWindow, TPM_NONOTIFY,
                TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP,
            },
        },
    },
    core::HSTRING,
};

pub const WM_TRAY: u32 = WM_APP + 1;

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
}

impl Tray {
    pub fn new(main: &Main, accent: [f32; 3]) -> Result<Self> {
        let tray = Self {
            hwnd: main.0,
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
        copy(&mut data.szTip, "Beneduce Overlay");
        // SAFETY: `data` is fully initialised.
        let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    }

    /// The window the menu belongs to.
    pub fn place(&self) -> HWND {
        self.hwnd
    }

    pub fn notify(&self, message: &str) {
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        copy(&mut data.szInfoTitle, "Beneduce Overlay");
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

/// Builds menus and remembers which command each item stands for.
#[derive(Default)]
struct Builder(Vec<Command>);

impl Builder {
    fn fill(&mut self, menu: HMENU, items: &[Item]) -> Result<()> {
        for item in items {
            // SAFETY: the menus are valid, and the labels outlive the calls, which copy them. A
            // submenu belongs to its parent and is destroyed with it.
            unsafe {
                match item {
                    Item::Note(text) => {
                        AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(text))?;
                    }
                    Item::Line => AppendMenuW(menu, MF_SEPARATOR, 0, None)?,
                    Item::Action {
                        label,
                        checked,
                        command,
                    } => {
                        self.0.push(*command);
                        let check = if *checked { MF_CHECKED } else { MF_STRING };
                        AppendMenuW(menu, check, self.0.len(), &HSTRING::from(label))?;
                    }
                    Item::Submenu(label, items) => {
                        let inner = CreatePopupMenu()?;
                        AppendMenuW(menu, MF_POPUP, inner.0 as usize, &HSTRING::from(label))?;
                        self.fill(inner, items)?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// Shows the menu and waits for a choice. Runs a nested message loop.
pub fn menu(hwnd: HWND, items: &[Item]) -> Result<Option<Command>> {
    // SAFETY: the menu is created, used and destroyed here on the window's own thread.
    unsafe {
        let menu = CreatePopupMenu()?;
        let mut builder = Builder::default();
        let filled = builder.fill(menu, items);
        let mut cursor = POINT::default();
        if filled.is_err() || GetCursorPos(&mut cursor).is_err() {
            DestroyMenu(menu)?;
            return filled.map(|()| None);
        }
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
            .and_then(|index| builder.0.get(index).copied()))
    }
}

fn copy(target: &mut [u16], text: &str) {
    let limit = target.len() - 1;
    for (slot, unit) in target[..limit].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
}

/// The sign of this program at exactly the size the tray shows.
fn draw_icon(accent: [f32; 3]) -> Result<HICON> {
    // SAFETY: only asks for a number.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 256);
    let pixels = logo::draw(size as usize, accent);
    let pixels: Vec<u8> = pixels
        .iter()
        .flat_map(|&[r, g, b, a]| [b, g, r, a])
        .collect();
    // One bit per pixel, in rows of whole 16-bit words. The alpha above decides instead.
    let mask = vec![0u8; (size as usize).div_ceil(16) * 2 * size as usize];
    // SAFETY: both buffers match the given sizes; the bitmaps are freed after the icon copied them.
    unsafe {
        let color = CreateBitmap(size, size, 1, 32, Some(pixels.as_ptr().cast()));
        let mask = CreateBitmap(size, size, 1, 1, Some(mask.as_ptr().cast()));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_accepts_the_icon() {
        let icon = draw_icon([0.9, 0.6, 0.2]).unwrap();
        // SAFETY: the icon was just created and is freed once.
        unsafe { DestroyIcon(icon).unwrap() };
    }
}
