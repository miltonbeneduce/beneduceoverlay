//! Just enough of the 64-bit Mono runtime's layout to find a class and read its fields.

use crate::{Error, Memory};

/// Where the runtime of the game keeps what is needed here. All are 64-bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layout {
    domain_assemblies: u64,
    class_name: u64,
    class_namespace: u64,
    class_vtable_size: u64,
    class_fields: u64,
    class_runtime_info: u64,
    class_field_count: u64,
    class_next: u64,
}

/// `mono-2.0-bdwgc.dll`
const WINDOWS: Layout = Layout {
    domain_assemblies: 0xA0,
    class_name: 0x48,
    class_namespace: 0x50,
    class_vtable_size: 0x5C,
    class_fields: 0x98,
    class_runtime_info: 0xD0,
    class_field_count: 0x100,
    class_next: 0x108,
};

/// `libmonobdwgc-2.0.dylib`, for Intel and Apple processors alike. Locks are larger there and bit
/// fields smaller. These were computed with a C compiler from the headers of Unity's Mono, branch
/// `unity-2022.3-mbe`, in the same way as the values above, which came out right.
const MAC: Layout = Layout {
    domain_assemblies: 0xB0,
    class_name: 0x40,
    class_namespace: 0x48,
    class_vtable_size: 0x54,
    class_fields: 0x90,
    class_runtime_info: 0xC8,
    class_field_count: 0xF8,
    class_next: 0x100,
};

// The same everywhere.
const ASSEMBLY_NAME: u64 = 0x10;
const ASSEMBLY_IMAGE: u64 = 0x60;
const IMAGE_CLASS_CACHE: u64 = 0x4D0;
const CACHE_SIZE: u64 = 0x18;
const CACHE_TABLE: u64 = 0x20;
const RUNTIME_INFO_VTABLE: u64 = 0x8;
const VTABLE_METHODS: u64 = 0x48;
const FIELD_SIZE: u64 = 0x20;
const LIST_ITEMS: u64 = 0x10;
const LIST_SIZE: u64 = 0x18;
const ARRAY_LENGTH: u64 = 0x18;
const ARRAY_DATA: u64 = 0x20;
const TEXT_LENGTH: u64 = 0x10;
const TEXT_DATA: u64 = 0x14;
// `Dictionary` keeps an array of entries: hash, next, key, value.
const DICTIONARY_ENTRIES: u64 = 0x18;
const DICTIONARY_ENTRY: usize = 24;
// `Blizzard.T5.Core.Map` keeps keys and values in arrays of their own.
const MAP_KEYS: u64 = 0x20;
const MAP_VALUES: u64 = 0x28;

// Limits that stop a changed layout from turning into an endless walk.
const MAX_ASSEMBLIES: usize = 2_000;
const MAX_BUCKETS: u32 = 1 << 20;
const MAX_CHAIN: usize = 10_000;
const MAX_FIELDS: u32 = 10_000;
const MAX_LIST: u32 = 64;
const MAX_ARRAY: u64 = 4_096;
const MAX_TEXT: u32 = 64;
const MAX_COMMANDS: u32 = 1_000;
const MAX_SYMBOLS: u32 = 1 << 20;
const MAX_NAMES: u32 = 1 << 26;

fn bytes<const N: usize>(memory: &impl Memory, address: u64) -> Result<[u8; N], Error> {
    let mut buffer = [0; N];
    memory.read(address, &mut buffer)?;
    Ok(buffer)
}

pub fn pointer(memory: &impl Memory, address: u64) -> Result<u64, Error> {
    bytes(memory, address).map(u64::from_le_bytes)
}

pub fn int(memory: &impl Memory, address: u64) -> Result<u32, Error> {
    bytes(memory, address).map(u32::from_le_bytes)
}

/// Compares a zero-terminated string without reading far past its end.
fn text_is(memory: &impl Memory, address: u64, expected: &str) -> Result<bool, Error> {
    if address == 0 {
        return Ok(false);
    }
    let mut buffer = vec![0; expected.len() + 1];
    // Most strings sit in one block; one that cannot be read in full is simply not a match.
    if memory.read(address, &mut buffer).is_err() {
        return Ok(false);
    }
    Ok(buffer.split_last() == Some((&0, expected.as_bytes())))
}

pub struct Runtime {
    domain: u64,
    layout: &'static Layout,
}

