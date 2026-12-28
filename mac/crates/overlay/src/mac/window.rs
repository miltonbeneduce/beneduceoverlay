//! The panel windows, and finding the game window they follow.
//!
//! The rest of the program counts in pixels of the screen the game is on, from the top left corner
//! of the main screen. macOS counts in points, which are two pixels wide on most screens.

use crate::{
    app::{self, Event},
    canvas::Bitmap,
};
use anyhow::{Context, Result};
use bo_core::layout::Rect;
use bo_mem::GameProcess;
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained, runtime::AnyObject,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSBackingStoreType, NSColor, NSCursor, NSEvent,
    NSEventModifierFlags, NSEventPhase, NSPanel, NSResponder, NSRunningApplication, NSScreen,
    NSStatusWindowLevel, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::{CFDictionary, CFNumber, CFString, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGWindowBounds, kCGWindowLayer, kCGWindowOwnerPID,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::kCAGravityBottomLeft;
use std::cell::Cell;

/// Counts up with every panel.
pub type PanelId = usize;
/// Process id of the game.
pub type GameId = i32;

thread_local! {
    static NEXT: Cell<PanelId> = const { Cell::new(1) };
    /// Pixels per point of the screen with the game.
    static SCALE: Cell<f64> = const { Cell::new(1.0) };
}

pub fn main_thread() -> Result<MainThreadMarker> {
    MainThreadMarker::new().context("windows only work on the main thread")
}

struct Surface {
    id: PanelId,
    /// How far a trackpad has scrolled since the last page.
    scrolled: Cell<f64>,
}

define_class!(
    // SAFETY: NSPanel allows subclasses, and this one has no state of its own.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BeneducePanel"]
    struct FocusPanel;

    impl FocusPanel {
        /// Windows without a title bar refuse the keyboard otherwise.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }
    }
);

define_class!(
    // SAFETY: NSView allows subclasses, and `Surface` needs no cleaning up.
    #[unsafe(super(NSView, NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BeneduceSurface"]
    #[ivars = Surface]
    struct SurfaceView;

    impl SurfaceView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// The game is always the active program, so every click is a first one.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        /// Only the search takes the keyboard, and it asks for it. A click leaves it to the game.
        #[unsafe(method(needsPanelToBecomeKey))]
        fn needs_panel_to_become_key(&self) -> bool {
            false
        }

        // The press decides, so dropping a dragged card on the panel does nothing.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            app::handle(Event::Clicked(self.ivars().id, self.position(event)));
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            app::handle(Event::MouseMoved(self.ivars().id, self.position(event)));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            app::handle(Event::MouseMoved(self.ivars().id, self.position(event)));
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, event: &NSEvent) {
            app::handle(Event::MouseMoved(self.ivars().id, self.position(event)));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _: &NSEvent) {
            app::handle(Event::MouseLeft(self.ivars().id));
        }

        #[unsafe(method(cursorUpdate:))]
        fn cursor_update(&self, _: &NSEvent) {
            NSCursor::pointingHandCursor().set();
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            /// Points of a trackpad for one page.
            const PAGE: f64 = 60.0;
            let moved = event.scrollingDeltaY();
            let turned = if event.hasPreciseScrollingDeltas() {
                // Not while it rolls on after the fingers have left.
                if event.momentumPhase() != NSEventPhase::None {
                    return;
                }
                if event.phase().contains(NSEventPhase::Began) {
                    self.ivars().scrolled.set(0.0);
                }
                let scrolled = self.ivars().scrolled.get() + moved;
                let turned = scrolled.abs() >= PAGE;
                self.ivars().scrolled.set(if turned { 0.0 } else { scrolled });
                turned
            } else {
                moved != 0.0
            };
            if turned {
                app::handle(Event::Turned(self.ivars().id, moved < 0.0));
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if event.modifierFlags().contains(NSEventModifierFlags::Command) {
                return;
            }
            let typed = event.characters().map(|typed| typed.to_string());
            for letter in typed.iter().flat_map(|typed| typed.chars()).filter_map(typed_letter) {
                app::handle(Event::Typed(self.ivars().id, letter));
            }
        }
    }
);

/// The letter as Windows would report it. `None` for keys such as the arrows.
fn typed_letter(letter: char) -> Option<char> {
    match letter {
        // The delete key above the return key.
        '\u{7f}' => Some('\u{8}'),
        // Enter on the number pad.
        '\u{3}' => Some('\r'),
        '\u{f700}'..='\u{f8ff}' => None,
        _ => Some(letter),
    }
}

