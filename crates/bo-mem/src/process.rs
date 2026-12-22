//! Opens the game process for reading.

use crate::{Error, Memory, Reader};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HMODULE},
        System::{
            Diagnostics::Debug::ReadProcessMemory,
            ProcessStatus::{EnumProcessModulesEx, GetModuleBaseNameW, LIST_MODULES_64BIT},
            Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ},
        },
        UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId},
    },
    core::w,
};

/// A handle that can query and read the game process, and nothing else.
pub struct GameProcess(HANDLE);

impl GameProcess {
    /// Process id of the running game, without opening the process.
    pub fn id() -> Option<u32> {
        let mut id = 0;
        // SAFETY: only looks up a window; `id` outlives the call.
        unsafe {
            let window = FindWindowW(w!("UnityWndClass"), w!("Hearthstone")).ok()?;
            GetWindowThreadProcessId(window, Some(&mut id));
        }
        (id != 0).then_some(id)
    }

    /// Opens the game and finds everything needed for later reads.
    pub fn attach(id: u32) -> Result<Reader<Self>, Error> {
        // SAFETY: the handle is owned by `Self` and closed on drop.
        let process = Self(
            unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, id) }
                .map_err(|_| Error::NotRunning)?,
        );
        let mono = process.module("mono-2.0-bdwgc.dll")?;
        Reader::new(process, mono)
    }

    fn module(&self, name: &str) -> Result<u64, Error> {
        let mut modules = [HMODULE::default(); 1024];
        let mut needed = 0;
        // SAFETY: the buffer and its size in bytes match.
        unsafe {
            EnumProcessModulesEx(
                self.0,
                modules.as_mut_ptr(),
                size_of_val(&modules) as u32,
                &mut needed,
                LIST_MODULES_64BIT,
            )
        }
        .map_err(|_| Error::NotRunning)?;
        let count = (needed as usize / size_of::<HMODULE>()).min(modules.len());
        for module in &modules[..count] {
            let mut buffer = [0u16; 260];
            // SAFETY: the buffer outlives the call.
            let length = unsafe { GetModuleBaseNameW(self.0, Some(*module), &mut buffer) };
            if String::from_utf16_lossy(&buffer[..length as usize]).eq_ignore_ascii_case(name) {
                return Ok(module.0 as u64);
            }
        }
        Err(Error::Layout("Mono runtime not loaded"))
    }
}

impl Memory for GameProcess {
    fn read(&self, address: u64, buffer: &mut [u8]) -> Result<(), Error> {
        // SAFETY: writes at most `buffer.len()` bytes into our own buffer.
        unsafe {
            ReadProcessMemory(
                self.0,
                address as *const _,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                None,
            )
        }
        .map_err(|_| Error::Unreadable(address))
    }
}

impl Drop for GameProcess {
    fn drop(&mut self) {
        // SAFETY: the handle is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
