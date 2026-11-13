//! Independently compiled quantities from the selected Worker source.
//!
//! The generator executes closed source getters. These rows are neither a
//! resource profile nor original payment or source qualification. BUILD_ID
//! binds this file and the implementations separately; it is intentionally
//! absent from the numeric table to avoid a self-hashing value.
use std::alloc::Layout;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceLayoutRow {
    pub family: &'static str,
    pub role: &'static str,
    pub requested: Option<(usize, usize)>,
    pub ipc_bytes: usize,
    pub max_simultaneous: usize,
}

/// Exact compiled operation and declaration bounds. This is descriptive data,
/// never a source or current payer, and is checked independently of the peer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceOperationRow {
    pub operation: &'static str,
    pub kind: crate::retained_current::NativeRetainedOperationKind,
    pub max_request_bytes: usize,
    pub max_response_bytes: usize,
    pub host_family: &'static str,
    pub worker_family: &'static str,
    /// Finite producer domain capacity within the existing current, not a source price.
    pub producer_capacity_bytes: usize,
    pub source_digest: [u8; 32],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceLayoutError {
    Target,
    Missing,
    Layout,
}

#[cfg(not(feature = "hdfs-reader-test-barriers"))]
include!("native_source_layouts.generated.rs");
#[cfg(feature = "hdfs-reader-test-barriers")]
include!("native_source_layouts.barriers.generated.rs");

pub fn check_target() -> Result<(), SourceLayoutError> {
    if cfg!(feature = "hdfs-reader-test-barriers") != SOURCE_TEST_BARRIERS
        || std::env::consts::OS != TARGET_OS
        || std::env::consts::ARCH != TARGET_ARCH
        || std::mem::size_of::<usize>() != TARGET_POINTER_BYTES
    {
        return Err(SourceLayoutError::Target);
    }
    Ok(())
}

