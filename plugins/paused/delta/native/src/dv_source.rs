//! Original covered Add/DV -> original execution W -> official decoder.
//! This module mints no source/Task/account. Masks retain only source-free W.
use super::{
    HeldTableInput,
    range_reader::{HeldRangeScope, RangeError},
};
use bytes::Bytes;
use delta_kernel::actions::deletion_vector::{
    DeletionVectorDescriptor as KernelDescriptor, DeletionVectorStorageType,
};
use delta_kernel::{
    DeltaResult, Engine, EvaluationHandler, FileMeta, FileSlice, JsonHandler, ParquetHandler,
    StorageHandler,
};
use deltalake_core::{
    DeltaTableError,
    delta_datafusion::native_layout,
    kernel::{DeletionVectorDescriptor, StorageType},
};
use prisena_delta::{DeltaDeletionVector, DeltaDvStorage, DeltaInspection};
use prisena_plugin_sdk::{
    blocking_source::ScanCheckpoint,
    query_funding::{FundingError, QueryWorkingOwner, WorkingLease},
};
use std::{fmt, mem::size_of, sync::Arc};
use url::Url;
#[path = "dv_preflight.rs"]
mod preflight;

pub(super) const MAX_PAYLOAD_BYTES: u64 = 32 * 1024;
pub(super) const MAX_ROWS: u64 = 16384;
const MAX_DV_TEXT: usize = 32 * 1024;
fn add(a: usize, b: usize) -> Result<usize, &'static str> {
    a.checked_add(b).ok_or("DV quote arithmetic")
}
fn mul(a: usize, b: usize) -> Result<usize, &'static str> {
    a.checked_mul(b).ok_or("DV quote arithmetic")
}
fn sum(parts: impl IntoIterator<Item = usize>) -> Result<usize, &'static str> {
    parts.into_iter().try_fold(0, add)
}
fn align8(n: usize) -> Result<usize, &'static str> {
    Ok(add(n, 7)? & !7)
}
// Source-only upper from exact Rust field-placement rules, not measured ABI.
fn aggregate(fields: usize, count: usize) -> Result<usize, &'static str> {
    align8(add(fields, mul(7, count + 1)?)?)
}
fn vector_peak(initial: usize, end: usize) -> Result<usize, &'static str> {
    // Selected RawVec growth uses max(required,2*old,min8): before the last
    // growth old<end and new<2*max(end,8), so old+new<=3*max(end,8).
    if end <= initial {
        Ok(initial)
    } else {
        mul(3, initial.max(end).max(8))
    }
}

pub(super) fn profile(inspection: &DeltaInspection) -> Result<(), &'static str> {
    let mut text = 0usize;
    let mut count = 0usize;
    for (index, add) in inspection.active_files.iter().enumerate() {
        if inspection.active_files[..index]
            .iter()
            .any(|old| old.relative_path == add.relative_path)
        {
            return Err("finite DV profile requires distinct original data paths");
        }
        let Some(dv) = &add.deletion_vector else {
            continue;
        };
        count += 1;
        text = text
            .checked_add(dv.identity.path_or_inline.len())
            .ok_or("DV source text arithmetic")?;
        if dv.size_in_bytes < 12
            || dv.size_in_bytes > MAX_PAYLOAD_BYTES
            || dv.cardinality > MAX_ROWS
            || dv
                .identity
                .offset
                .is_some_and(|offset| offset < 1 || offset > i32::MAX as u64)
            || matches!(dv.identity.storage, DeltaDvStorage::UuidRelative)
                && dv.identity.offset.is_none()
            || matches!(dv.identity.storage, DeltaDvStorage::Inline) && dv.identity.offset.is_some()
        {
            return Err("finite original DV descriptor profile");
        }
    }
    if count > 16 || text > MAX_DV_TEXT {
        return Err("finite original DV count/text profile");
    }
    Ok(())
}
pub(super) fn core_descriptor(
    dv: &DeltaDeletionVector,
) -> deltalake_core::DeltaResult<DeletionVectorDescriptor> {
    let refused = || DeltaTableError::Generic("original DV scalar range".into());
    Ok(DeletionVectorDescriptor {
        storage_type: match dv.identity.storage {
            DeltaDvStorage::Inline => StorageType::Inline,
            DeltaDvStorage::UuidRelative => StorageType::UuidRelativePath,
        },
        path_or_inline_dv: dv.identity.path_or_inline.clone(),
        offset: dv
            .identity
            .offset
            .map(i32::try_from)
            .transpose()
            .map_err(|_| refused())?,
        size_in_bytes: i32::try_from(dv.size_in_bytes).map_err(|_| refused())?,
        cardinality: i64::try_from(dv.cardinality).map_err(|_| refused())?,
    })
}
pub(super) fn core_matches(
    original: &DeltaDeletionVector,
    descriptor: &DeletionVectorDescriptor,
) -> bool {
    let storage = match original.identity.storage {
        DeltaDvStorage::Inline => StorageType::Inline,
        DeltaDvStorage::UuidRelative => StorageType::UuidRelativePath,
    };
    descriptor.storage_type == storage
        && descriptor.path_or_inline_dv == original.identity.path_or_inline
        && descriptor.offset.and_then(|n| u64::try_from(n).ok()) == original.identity.offset
        && u64::try_from(descriptor.size_in_bytes).ok() == Some(original.size_in_bytes)
        && u64::try_from(descriptor.cardinality).ok() == Some(original.cardinality)
}