impl SurfaceView {
    fn new(mtm: MainThreadMarker, id: PanelId) -> Retained<Self> {
        let view = Self::alloc(mtm).set_ivars(Surface {
            id,
            scrolled: Cell::new(0.0),
        });
        // SAFETY: the initialiser of NSView.
        unsafe { msg_send![super(view), init] }
    }

    /// Pixels from the top left corner.
    fn position(&self, event: &NSEvent) -> (i32, i32) {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let scale = SCALE.get();
        (
            (point.x * scale).floor() as i32,
            (point.y * scale).floor() as i32,
        )
    }
}

/// A small always-on-top window that never takes the focus from the game.
pub struct Panel {
    window: Retained<FocusPanel>,
    view: Retained<SurfaceView>,
    id: PanelId,
    position: Option<(Rect, f64)>,
    visible: bool,
}

impl Panel {
    /// Without `clickable`, every click goes through to the game.
    pub fn new(clickable: bool) -> Result<Self> {
        let mtm = main_thread()?;
        let id = NEXT.replace(NEXT.get() + 1);
        let empty = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
        // Non-activating: clicking or typing here keeps the game the active program.
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        // SAFETY: the initialiser of NSPanel, with valid arguments.
        let window: Retained<FocusPanel> = unsafe {
            msg_send![
                FocusPanel::alloc(mtm),
                initWithContentRect: empty,
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        };
        // SAFETY: the window is owned by `Self`, so closing it must not free it as well.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setHidesOnDeactivate(false);
        window.setBecomesKeyOnlyIfNeeded(true);
        window.setIgnoresMouseEvents(!clickable);
        window.setLevel(NSStatusWindowLevel);
        // Also above a game that fills the screen, which macOS puts in a space of its own.
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        let view = SurfaceView::new(mtm, id);
        view.setWantsLayer(true);
        if clickable {
            let options = NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::MouseMoved
                | NSTrackingAreaOptions::CursorUpdate
                | NSTrackingAreaOptions::ActiveAlways
                | NSTrackingAreaOptions::InVisibleRect;
            let owner: &AnyObject = &view;
            // SAFETY: the view owns the area and is therefore there as long as it.
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    empty,
                    options,
                    Some(owner),
                    None,
                )
            };
            view.addTrackingArea(&area);
        }
        window.setContentView(Some(&view));
        Ok(Self {
            window,
            view,
            id,
            position: None,
            visible: false,
        })
    }

    pub fn is(&self, id: PanelId) -> bool {
        self.id == id
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Whether typed text goes to this panel.
    pub fn has_focus(&self) -> bool {
        self.visible && self.window.isKeyWindow()
    }

    pub fn take_focus(&self) {
        self.window.makeKeyAndOrderFront(None);
        self.window.makeFirstResponder(Some(&self.view));
    }

    /// Shows the panel at `position`. Pass a bitmap only when the content changed.
    pub fn show(&mut self, position: Rect, content: Option<&Bitmap>) -> Result<()> {
        self.show_scaled(position, content, SCALE.get())
    }

    /// The same for a screen with `scale` pixels per point.
    pub fn show_scaled(
        &mut self,
        position: Rect,
        content: Option<&Bitmap>,
        scale: f64,
    ) -> Result<()> {
        if self.position != Some((position, scale)) {
            let frame = to_cocoa(position, scale, main_height()?);
            self.window.setFrame_display(frame, false);
            self.position = Some((position, scale));
        }
        let layer = self.view.layer().context("no layer")?;
        if let Some(bitmap) = content {
            let image = bitmap.image()?;
            let image: &CFType = &image;
            let image: &AnyObject = image.as_ref();
            // SAFETY: a layer shows a CGImage. The constant belongs to the system.
            unsafe {
                layer.setContents(Some(image));
                // One pixel of the picture for each of the screen, also if the window is wider.
                layer.setContentsGravity(kCAGravityBottomLeft);
            }
        }
        layer.setContentsScale(scale);
        if !self.visible {
            self.window.orderFrontRegardless();
            self.visible = true;
        }
        Ok(())
    }

    pub fn hide(&mut self) {
        if self.visible {
            self.window.orderOut(None);
            self.visible = false;
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.window.close();
    }
}

/// Points from the bottom left corner of the main screen, in whole numbers so nothing is blurred.
fn to_cocoa(area: Rect, scale: f64, main_height: f64) -> NSRect {
    let [x, y, width, height] =
        [area.x, area.y, area.width, area.height].map(|pixels| f64::from(pixels) / scale);
    let (x, y) = (x.round(), y.round());
    let (width, height) = (width.ceil().max(1.0), height.ceil().max(1.0));
    NSRect::new(
        NSPoint::new(x, main_height - y - height),
        NSSize::new(width, height),
    )
}

/// The main screen is the first one. Its bottom left corner is where macOS starts to count.
fn main_height() -> Result<f64> {
    let screens = NSScreen::screens(main_thread()?);
    let main = screens.firstObject().context("no screen")?;
    Ok(main.frame().size.height)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameWindow {
    pub id: GameId,
    pub area: Rect,
    pub foreground: bool,
}

pub enum GameState {
    Closed,
    /// Also if the game is in another space.
    Minimized,
    Open(GameWindow),
}

/// One window, in points from the top left corner of the main screen.
#[derive(Debug, Clone, Copy)]
struct Seen {
    owner: i32,
    layer: i32,
    bounds: CGRect,
}

/// Every window on the screen. Needs no permission, because no names or pictures are asked for.
fn windows() -> Vec<Seen> {
    let options = CGWindowListOption::OptionOnScreenOnly;
    let Some(list) = CGWindowListCopyWindowInfo(options, 0) else {
        return Vec::new();
    };
    // SAFETY: the list holds one dictionary for each window, with these keys and types.
    unsafe {
        let list = list.cast_unchecked::<CFDictionary<CFString, CFType>>();
        let number = |window: &CFDictionary<CFString, CFType>, key: &CFString| {
            window.get(key)?.downcast::<CFNumber>().ok()?.as_i32()
        };
        list.iter()
            .filter_map(|window| {
                let bounds = window.get(kCGWindowBounds)?;
                let bounds = bounds.downcast::<CFDictionary>().ok()?;
                let mut area = CGRect::default();
                CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut area).then_some(())?;
                Some(Seen {
                    owner: number(&window, kCGWindowOwnerPID)?,
                    layer: number(&window, kCGWindowLayer)?,
                    bounds: area,
                })
            })
            .collect()
    }
}

/// The level of the menu bar, which is not there while a program fills the screen.
const MENU_BAR: i32 = 24;

/// Looks the game up by its program and window only. The game process itself is not opened.
pub fn find_game() -> GameState {
    let Some(id) = GameProcess::id().map(|id| id.cast_signed()) else {
        return GameState::Closed;
    };
    let Ok(mtm) = main_thread() else {
        return GameState::Minimized;
    };
    let windows = windows();
    let size = |window: &Seen| window.bounds.size.width * window.bounds.size.height;
    let game = windows
        .iter()
        .filter(|window| window.owner == id && window.layer == 0)
        .max_by(|a, b| size(a).total_cmp(&size(b)));
    let (Some(game), Ok(main_height)) = (game, main_height()) else {
        return GameState::Minimized;
    };
    let Some(screen) = screen_with(mtm, game.bounds, main_height) else {
        return GameState::Minimized;
    };
    let whole = from_cocoa(screen.frame(), main_height);
    let menu_bar = windows
        .iter()
        .any(|window| window.layer == MENU_BAR && covers_top(window.bounds, whole));
    let title = title_height(mtm);
    let area = content(game.bounds, whole, menu_bar, title);
    if area.size.height < 1.0 {
        return GameState::Minimized;
    }
    let scale = screen.backingScaleFactor();
    SCALE.set(scale);
    let front = NSWorkspace::sharedWorkspace().frontmostApplication();
    GameState::Open(GameWindow {
        id,
        area: pixels(area, scale),
        foreground: front.is_some_and(|front| front.processIdentifier() == id),
    })
}

fn covers_top(window: CGRect, screen: CGRect) -> bool {
    window.origin.x == screen.origin.x
        && window.origin.y == screen.origin.y
        && window.size.width == screen.size.width
}

/// The part of the window the game draws in, without the title bar.
fn content(window: CGRect, screen: CGRect, menu_bar: bool, title: f64) -> CGRect {
    let wide = window.origin.x == screen.origin.x && window.size.width == screen.size.width;
    // On a screen with a notch, a program that fills the screen may start below the notch.
    let end = |area: CGRect| area.origin.y + area.size.height;
    let full = wide
        && (window.size.height >= screen.size.height || (!menu_bar && end(window) == end(screen)));
    if full {
        return window;
    }
    CGRect {
        origin: CGPoint {
            x: window.origin.x,
            y: window.origin.y + title,
        },
        size: CGSize {
            width: window.size.width,
            height: window.size.height - title,
        },
    }
}

/// Height of a title bar in this version of macOS.
fn title_height(mtm: MainThreadMarker) -> f64 {
    let inside = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0, 300.0));
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
    let outside = NSWindow::frameRectForContentRect_styleMask(inside, style, mtm);
    outside.size.height - inside.size.height
}

