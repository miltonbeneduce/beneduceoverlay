//! The icon in the menu bar, and showing its menu.

use super::{shell::Main, toast, window::main_thread};
use crate::{
    app::{self, Event},
    tray::{Command, Item},
};
use anyhow::{Context, Result};
use bo_core::logo;
use objc2::{
    AllocAnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject},
    sel,
};
use objc2_app_kit::{
    NSBitmapFormat, NSBitmapImageRep, NSControlStateValueOn, NSDeviceRGBColorSpace, NSEventMask,
    NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusBarButton, NSStatusItem,
};
use objc2_foundation::{NSPoint, NSSize, NSString};
use std::cell::{Cell, RefCell};

/// Points of the icon.
const SIZE: usize = 18;

thread_local! {
    /// What the rows of the open menu stand for.
    static COMMANDS: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
    static OPEN: Cell<bool> = const { Cell::new(false) };
    static CHOICE: Cell<Option<Command>> = const { Cell::new(None) };
}

define_class!(
    // SAFETY: NSObject has no requirements for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BeneduceMenuTarget"]
    struct Target;

    impl Target {
        #[unsafe(method(iconClicked:))]
        fn icon_clicked(&self, _: Option<&AnyObject>) {
            app::handle(Event::Menu);
        }

        #[unsafe(method(rowChosen:))]
        fn row_chosen(&self, row: &NSMenuItem) {
            let command = COMMANDS.with_borrow(|commands| {
                let index = usize::try_from(row.tag()).ok()?;
                commands.get(index).copied()
            });
            if OPEN.get() {
                CHOICE.set(command);
            } else if let Some(command) = command {
                app::handle(Event::Chosen(command));
            }
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let target = Self::alloc(mtm).set_ivars(());
        // SAFETY: the initialiser of NSObject.
        unsafe { msg_send![super(target), init] }
    }
}

pub struct Tray {
    item: Retained<NSStatusItem>,
    button: Retained<NSStatusBarButton>,
    target: Retained<Target>,
}

/// Where the menu opens.
pub struct Place {
    button: Retained<NSStatusBarButton>,
    target: Retained<Target>,
}

impl Tray {
    pub fn new(_: &Main, accent: [f32; 3]) -> Result<Self> {
        const SQUARE: f64 = -2.0;
        let mtm = main_thread()?;
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(SQUARE);
        let button = item.button(mtm).context("no place in the menu bar")?;
        button.setImage(Some(&*icon(accent)?));
        button.setToolTip(Some(&NSString::from_str("Beneduce Overlay")));
        let target = Target::new(mtm);
        // SAFETY: the target has this method and lives as long as the button.
        unsafe {
            button.setTarget(Some(&target));
            button.setAction(Some(sel!(iconClicked:)));
        }
        button.sendActionOn(NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown);
        Ok(Self {
            item,
            button,
            target,
        })
    }

    pub fn place(&self) -> Place {
        Place {
            button: self.button.clone(),
            target: self.target.clone(),
        }
    }

    pub fn notify(&self, message: &str) {
        toast::show(message);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

/// Shows the menu and waits for a choice. Timers and other events go on meanwhile.
pub fn menu(place: Place, items: &[Item]) -> Result<Option<Command>> {
    let mtm = main_thread()?;
    if OPEN.get() {
        return Ok(None);
    }
    COMMANDS.with_borrow_mut(Vec::clear);
    let menu = fill(mtm, &place.target, items);
    let button = &place.button;
    let below = NSPoint::new(0.0, button.bounds().size.height + 5.0);
    OPEN.set(true);
    button.highlight(true);
    menu.popUpMenuPositioningItem_atLocation_inView(None, below, Some(button));
    button.highlight(false);
    OPEN.set(false);
    Ok(CHOICE.take())
}

fn fill(mtm: MainThreadMarker, target: &Target, items: &[Item]) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    for item in items {
        let titled = |title: &str| {
            let row = NSMenuItem::new(mtm);
            row.setTitle(&NSString::from_str(title));
            row
        };
        let row = match item {
            Item::Note(text) => {
                let row = titled(text);
                row.setEnabled(false);
                row
            }
            Item::Line => NSMenuItem::separatorItem(mtm),
            Item::Action {
                label,
                checked,
                command,
            } => {
                let row = titled(label);
                let index = COMMANDS.with_borrow_mut(|commands| {
                    commands.push(*command);
                    commands.len() - 1
                });
                row.setTag(index as isize);
                if *checked {
                    row.setState(NSControlStateValueOn);
                }
                // SAFETY: the target has this method and outlives the menu.
                unsafe {
                    row.setTarget(Some(target));
                    row.setAction(Some(sel!(rowChosen:)));
                }
                row
            }
            Item::Submenu(label, items) => {
                let row = titled(label);
                row.setSubmenu(Some(&fill(mtm, target, items)));
                row
            }
        };
        menu.addItem(&row);
    }
    menu
}

/// The sign of this program, sharp on screens with one or two pixels per point.
fn icon(accent: [f32; 3]) -> Result<Retained<NSImage>> {
    let points = NSSize::new(SIZE as f64, SIZE as f64);
    let image = NSImage::initWithSize(NSImage::alloc(), points);
    for scale in [1, 2] {
        let side = SIZE * scale;
        // SAFETY: without buffers of ours, the picture makes one with these properties.
        let picture = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                side as isize,
                side as isize,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                NSBitmapFormat::AlphaNonpremultiplied,
                side as isize * 4,
                32,
            )
        }
        .context("no picture for the menu bar")?;
        let pixels = logo::draw(side, accent).into_flattened();
        // SAFETY: the picture owns this many bytes, because the length of a row was given.
        unsafe {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), picture.bitmapData(), pixels.len());
        }
        picture.setSize(points);
        image.addRepresentation(&picture);
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_accepts_the_icon() {
        let icon = icon([0.9, 0.6, 0.2]).unwrap();
        assert!(icon.isValid());
        assert_eq!(icon.representations().len(), 2);
    }
}
