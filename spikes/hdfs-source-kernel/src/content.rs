//! Detached non-secret content; allocation and source authority remain external.
use crate::{BlockContentView, ClosedFileShape, FileContentView};

pub const MAX_CONTENT_COMPONENT_BYTES: usize = 16 * 1024 * 1024;

/// Opaque initialized caller storage, not an admitted block or source grant.
/// Equality is available for storage-preservation checks; fields stay private.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ContentBlockSlot {
    pool_start: u32,
    pool_len: u32,
    block_id: u64,
    generation_stamp: u64,
    offset: u64,
    length: u64,
}
impl ContentBlockSlot {
    pub const EMPTY: Self = Self {
        pool_start: 0,
        pool_len: 0,
        block_id: 0,
        generation_stamp: 0,
        offset: 0,
        length: 0,
    };
}
/// Used element extents and compiled inline wrapper layout only. Caller pays
/// complete backing allocations, controls and simultaneous original/fresh copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentCopyRequirements {
    pub block_slots: usize,
    pub pool_bytes: usize,
    pub element_bytes: usize,
    pub block_slot_alignment: usize,
    pub wrapper_bytes: usize,
    pub wrapper_alignment: usize,
    pub component_bytes: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentCopyErrorKind {
    Capacity,
    Limit,
    Arithmetic,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentCopyError {
    pub kind: ContentCopyErrorKind,
    pub message: &'static str,
}
impl core::fmt::Display for ContentCopyError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "HDFS content {:?}: {}", self.kind, self.message)
    }
}
impl core::error::Error for ContentCopyError {}
/// Single-use immutable content-copy quote; no allocation or funding grant.
/// The plan deliberately has no Debug representation:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::ContentCopyPlan;
/// fn dump(plan: ContentCopyPlan<'_>) { std::println!("{:?}", plan); }
/// ```
pub struct ContentCopyPlan<'shape> {
    content: FileContentView<'shape>,
    requirements: ContentCopyRequirements,
}
/// Complete non-secret content in caller storage; no bound source authority.
/// The original wire and semantic scratch are not retained. The caller must
/// pay complete destination allocations and retain that payment through aliases.
///
/// The copied view cannot escape its block storage, even with a longer arena:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::*;
/// fn escape_slots<'a>(plan: ContentCopyPlan<'_>, pools: &'a mut [u8])
///     -> DetachedFileWitness<'a> {
///     let mut slots = [ContentBlockSlot::EMPTY; 2];
///     plan.copy_into(&mut slots, pools).unwrap()
/// }
/// ```
/// Nor can it escape its pool-byte arena:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::*;
/// fn escape_arena<'a>(plan: ContentCopyPlan<'_>, slots: &'a mut [ContentBlockSlot])
///     -> DetachedFileWitness<'a> {
///     let mut pools = [0; 4];
///     plan.copy_into(slots, &mut pools).unwrap()
/// }
/// ```
/// Caller pool storage cannot be reused while the copied view is still used:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::*;
/// fn mutate(plan: ContentCopyPlan<'_>, slots: &mut [ContentBlockSlot], pools: &mut [u8]) {
///     let witness = plan.copy_into(slots, pools).unwrap();
///     pools[0] = 7;
///     let _ = witness.length();
/// }
/// ```
/// The typed destination has the same exclusive lifetime:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::*;
/// fn mutate(plan: ContentCopyPlan<'_>, slots: &mut [ContentBlockSlot], pools: &mut [u8]) {
///     let witness = plan.copy_into(slots, pools).unwrap();
///     slots[0] = ContentBlockSlot::EMPTY;
///     let _ = witness.length();
/// }
/// ```
/// A block projection borrows its witness rather than exposing an arena lifetime:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::*;
/// fn escape<'a>(witness: DetachedFileWitness<'a>) -> BlockContentView<'a> {
///     witness.block(0).unwrap()
/// }
/// ```
/// There is no private token/replica access on retained content:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::DetachedFileWitness;
/// fn access(witness: DetachedFileWitness<'_>) { let _ = witness.access(0); }
/// ```
/// There is no whole-witness Debug representation:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::DetachedFileWitness;
/// fn dump(witness: DetachedFileWitness<'_>) { std::println!("{:?}", witness); }
/// ```
pub struct DetachedFileWitness<'destination> {
    slots: &'destination [ContentBlockSlot],
    pools: &'destination [u8],
    file_id: u64,
    length: u64,
    mtime: u64,
}
/// Quote a detached copy of an admitted immutable shape's complete main vector.
/// Generic source/Job binding and joint original/fresh/copy payment remain external.
/// This never copies tokens, replica metadata or the redundant tail.
pub fn plan_content_copy<'shape>(
    shape: &'shape ClosedFileShape<'_, '_>,
) -> Result<ContentCopyPlan<'shape>, ContentCopyError> {
    let content = shape.content();
    let mut pool_bytes = 0usize;
    for ordinal in 0..content.block_count() {
        let block = admitted_block(&content, ordinal);
        pool_bytes = pool_bytes
            .checked_add(block.pool_id.len())
            .ok_or(ContentCopyError {
                kind: ContentCopyErrorKind::Arithmetic,
                message: "pool extent",
            })?;
    }
    let element_bytes = core::mem::size_of::<ContentBlockSlot>()
        .checked_mul(content.block_count())
        .and_then(|slots| slots.checked_add(pool_bytes))
        .ok_or(ContentCopyError {
            kind: ContentCopyErrorKind::Arithmetic,
            message: "element extent",
        })?;
    let wrapper_bytes = core::mem::size_of::<DetachedFileWitness<'_>>();
    let component_bytes = element_bytes
        .checked_add(wrapper_bytes)
        .ok_or(ContentCopyError {
            kind: ContentCopyErrorKind::Arithmetic,
            message: "component extent",
        })?;
    if component_bytes > MAX_CONTENT_COMPONENT_BYTES {
        return Err(ContentCopyError {
            kind: ContentCopyErrorKind::Limit,
            message: "content component bytes",
        });
    }
    let requirements = ContentCopyRequirements {
        block_slots: content.block_count(),
        pool_bytes,
        element_bytes,
        block_slot_alignment: core::mem::align_of::<ContentBlockSlot>(),
        wrapper_bytes,
        wrapper_alignment: core::mem::align_of::<DetachedFileWitness<'_>>(),
        component_bytes,
    };
    Ok(ContentCopyPlan {
        content,
        requirements,
    })
}

