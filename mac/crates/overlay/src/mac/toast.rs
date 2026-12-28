//! Messages in the corner of the screen. The notifications of macOS need a permission and a paid
//! certificate, and would often not appear at all.

use super::window::{Panel, main_thread};
use crate::canvas::{Bitmap, MUTED, Painter, TEXT, Text};
use anyhow::{Context, Result};
use block2::RcBlock;
use bo_core::layout::Rect;
use objc2_app_kit::NSScreen;
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};
use std::{cell::RefCell, collections::VecDeque, ptr::NonNull};

const SECONDS: f64 = 8.0;
const WIDTH: f32 = 340.0;
const MARGIN: f32 = 14.0;

#[derive(Default)]
struct Toasts {
    waiting: VecDeque<String>,
    shown: Option<Panel>,
}

thread_local! {
    static TOASTS: RefCell<Toasts> = RefCell::default();
}

/// Shows `message` for some seconds, after those that are already waiting.
pub fn show(message: &str) {
    let busy = TOASTS.with_borrow_mut(|toasts| {
        toasts.waiting.push_back(message.to_owned());
        toasts.shown.is_some()
    });
    if !busy {
        next();
    }
}

fn next() {
    let message = TOASTS.with_borrow_mut(|toasts| {
        toasts.shown = None;
        toasts.waiting.pop_front()
    });
    let Some(message) = message else {
        return;
    };
    match open(&message) {
        Ok(panel) => TOASTS.with_borrow_mut(|toasts| toasts.shown = Some(panel)),
        Err(error) => eprintln!("cannot show \"{message}\": {error:#}"),
    }
    let block = RcBlock::new(|_: NonNull<NSTimer>| next());
    // SAFETY: the block runs on this thread, and the constant belongs to the system.
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_repeats_block(SECONDS, false, &block);
        NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
    }
}

fn open(message: &str) -> Result<Panel> {
    let screens = NSScreen::screens(main_thread()?);
    let screen = screens.firstObject().context("no screen")?;
    let scale = screen.backingScaleFactor();
    let bitmap = draw(message, scale as f32)?;
    // Below the menu bar.
    let (whole, free) = (screen.frame(), screen.visibleFrame());
    let top = whole.size.height - (free.origin.y + free.size.height) + 10.0;
    let right = (free.origin.x + free.size.width - 10.0) * scale;
    let place = Rect {
        x: right as i32 - bitmap.width,
        y: (top * scale) as i32,
        width: bitmap.width,
        height: bitmap.height,
    };
    let mut panel = Panel::new(false)?;
    panel.show_scaled(place, Some(&bitmap), scale)?;
    Ok(panel)
}

fn draw(message: &str, scale: f32) -> Result<Bitmap> {
    let px = |units: f32| units * scale;
    let painter = Painter::new()?;
    let text = |text: &str, weight, color| Text {
        text: text.to_owned(),
        size: px(13.0),
        weight,
        color,
    };
    let (title, body) = (
        text("Beneduce Overlay", 700, MUTED),
        text(message, 400, TEXT),
    );
    let inner = px(WIDTH - 2.0 * MARGIN);
    let line = px(20.0);
    let height = px(2.0 * MARGIN) + line + painter.height(&body, inner)?;
    let bitmap = Bitmap::new(px(WIDTH).ceil() as i32, height.ceil() as i32)?;
    painter.paint(&bitmap, |painter| {
        painter.panel(crate::odds::whole(&bitmap), px(10.0))?;
        let (left, top) = (px(MARGIN), px(MARGIN) + line);
        painter.text(&title, left, top - line, top - px(2.0))?;
        painter.paragraph(&body, [left, top, left + inner, height])
    })?;
    Ok(bitmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_messages_get_more_room() {
        let short = draw("Restart Hearthstone once.", 2.0).unwrap();
        let long = draw(&"Restart Hearthstone once. ".repeat(6), 2.0).unwrap();
        assert_eq!(short.width, 680);
        assert!(long.height > short.height + 50);
    }
}
