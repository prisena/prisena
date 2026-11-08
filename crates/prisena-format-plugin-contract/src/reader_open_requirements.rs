//! Read-only arithmetic over the selected Runtime's actual named Layouts.
//!
//! Native startup/build/cohort and the independently selected source profile
//! must be checked before using a peer description. These descriptive values
//! cannot qualify a source, create money or construct a Job/account. String
//! bounds cover accepted backing capacity, including last-one-wins protobuf
//! fields; matching final string lengths alone is insufficient.

use std::alloc::Layout;

use crate::grpc_wire::{ReaderImportLayouts, ReaderRequestedLayout};

pub const JOB_ID_CAPACITY_BOUND: usize = 128;
/// Source reference, opaque revision, connection, binding, window, epoch,
/// display name and display path, in the actual SourceInfo field order.
pub const SOURCE_STRING_CAPACITY_BOUNDS: [usize; 8] = [
    crate::MAX_ID_BYTES,
    crate::MAX_ID_BYTES,
    crate::MAX_ID_BYTES,
    crate::MAX_ID_BYTES,
    crate::MAX_ID_BYTES,
    crate::MAX_ID_BYTES,
    crate::MAX_SOURCE_PATH_BYTES,
    2 * crate::MAX_SOURCE_PATH_BYTES,
];
pub const WITNESS_BYTE_LIMIT: usize = 32 * 1024 * 1024;
pub const OPERATION_BYTE_LIMIT: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DescriptionError {
    Layout,
    Capacity,
}