/// Borrow one independently named source role. Absence is meaningful only for
/// a getter's optional allocation (for example an unboxed task future).
pub fn requested_layout(family: &str, role: &str) -> Result<Option<Layout>, SourceLayoutError> {
    check_target()?;
    let row = ROWS
        .iter()
        .find(|row| row.family == family && row.role == role)
        .ok_or(SourceLayoutError::Missing)?;
    row.requested
        .map(|(bytes, align)| {
            Layout::from_size_align(bytes, align).map_err(|_| SourceLayoutError::Layout)
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_table_preserves_role_alignment_and_optional_allocations() {
        check_target().unwrap();
        for (index, row) in ROWS.iter().enumerate() {
            assert!(!row.family.is_empty() && !row.role.is_empty());
            assert!(
                ROWS[..index]
                    .iter()
                    .all(|previous| { (previous.family, previous.role) != (row.family, row.role) })
            );
            let layout = requested_layout(row.family, row.role).unwrap();
            assert_eq!(
                layout.map(|layout| (layout.size(), layout.align())),
                row.requested
            );
        }
        assert_eq!(
            requested_layout("unknown-source", "unknown-role"),
            Err(SourceLayoutError::Missing)
        );
    }
}

/// Recompute a source operation's joint quantity digest without allocation.
/// Build identity and source qualification are checked independently; a digest
/// never constructs a payer, original loan or callable operation.
pub fn operation_source_digest(
    operation: &SourceOperationRow,
) -> Result<[u8; 32], SourceLayoutError> {
    use sha2::{Digest, Sha256};
    check_target()?;
    let mut digest = Sha256::new();
    digest.update(b"prisena/native-retained-joint-source-quantities/v1\0");
    fn text(digest: &mut Sha256, value: &str) {
        digest.update((value.len() as u64).to_be_bytes());
        digest.update(value.as_bytes());
    }
    text(&mut digest, TARGET_OS);
    text(&mut digest, TARGET_ARCH);
    digest.update((TARGET_POINTER_BYTES as u64).to_be_bytes());
    digest.update([operation.kind as u8]);
    text(&mut digest, operation.operation);
    for value in [
        operation.max_request_bytes,
        operation.max_response_bytes,
        operation.producer_capacity_bytes,
    ] {
        digest.update((value as u64).to_be_bytes());
    }
    if operation.host_family == operation.worker_family {
        return Err(SourceLayoutError::Layout);
    }
    for family in [operation.host_family, operation.worker_family] {
        text(&mut digest, family);
        let count = ROWS.iter().filter(|row| row.family == family).count();
        if count == 0 {
            return Err(SourceLayoutError::Missing);
        }
        digest.update((count as u64).to_be_bytes());
        let mut previous_role = None;
        for row in ROWS.iter().filter(|row| row.family == family) {
            if previous_role.is_some_and(|previous: &str| previous >= row.role) {
                return Err(SourceLayoutError::Layout);
            }
            previous_role = Some(row.role);
            text(&mut digest, row.role);
            match row.requested {
                Some((size, align)) => {
                    Layout::from_size_align(size, align).map_err(|_| SourceLayoutError::Layout)?;
                    if row.ipc_bytes > size || row.max_simultaneous == 0 {
                        return Err(SourceLayoutError::Layout);
                    }
                    digest.update([1]);
                    digest.update((size as u64).to_be_bytes());
                    digest.update((align as u64).to_be_bytes());
                }
                None => {
                    if row.ipc_bytes != 0 || row.max_simultaneous == 0 {
                        return Err(SourceLayoutError::Layout);
                    }
                    digest.update([0]);
                }
            }
            digest.update((row.ipc_bytes as u64).to_be_bytes());
            digest.update((row.max_simultaneous as u64).to_be_bytes());
        }
    }
    Ok(digest.finalize().into())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessSourceRow {
    pub plugin_id: &'static str,
    pub requirements: crate::NativeWorkerProcessSourceRequirements,
}

/// Borrow the independently compiled complete process plan. Missing inputs and
/// unsupported targets stay explicit; a caller cannot substitute its amounts.
pub fn compiled_native_worker_process_source_requirements(
    plugin_id: &str,
) -> Result<crate::NativeWorkerProcessSourceRequirements, SourceLayoutError> {
    check_target()?;
    if !MISSING_SOURCE_FAMILIES.is_empty() {
        return Err(SourceLayoutError::Missing);
    }
    let source = PROCESS_SOURCE_REQUIREMENTS
        .iter()
        .find(|source| source.plugin_id == plugin_id)
        .ok_or(SourceLayoutError::Missing)?;
    source
        .requirements
        .validate()
        .map_err(|_| SourceLayoutError::Layout)?;
    Ok(source.requirements)
}

/// Complete selected runtime controls for one native Open. These are quantities
/// inside the existing original operation; they grant no source or money.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeHdfsOpenSourceRequirements {
    pub bootstrap: crate::reader_open_requirements::BootstrapRequirements,
    pub control_bytes: usize,
    pub control_ipc_bytes: usize,
    pub output_ipc_bytes: usize,
    pub digest: [u8; 32],
}
impl NativeHdfsOpenSourceRequirements {
    pub fn validate(self) -> Result<(), SourceLayoutError> {
        self.bootstrap
            .validate()
            .map_err(|_| SourceLayoutError::Layout)?;
        let live = self
            .bootstrap
            .live_bytes
            .checked_add(self.control_bytes)
            .ok_or(SourceLayoutError::Layout)?;
        let ipc = self
            .bootstrap
            .ipc_bytes
            .checked_add(self.control_ipc_bytes)
            .and_then(|value| value.checked_add(self.output_ipc_bytes))
            .ok_or(SourceLayoutError::Layout)?;
        if self.digest == [0; 32]
            || self.control_bytes == 0
            || self.control_ipc_bytes == 0
            || self.output_ipc_bytes == 0
            || live > 64 * 1024 * 1024
            || ipc > 64 * 1024 * 1024
        {
            return Err(SourceLayoutError::Layout);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenSourceRow {
    pub plugin_id: &'static str,
    pub requirements: NativeHdfsOpenSourceRequirements,
}

pub fn compiled_native_hdfs_open_source_requirements(
    plugin_id: &str,
) -> Result<NativeHdfsOpenSourceRequirements, SourceLayoutError> {
    check_target()?;
    if !MISSING_SOURCE_FAMILIES.is_empty() {
        return Err(SourceLayoutError::Missing);
    }
    let source = OPEN_SOURCE_REQUIREMENTS
        .iter()
        .find(|source| source.plugin_id == plugin_id)
        .ok_or(SourceLayoutError::Missing)?;
    source.requirements.validate()?;
    Ok(source.requirements)
}

/// Actual format source data, independently exported from the compiled plugin.
/// Finite P/W/Q values are domain capacities, never allocation prices or loans.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeHdfsFormatSourceRequirements {
    pub metadata_digest: [u8; 32],
    pub planning_bytes: usize,
    pub working_bytes: usize,
    pub quarantine_bytes: usize,
    pub control_bytes: usize,
}
impl NativeHdfsFormatSourceRequirements {
    pub fn validate(self) -> Result<(), SourceLayoutError> {
        let values = [
            self.planning_bytes,
            self.working_bytes,
            self.quarantine_bytes,
            self.control_bytes,
        ];
        let total = values
            .into_iter()
            .try_fold(0usize, usize::checked_add)
            .ok_or(SourceLayoutError::Layout)?;
        if self.metadata_digest == [0; 32] || values.contains(&0) || total > 64 * 1024 * 1024 {
            return Err(SourceLayoutError::Layout);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FormatSourceRow {
    pub plugin_id: &'static str,
    pub requirements: NativeHdfsFormatSourceRequirements,
}

pub fn compiled_native_hdfs_format_source_requirements(
    plugin_id: &str,
) -> Result<NativeHdfsFormatSourceRequirements, SourceLayoutError> {
    check_target()?;
    if !MISSING_SOURCE_FAMILIES.is_empty() {
        return Err(SourceLayoutError::Missing);
    }
    let selected = FORMAT_SOURCE_REQUIREMENTS
        .iter()
        .find(|source| source.plugin_id == plugin_id)
        .ok_or(SourceLayoutError::Missing)?;
    selected.requirements.validate()?;
    Ok(selected.requirements)
}

/// Independently compiled Reader selection. Serialized quantities do not create
/// payment, a source, credential supply, a process or a startup qualification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderSourceRow {
    pub plugin_id: &'static str,
    pub operation: &'static str,
    pub reading: crate::hdfs_reader::Budget,
    pub transport: crate::hdfs_reader_source::TransportShares,
    pub legacy_namenode: crate::hdfs_reader_source::LegacyNnShares,
    pub capsule_maximum_bytes: usize,
    pub layout_profile: crate::hdfs_reader_source::ReaderLayoutProfile,
    pub partition_control_bytes: usize,
    pub runtime_control_bytes: usize,
    pub runtime_control_ipc_bytes: usize,
    pub source_digest: [u8; 32],
}

pub fn reader_source_digest(source: &ReaderSourceRow) -> Result<[u8; 32], SourceLayoutError> {
    use sha2::{Digest, Sha256};
    check_target()?;
    let mut hash = Sha256::new();
    hash.update(b"prisena/native-reader-selected-source/v1\0");
    fn text(hash: &mut Sha256, value: &str) {
        hash.update((value.len() as u64).to_be_bytes());
        hash.update(value.as_bytes());
    }
    fn number(hash: &mut Sha256, value: u64) {
        hash.update(value.to_be_bytes());
    }
    text(&mut hash, TARGET_OS);
    text(&mut hash, TARGET_ARCH);
    number(&mut hash, TARGET_POINTER_BYTES as u64);
    text(&mut hash, source.plugin_id);
    text(&mut hash, source.operation);
    let budget = source.reading;
    source
        .reading
        .validate()
        .map_err(|_| SourceLayoutError::Layout)?;
    number(&mut hash, budget.operation as u64);
    for value in [
        budget.live_bytes,
        budget.kerberos_bytes,
        budget.decoded_dn_bytes,
        budget.socket_stream_bytes,
        budget.final_control_stream_bytes,
        budget.ipc_live_bytes,
        u64::from(budget.logical_calls_and_segments),
        u64::from(budget.physical_attempts),
        u64::from(budget.namenode_channels),
        u64::from(budget.datanode_attempts),
        u64::from(budget.queued_operations),
        u64::from(budget.owned_tasks),
        u64::from(budget.final_control_calls),
        u64::from(budget.final_control_attempts),
    ] {
        number(&mut hash, value);
    }
    let plan = source.transport;
    for value in [
        u64::from(plan.namenode.calls),
        u64::from(plan.namenode.attempts),
        plan.namenode.stream_bytes,
        u64::from(plan.datanode.segments),
        u64::from(plan.datanode.attempts),
        plan.datanode.decoded_bytes,
        plan.datanode.stream_bytes,
        u64::from(plan.final_control.calls),
        u64::from(plan.final_control.attempts),
        plan.final_control.stream_bytes,
    ] {
        number(&mut hash, value);
    }
    for part in [
        source.legacy_namenode.payload,
        source.legacy_namenode.final_control,
    ] {
        number(&mut hash, u64::from(part.connections));
        number(&mut hash, u64::from(part.calls));
        number(&mut hash, part.stream_bytes);
        number(&mut hash, part.logical_bytes);
    }
    number(&mut hash, source.capsule_maximum_bytes as u64);
    let profile = source.layout_profile;
    for layout in [
        profile.layouts.payment,
        profile.layouts.nn_funding,
        profile.layouts.located_reply,
        profile.layouts.partition,
    ] {
        layout.layout().map_err(|_| SourceLayoutError::Layout)?;
        number(&mut hash, layout.bytes);
        number(&mut hash, layout.alignment);
    }
    number(&mut hash, profile.final_reservation.bytes);
    number(&mut hash, profile.final_reservation.kerberos_bytes);
    number(&mut hash, source.partition_control_bytes as u64);
    number(&mut hash, source.runtime_control_bytes as u64);
    number(&mut hash, source.runtime_control_ipc_bytes as u64);
    for family in [
        "reader.startup.host",
        "reader.startup.child",
        "reader.startup.core",
        "reader.child.control",
    ] {
        text(&mut hash, family);
        let count = ROWS.iter().filter(|row| row.family == family).count();
        if count == 0 {
            return Err(SourceLayoutError::Missing);
        }
        number(&mut hash, count as u64);
        let mut previous_role = None;
        for row in ROWS.iter().filter(|row| row.family == family) {
            if previous_role.is_some_and(|previous: &str| previous >= row.role) {
                return Err(SourceLayoutError::Layout);
            }
            previous_role = Some(row.role);
            text(&mut hash, row.role);
            match row.requested {
                Some((bytes, align)) => {
                    Layout::from_size_align(bytes, align).map_err(|_| SourceLayoutError::Layout)?;
                    if row.ipc_bytes > bytes || row.max_simultaneous == 0 {
                        return Err(SourceLayoutError::Layout);
                    }
                    hash.update([1]);
                    number(&mut hash, bytes as u64);
                    number(&mut hash, align as u64);
                }
                None => {
                    if row.ipc_bytes != 0 || row.max_simultaneous == 0 {
                        return Err(SourceLayoutError::Layout);
                    }
                    hash.update([0]);
                }
            }
            number(&mut hash, row.ipc_bytes as u64);
            number(&mut hash, row.max_simultaneous as u64);
        }
    }
    Ok(hash.finalize().into())
}

pub fn compiled_native_reader_source_requirements(
    plugin_id: &str,
) -> Result<ReaderSourceRow, SourceLayoutError> {
    check_target()?;
    if !MISSING_SOURCE_FAMILIES.is_empty() {
        return Err(SourceLayoutError::Missing);
    }
    let source = *READER_SOURCE_REQUIREMENTS
        .iter()
        .find(|source| source.plugin_id == plugin_id)
        .ok_or(SourceLayoutError::Missing)?;
    if reader_source_digest(&source)? != source.source_digest {
        return Err(SourceLayoutError::Layout);
    }
    Ok(source)
}
