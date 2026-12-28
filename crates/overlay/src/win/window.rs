//! The click-through panel window, and finding the game window it follows.

use super::shell::CLASS;
use crate::canvas::Bitmap;
use anyhow::Result;
use bo_core::layout::Rect;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, ClientToScreen},
        UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, FindWindowW, GetClientRect, GetCursorPos,
            GetForegroundWindow, GetSystemMetrics, HWND_TOPMOST, IsIconic, SM_CXSCREEN,
            SM_CYSCREEN, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
            SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos, ShowWindow, ULW_ALPHA,
            UpdateLayeredWindow, WINDOW_EX_STYLE, WS_EX_LAYERED, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::w,
};

pub type PanelId = HWND;
pub type GameId = HWND;

/// A small always-on-top window that never takes the focus from the game.
pub struct Panel {
    hwnd: HWND,
    position: Option<Rect>,
    visible: bool,
}

impl Panel {
    /// Without `clickable`, every click goes through to the game.
    pub fn new(clickable: bool) -> Result<Self> {
        let through = if clickable {
            WINDOW_EX_STYLE(0)
        } else {
            WS_EX_TRANSPARENT
        };
        // SAFETY: `Main::new` registered the class before.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | through | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                CLASS,
                w!("Beneduce Overlay panel"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )?
        };
        Ok(Self {
            hwnd,
            position: None,
            visible: false,
        })
    }

    pub fn is(&self, id: PanelId) -> bool {
        self.hwnd == id
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Whether typed text goes to this panel.
    pub fn has_focus(&self) -> bool {
        // SAFETY: no arguments.
        self.visible && unsafe { GetForegroundWindow() } == self.hwnd
    }

    pub fn take_focus(&self) {
        focus(self.hwnd);
    }

    /// Shows the panel at `position`. Pass a bitmap only when the content changed.
    pub fn show(&mut self, position: Rect, content: Option<&Bitmap>) -> Result<()> {
        if let Some(bitmap) = content {
            let origin = POINT {
                x: position.x,
                y: position.y,
            };
            let size = SIZE {
                cx: bitmap.width,
                cy: bitmap.height,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            // SAFETY: every pointer refers to a local that outlives the call.
            unsafe {
                UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    Some(&origin),
                    Some(&size),
                    Some(bitmap.dc),
                    Some(&POINT { x: 0, y: 0 }),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )?;
            }
        } else if self.position != Some(position) {
            // UpdateLayeredWindow refuses to only move a window.
            // SAFETY: the window belongs to this thread.
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    None,
                    position.x,
                    position.y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                )?;
            }
        }
        self.position = Some(position);
        if !self.visible {
            // SAFETY: the window belongs to this thread.
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )?;
            }
            self.visible = true;
        }
        Ok(())
    }

    pub fn hide(&mut self) {
        if self.visible {
            // SAFETY: the window belongs to this thread.
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        // SAFETY: the window belongs to this thread and is destroyed once.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameWindow {
    pub id: GameId,
    pub area: Rect,
    pub foreground: bool,
}

pub enum GameState {
    Closed,
    Minimized,
    Open(GameWindow),
}

/// Looks the game up by its window only. The game process itself is not opened.
pub fn find_game() -> GameState {
    // SAFETY: only queries window state; an invalid handle makes the calls fail harmlessly.
    unsafe {
        let Ok(hwnd) = FindWindowW(w!("UnityWndClass"), w!("Hearthstone")) else {
            return GameState::Closed;
        };
        let (mut client, mut origin) = (RECT::default(), POINT::default());
        if IsIconic(hwnd).as_bool()
            || GetClientRect(hwnd, &mut client).is_err()
            || !ClientToScreen(hwnd, &mut origin).as_bool()
            || client.bottom == 0
        {
            return GameState::Minimized;
        }
        GameState::Open(GameWindow {
            id: hwnd,
            area: Rect {
                x: origin.x,
                y: origin.y,
                width: client.right,
                height: client.bottom,
            },
            foreground: GetForegroundWindow() == hwnd,
        })
    }
}

/// Lets the user type into this window.
pub fn focus(hwnd: HWND) {
    // SAFETY: Windows refuses harmlessly if the window is gone or the user is busy elsewhere.
    let _ = unsafe { SetForegroundWindow(hwnd) };
}

/// Asks for one message when the mouse leaves this panel.
pub fn report_leaving(panel: PanelId) {
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: panel,
        dwHoverTime: 0,
    };
    // SAFETY: `track` is fully initialised and outlives the call.
    let _ = unsafe { TrackMouseEvent(&mut track) };
}

/// Where the mouse is on the screen.
pub fn mouse() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: `point` outlives the call.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

/// Stands in for the game window during a replay.
pub fn primary_screen() -> GameWindow {
    // SAFETY: no arguments that could be invalid.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    GameWindow {
        id: GameId::default(),
        area: Rect {
            x: 0,
            y: 0,
            width,
            height,
        },
        foreground: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    #[test]
    fn a_panel_moves_without_being_drawn_again() {
        let _main = crate::os::shell::Main::new().unwrap();
        let mut panel = Panel::new(false).unwrap();
        let bitmap = Bitmap::new(30, 20).unwrap();
        let at = |x, y| Rect {
            x,
            y,
            width: 30,
            height: 20,
        };
        panel.show(at(10, 10), Some(&bitmap)).unwrap();
        panel.show(at(50, 70), None).unwrap();
        let mut rect = RECT::default();
        // SAFETY: the window exists and `rect` outlives the call.
        unsafe { GetWindowRect(panel.hwnd, &mut rect).unwrap() };
        assert_eq!(
            (rect.left, rect.top, rect.right, rect.bottom),
            (50, 70, 80, 90)
        );
    }
}
