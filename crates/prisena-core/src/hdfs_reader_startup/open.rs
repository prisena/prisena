//! Bind an actual native Open description to an independently qualified source.
//! No description, Layout subtotal or matching BUILD_ID constructs qualification.
use super::SelectedNativeStartupQualification;
use prisena_format_plugin_contract::reader_open_requirements::{self, ImportQuote};
use prisena_format_plugin_host::{HdfsOpenDescription, WorkerConnection};
use std::{alloc::Layout, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OpenSelectionFailure {
    Connection,
    Operation,
    Profile,
    Layout,
    Capacity,
}

/// Exact source-selected requirements. Only the complete Core qualification
/// owner may create this; the native peer's reply cannot fill these fields.
pub(super) struct SelectedOpenProfile {
    pub(super) operation: &'static str,
    pub(super) metadata_digest: [u8; 32],
    pub(super) execution_digest: [u8; 32],
    pub(super) import_layouts: [Layout; 5],
    pub(super) format_bytes: [usize; 5],
}

/// A borrowed, native-only selection. Its constructor requires the otherwise
/// unconstructible complete qualification, and retains the actual description
/// and connection so a later reserve rechecks the same live native owner.
pub(crate) struct SourceImportSelection<'a> {
    qualified: &'a SelectedNativeStartupQualification,
    connection: &'a Arc<WorkerConnection>,
    description: &'a HdfsOpenDescription,
    quote: ImportQuote,
    metadata_bytes: usize,
}
impl SelectedNativeStartupQualification {
    pub(crate) fn check_readiness(
        &self,
        ready: &prisena_format_plugin_host::HostReaderReadiness,
    ) -> Result<(), OpenSelectionFailure> {
        let selected = &self.open;
        if ready.metadata_profile_digest() != &selected.metadata_digest
            || ready.execution_profile_digest() != &selected.execution_digest
            || [
                ready.planning_bytes(),
                ready.working_bytes(),
                ready.quarantine_bytes(),
                ready.control_bytes(),
                ready.control_ipc_bytes(),
            ]
            .into_iter()
            .zip(selected.format_bytes)
            .any(|(actual, expected)| u64::try_from(expected).ok() != Some(actual))
        {
            return Err(OpenSelectionFailure::Profile);
        }
        Ok(())
    }
    pub(crate) fn bind_source_import<'a>(
        &'a self,
        connection: &'a Arc<WorkerConnection>,
        description: &'a HdfsOpenDescription,
        metadata_bytes: usize,
    ) -> Result<SourceImportSelection<'a>, OpenSelectionFailure> {
        if !description.belongs_to_connection(connection) {
            return Err(OpenSelectionFailure::Connection);
        }
        let selected = &self.open;
        if description.operation_key() != selected.operation {
            return Err(OpenSelectionFailure::Operation);
        }
        let requirements = description.requirements();
        if selected.metadata_digest == [0; 32]
            || selected.execution_digest == [0; 32]
            || description.metadata_profile_digest() != selected.metadata_digest
            || requirements.execution_profile_digest.as_slice() != selected.execution_digest
            || [
                requirements.planning_bytes,
                requirements.working_bytes,
                requirements.quarantine_bytes,
                requirements.control_bytes,
                requirements.control_ipc_bytes,
            ]
            .into_iter()
            .zip(selected.format_bytes)
            .any(|(actual, expected)| u64::try_from(expected).ok() != Some(actual))
        {
            return Err(OpenSelectionFailure::Profile);
        }
        let layouts = description
            .native_reply()
            .import_layouts
            .as_ref()
            .ok_or(OpenSelectionFailure::Layout)?;
        for (actual, expected) in [
            layouts.account_fixed.as_ref(),
            layouts.source_fixed.as_ref(),
            layouts.import_gate.as_ref(),
            layouts.readiness_fixed.as_ref(),
            layouts.retirement_observer.as_ref(),
        ]
        .into_iter()
        .zip(selected.import_layouts)
        {
            if reader_open_requirements::decode_layout(actual).ok() != Some(expected) {
                return Err(OpenSelectionFailure::Layout);
            }
        }
        let quote = description
            .import_quote(metadata_bytes)
            .map_err(|_| OpenSelectionFailure::Capacity)?;
        Ok(SourceImportSelection {
            qualified: self,
            connection,
            description,
            quote,
            metadata_bytes,
        })
    }
}
impl SourceImportSelection<'_> {
    pub(crate) fn qualification(&self) -> &SelectedNativeStartupQualification {
        self.qualified
    }
    pub(crate) fn check_current(&self) -> Result<(), OpenSelectionFailure> {
        if self.description.belongs_to_connection(self.connection) {
            Ok(())
        } else {
            Err(OpenSelectionFailure::Connection)
        }
    }
    pub(crate) fn connection(&self) -> &Arc<WorkerConnection> {
        self.connection
    }
    pub(crate) fn metadata_bytes(&self) -> usize {
        self.metadata_bytes
    }
    pub(crate) fn import_quote(&self) -> ImportQuote {
        self.quote
    }
}
