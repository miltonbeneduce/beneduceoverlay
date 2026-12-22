//! Just enough of the 64-bit Mono runtime's layout to find a class and read its fields.

use crate::{Error, Memory};

// Offsets for `mono-2.0-bdwgc.dll`, 64-bit.
const DOMAIN_ASSEMBLIES: u64 = 0xA0;
const ASSEMBLY_NAME: u64 = 0x10;
const ASSEMBLY_IMAGE: u64 = 0x60;
const IMAGE_CLASS_CACHE: u64 = 0x4D0;
const CACHE_SIZE: u64 = 0x18;
const CACHE_TABLE: u64 = 0x20;
const CLASS_NAME: u64 = 0x48;
const CLASS_NAMESPACE: u64 = 0x50;
const CLASS_VTABLE_SIZE: u64 = 0x5C;
const CLASS_FIELDS: u64 = 0x98;
const CLASS_RUNTIME_INFO: u64 = 0xD0;
const CLASS_FIELD_COUNT: u64 = 0x100;
const CLASS_NEXT: u64 = 0x108;
const RUNTIME_INFO_VTABLE: u64 = 0x8;
const VTABLE_METHODS: u64 = 0x48;
const FIELD_SIZE: u64 = 0x20;
const LIST_ITEMS: u64 = 0x10;
const LIST_SIZE: u64 = 0x18;
const ARRAY_LENGTH: u64 = 0x18;
const ARRAY_DATA: u64 = 0x20;

// Limits that stop a changed layout from turning into an endless walk.
const MAX_ASSEMBLIES: usize = 2_000;
const MAX_BUCKETS: u32 = 1 << 20;
const MAX_CHAIN: usize = 10_000;
const MAX_FIELDS: u32 = 10_000;
const MAX_LIST: u32 = 64;

fn bytes<const N: usize>(memory: &impl Memory, address: u64) -> Result<[u8; N], Error> {
    let mut buffer = [0; N];
    memory.read(address, &mut buffer)?;
    Ok(buffer)
}

pub fn pointer(memory: &impl Memory, address: u64) -> Result<u64, Error> {
    bytes(memory, address).map(u64::from_le_bytes)
}

fn int(memory: &impl Memory, address: u64) -> Result<u32, Error> {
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
}

impl Runtime {
    pub fn attach(memory: &impl Memory, base: u64) -> Result<Self, Error> {
        let function = export(memory, base, "mono_get_root_domain")?;
        // mov rax, [rip + offset]; ret
        let code: [u8; 8] = bytes(memory, function)?;
        if code[..3] != [0x48, 0x8B, 0x05] || code[7] != 0xC3 {
            return Err(Error::Layout("mono_get_root_domain"));
        }
        let offset = i32::from_le_bytes([code[3], code[4], code[5], code[6]]);
        let domain = pointer(memory, (function + 7).wrapping_add_signed(offset.into()))?;
        if domain == 0 {
            return Err(Error::Layout("root domain"));
        }
        Ok(Self { domain })
    }

    fn image(&self, memory: &impl Memory, name: &str) -> Result<u64, Error> {
        let mut node = pointer(memory, self.domain + DOMAIN_ASSEMBLIES)?;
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

    /// Finds a class outside any namespace.
    pub fn class(&self, memory: &impl Memory, image: &str, name: &str) -> Result<Class, Error> {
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
                if text_is(memory, pointer(memory, class + CLASS_NAME)?, name)?
                    && text_is(memory, pointer(memory, class + CLASS_NAMESPACE)?, "")?
                {
                    return Ok(Class(class));
                }
                class = pointer(memory, class + CLASS_NEXT)?;
            }
        }
        Err(Error::Layout("class not found"))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Class(u64);

pub struct Field {
    pub offset: u32,
}

impl Class {
    pub fn field(self, memory: &impl Memory, name: &str) -> Result<Field, Error> {
        let fields = pointer(memory, self.0 + CLASS_FIELDS)?;
        let count = int(memory, self.0 + CLASS_FIELD_COUNT)?;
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
        let runtime_info = pointer(memory, self.0 + CLASS_RUNTIME_INFO)?;
        if runtime_info == 0 {
            return Ok(0);
        }
        let vtable = pointer(memory, runtime_info + RUNTIME_INFO_VTABLE)?;
        if vtable == 0 {
            return Ok(0);
        }
        let methods = u64::from(int(memory, self.0 + CLASS_VTABLE_SIZE)?);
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