#[derive(Debug)]
pub(super) enum Error {
    Profile(&'static str),
    Funding(FundingError),
    Interrupted(deltalake_core::datafusion::error::DataFusionError),
    Source {
        cause: RangeError,
        _bridge: WorkingLease,
    },
    Kernel {
        // Field order covers the kernel Box through its actual deallocation.
        cause: Box<delta_kernel::Error>,
        _decoder: WorkingLease,
        _bridge: WorkingLease,
    },
    Invalid {
        reason: &'static str,
        _bridge: WorkingLease,
    },
}
// The original W receipts stay outside the Box, after its cause field. They
// cover both the kernel payload Drop and the Box allocation deallocation.
fn kernel_failure_owner_bytes() -> usize {
    std::alloc::Layout::new::<delta_kernel::Error>().size()
}
fn kernel_failure(
    cause: delta_kernel::Error,
    decoder: WorkingLease,
    bridge: WorkingLease,
) -> Error {
    Error::Kernel {
        cause: Box::new(cause),
        _decoder: decoder,
        _bridge: bridge,
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Profile(reason) | Self::Invalid { reason, .. } => f.write_str(reason),
            Self::Funding(cause) => cause.fmt(f),
            Self::Interrupted(cause) => cause.fmt(f),
            Self::Source { cause, .. } => cause.fmt(f),
            Self::Kernel { cause, .. } => cause.fmt(f),
        }
    }
}
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Funding(cause) => Some(cause),
            Self::Source { cause, .. } => Some(cause),
            Self::Kernel { cause, .. } => Some(cause.as_ref()),
            Self::Interrupted(cause) => Some(cause),
            _ => None,
        }
    }
}
impl From<FundingError> for Error {
    fn from(cause: FundingError) -> Self {
        Self::Funding(cause)
    }
}
struct Check<'a>(&'a ScanCheckpoint);
impl preflight::Control for Check<'_> {
    type Error = deltalake_core::datafusion::error::DataFusionError;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        (self.0)()
    }
}
fn preflight_failure(
    error: preflight::Error<deltalake_core::datafusion::error::DataFusionError>,
    bridge: WorkingLease,
) -> Error {
    match error {
        preflight::Error::Interrupted(cause) => Error::Interrupted(cause),
        preflight::Error::Invalid(reason)
        | preflight::Error::Unsupported(reason)
        | preflight::Error::Limit(reason) => Error::Invalid {
            reason,
            _bridge: bridge,
        },
    }
}
/// Per-original physical execution only. No Scope/Task/source callback escapes.
pub(super) struct PaidMask {
    mask: Vec<bool>,
    highest: Option<u64>,
    cardinality: u64,
    allocation_rows: u64,
    // All payload/control fields are dropped before the original W receipt.
    _decoder: WorkingLease,
}
impl PaidMask {
    pub(super) fn view(&self) -> deltalake_core::delta_datafusion::DeltaDvMaskView<'_> {
        deltalake_core::delta_datafusion::DeltaDvMaskView {
            keep_mask: &self.mask,
            physical_rows_allocation_bound: self.allocation_rows,
        }
    }
    pub(super) fn validate_complete(&self, decoded_rows: u64) -> Result<(), &'static str> {
        if decoded_rows != self.allocation_rows
            || self.highest.is_some_and(|highest| highest >= decoded_rows)
            || self.cardinality > decoded_rows
        {
            return Err("DV contradicts complete actual physical rows");
        }
        Ok(())
    }
}
struct MaskEngine {
    base: Arc<dyn Engine>,
    storage: Arc<MaskStorage>,
}
impl Engine for MaskEngine {
    fn evaluation_handler(&self) -> Arc<dyn EvaluationHandler> {
        self.base.evaluation_handler()
    }
    fn storage_handler(&self) -> Arc<dyn StorageHandler> {
        self.storage.clone()
    }
    fn json_handler(&self) -> Arc<dyn JsonHandler> {
        self.base.json_handler()
    }
    fn parquet_handler(&self) -> Arc<dyn ParquetHandler> {
        self.base.parquet_handler()
    }
}
// Full SDK Bytes already belong to the original W/read ledger. This facade
// serves ONLY that original whole object; it never reads/reopens/resolves I/O.
struct MaskStorage {
    root: Url,
    relative: Option<String>,
    bytes: Option<Bytes>,
}
impl StorageHandler for MaskStorage {
    fn read_files(
        &self,
        files: Vec<FileSlice>,
    ) -> DeltaResult<Box<dyn Iterator<Item = DeltaResult<Bytes>>>> {
        if files.len() != 1 || files[0].1.is_some() {
            return Err(delta_kernel::Error::generic(
                "checked DV requires one original whole object",
            ));
        }
        let url = &files[0].0;
        let path = url.as_str().strip_prefix(self.root.as_str());
        let valid = url.query().is_none()
            && url.fragment().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && path
                .zip(self.relative.as_deref())
                .is_some_and(|(encoded, relative)| {
                    super::original_input::original_path_matches(encoded, relative)
                });
        if !valid {
            return Err(delta_kernel::Error::generic(
                "checked DV changed original member identity",
            ));
        }
        let bytes = self.bytes.as_ref().ok_or_else(|| {
            delta_kernel::Error::generic("inline DV unexpectedly requested a file")
        })?;
        Ok(Box::new(std::iter::once(Ok(bytes.clone()))))
    }
    fn list_from(&self, _: &Url) -> DeltaResult<Box<dyn Iterator<Item = DeltaResult<FileMeta>>>> {
        Err(delta_kernel::Error::generic("checked DV forbids listing"))
    }
    fn copy_atomic(&self, _: &Url, _: &Url) -> DeltaResult<()> {
        Err(delta_kernel::Error::generic("checked DV is read only"))
    }
    fn put(&self, _: &Url, _: Bytes, _: bool) -> DeltaResult<()> {
        Err(delta_kernel::Error::generic("checked DV is read only"))
    }
    fn head(&self, _: &Url) -> DeltaResult<FileMeta> {
        Err(delta_kernel::Error::generic("checked DV forbids head"))
    }
    fn delete(&self, _: &Url) -> DeltaResult<()> {
        Err(delta_kernel::Error::generic("checked DV is read only"))
    }
}
/// Exact entered one-bucket/container families. These are source uppers;
/// compiled ABI/allocator tests remain separate and cannot derive this sum.
fn decoder_bytes(summary: preflight::Summary) -> Result<usize, &'static str> {
    let s = |n: u64| usize::try_from(n).map_err(|_| "DV quoted extent");
    // Rust BTree leaf fields: parent8,index2,len2,11keys*u32,11values*Vec24.
    let leaf = aggregate(8 + 2 + 2 + 11 * 4 + 11 * 24, 5)?;
    // Store max Vec24 plus tag<=8; container adds u16 key. All exact selected
    // source fields align<=8; no invented repr/private mirror exists here.
    let store = aggregate(24 + 8, 2)?;
    let container = aggregate(store + 2, 2)?;
    let runs = s(summary.run_intervals)?;
    sum([
        s(summary.decoded_capacity_bytes)?,
        mul(s(summary.maps)?, leaf)?,
        mul(s(summary.containers)?, 9 + container)?,
        mul(s(summary.array_values)?, 2)?,
        mul(s(summary.bitmap_containers)?, 8192)?,
        if runs == 0 {
            0
        } else {
            add(mul(4, runs)?, mul(4, 4usize.max(mul(3, runs)?))?)?
        },
        s(summary.highest.map_or(0, |highest| highest + 1))?,
        native_layout::arc_bytes::<PaidMask>().map_err(|_| "DV mask owner Layout")?,
        // This one actual Box replaces the old inline native-error control
        // term. It is not borrowed from mask/roaring/formatting source terms.
        kernel_failure_owner_bytes(),
    ])
}
fn bridge_bytes(
    root: &Url,
    dv: &DeltaDeletionVector,
    relative: Option<&str>,
) -> Result<usize, &'static str> {
    let prefix = dv.identity.path_or_inline.len().saturating_sub(20);
    let literal = "deletion_vector_".len() + ".bin".len() + usize::from(prefix != 0);
    let relative_len = sum([prefix, literal, 36])?;
    let absolute = add(root.as_str().len(), mul(3, relative_len)?)?;
    let external = matches!(dv.identity.storage, DeltaDvStorage::UuidRelative);
    // fmt::format initially reserves at most twice its literal estimate.
    // RawVec growth old+new is <=3*max(initial,final). Keep each actual
    // independent eager diagnostic, not an arbitrary formatting margin.
    let formatted = |literal: usize, args: usize| mul(3, mul(2, literal)?.max(add(literal, args)?));
    let eager = if external {
        sum([
            formatted("size_in_bytes doesn't fit in usize for ".len(), absolute)?,
            formatted("No deletion vector data for ".len(), absolute)?,
            formatted(
                "Offset  doesn't fit in usize for ".len(),
                add(absolute, "Some(2147483647)".len())?,
            )?,
        ])?
    } else {
        0
    };
    let storage_failure = [
        "checked DV requires one original whole object",
        "checked DV changed original member identity",
        "inline DV unexpectedly requested a file",
        "checked DV forbids listing",
        "checked DV is read only",
        "checked DV forbids head",
    ]
    .into_iter()
    .map(str::len)
    .max()
    .unwrap_or(0);
    sum([
        native_layout::arc_bytes::<MaskEngine>().map_err(|_| "DV engine Layout")?,
        native_layout::arc_bytes::<MaskStorage>().map_err(|_| "DV storage Layout")?,
        root.as_str().len(),
        relative.map_or(0, str::len),
        dv.identity.path_or_inline.len(),
        if external {
            sum([
                // Original public absolute_path: UUID decode16, formatted relative
                // name, Url::join. Actual read then clones its resolved path once.
                16,
                formatted(literal, add(prefix, 36)?)?,
                vector_peak(relative_len, absolute)?,
                absolute,
                size_of::<FileSlice>(),
                size_of::<std::iter::Once<DeltaResult<Bytes>>>(),
            ])?
        } else {
            0
        },
        eager,
        storage_failure,
    ])
}

