//! Preconstructor TLV source bounds from the loaded Rust executable's actual
//! public Mach-O sections, pinned std destructor storage and selected dyld list.
//! These are NOT Source8 qualification or posthoc allocation measurements.
use super::WorkerConnectionError as E;
use bytes::native_funding::{RequestedLayout, Role};
use std::alloc::Layout;
#[repr(C)]
struct Header {
    magic: u32,
    cpu: u32,
    subtype: u32,
    filetype: u32,
    commands: u32,
    command_bytes: u32,
    flags: u32,
    reserved: u32,
}
#[repr(C)]
struct Command {
    kind: u32,
    bytes: u32,
}
#[repr(C)]
struct Segment {
    kind: u32,
    bytes: u32,
    name: [u8; 16],
    address: u64,
    size: u64,
    fileoff: u64,
    filesize: u64,
    maxprot: u32,
    initprot: u32,
    sections: u32,
    flags: u32,
}
#[repr(C)]
struct Section {
    name: [u8; 16],
    segment: [u8; 16],
    address: u64,
    size: u64,
    offset: u32,
    align: u32,
    reloc: u32,
    relocations: u32,
    flags: u32,
    r1: u32,
    r2: u32,
    r3: u32,
}
unsafe extern "C" {
    fn _dyld_get_image_header(index: u32) -> *const Header;
    fn _dyld_image_count() -> u32;
}
// Exactly the selected primary dyld source fields; not sizeof(pointer) for an
// opaque allocation. Each Rust linkage unit registers its std run_dtors once.
#[repr(C)]
struct Terminator {
    call: unsafe extern "C" fn(*mut u8),
    object: *mut u8,
}
#[repr(C)]
struct Terminators {
    next: *mut Terminators,
    count: usize,
    entries: [Terminator; 7],
}
type RustDtor = (*mut u8, unsafe extern "C" fn(*mut u8));
fn image_template_layout() -> Result<Layout, E> {
    // Public dyld ABI returns the live immutable loaded main-image commands;
    // no allocation, path lookup, image copying or on-disk caller input.
    // Image0 can be a DYLD_INSERT_LIBRARIES image on modern deployments.
    // Select the unique actual loaded executable; never treat a dylib's TLS
    // extent as the Rust source or silently accept an unknown image/type.
    let count = unsafe { _dyld_image_count() };
    let mut executable = None;
    for index in 0..count {
        let candidate = unsafe { _dyld_get_image_header(index) };
        if candidate.is_null() {
            continue;
        }
        let header = unsafe { &*candidate };
        if header.magic == 0xfeedfacf && header.filetype == 2 {
            if executable.is_some() {
                return Err(E::FailedPrecondition);
            }
            executable = Some(candidate);
        }
    }
    let pointer = executable.ok_or(E::FailedPrecondition)?;
    let header = unsafe { &*pointer };
    let begin = (pointer as usize)
        .checked_add(std::mem::size_of::<Header>())
        .ok_or(E::CapacityExceeded)?;
    let end = begin
        .checked_add(header.command_bytes as usize)
        .ok_or(E::CapacityExceeded)?;
    let mut cursor = begin;
    let mut first = None;
    let mut last = 0u64;
    for _ in 0..header.commands {
        if cursor
            .checked_add(std::mem::size_of::<Command>())
            .is_none_or(|n| n > end)
        {
            return Err(E::FailedPrecondition);
        }
        let command = unsafe { &*(cursor as *const Command) };
        let next = cursor
            .checked_add(command.bytes as usize)
            .filter(|n| *n <= end && *n > cursor)
            .ok_or(E::FailedPrecondition)?;
        if command.kind == 0x19 {
            if (command.bytes as usize) < std::mem::size_of::<Segment>() {
                return Err(E::FailedPrecondition);
            }
            let segment = unsafe { &*(cursor as *const Segment) };
            let table = cursor
                .checked_add(std::mem::size_of::<Segment>())
                .ok_or(E::CapacityExceeded)?;
            let table_end = (segment.sections as usize)
                .checked_mul(std::mem::size_of::<Section>())
                .and_then(|n| table.checked_add(n))
                .ok_or(E::CapacityExceeded)?;
            if table_end > next {
                return Err(E::FailedPrecondition);
            }
            for index in 0..segment.sections as usize {
                let at = table
                    .checked_add(
                        index
                            .checked_mul(std::mem::size_of::<Section>())
                            .ok_or(E::CapacityExceeded)?,
                    )
                    .ok_or(E::CapacityExceeded)?;
                let section = unsafe { &*(at as *const Section) };
                if matches!(section.flags & 0xff, 0x11 | 0x12) {
                    let section_end = section
                        .address
                        .checked_add(section.size)
                        .ok_or(E::CapacityExceeded)?;
                    // Mirrors the selected dyld ordered contiguous-template
                    // recipe. Reject reordered/overlapping unfamiliar images.
                    if first.is_none() {
                        first = Some(section.address);
                    } else if section.address < last {
                        return Err(E::FailedPrecondition);
                    }
                    last = section_end;
                }
            }
        }
        cursor = next;
    }
    if cursor != end {
        return Err(E::FailedPrecondition);
    }
    let extent = last
        .checked_sub(first.ok_or(E::FailedPrecondition)?)
        .filter(|n| *n != 0)
        .ok_or(E::FailedPrecondition)?;
    Layout::from_size_align(
        usize::try_from(extent).map_err(|_| E::CapacityExceeded)?,
        std::mem::align_of::<usize>(),
    )
    .map_err(|_| E::CapacityExceeded)
}
pub fn native_raw_reader_thread_tls_requested_layouts() -> Result<[RequestedLayout; 3], E> {
    Ok([
        RequestedLayout {
            role: Role::Backing,
            layout: image_template_layout()?,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<Terminators>(),
        },
        // Pinned std RawVec growth starts at4 non-ZST entries. Actual fixed
        // startup/stop slice creates Tokio CONTEXT's one destructor. The full
        // event/observer/CF path still needs independent actual-source audit. This does not
        // grant an arbitrary TLS/callback family or native panic-hook allowance.
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::array::<RustDtor>(4).map_err(|_| E::CapacityExceeded)?,
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_loaded_main_image_tlv_extent_and_selected_destructor_storage_are_source_layouts() {
        let layouts = native_raw_reader_thread_tls_requested_layouts().unwrap();
        assert!(layouts[0].layout.size() > 0);
        assert_eq!(layouts[1].layout, Layout::new::<Terminators>());
        assert_eq!(layouts[2].layout, Layout::array::<RustDtor>(4).unwrap());
        assert!(std::mem::size_of::<Terminators>() > std::mem::size_of::<*mut Terminators>());
    }
}
