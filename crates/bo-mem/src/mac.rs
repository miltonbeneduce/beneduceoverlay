//! Opens the game process for reading, on a Mac.

use crate::{Error, Memory, Reader, mono::MACH_O};
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    ptr,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

type Port = u32;

#[repr(C)]
#[derive(Default)]
struct RegionInfo {
    protection: i32,
    max_protection: i32,
    inheritance: u32,
    shared: u32,
    reserved: u32,
    offset: [u32; 2],
    behavior: i32,
    wired: u16,
}

const REGION_BASIC_INFO_64: c_int = 9;
const REGION_BASIC_COUNT_64: u32 = 9;

#[repr(C)]
struct Right {
    name: *const c_char,
    length: usize,
    value: *const c_void,
    flags: u32,
}

#[repr(C)]
struct Rights {
    count: u32,
    items: *const Right,
}

const INTERACTION_ALLOWED: u32 = 1;
const EXTEND_RIGHTS: u32 = 1 << 1;
const PREAUTHORIZE: u32 = 1 << 4;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn AuthorizationCreate(
        rights: *const Rights,
        environment: *const c_void,
        flags: u32,
        authorization: *mut *mut c_void,
    ) -> i32;
    fn AuthorizationFree(authorization: *mut c_void, flags: u32) -> i32;
}

unsafe extern "C" {
    static mach_task_self_: Port;
    fn task_for_pid(own: Port, pid: c_int, task: *mut Port) -> c_int;
    fn mach_port_deallocate(own: Port, name: Port) -> c_int;
    fn mach_vm_read_overwrite(
        task: Port,
        address: u64,
        size: u64,
        data: u64,
        read: *mut u64,
    ) -> c_int;
    fn mach_vm_region(
        task: Port,
        address: *mut u64,
        size: *mut u64,
        flavor: c_int,
        info: *mut RegionInfo,
        count: *mut u32,
        object: *mut Port,
    ) -> c_int;
    fn proc_listallpids(buffer: *mut c_void, size: c_int) -> c_int;
    fn proc_pidpath(pid: c_int, buffer: *mut c_void, size: u32) -> c_int;
    fn proc_regionfilename(pid: c_int, address: u64, buffer: *mut c_void, size: u32) -> c_int;
}

const PATH: usize = 4096;
const GAME: &str = "/Hearthstone.app/Contents/MacOS/Hearthstone";
const MONO: &str = "/libmonobdwgc-2.0.dylib";

/// Whether [`authorize`] succeeded, and nothing was refused since.
static ALLOWED: AtomicBool = AtomicBool::new(false);

/// Asks for the right to look into other programs. macOS may show its own window for a password,
/// and remembers the answer for some hours. Returns whether it is allowed.
///
/// Without this, [`GameProcess::attach`] always fails. It never leads to a window by itself,
/// because the user may be in the middle of a match.
pub fn authorize() -> bool {
    let allowed = taskport_right(INTERACTION_ALLOWED | EXTEND_RIGHTS | PREAUTHORIZE);
    ALLOWED.store(allowed, Ordering::Relaxed);
    allowed
}

fn taskport_right(flags: u32) -> bool {
    let right = Right {
        name: c"system.privilege.taskport".as_ptr(),
        length: 0,
        value: ptr::null(),
        flags: 0,
    };
    let rights = Rights {
        count: 1,
        items: &right,
    };
    let mut authorization = ptr::null_mut();
    // SAFETY: every pointer refers to a local that outlives the call. The result is freed once.
    unsafe {
        let status = AuthorizationCreate(&rights, ptr::null(), flags, &mut authorization);
        if !authorization.is_null() {
            AuthorizationFree(authorization, 0);
        }
        status == 0
    }
}

fn ends_with(buffer: &[u8; PATH], end: &str) -> bool {
    CStr::from_bytes_until_nul(buffer).is_ok_and(|path| path.to_bytes().ends_with(end.as_bytes()))
}

fn is_game(pid: c_int) -> bool {
    let mut path = [0; PATH];
    // SAFETY: the buffer and its size match.
    let length = unsafe { proc_pidpath(pid, path.as_mut_ptr().cast(), PATH as u32) };
    length > 0 && ends_with(&path, GAME)
}