pub(super) struct FileRows {
    pub(super) active_index: usize,
    pub(super) allocation_rows: u64,
}

/// Actual original Fn4 is the sole caller. The original W is borrowed here;
/// helper metadata uses original P and Data/decoder work uses only this W.
pub(super) fn load(
    held: &HeldTableInput,
    ranges: &HeldRangeScope,
    file: FileRows,
    working: &QueryWorkingOwner,
    checkpoint: &ScanCheckpoint,
    base: Arc<dyn Engine>,
    root: &Url,
) -> Result<Option<Arc<PaidMask>>, Error> {
    let FileRows {
        active_index: index,
        allocation_rows,
    } = file;
    let input = &held.session.inspection;
    let add = input
        .active_files
        .get(index)
        .ok_or(Error::Profile("DV original Add index"))?;
    let Some(dv) = &add.deletion_vector else {
        return Ok(None);
    };
    if allocation_rows > MAX_ROWS {
        return Err(Error::Profile("DV allocation rows outside selected family"));
    }
    profile(input).map_err(Error::Profile)?;
    let member = match dv.identity.storage {
        DeltaDvStorage::Inline => None,
        DeltaDvStorage::UuidRelative => {
            let super::row_source::RowSources::Bound(bound) = &held.session.row_sources else {
                return Err(Error::Profile("DV requires original held sources"));
            };
            let mut found = bound
                .deletion_vectors
                .iter()
                .filter(|entry| entry.active_index == index);
            let entry = found
                .next()
                .ok_or(Error::Profile("DV original member missing"))?;
            if found.next().is_some() {
                return Err(Error::Profile("DV original member repeated"));
            }
            Some(entry.id)
        }
    };
    let relative = member
        .map(|id| {
            held.session
                .source
                .member_path(id)
                .map_err(|_| Error::Profile("DV original member path"))
        })
        .transpose()?;
    let relative = relative
        .map(|path| {
            path.to_str()
                .ok_or(Error::Profile("DV original UTF8 member"))
        })
        .transpose()?;
    let bridge = working.reserve(bridge_bytes(root, dv, relative).map_err(Error::Profile)?)?;
    (checkpoint)().map_err(Error::Interrupted)?;
    let bytes = match member {
        None => None,
        Some(member) => match ranges.deletion_vector_bytes(member, working.clone()) {
            Ok(bytes) => Some(bytes),
            Err(cause) => {
                return Err(Error::Source {
                    cause,
                    _bridge: bridge,
                });
            }
        },
    };
    let mut control = Check(checkpoint);
    let preflight = match &bytes {
        None => preflight::preflight_inline(
            &dv.identity.path_or_inline,
            dv.size_in_bytes,
            dv.cardinality,
            allocation_rows,
            preflight::Limits::default(),
            &mut control,
        ),
        Some(bytes) => preflight::preflight_external(
            bytes,
            dv.identity.offset,
            dv.size_in_bytes,
            dv.cardinality,
            allocation_rows,
            preflight::Limits::default(),
            &mut control,
        ),
    };
    let summary = match preflight {
        Ok(summary) => summary,
        Err(cause) => return Err(preflight_failure(cause, bridge)),
    };
    if dv
        .max_row_index
        .is_some_and(|declared| summary.highest != Some(declared))
    {
        return Err(Error::Invalid {
            reason: "declared DV maximum differs from original bitmap",
            _bridge: bridge,
        });
    }
    let mask = decode_checked(
        DecodeInput {
            dv,
            allocation_rows,
            root,
            relative,
            bytes,
            base,
        },
        summary,
        working,
        bridge,
    )?;
    (checkpoint)().map_err(Error::Interrupted)?;
    Ok(Some(mask))
}
struct DecodeInput<'a> {
    dv: &'a DeltaDeletionVector,
    allocation_rows: u64,
    root: &'a Url,
    relative: Option<&'a str>,
    bytes: Option<Bytes>,
    base: Arc<dyn Engine>,
}
// This private function starts only after original binding and borrowed byte
// preflight. It admits no source and consumes the caller's same original W.
fn decode_checked(
    input: DecodeInput<'_>,
    summary: preflight::Summary,
    working: &QueryWorkingOwner,
    bridge: WorkingLease,
) -> Result<Arc<PaidMask>, Error> {
    let DecodeInput {
        dv,
        allocation_rows,
        root,
        relative,
        bytes,
        base,
    } = input;
    // This new official decoder enters kernel trace sites. A process-ever flag
    // is not admission; require the actual current NoSubscriber and fixed OFF
    // filters on this real Fn4 thread before its first constructor request.
    if !super::constructor_diagnostics::ConstructorDiagnostics::CurrentNoSubscriber.admitted() {
        return Err(Error::Invalid {
            reason: "DV current diagnostics profile",
            _bridge: bridge,
        });
    }
    let decoder = working.reserve(decoder_bytes(summary).map_err(Error::Profile)?)?;
    let descriptor = KernelDescriptor {
        storage_type: match dv.identity.storage {
            DeltaDvStorage::Inline => DeletionVectorStorageType::Inline,
            DeltaDvStorage::UuidRelative => DeletionVectorStorageType::PersistedRelative,
        },
        path_or_inline_dv: dv.identity.path_or_inline.clone(),
        offset: dv.identity.offset.map(|n| n as i32),
        size_in_bytes: dv.size_in_bytes as i32,
        cardinality: dv.cardinality as i64,
    };
    let storage = Arc::new(MaskStorage {
        root: root.clone(),
        relative: relative.map(str::to_owned),
        bytes,
    });
    let engine = Arc::new(MaskEngine { base, storage });
    let result = delta_kernel::scan::state::DvInfo::from(descriptor)
        .get_selection_vector(engine.as_ref(), root);
    let mask = match result {
        Ok(Some(mask)) => mask,
        Ok(None) => {
            return Err(Error::Invalid {
                reason: "official DV returned no mask",
                _bridge: bridge,
            });
        }
        Err(cause) => {
            return Err(kernel_failure(cause, decoder, bridge));
        }
    };
    // Independent consistency checks do not authorize the earlier allocation:
    // that was bounded and prepaid from the borrowed grammar's actual maximum.
    if mask.len() as u64 != summary.highest.map_or(0, |highest| highest + 1)
        || mask.iter().filter(|&&keep| !keep).count() as u64 != summary.cardinality
    {
        return Err(Error::Invalid {
            reason: "official DV output differs from checked original bitmap",
            _bridge: bridge,
        });
    }
    drop(engine); // Iterator/handler/Bytes/root payloads precede bridge refund.
    drop(bridge);
    Ok(Arc::new(PaidMask {
        mask,
        highest: summary.highest,
        cardinality: summary.cardinality,
        allocation_rows,
        _decoder: decoder,
    }))
}