impl Runtime {
    pub fn attach(memory: &impl Memory, base: u64) -> Result<Self, Error> {
        let (layout, slot) = if int(memory, base) == Ok(MACH_O) {
            let function = symbol(memory, base, "_mono_get_root_domain")?;
            (&MAC, returned_global(memory, function)?)
        } else {
            let function = export(memory, base, "mono_get_root_domain")?;
            (&WINDOWS, returned_global(memory, function)?)
        };
        let domain = pointer(memory, slot)?;
        if domain == 0 {
            return Err(Error::Layout("root domain"));
        }
        Ok(Self { domain, layout })
    }

    /// The class of an object.
    pub fn class_of(&self, memory: &impl Memory, object: u64) -> Result<Class, Error> {
        let address = pointer(memory, pointer(memory, object)?)?;
        Ok(self.known(address))
    }

    fn known(&self, address: u64) -> Class {
        Class {
            address,
            layout: self.layout,
        }
    }

    /// Reads a field of an object that holds another object. Zero means null.
    pub fn object_field(
        &self,
        memory: &impl Memory,
        object: u64,
        name: &str,
    ) -> Result<u64, Error> {
        let field = self.class_of(memory, object)?.field(memory, name)?;
        pointer(memory, object + u64::from(field.offset))
    }

    fn image(&self, memory: &impl Memory, name: &str) -> Result<u64, Error> {
        let mut node = pointer(memory, self.domain + self.layout.domain_assemblies)?;
        for _ in 0..MAX_ASSEMBLIES {
            if node == 0 {
                break;
            }
            let assembly = pointer(memory, node)?;
            if text_is(memory, pointer(memory, assembly + ASSEMBLY_NAME)?, name)? {
                return pointer(memory, assembly + ASSEMBLY_IMAGE);
            }
            node = pointer(memory, node + 8)?;
        }
        Err(Error::Layout("assembly list"))
    }

