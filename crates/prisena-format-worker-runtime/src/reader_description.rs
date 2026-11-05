//! Read-only selected HDFS Open requirements. No Job/Source/FD, adapter call,
//! task, allocator, account or native qualification is constructed here.
use std::alloc::Layout;

use prisena_format_plugin_contract::grpc_wire::{ReaderImportLayouts, ReaderReadiness};
use prisena_format_plugin_contract::reader_open_requirements::requested_layout;

use crate::hdfs_execution::{HdfsExecutionError, HdfsExecutionOwner};

pub(crate) fn import_layouts() -> Result<ReaderImportLayouts, HdfsExecutionError> {
    // These selected Mutex/Condvar quotes are Darwin-specific; another cohort
    // cannot relabel their numeric fields as actual platform Layouts.
    crate::source_range::hdfs_native_mutex_layout()?;
    Ok(ReaderImportLayouts {
        account_fixed: Some(requested_layout(HdfsExecutionOwner::fixed_control_layout()?)),
        source_fixed: Some(requested_layout(
            crate::AdapterSourceAuthority::reader_fixed_control_layout()?,
        )),
        import_gate: Some(requested_layout(
            crate::reader_job::ReaderGate::control_layout()?,
        )),
        readiness_fixed: Some(requested_layout(Layout::new::<ReaderReadiness>())),
        source_retirement: Some(requested_layout(
            crate::reader_retirement::ReaderRetirement::layout()?,
        )),
        import_retirement: Some(requested_layout(
            crate::reader_retirement::ReaderRetirement::layout()?,
        )),
        format_retirement: Some(requested_layout(
            crate::reader_retirement::ReaderRetirement::layout()?,
        )),
    })
}
