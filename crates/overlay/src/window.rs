//! The click-through panel window, and finding the game window it follows.

use crate::canvas::Bitmap;
use anyhow::Result;
use bo_core::layout::Rect;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, ClientToScreen},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, FindWindowW, GetClientRect, GetCursorPos,
            GetForegroundWindow, GetSystemMetrics, HWND_TOPMOST, IsIconic, SM_CXSCREEN,
            SM_CYSCREEN, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
            SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WINDOW_EX_STYLE,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
            WS_POPUP,
        },
    },
    core::{PCWSTR, w},
};

/// A small always-on-top window that never takes the focus from the game.
pub struct Panel {
    hwnd: HWND,
    position: Option<Rect>,
    visible: bool,
}

impl Panel {
    /// Without `clickable`, every click goes through to the game.
    pub fn new(class: PCWSTR, clickable: bool) -> Result<Self> {
        let through = if clickable {
            WINDOW_EX_STYLE(0)
        } else {
            WS_EX_TRANSPARENT
        };
        // SAFETY: `class` is a registered window class.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | through | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class,
                w!("BeneduceOverlay panel"),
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

    pub fn is(&self, hwnd: HWND) -> bool {
        self.hwnd == hwnd
    }

    /// Shows the panel at `position`. Pass a bitmap only when the content changed.
    pub fn show(&mut self, position: Rect, content: Option<&Bitmap>) -> Result<()> {
        if content.is_some() || self.position != Some(position) {
            let origin = POINT {
                x: position.x,
                y: position.y,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            let size = content.map(|bitmap| SIZE {
                cx: bitmap.width,
                cy: bitmap.height,
            });
            // SAFETY: every pointer refers to a local that outlives the call.
            unsafe {
                UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    Some(&origin),
                    size.as_ref().map(|size| size as *const SIZE),
                    content.map(|bitmap| bitmap.dc),
                    content.map(|_| &POINT { x: 0, y: 0 } as *const POINT),
                    COLORREF(0),
                    content.map(|_| &blend as *const BLENDFUNCTION),
                    ULW_ALPHA,
                )?;
            }
            self.position = Some(position);
        }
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
        area: Rect {
            x: 0,
            y: 0,
            width,
            height,
        },
        foreground: true,
    }
}