fn admitted_block<'a>(content: &'a FileContentView<'_>, ordinal: usize) -> BlockContentView<'a> {
    // The plan borrows a privately constructed, immutable admitted shape.
    // Its count is the exact initialized main-vector prefix; every pool span
    // is in the original status and was UTF-8 checked before that shape escaped.
    content
        .block(ordinal)
        .expect("admitted immutable content block")
}

impl ContentCopyPlan<'_> {
    pub fn requirements(&self) -> ContentCopyRequirements {
        self.requirements
    }
    /// Consume this quote and exclusive destination slices. All capacity checks
    /// precede any write; unused suffixes stay unchanged. Success retains only
    /// used immutable destination prefixes, never the input shape/wire/scratch.
    pub fn copy_into<'destination>(
        self,
        blocks: &'destination mut [ContentBlockSlot],
        pool_bytes: &'destination mut [u8],
    ) -> Result<DetachedFileWitness<'destination>, ContentCopyError> {
        // No destination mutation before both complete extents are admitted.
        if blocks.len() < self.requirements.block_slots
            || pool_bytes.len() < self.requirements.pool_bytes
        {
            return Err(ContentCopyError {
                kind: ContentCopyErrorKind::Capacity,
                message: "caller content storage",
            });
        }
        let blocks = &mut blocks[..self.requirements.block_slots];
        let pool_bytes = &mut pool_bytes[..self.requirements.pool_bytes];
        let mut start = 0;
        for (ordinal, slot) in blocks.iter_mut().enumerate() {
            let block = admitted_block(&self.content, ordinal);
            // Exact aggregate was checked against 16 MiB before any write;
            // all positive prefixes and individual spans therefore fit u32.
            let end = start + block.pool_id.len();
            pool_bytes[start..end].copy_from_slice(block.pool_id.as_bytes());
            *slot = ContentBlockSlot {
                pool_start: start as u32,
                pool_len: block.pool_id.len() as u32,
                block_id: block.block_id,
                generation_stamp: block.generation_stamp,
                offset: block.offset,
                length: block.length,
            };
            start = end;
        }
        Ok(DetachedFileWitness {
            slots: blocks,
            pools: pool_bytes,
            file_id: self.content.file_id(),
            length: self.content.length(),
            mtime: self.content.modification_time(),
        })
    }
}
impl DetachedFileWitness<'_> {
    pub fn same_file_content(&self, fresh: &ClosedFileShape<'_, '_>) -> bool {
        let content = fresh.content();
        (self.file_id, self.length, self.mtime, self.slots.len())
            == (
                content.file_id(),
                content.length(),
                content.modification_time(),
                content.block_count(),
            )
            && (0..self.slots.len()).all(|i| {
                self.block(i)
                    .zip(content.block(i))
                    .is_some_and(|(a, b)| a == b)
            })
    }
    pub fn same_stored_content(&self, other: &DetachedFileWitness<'_>) -> bool {
        (self.file_id, self.length, self.mtime, self.slots.len())
            == (other.file_id, other.length, other.mtime, other.slots.len())
            && (0..self.slots.len()).all(|i| {
                self.block(i)
                    .zip(other.block(i))
                    .is_some_and(|(a, b)| a == b)
            })
    }
    pub fn file_id(&self) -> u64 {
        self.file_id
    }
    pub fn length(&self) -> u64 {
        self.length
    }
    pub fn modification_time(&self) -> u64 {
        self.mtime
    }
    pub fn block_count(&self) -> usize {
        self.slots.len()
    }
    pub fn block(&self, ordinal: usize) -> Option<BlockContentView<'_>> {
        let slot = self.slots.get(ordinal)?;
        let start = slot.pool_start as usize;
        let end = start.checked_add(slot.pool_len as usize)?;
        Some(BlockContentView {
            pool_id: core::str::from_utf8(self.pools.get(start..end)?).ok()?,
            block_id: slot.block_id,
            generation_stamp: slot.generation_stamp,
            offset: slot.offset,
            length: slot.length,
        })
    }
}
