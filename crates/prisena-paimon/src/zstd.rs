//! Single-frame Zstandard metadata decoding into caller-owned storage.
//!
//! The caller prepays and retains source, output, aligned context storage and
//! native-call/stack/error allowances. This function allocates nothing, uses no
//! streaming/dictionary context, and never frees a static context. Success is
//! codec validation only: it grants no OCF record, source or native authority.
//! Calls into C are synchronous and cannot be interrupted mid-call; checkpoint
//! failure after a call prevents publication of its output.

use std::fmt;
use std::mem::{MaybeUninit, size_of};
use zstd_safe::zstd_sys as sys;

pub const MAX_STORED_BYTES: usize = 1024 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
pub const MAX_WORKSPACE_BYTES: usize = 128 * 1024;
pub const MAX_WINDOW_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_INTERNAL_BLOCKS: usize = 256;
const VERSION_NUMBER: u32 = 10507;
// The generated C macro bindings are signed; safe's typed constants preserve
// the unsigned 64-bit ABI sentinel values used by frameContentSize.
const CONTENT_SIZE_UNKNOWN: u64 = zstd_safe::CONTENTSIZE_UNKNOWN;
const CONTENT_SIZE_ERROR: u64 = zstd_safe::CONTENTSIZE_ERROR;

/// Fixed errors never allocate or detach an interruption from its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    RuntimeVersion,
    WorkspaceEstimate,
    StoredLimit,
    OutputLimit,
    WorkspaceLimit,
    WorkspaceTooSmall,
    WorkspaceAlignment,
    FrameHeader,
    TruncatedHeader,
    UnsupportedFrame,
    Dictionary,
    WindowLimit,
    FrameExtent,
    InternalBlockLimit,
    ReservedBlock,
    MultipleFramesOrTrailing,
    DeclaredOutputLimit,
    ContextInitialization,
    DecodedOutputLimit,
    NativeMemoryDenied,
    Decode,
    ContentSizeMismatch,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::RuntimeVersion => "Zstandard runtime is outside the selected 1.5.7 cohort",
            Self::WorkspaceEstimate => {
                "Zstandard context estimate exceeds its fixed workspace ceiling"
            }
            Self::StoredLimit => "Zstandard stored metadata exceeds 1 MiB",
            Self::OutputLimit => "Zstandard destination exceeds 1 MiB",
            Self::WorkspaceLimit => "Zstandard workspace exceeds 128 KiB",
            Self::WorkspaceTooSmall => {
                "Zstandard workspace is smaller than the native context estimate"
            }
            Self::WorkspaceAlignment => "Zstandard workspace must be aligned to eight bytes",
            Self::FrameHeader => "Invalid Zstandard frame header",
            Self::TruncatedHeader => "Truncated Zstandard frame header",
            Self::UnsupportedFrame => "Metadata requires one ordinary Zstandard frame",
            Self::Dictionary => "Zstandard metadata dictionary IDs are not admitted",
            Self::WindowLimit => "Zstandard frame window exceeds 8 MiB",
            Self::FrameExtent => "Invalid or truncated Zstandard frame extent",
            Self::InternalBlockLimit => "Zstandard metadata exceeds 256 internal blocks",
            Self::ReservedBlock => "Zstandard metadata has a reserved internal block type",
            Self::MultipleFramesOrTrailing => {
                "Zstandard metadata has additional frames or trailing bytes"
            }
            Self::DeclaredOutputLimit => {
                "Zstandard declared content exceeds the supplied destination"
            }
            Self::ContextInitialization => "Cannot initialize the caller-owned Zstandard context",
            Self::DecodedOutputLimit => {
                "Zstandard decoded content exceeds the supplied destination"
            }
            Self::NativeMemoryDenied => "Zstandard static context refused additional native memory",
            Self::Decode => "Invalid Zstandard metadata payload or checksum",
            Self::ContentSizeMismatch => "Zstandard decoded and declared content sizes differ",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Debug, PartialEq, Eq)]
pub enum ZstdError<E> {
    Interrupted(E),
    Invalid(Error),
}

impl<E: fmt::Display> fmt::Display for ZstdError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(error) => error.fmt(formatter),
            Self::Invalid(error) => error.fmt(formatter),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for ZstdError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(error) => Some(error),
            Self::Invalid(error) => Some(error),
        }
    }
}

