//! Tray icon and its menu.

use anyhow::Result;
use bo_core::{settings::Settings, tribe::Tribe};
use bo_data::Bracket;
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
                GetCursorPos, HICON, HMENU, ICONINFO, MF_CHECKED, MF_GRAYED, MF_POPUP,
                MF_SEPARATOR, MF_STRING, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD,
                TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP,
            },
        },
    },
    core::HSTRING,
};

pub const WM_TRAY: u32 = WM_APP + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    ToggleTurn,
    ToggleApm,
    ToggleHeroes,
    ToggleComps,
    ToggleOdds,
    ToggleLuck,
    ToggleOpponentLabels,
    ToggleOpponents,
    Bracket(Bracket),
    Tribe(Tribe),
    DetectTribes,
    ReadMemory(bool),
    ReadRating(bool),
    ToggleSession,
    ToggleBackground,
    OpenSettings,
    Quit,
}

/// Everything the menu shows.
pub struct Menu {
    pub settings: Settings,
    pub status: &'static str,
    pub lobby_status: String,
    /// Lobby types picked by hand.
    pub manual: Vec<Tribe>,
    /// Lobby types that can be picked.
    pub choices: Vec<Tribe>,
}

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

/// Builds menus and remembers which command each item stands for.
#[derive(Default)]
struct Builder(Vec<Command>);

impl Builder {
    fn item(&mut self, menu: HMENU, label: &str, checked: bool, command: Command) -> Result<()> {
        self.0.push(command);
        let check = if checked { MF_CHECKED } else { MF_STRING };
        // SAFETY: the menu is valid and the label outlives the call, which copies it.
        unsafe { AppendMenuW(menu, check, self.0.len(), &HSTRING::from(label))? };
        Ok(())
    }

    fn fill(&mut self, root: HMENU, menu: &Menu) -> Result<()> {
        let panels = &menu.settings.panels;
        note(root, menu.status)?;
        line(root)?;
        self.item(
            root,
            "Hero statistics",
            panels.heroes,
            Command::ToggleHeroes,
        )?;
        self.item(root, "Comp statistics", panels.comps, Command::ToggleComps)?;
        self.item(root, "Fight odds", panels.odds, Command::ToggleOdds)?;
        self.item(root, "Luck", panels.luck, Command::ToggleLuck)?;
        self.item(
            root,
            "Opponents' tier and type",
            panels.opponent_labels,
            Command::ToggleOpponentLabels,
        )?;
        self.item(
            root,
            "Opponents' last board",
            panels.opponents,
            Command::ToggleOpponents,
        )?;
        self.item(
            root,
            "Session recap",
            panels.session,
            Command::ToggleSession,
        )?;
        self.item(root, "Turn counter", panels.turn, Command::ToggleTurn)?;
        self.item(root, "Actions per minute", panels.apm, Command::ToggleApm)?;
        line(root)?;

        let players = submenu(root, "Statistics from")?;
        let current = Bracket::valid(menu.settings.bracket);
        for bracket in Bracket::ALL {
            let command = Command::Bracket(bracket);
            self.item(players, &bracket.label(), bracket == current, command)?;
        }

        let lobby = submenu(root, "Lobby types")?;
        note(lobby, &menu.lobby_status)?;
        line(lobby)?;
        let automatic = menu.manual.is_empty();
        self.item(
            lobby,
            "Detect automatically",
            automatic,
            Command::DetectTribes,
        )?;
        for &tribe in &menu.choices {
            let picked = menu.manual.contains(&tribe);
            self.item(lobby, tribe.name(), picked, Command::Tribe(tribe))?;
        }
        line(lobby)?;
        let reads = menu.settings.read_memory == Some(true);
        let command = Command::ReadMemory(!reads);
        self.item(lobby, "Read from the game's memory", reads, command)?;

        let reads = menu.settings.read_rating == Some(true);
        let command = Command::ReadRating(!reads);
        self.item(root, "Read ratings from the game's memory", reads, command)?;

        let hides = menu.settings.hide_in_background;
        let label = "Hide when Hearthstone is in the background";
        self.item(root, label, hides, Command::ToggleBackground)?;
        line(root)?;
        self.item(root, "Open settings folder", false, Command::OpenSettings)?;
        self.item(root, "Quit", false, Command::Quit)
    }
}

/// Text that cannot be clicked.
fn note(menu: HMENU, text: &str) -> Result<()> {
    // SAFETY: the menu is valid and the text outlives the call, which copies it.
    unsafe { AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(text))? };
    Ok(())
}

fn line(menu: HMENU) -> Result<()> {
    // SAFETY: the menu is valid.
    unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, None)? };
    Ok(())
}

/// The new menu belongs to `parent` and is destroyed with it.
fn submenu(parent: HMENU, label: &str) -> Result<HMENU> {
    // SAFETY: both menus are valid and the label is copied.
    unsafe {
        let menu = CreatePopupMenu()?;
        AppendMenuW(parent, MF_POPUP, menu.0 as usize, &HSTRING::from(label))?;
        Ok(menu)
    }
}

/// Shows the menu and waits for a choice. Runs a nested message loop.
pub fn menu(hwnd: HWND, content: &Menu) -> Result<Option<Command>> {
    // SAFETY: the menu is created, used and destroyed here on the window's own thread.
    unsafe {
        let menu = CreatePopupMenu()?;
        let mut builder = Builder::default();
        let filled = builder.fill(menu, content);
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