fn from_cocoa(area: NSRect, main_height: f64) -> CGRect {
    CGRect {
        origin: CGPoint {
            x: area.origin.x,
            y: main_height - area.origin.y - area.size.height,
        },
        size: area.size,
    }
}

/// The screen with the middle of `area`.
fn screen_with(
    mtm: MainThreadMarker,
    area: CGRect,
    main_height: f64,
) -> Option<Retained<NSScreen>> {
    let x = area.origin.x + area.size.width / 2.0;
    let y = area.origin.y + area.size.height / 2.0;
    let screens = NSScreen::screens(mtm);
    let inside = |screen: &Retained<NSScreen>| {
        let frame = from_cocoa(screen.frame(), main_height);
        (frame.origin.x..frame.origin.x + frame.size.width).contains(&x)
            && (frame.origin.y..frame.origin.y + frame.size.height).contains(&y)
    };
    screens
        .iter()
        .find(inside)
        .or_else(|| screens.firstObject())
}

fn pixels(area: CGRect, scale: f64) -> Rect {
    let [x, y, width, height] = [
        area.origin.x,
        area.origin.y,
        area.size.width,
        area.size.height,
    ]
    .map(|points| (points * scale).round() as i32);
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// Lets the user play on after typing.
pub fn focus(game: GameId) {
    let Ok(mtm) = main_thread() else {
        return;
    };
    // The game stayed the active program, so it is enough that the panel gives the keys back.
    if let Some(window) = NSApplication::sharedApplication(mtm).keyWindow() {
        window.orderOut(None);
        window.orderFrontRegardless();
    }
    if let Some(game) = NSRunningApplication::runningApplicationWithProcessIdentifier(game)
        && !game.isActive()
    {
        game.activateWithOptions(NSApplicationActivationOptions::empty());
    }
}

/// Every panel reports this by itself.
pub fn report_leaving(_: PanelId) {}

/// Where the mouse is on the screen.
pub fn mouse() -> Option<(i32, i32)> {
    let point = NSEvent::mouseLocation();
    let (scale, height) = (SCALE.get(), main_height().ok()?);
    Some((
        (point.x * scale).floor() as i32,
        ((height - point.y) * scale).floor() as i32,
    ))
}

/// Stands in for the game window during a replay.
pub fn primary_screen() -> GameWindow {
    let screen = main_thread()
        .ok()
        .and_then(|mtm| NSScreen::screens(mtm).firstObject());
    let area = screen.map_or_else(Rect::default, |screen| {
        let scale = screen.backingScaleFactor();
        SCALE.set(scale);
        let frame = screen.frame();
        pixels(from_cocoa(frame, frame.size.height), scale)
    });
    GameWindow {
        id: 0,
        area,
        foreground: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f64, y: f64, width: f64, height: f64) -> CGRect {
        CGRect {
            origin: CGPoint { x, y },
            size: CGSize { width, height },
        }
    }

    #[test]
    fn only_a_game_that_fills_the_screen_has_no_title_bar() {
        let screen = area(0.0, 0.0, 1512.0, 982.0);
        let shown = |window, menu_bar| content(window, screen, menu_bar, 28.0);
        let window = area(100.0, 80.0, 1280.0, 748.0);
        assert_eq!(shown(window, true), area(100.0, 108.0, 1280.0, 720.0));
        assert_eq!(shown(screen, false), screen);
        // Below the notch, either filling the screen or only as large as possible.
        let below = area(0.0, 38.0, 1512.0, 944.0);
        assert_eq!(shown(below, false), below);
        assert_eq!(shown(below, true), area(0.0, 66.0, 1512.0, 916.0));
        // Screens beside the main one have other coordinates.
        let second = area(-1920.0, 100.0, 1920.0, 1080.0);
        assert_eq!(content(second, second, false, 28.0), second);
    }

    #[test]
    fn pixels_and_points_fit_together() {
        let game = pixels(area(100.0, 108.0, 1280.0, 720.0), 2.0);
        assert_eq!(
            (game.x, game.y, game.width, game.height),
            (200, 216, 2560, 1440)
        );
        let back = to_cocoa(game, 2.0, 982.0);
        assert_eq!((back.origin.x, back.origin.y), (100.0, 154.0));
        assert_eq!((back.size.width, back.size.height), (1280.0, 720.0));
        let odd = Rect {
            x: 201,
            y: 5,
            width: 101,
            height: 33,
        };
        let odd = to_cocoa(odd, 2.0, 100.0);
        assert_eq!((odd.size.width, odd.size.height), (51.0, 17.0));
        assert_eq!(odd.origin.y + odd.size.height, 97.0);
    }

    #[test]
    fn keys_arrive_like_on_windows() {
        assert_eq!(typed_letter('\u{7f}'), Some('\u{8}'));
        assert_eq!(typed_letter('å'), Some('å'));
        assert_eq!(typed_letter('\u{f702}'), None);
    }
}