/// Native context bytes only. It excludes caller buffers, Rust values, C stack,
/// errors and allocator overhead, and is not a complete working reservation.
pub fn workspace_bytes() -> Result<usize, Error> {
    // SAFETY: Both queries take no pointers and allocate no storage in 1.5.7.
    let (version, bytes) = unsafe { (sys::ZSTD_versionNumber(), sys::ZSTD_estimateDCtxSize()) };
    if version != VERSION_NUMBER {
        return Err(Error::RuntimeVersion);
    }
    if bytes == 0 || bytes > MAX_WORKSPACE_BYTES {
        return Err(Error::WorkspaceEstimate);
    }
    Ok(bytes)
}

fn is_error(code: usize) -> bool {
    // SAFETY: The native error classifier accepts every size_t value.
    unsafe { sys::ZSTD_isError(code) != 0 }
}

fn decode_error(code: usize) -> Error {
    // SAFETY: Called with a native error result; the classifier allocates nothing.
    match unsafe { sys::ZSTD_getErrorCode(code) } {
        sys::ZSTD_ErrorCode::ZSTD_error_dstSize_tooSmall => Error::DecodedOutputLimit,
        sys::ZSTD_ErrorCode::ZSTD_error_memory_allocation => Error::NativeMemoryDenied,
        _ => Error::Decode,
    }
}

/// Bound internal block iteration before invoking either native body scan.
/// This validates storage extents, not entropy coding or regenerated sizes.
fn frame_blocks<E>(
    stored: &[u8],
    frame: &sys::ZSTD_FrameHeader,
    checkpoint: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), ZstdError<E>> {
    let checksum_bytes = if frame.checksumFlag == 0 { 0 } else { 4 };
    let payload_end = stored
        .len()
        .checked_sub(checksum_bytes)
        .ok_or(ZstdError::Invalid(Error::FrameExtent))?;
    let mut position = usize::try_from(frame.headerSize)
        .ok()
        .filter(|offset| *offset <= payload_end)
        .ok_or(ZstdError::Invalid(Error::FrameExtent))?;
    let mut blocks = 0;
    loop {
        let header_end = position
            .checked_add(3)
            .filter(|offset| *offset <= payload_end)
            .ok_or(ZstdError::Invalid(Error::FrameExtent))?;
        let bytes = &stored[position..header_end];
        let header = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]);
        blocks += 1;
        if blocks > MAX_INTERNAL_BLOCKS {
            return Err(ZstdError::Invalid(Error::InternalBlockLimit));
        }
        let kind = (header >> 1) & 3;
        if kind == 3 {
            return Err(ZstdError::Invalid(Error::ReservedBlock));
        }
        let stored_size = if kind == 1 { 1 } else { (header >> 3) as usize };
        position = header_end
            .checked_add(stored_size)
            .filter(|offset| *offset <= payload_end)
            .ok_or(ZstdError::Invalid(Error::FrameExtent))?;
        if blocks.is_multiple_of(64) {
            checkpoint().map_err(ZstdError::Interrupted)?;
        }
        if header & 1 != 0 {
            return if position == payload_end {
                Ok(())
            } else {
                Err(ZstdError::Invalid(Error::MultipleFramesOrTrailing))
            };
        }
    }
}