/// Temporary paid path value only. The caller must still observe it through
/// the original native Root grant; this value carries no open/read authority.
pub(crate) struct CapturedDvPath {
    path: std::path::PathBuf,
    _lease: prisena_capture::CaptureReservation,
}
impl CapturedDvPath {
    pub(crate) fn as_path(&self) -> &std::path::Path {
        &self.path
    }
}
pub(crate) fn observe_path(
    dv: &DeltaDeletionVector,
    root: &std::path::Path,
    runtime: &prisena_capture::CaptureRuntime,
) -> Result<Option<CapturedDvPath>, prisena_format_worker_runtime::AdapterFailure> {
    use prisena_format_worker_runtime::AdapterFailure;
    let error = || AdapterFailure::new("deltaInvalidMetadata", "original-DV-path");
    if matches!(dv.identity.storage, DeltaDvStorage::Inline) {
        return Ok(None);
    }
    let root_text = super::original_input::canonical_root_text(root).ok_or_else(error)?;
    let amount = (|| -> Result<usize, &'static str> {
        let root_url = add(mul(3, root_text.len())?, 8)?;
        let prefix = dv
            .identity
            .path_or_inline
            .len()
            .checked_sub(20)
            .ok_or("DV UUID suffix")?;
        let literal = "deletion_vector_".len() + ".bin".len() + usize::from(prefix != 0);
        let relative_len = sum([prefix, literal, 36])?;
        let absolute = add(root_url, mul(3, relative_len)?)?;
        // Original root parse/mutation/decode, descriptor String, public UUID
        // resolution, Url::join, to_file_path and retained relative PathBuf.
        sum([
            "file:///".len(),
            vector_peak("file:///".len(), root_url)?,
            vector_peak(0, root_url)?,
            root_text.len(),
            dv.identity.path_or_inline.len(),
            16,
            mul(3, mul(2, literal)?.max(relative_len))?,
            vector_peak(relative_len, absolute)?,
            vector_peak(0, absolute)?,
            absolute,
            // Exact owned AdapterFailure/Kernel path error prefix, not data.
            size_of::<AdapterFailure>(),
            size_of::<delta_kernel::Error>(),
            // A syntactically allowed UUID suffix can still overflow z85 or
            // decode its padded tail to<16 bytes. Preserve/pay the real kernel
            // error before mapping it into the original Open failure.
            "Failed to decode DV uuid".len().max(vector_peak(
                0,
                "invalid length: expected 16 bytes, found ".len() + 2,
            )?),
            "deltaInvalidMetadata".len() + "original-DV-path".len(),
        ])
    })()
    .map_err(|_| error())?;
    let lease = runtime
        .reserve(prisena_capture::ResourceDelta::default().working_bytes(amount as u64))
        .map_err(super::super::capture_failure)?;
    let original = KernelDescriptor {
        storage_type: DeletionVectorStorageType::PersistedRelative,
        path_or_inline_dv: dv.identity.path_or_inline.clone(),
        offset: dv.identity.offset.and_then(|n| i32::try_from(n).ok()),
        size_in_bytes: i32::try_from(dv.size_in_bytes).map_err(|_| error())?,
        cardinality: i64::try_from(dv.cardinality).map_err(|_| error())?,
    };
    let root_url = super::original_input::canonical_root_url(root_text).map_err(|_| error())?;
    let url = original
        .absolute_path(root_url.get_url())
        .map_err(|_| error())?
        .ok_or_else(error)?;
    if url.scheme() != "file"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(error());
    }
    let absolute = url.to_file_path().map_err(|_| error())?;
    let relative = absolute.strip_prefix(root).map_err(|_| error())?;
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err(error());
    }
    Ok(Some(CapturedDvPath {
        path: relative.to_owned(),
        _lease: lease,
    }))
}

#[cfg(test)]
#[path = "dv_payment_tests.rs"]
mod payment_tests;