/// Source-selected descriptors of the SAME original bootstrap reservation.
/// Arithmetic validation does not create payment or source qualification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BootstrapRequirements {
    pub live_bytes: usize,
    pub ipc_bytes: usize,
}
impl BootstrapRequirements {
    pub fn validate(self) -> Result<(), DescriptionError> {
        if self.live_bytes == 0
            || self.live_bytes > OPERATION_BYTE_LIMIT
            || self.ipc_bytes == 0
            || self.ipc_bytes > self.live_bytes
        {
            return Err(DescriptionError::Capacity);
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImportQuote {
    /// SourceRoot: exact metadata buffer plus account and retained source.
    pub witness_bytes: usize,
    /// Original Open: import gate, retained readiness and observer. This is
    /// separate from the Format profile's WORK/VALUES/Q requirements.
    pub open_control_bytes: usize,
    /// Separate original VALUES share, never borrowed from import WORK.
    pub bootstrap_values_bytes: usize,
    pub bootstrap_ipc_bytes: usize,
    /// Distinct original shares; SourceRoot and Open/Format never reuse one
    /// queue/control allocation or a returned balance as fresh capacity.
    pub source_retirement_bytes: usize,
    pub import_retirement_bytes: usize,
    pub format_retirement_bytes: usize,
}

/// Preserve each actual requested Layout's alignment; this is not a Rust type
/// name, opaque amount echo or a native qualification constructor.
pub fn requested_layout(layout: Layout) -> ReaderRequestedLayout {
    ReaderRequestedLayout {
        size_bytes: layout.size() as u64,
        alignment: layout.align() as u64,
    }
}

pub fn decode_layout(value: Option<&ReaderRequestedLayout>) -> Result<Layout, DescriptionError> {
    let value = value.ok_or(DescriptionError::Layout)?;
    let bytes = usize::try_from(value.size_bytes).map_err(|_| DescriptionError::Layout)?;
    let alignment = usize::try_from(value.alignment).map_err(|_| DescriptionError::Layout)?;
    if bytes == 0 {
        return Err(DescriptionError::Layout);
    }
    Layout::from_size_align(bytes, alignment).map_err(|_| DescriptionError::Layout)
}

/// Bounds every accepted backing allocation; no strings or owners are created.
pub fn validate_source_capacities(capacities: [usize; 8]) -> Result<(), DescriptionError> {
    if capacities
        .into_iter()
        .zip(SOURCE_STRING_CAPACITY_BOUNDS)
        .any(|(actual, bound)| actual > bound)
    {
        return Err(DescriptionError::Capacity);
    }
    Ok(())
}

/// Shared source-bound calculation used by Host before any metadata FD/Submit.
/// Role sender layouts cover their actual fixed-frame/controller/epilogue
/// ownership. They describe requested storage; native qualification and real
/// original payments remain separate and cannot be created by this arithmetic.
pub fn import_quote(
    layouts: &ReaderImportLayouts,
    metadata_bytes: usize,
) -> Result<ImportQuote, DescriptionError> {
    if metadata_bytes == 0 || metadata_bytes > crate::hdfs_source_metadata::MAX_METADATA_BYTES {
        return Err(DescriptionError::Capacity);
    }
    let account = decode_layout(layouts.account_fixed.as_ref())?;
    let source = decode_layout(layouts.source_fixed.as_ref())?;
    let gate = decode_layout(layouts.import_gate.as_ref())?;
    let readiness = decode_layout(layouts.readiness_fixed.as_ref())?;
    let source_retirement = decode_layout(layouts.source_retirement.as_ref())?;
    let import_retirement = decode_layout(layouts.import_retirement.as_ref())?;
    let format_retirement = decode_layout(layouts.format_retirement.as_ref())?;
    // Actual Job binding is inline in account_fixed, with no String backing.
    let account_strings = 2 * crate::MAX_ID_BYTES;
    // SourceInfo owns all eight strings. SourceGrant additionally clones the
    // source reference; account owns separate source/epoch strings above, with its actual Job inline.
    let source_strings = SOURCE_STRING_CAPACITY_BOUNDS
        .into_iter()
        .try_fold(3 * crate::MAX_ID_BYTES, usize::checked_add)
        .ok_or(DescriptionError::Capacity)?;
    // Actual readiness clones Job/source/revision/epoch and owns five 32-byte
    // buffers, including the nested execution-profile digest.
    let readiness_payload = JOB_ID_CAPACITY_BOUND + 3 * crate::MAX_ID_BYTES + 5 * 32;
    let witness_bytes = metadata_bytes
        .checked_add(account.size())
        .and_then(|v| v.checked_add(account_strings))
        .and_then(|v| v.checked_add(source.size()))
        .and_then(|v| v.checked_add(source_strings))
        .and_then(|v| v.checked_add(source_retirement.size()))
        .filter(|v| *v <= WITNESS_BYTE_LIMIT)
        .ok_or(DescriptionError::Capacity)?;
    let open_control_bytes = gate
        .size()
        .checked_add(readiness.size())
        .and_then(|v| v.checked_add(readiness_payload))
        .and_then(|v| v.checked_add(import_retirement.size()))
        .and_then(|v| v.checked_add(format_retirement.size()))
        .filter(|v| *v <= OPERATION_BYTE_LIMIT)
        .ok_or(DescriptionError::Capacity)?;
    Ok(ImportQuote {
        witness_bytes,
        open_control_bytes,
        bootstrap_values_bytes: 0,
        bootstrap_ipc_bytes: 0,
        source_retirement_bytes: source_retirement.size(),
        import_retirement_bytes: import_retirement.size(),
        format_retirement_bytes: format_retirement.size(),
    })
}

/// The native caller supplies independently selected bootstrap descriptors.
/// The legacy descriptive layout subtotal has no bootstrap allowance.
pub fn import_quote_with_bootstrap(
    layouts: &ReaderImportLayouts,
    metadata_bytes: usize,
    bootstrap: BootstrapRequirements,
) -> Result<ImportQuote, DescriptionError> {
    bootstrap.validate()?;
    let mut quote = import_quote(layouts, metadata_bytes)?;
    quote
        .open_control_bytes
        .checked_add(bootstrap.live_bytes)
        .filter(|n| *n <= OPERATION_BYTE_LIMIT)
        .ok_or(DescriptionError::Capacity)?;
    quote.bootstrap_values_bytes = bootstrap.live_bytes;
    quote.bootstrap_ipc_bytes = bootstrap.ipc_bytes;
    Ok(quote)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layouts() -> ReaderImportLayouts {
        let value = || Some(requested_layout(Layout::from_size_align(64, 8).unwrap()));
        ReaderImportLayouts {
            account_fixed: value(),
            source_fixed: value(),
            import_gate: value(),
            readiness_fixed: value(),
            source_retirement: value(),
            import_retirement: value(),
            format_retirement: value(),
        }
    }

    #[test]
    fn reader_open_quote_keeps_witness_and_open_control_separate() {
        let q = import_quote(&layouts(), 100).unwrap();
        assert_eq!(
            q.witness_bytes,
            // SourceInfo, SourceGrant reference and the original Job's two
            // source/revision aliases all remain on this witness payer.
            100 + 3 * 64 + 2 * 96 + 9 * 96 + 3 * 4096
        );
        assert_eq!(q.open_control_bytes, 4 * 64 + 128 + 3 * 96 + 5 * 32);
        assert_eq!(
            (
                q.source_retirement_bytes,
                q.import_retirement_bytes,
                q.format_retirement_bytes
            ),
            (64, 64, 64)
        );
        assert_eq!(
            import_quote(&layouts(), 101).unwrap().witness_bytes,
            q.witness_bytes + 1
        );
        assert!(import_quote(&layouts(), 0).is_err());
        assert!(
            import_quote(
                &layouts(),
                crate::hdfs_source_metadata::MAX_METADATA_BYTES + 1
            )
            .is_err()
        );
    }

    #[test]
    fn reader_open_description_rejects_missing_layout_overflow_and_capacity_not_length() {
        let mut missing = layouts();
        missing.import_gate = None;
        assert_eq!(import_quote(&missing, 1), Err(DescriptionError::Layout));
        let mut overflow = layouts();
        overflow.account_fixed = Some(ReaderRequestedLayout {
            size_bytes: u64::MAX,
            alignment: 8,
        });
        assert!(import_quote(&overflow, 1).is_err());
        let mut alignment = layouts();
        alignment.source_fixed.as_mut().unwrap().alignment = 3;
        assert!(import_quote(&alignment, 1).is_err());
        validate_source_capacities(SOURCE_STRING_CAPACITY_BOUNDS).unwrap();
        let mut capacities = SOURCE_STRING_CAPACITY_BOUNDS;
        capacities[1] += 1;
        assert_eq!(
            validate_source_capacities(capacities),
            Err(DescriptionError::Capacity)
        );
    }

    #[test]
    fn reader_open_widest_description_fits_existing_control_bound() {
        use crate::grpc_wire::{
            CallContext, ContractIdentity, DescribeHdfsOpenReply, ReaderFormatRequirements,
        };
        use prost::Message;
        let reply = DescribeHdfsOpenReply {
            context: Some(CallContext {
                worker_epoch: Some("e".repeat(crate::MAX_ID_BYTES)),
                connection_epoch: u64::MAX,
            }),
            operation_key: Some("o".repeat(crate::MAX_OPERATION_KEY_BYTES)),
            build_id: Some(crate::BUILD_ID.into()),
            contract: Some(ContractIdentity {
                version: Some("v".repeat(crate::MAX_ID_BYTES)),
                descriptor_sha256: Some("d".repeat(64)),
                semantic_sha256: Some("s".repeat(64)),
                contract_sha256: Some("c".repeat(64)),
            }),
            catalog_sha256: Some("c".repeat(64)),
            target_operating_system: Some("macos".into()),
            target_architecture: Some("aarch64".into()),
            target_pointer_width: 64,
            metadata_profile_digest: vec![1; 32],
            requirements: Some(ReaderFormatRequirements {
                execution_profile_digest: vec![2; 32],
                planning_bytes: u64::MAX,
                working_bytes: u64::MAX,
                quarantine_bytes: u64::MAX,
                control_bytes: u64::MAX,
                control_ipc_bytes: u64::MAX,
                output_ipc_bytes: u64::MAX,
            }),
            import_layouts: Some(layouts()),
        };
        // An encoded transport bound only, never an allocation quote.
        assert!(reply.encoded_len() <= crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES);
    }
    #[test]
    fn bootstrap_values_and_ipc_are_independent_from_the_old_import_work_subtotal() {
        let legacy = import_quote(&layouts(), 100).unwrap();
        assert_eq!(
            (legacy.bootstrap_values_bytes, legacy.bootstrap_ipc_bytes),
            (0, 0)
        );
        let selected = BootstrapRequirements {
            live_bytes: 8192,
            ipc_bytes: 4096,
        };
        let quote = import_quote_with_bootstrap(&layouts(), 100, selected).unwrap();
        assert_eq!(quote.open_control_bytes, legacy.open_control_bytes);
        assert_eq!(
            (quote.bootstrap_values_bytes, quote.bootstrap_ipc_bytes),
            (8192, 4096)
        );
        for selected in [
            BootstrapRequirements {
                live_bytes: 0,
                ipc_bytes: 1,
            },
            BootstrapRequirements {
                live_bytes: 1,
                ipc_bytes: 0,
            },
            BootstrapRequirements {
                live_bytes: 1,
                ipc_bytes: 2,
            },
            BootstrapRequirements {
                live_bytes: OPERATION_BYTE_LIMIT,
                ipc_bytes: 1,
            },
        ] {
            assert!(import_quote_with_bootstrap(&layouts(), 100, selected).is_err());
        }
    }
}

/// Funding-only metadata preparation quantities; this is not a format profile,
/// Reader Source/authority, Job, account, original money or qualification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KnownStructuralPreparationRequirements {
    digest: [u8; 32],
    metadata_control_bytes: usize,
    initial_control_bytes: usize,
    bootstrap: BootstrapRequirements,
}
impl KnownStructuralPreparationRequirements {
    pub fn digest(self) -> [u8; 32] {
        self.digest
    }
    pub fn metadata_control_bytes(self) -> usize {
        self.metadata_control_bytes
    }
    pub fn initial_control_bytes(self) -> usize {
        self.initial_control_bytes
    }
    pub fn bootstrap(self) -> BootstrapRequirements {
        self.bootstrap
    }
    /// # Safety
    /// Caller is the selected compiled source factory and independently derives
    /// COMPLETE actual metadata/account/cancel/bootstrap/phase constructors and
    /// overlap quantities. No generic F/T, received amount/Role/fixture subtotal
    /// may choose these parts. This constructor creates DATA ONLY, never credit.
    pub unsafe fn from_source_compiled_parts(
        digest: [u8; 32],
        metadata_control_bytes: usize,
        initial_control_bytes: usize,
        bootstrap: BootstrapRequirements,
    ) -> Result<Self, DescriptionError> {
        bootstrap.validate()?;
        if digest == [0; 32]
            || metadata_control_bytes == 0
            || initial_control_bytes == 0
            || metadata_control_bytes
                .checked_add(initial_control_bytes)
                .and_then(|n| n.checked_add(bootstrap.live_bytes))
                .is_none_or(|n| n > OPERATION_BYTE_LIMIT)
        {
            return Err(DescriptionError::Capacity);
        }
        Ok(Self {
            digest,
            metadata_control_bytes,
            initial_control_bytes,
            bootstrap,
        })
    }
}

/// Private financial metadata key; not a catalogued format operation or Source.
pub const KNOWN_STRUCTURAL_PREPARATION_OPERATION: &str = "native.financial.prepare";