/// Decode exactly one ordinary frame without allocating inside this function.
///
/// `workspace` supplies at least `workspace_bytes()` bytes and at most 128 KiB;
/// the u64 slice and explicit alignment check satisfy the native eight-byte
/// contract. Source/output/workspace borrows must stay disjoint. Unknown frame
/// content sizes are admitted under the supplied output ceiling; a known size
/// larger than that ceiling refuses before context construction. A checked
/// prepass admits at most 256 internal blocks and checks interruption every 64
/// blocks; ordinary small frames retain the three surrounding checkpoints.
///
/// On any error, including the final checkpoint, output is unpublished scratch.
/// The caller must retain all covering owners and must not consume partial
/// output. The context is initialized anew each call and has no free operation.
pub fn decode<E>(
    stored: &[u8],
    output: &mut [u8],
    workspace: &mut [u64],
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<usize, ZstdError<E>> {
    checkpoint().map_err(ZstdError::Interrupted)?;
    if stored.len() > MAX_STORED_BYTES {
        return Err(ZstdError::Invalid(Error::StoredLimit));
    }
    if output.len() > MAX_OUTPUT_BYTES {
        return Err(ZstdError::Invalid(Error::OutputLimit));
    }
    let workspace_size = workspace
        .len()
        .checked_mul(size_of::<u64>())
        .filter(|bytes| *bytes <= MAX_WORKSPACE_BYTES)
        .ok_or(ZstdError::Invalid(Error::WorkspaceLimit))?;
    let required = workspace_bytes().map_err(ZstdError::Invalid)?;
    if workspace_size < required {
        return Err(ZstdError::Invalid(Error::WorkspaceTooSmall));
    }
    if workspace.as_ptr().align_offset(8) != 0 {
        return Err(ZstdError::Invalid(Error::WorkspaceAlignment));
    }

    let mut frame = MaybeUninit::<sys::ZSTD_FrameHeader>::zeroed();
    // SAFETY: The header has its exact generated C layout and writable storage;
    // the immutable source slice is valid for the stated byte count. The parser
    // is allocation-free and may report incomplete input without filling it.
    let header = unsafe {
        sys::ZSTD_getFrameHeader(frame.as_mut_ptr(), stored.as_ptr().cast(), stored.len())
    };
    if is_error(header) {
        return Err(ZstdError::Invalid(Error::FrameHeader));
    }
    if header != 0 {
        return Err(ZstdError::Invalid(Error::TruncatedHeader));
    }
    // SAFETY: A zero native result fills a valid ordinary/skippable header.
    let frame = unsafe { frame.assume_init() };
    if frame.frameType != sys::ZSTD_FrameType_e::ZSTD_frame {
        return Err(ZstdError::Invalid(Error::UnsupportedFrame));
    }
    if frame.dictID != 0 {
        return Err(ZstdError::Invalid(Error::Dictionary));
    }
    if frame.windowSize > MAX_WINDOW_BYTES {
        return Err(ZstdError::Invalid(Error::WindowLimit));
    }
    if frame.frameContentSize == CONTENT_SIZE_ERROR {
        return Err(ZstdError::Invalid(Error::FrameHeader));
    }
    if frame.frameContentSize != CONTENT_SIZE_UNKNOWN
        && frame.frameContentSize > output.len() as u64
    {
        return Err(ZstdError::Invalid(Error::DeclaredOutputLimit));
    }
    frame_blocks(stored, &frame, &mut checkpoint)?;
    // SAFETY: The extent scanner only reads the bounded immutable source. It
    // returns the first frame extent, not authority for a concatenated series.
    let extent = unsafe { sys::ZSTD_findFrameCompressedSize(stored.as_ptr().cast(), stored.len()) };
    if is_error(extent) {
        return Err(ZstdError::Invalid(Error::FrameExtent));
    }
    if extent != stored.len() {
        return Err(ZstdError::Invalid(Error::MultipleFramesOrTrailing));
    }
    checkpoint().map_err(ZstdError::Interrupted)?;

    // SAFETY: The caller-owned arena is writable, at least the exact context
    // estimate, eight-byte aligned, and remains live through the synchronous
    // call. No dictionary, streaming, legacy or allocating context API is used.
    let context =
        unsafe { sys::ZSTD_initStaticDCtx(workspace.as_mut_ptr().cast(), workspace_size) };
    if context.is_null() {
        return Err(ZstdError::Invalid(Error::ContextInitialization));
    }
    // SAFETY: Rust's mutable slices provide disjoint live writable destinations;
    // their actual lengths are the native capacities. The source is one exact
    // ordinary frame. The static context never grows/mallocs, and must not be
    // passed to ZSTD_freeDCtx. This call does not publish the resulting bytes.
    let decoded = unsafe {
        sys::ZSTD_decompressDCtx(
            context,
            output.as_mut_ptr().cast(),
            output.len(),
            stored.as_ptr().cast(),
            stored.len(),
        )
    };
    if is_error(decoded) {
        return Err(ZstdError::Invalid(decode_error(decoded)));
    }
    if decoded > output.len() {
        return Err(ZstdError::Invalid(Error::DecodedOutputLimit));
    }
    if frame.frameContentSize != CONTENT_SIZE_UNKNOWN && frame.frameContentSize != decoded as u64 {
        return Err(ZstdError::Invalid(Error::ContentSizeMismatch));
    }
    checkpoint().map_err(ZstdError::Interrupted)?;
    Ok(decoded)
}

#[cfg(test)]
#[path = "zstd_tests.rs"]
mod tests;