    /// Finds a class. `namespace` is empty for the game's own classes.
    pub fn class(
        &self,
        memory: &impl Memory,
        image: &str,
        namespace: &str,
        name: &str,
    ) -> Result<Class, Error> {
        let cache = self.image(memory, image)? + IMAGE_CLASS_CACHE;
        let buckets = int(memory, cache + CACHE_SIZE)?;
        if buckets == 0 || buckets > MAX_BUCKETS {
            return Err(Error::Layout("class cache"));
        }
        let mut table = vec![0; buckets as usize * 8];
        memory.read(pointer(memory, cache + CACHE_TABLE)?, &mut table)?;
        for bucket in table.as_chunks().0 {
            let mut class = u64::from_le_bytes(*bucket);
            for _ in 0..MAX_CHAIN {
                if class == 0 {
                    break;
                }
                let space = pointer(memory, class + self.layout.class_namespace);
                if self.known(class).is(memory, name)? && text_is(memory, space?, namespace)? {
                    return Ok(self.known(class));
                }
                class = pointer(memory, class + self.layout.class_next)?;
            }
        }
        Err(Error::Layout("class not found"))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Class {
    address: u64,
    layout: &'static Layout,
}

pub struct Field {
    pub offset: u32,
}

impl Class {
    pub fn is(self, memory: &impl Memory, name: &str) -> Result<bool, Error> {
        text_is(
            memory,
            pointer(memory, self.address + self.layout.class_name)?,
            name,
        )
    }

    pub fn field(self, memory: &impl Memory, name: &str) -> Result<Field, Error> {
        let fields = pointer(memory, self.address + self.layout.class_fields)?;
        let count = int(memory, self.address + self.layout.class_field_count)?;
        if fields == 0 || count > MAX_FIELDS {
            return Err(Error::Layout("field list"));
        }
        for index in 0..u64::from(count) {
            let field = fields + index * FIELD_SIZE;
            if text_is(memory, pointer(memory, field + 8)?, name)? {
                return Ok(Field {
                    offset: int(memory, field + 0x18)?,
                });
            }
        }
        Err(Error::Layout("field not found"))
    }

    /// Reads a static field that holds an object. Zero means null or not initialised yet.
    pub fn static_pointer(self, memory: &impl Memory, name: &str) -> Result<u64, Error> {
        let runtime_info = pointer(memory, self.address + self.layout.class_runtime_info)?;
        if runtime_info == 0 {
            return Ok(0);
        }
        let vtable = pointer(memory, runtime_info + RUNTIME_INFO_VTABLE)?;
        if vtable == 0 {
            return Ok(0);
        }
        let methods = u64::from(int(memory, self.address + self.layout.class_vtable_size)?);
        let statics = pointer(memory, vtable + VTABLE_METHODS + methods * 8)?;
        if statics == 0 {
            return Ok(0);
        }
        let field = self.field(memory, name)?;
        pointer(memory, statics + u64::from(field.offset))
    }
}

/// Reads a `List<T>` where `T` is a 32-bit number or enum.
pub fn int_list(memory: &impl Memory, list: u64) -> Result<Vec<i32>, Error> {
    let items = pointer(memory, list + LIST_ITEMS)?;
    let size = int(memory, list + LIST_SIZE)?;
    if size == 0 || items == 0 {
        return Ok(Vec::new());
    }
    if size > MAX_LIST || u64::from(size) > pointer(memory, items + ARRAY_LENGTH)? {
        return Err(Error::Layout("list"));
    }
    let mut data = vec![0; size as usize * 4];
    memory.read(items + ARRAY_DATA, &mut data)?;
    Ok(data
        .as_chunks()
        .0
        .iter()
        .map(|value| i32::from_le_bytes(*value))
        .collect())
}

/// The data of an array whose elements are `N` bytes long.
fn array<const N: usize>(memory: &impl Memory, array: u64) -> Result<Vec<[u8; N]>, Error> {
    if array == 0 {
        return Ok(Vec::new());
    }
    let length = pointer(memory, array + ARRAY_LENGTH)?;
    if length > MAX_ARRAY {
        return Err(Error::Layout("array"));
    }
    let mut data = vec![0; length as usize * N];
    memory.read(array + ARRAY_DATA, &mut data)?;
    Ok(data.as_chunks().0.to_vec())
}

/// The objects a `Dictionary` with object keys holds.
pub fn dictionary_values(memory: &impl Memory, dictionary: u64) -> Result<Vec<u64>, Error> {
    let entries = pointer(memory, dictionary + DICTIONARY_ENTRIES)?;
    Ok(array::<DICTIONARY_ENTRY>(memory, entries)?
        .iter()
        .filter_map(|entry| entry.last_chunk().map(|value| u64::from_le_bytes(*value)))
        .filter(|value| *value != 0)
        .collect())
}

/// The objects a `Map` holds, whatever its keys are.
pub fn map_values(memory: &impl Memory, map: u64) -> Result<Vec<u64>, Error> {
    let mut values = map_slots(memory, map)?;
    values.retain(|value| *value != 0);
    Ok(values)
}

/// The keys and objects of a `Map` with numbers as keys.
pub fn int_map(memory: &impl Memory, map: u64) -> Result<Vec<(i32, u64)>, Error> {
    let keys = array(memory, pointer(memory, map + MAP_KEYS)?)?;
    let values = map_slots(memory, map)?;
    Ok(keys
        .into_iter()
        .map(i32::from_le_bytes)
        .zip(values)
        .filter(|(_, value)| *value != 0)
        .collect())
}

fn map_slots(memory: &impl Memory, map: u64) -> Result<Vec<u64>, Error> {
    let values = array(memory, pointer(memory, map + MAP_VALUES)?)?;
    Ok(values.into_iter().map(u64::from_le_bytes).collect())
}

/// Reads a short text. Zero gives an empty one.
pub fn text(memory: &impl Memory, address: u64) -> Result<String, Error> {
    if address == 0 {
        return Ok(String::new());
    }
    let length = int(memory, address + TEXT_LENGTH)?;
    if length > MAX_TEXT {
        return Err(Error::Layout("text"));
    }
    let mut data = vec![0; length as usize * 2];
    memory.read(address + TEXT_DATA, &mut data)?;
    let units: Vec<u16> = data
        .as_chunks()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .collect();
    Ok(String::from_utf16_lossy(&units))
}

/// Address of a function exported by a loaded 64-bit module.
fn export(memory: &impl Memory, base: u64, name: &str) -> Result<u64, Error> {
    let header = base + u64::from(int(memory, base + 0x3C)?);
    if bytes::<4>(memory, header)? != *b"PE\0\0" {
        return Err(Error::Layout("module header"));
    }
    let exports = base + u64::from(int(memory, header + 0x88)?);
    let count = int(memory, exports + 0x18)?;
    let table = |slot: u64| Ok::<_, Error>(base + u64::from(int(memory, exports + slot)?));
    let (functions, names, ordinals) = (table(0x1C)?, table(0x20)?, table(0x24)?);
    for index in 0..u64::from(count.min(MAX_BUCKETS)) {
        let address = base + u64::from(int(memory, names + index * 4)?);
        if text_is(memory, address, name)? {
            let ordinal = u16::from_le_bytes(bytes(memory, ordinals + index * 2)?);
            return Ok(base + u64::from(int(memory, functions + u64::from(ordinal) * 4)?));
        }
    }
    Err(Error::Layout("export not found"))
}

/// The address a function reads its result from, if it does nothing else.
fn returned_global(memory: &impl Memory, function: u64) -> Result<u64, Error> {
    let unusual = Err(Error::Layout("mono_get_root_domain"));
    let start: [u8; 8] = bytes(memory, function)?;
    // push rbp; mov rbp, rsp
    let frame = if start.starts_with(&[0x55, 0x48, 0x89, 0xE5]) {
        4
    } else {
        0
    };
    let code: [u8; 8] = bytes(memory, function + frame)?;
    // mov rax, [rip + offset]; then ret or pop rbp
    if code[..3] == [0x48, 0x8B, 0x05] && code[7] == if frame == 0 { 0xC3 } else { 0x5D } {
        let offset = i32::from_le_bytes([code[3], code[4], code[5], code[6]]);
        return Ok((function + frame + 7).wrapping_add_signed(offset.into()));
    }
    // adrp x, page; ldr x0, [x, offset]; ret
    let [page, load, end] = [0, 4, 8].map(|offset| int(memory, function + offset));
    let (page, load) = (page?, load?);
    if page & 0x9F00_0000 != 0x9000_0000
        || load & 0xFFC0_001F != 0xF940_0000
        || load >> 5 & 0x1F != page & 0x1F
        || end? != 0xD65F_03C0
    {
        return unusual;
    }
    let pages = (page >> 5 & 0x7_FFFF) << 2 | page >> 29 & 3;
    // The highest of these 21 bits is the sign.
    let pages = i64::from((pages << 11).cast_signed() >> 11);
    let address = (function & !0xFFF).wrapping_add_signed(pages << 12);
    Ok(address + u64::from(load >> 10 & 0xFFF) * 8)
}

/// How a loaded 64-bit module of a Mac starts.
pub const MACH_O: u32 = 0xFEED_FACF;

/// Address of a symbol in a loaded 64-bit module of a Mac.
fn symbol(memory: &impl Memory, base: u64, name: &str) -> Result<u64, Error> {
    const HEADER: u64 = 0x20;
    const SEGMENT: u32 = 0x19;
    const SYMBOLS: u32 = 2;
    let mut command = base + HEADER;
    let (mut text, mut names, mut table) = (None, None, None);
    for _ in 0..int(memory, base + 0x10)?.min(MAX_COMMANDS) {
        match int(memory, command)? {
            SEGMENT => {
                let segment: [u8; 16] = bytes(memory, command + 8)?;
                let address = pointer(memory, command + 0x18)?;
                if segment.starts_with(b"__TEXT\0") {
                    text = Some(address);
                } else if segment.starts_with(b"__LINKEDIT\0") {
                    names = Some((address, pointer(memory, command + 0x28)?));
                }
            }
            SYMBOLS => {
                let [symbols, count, strings, size] =
                    [8, 0xC, 0x10, 0x14].map(|offset| int(memory, command + offset));
                table = Some((symbols?, count?, strings?, size?));
            }
            _ => {}
        }
        command += u64::from(int(memory, command + 4)?);
    }
    let (Some(text), Some((address, offset)), Some((symbols, count, strings, size))) =
        (text, names, table)
    else {
        return Err(Error::Layout("module header"));
    };
    if count > MAX_SYMBOLS || size > MAX_NAMES {
        return Err(Error::Layout("symbols"));
    }
    // Addresses in the file are as if the module were loaded where it asked to be.
    let slide = base.wrapping_sub(text);
    // Both tables are in the last segment, but their offsets count from the start of the file.
    let place = |at: u32| {
        address
            .wrapping_add(slide)
            .wrapping_add(u64::from(at))
            .wrapping_sub(offset)
    };
    let mut list = vec![0; count as usize * 16];
    memory.read(place(symbols), &mut list)?;
    let mut texts = vec![0; size as usize];
    memory.read(place(strings), &mut texts)?;
    for entry in list.as_chunks::<16>().0 {
        let start = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) as usize;
        let found = texts.get(start..).and_then(|rest| {
            let rest = rest.strip_prefix(name.as_bytes())?;
            (rest.first() == Some(&0)).then_some(())
        });
        // The upper half holds the address, which is zero for symbols of other modules.
        let value = entry
            .last_chunk()
            .map_or(0, |value| u64::from_le_bytes(*value));
        if found.is_some() && value != 0 {
            return Ok(value.wrapping_add(slide));
        }
    }
    Err(Error::Layout("export not found"))
}