/// The right to read the game process. Nothing here ever writes to it.
pub struct GameProcess {
    task: Port,
    pid: c_int,
}

impl GameProcess {
    /// Process id of the running game, without opening the process.
    pub fn id() -> Option<u32> {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let last = LAST.load(Ordering::Relaxed);
        if last != 0 && is_game(last.cast_signed()) {
            return Some(last);
        }
        let mut pids = [0 as c_int; 8192];
        // SAFETY: the buffer and its size in bytes match.
        let count =
            unsafe { proc_listallpids(pids.as_mut_ptr().cast(), size_of_val(&pids) as c_int) };
        let count = usize::try_from(count).unwrap_or(0).min(pids.len());
        let found = pids[..count].iter().find(|pid| **pid > 0 && is_game(**pid));
        let found = found.map(|pid| pid.cast_unsigned());
        LAST.store(found.unwrap_or(0), Ordering::Relaxed);
        found
    }

    /// Opens the game and finds everything needed for later reads.
    pub fn attach(id: u32) -> Result<Reader<Self>, Error> {
        let pid = id.cast_signed();
        if !is_game(pid) {
            return Err(Error::NotRunning);
        }
        let process = Self::open(pid)?;
        let mono = process.module(MONO)?;
        Reader::new(process, mono)
    }

    fn open(pid: c_int) -> Result<Self, Error> {
        if !ALLOWED.load(Ordering::Relaxed) || !taskport_right(EXTEND_RIGHTS) {
            return Err(Error::NotAllowed);
        }
        let mut task = 0;
        // SAFETY: `task` outlives the call. The port is owned by `Self` and released on drop.
        let result = unsafe { task_for_pid(mach_task_self_, pid, &mut task) };
        if result != 0 || task == 0 {
            // The game may have closed. Otherwise macOS refused, and would refuse again.
            if is_game(pid) {
                ALLOWED.store(false, Ordering::Relaxed);
            }
            return Err(Error::NotAllowed);
        }
        Ok(Self { task, pid })
    }

    /// Where the file whose path ends with `name` is loaded.
    fn module(&self, name: &str) -> Result<u64, Error> {
        let mut address = 0;
        loop {
            let (mut size, mut object) = (0, 0);
            let mut info = RegionInfo::default();
            let mut count = REGION_BASIC_COUNT_64;
            // SAFETY: every pointer refers to a local that outlives the call, and `count` is the
            // size of `info` in 32-bit numbers.
            let result = unsafe {
                mach_vm_region(
                    self.task,
                    &mut address,
                    &mut size,
                    REGION_BASIC_INFO_64,
                    &mut info,
                    &mut count,
                    &mut object,
                )
            };
            if result != 0 || size == 0 {
                return Err(Error::Layout("Mono runtime not loaded"));
            }
            let mut path = [0; PATH];
            // SAFETY: the buffer and its size match.
            let length = unsafe {
                proc_regionfilename(self.pid, address, path.as_mut_ptr().cast(), PATH as u32)
            };
            let mut start = [0; 4];
            if length > 0
                && ends_with(&path, name)
                && self.read(address, &mut start).is_ok()
                && u32::from_le_bytes(start) == MACH_O
            {
                return Ok(address);
            }
            address += size;
        }
    }
}

impl Memory for GameProcess {
    fn read(&self, address: u64, buffer: &mut [u8]) -> Result<(), Error> {
        let (size, mut read) = (buffer.len() as u64, 0);
        // SAFETY: writes at most `buffer.len()` bytes into our own buffer.
        let result = unsafe {
            mach_vm_read_overwrite(
                self.task,
                address,
                size,
                buffer.as_mut_ptr() as u64,
                &mut read,
            )
        };
        if result == 0 && read == size {
            Ok(())
        } else {
            Err(Error::Unreadable(address))
        }
    }
}

impl Drop for GameProcess {
    fn drop(&mut self) {
        // SAFETY: the port is released once.
        let _ = unsafe { mach_port_deallocate(mach_task_self_, self.task) };
    }
}
