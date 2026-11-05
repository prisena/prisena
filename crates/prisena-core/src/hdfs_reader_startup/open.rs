//! Bind an actual native Open description to an independently qualified source.
//! No description, Layout subtotal or matching BUILD_ID constructs qualification.
use super::SelectedNativeStartupQualification;
use prisena_format_plugin_contract::grpc_wire::ReaderImportLayouts;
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
    pub(super) import_layouts: SelectedImportLayouts,
    pub(super) format_bytes: [usize; 6],
}

/// Each role is selected independently from the actual compiled source. Equal
/// totals, swapped roles or a peer's descriptions cannot satisfy this match.
pub(super) struct SelectedImportLayouts {
    pub(super) account: Layout,
    pub(super) source: Layout,
    pub(super) import_gate: Layout,
    pub(super) readiness: Layout,
    pub(super) source_retirement: Layout,
    pub(super) import_retirement: Layout,
    pub(super) format_retirement: Layout,
}
impl SelectedImportLayouts {
    fn check(&self, actual: &ReaderImportLayouts) -> Result<(), OpenSelectionFailure> {
        for (actual, expected) in [
            (actual.account_fixed.as_ref(), self.account),
            (actual.source_fixed.as_ref(), self.source),
            (actual.import_gate.as_ref(), self.import_gate),
            (actual.readiness_fixed.as_ref(), self.readiness),
            (actual.source_retirement.as_ref(), self.source_retirement),
            (actual.import_retirement.as_ref(), self.import_retirement),
            (actual.format_retirement.as_ref(), self.format_retirement),
        ] {
            if reader_open_requirements::decode_layout(actual).ok() != Some(expected) {
                return Err(OpenSelectionFailure::Layout);
            }
        }
        Ok(())
    }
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
                ready.output_ipc_bytes(),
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
                requirements.output_ipc_bytes,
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
        selected.import_layouts.check(layouts)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use reader_open_requirements::{import_quote, requested_layout};

    #[test]
    fn all_three_retirement_layouts_match_their_independent_role_and_preserve_payer_quotes() {
        // Pure Layout matching/arithmetic. No native qualification, Source,
        // account, payment or actual Worker description is constructed here.
        let layout = |bytes| Layout::from_size_align(bytes, 8).unwrap();
        let selected = SelectedImportLayouts {
            account: layout(8),
            source: layout(16),
            import_gate: layout(24),
            readiness: layout(32),
            source_retirement: layout(40),
            import_retirement: layout(48),
            format_retirement: layout(56),
        };
        let actual = ReaderImportLayouts {
            account_fixed: Some(requested_layout(selected.account)),
            source_fixed: Some(requested_layout(selected.source)),
            import_gate: Some(requested_layout(selected.import_gate)),
            readiness_fixed: Some(requested_layout(selected.readiness)),
            source_retirement: Some(requested_layout(selected.source_retirement)),
            import_retirement: Some(requested_layout(selected.import_retirement)),
            format_retirement: Some(requested_layout(selected.format_retirement)),
        };
        selected.check(&actual).unwrap();
        let quote = import_quote(&actual, 100).unwrap();
        assert_eq!(quote.source_retirement_bytes, 40);
        assert_eq!(quote.import_retirement_bytes, 48);
        assert_eq!(quote.format_retirement_bytes, 56);
        for role in 0..3 {
            let mut wrong = actual.clone();
            let replace = |wrong: &mut ReaderImportLayouts, value| match role {
                0 => wrong.source_retirement = value,
                1 => wrong.import_retirement = value,
                _ => wrong.format_retirement = value,
            };
            replace(&mut wrong, None);
            assert_eq!(selected.check(&wrong), Err(OpenSelectionFailure::Layout));
            replace(&mut wrong, Some(requested_layout(layout(64))));
            assert_eq!(selected.check(&wrong), Err(OpenSelectionFailure::Layout));
            let changed = import_quote(&wrong, 100).unwrap();
            if role == 0 {
                assert!(changed.witness_bytes > quote.witness_bytes);
                assert_eq!(changed.open_control_bytes, quote.open_control_bytes);
            } else {
                assert_eq!(changed.witness_bytes, quote.witness_bytes);
                assert!(changed.open_control_bytes > quote.open_control_bytes);
            }
        }
        let mut swapped = actual;
        std::mem::swap(
            &mut swapped.import_retirement,
            &mut swapped.format_retirement,
        );
        assert_eq!(selected.check(&swapped), Err(OpenSelectionFailure::Layout));
    }
}
impl SourceImportSelection<'_> {
    pub(crate) fn metadata_profile_digest(&self) -> [u8; 32] {
        self.qualified.open.metadata_digest
    }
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
impl SelectedNativeStartupQualification {
    pub(crate) fn metadata_execution(
        &self,
    ) -> Result<
        prisena_format_plugin_contract::reader_metadata_header::ExecutionRequirements,
        OpenSelectionFailure,
    > {
        let [
            planning_bytes,
            working_bytes,
            quarantine_bytes,
            control_bytes,
            control_ipc_bytes,
            output_ipc_bytes,
        ] = self.open.format_bytes.map(u64::try_from);
        Ok(
            prisena_format_plugin_contract::reader_metadata_header::ExecutionRequirements {
                profile_digest: self.open.execution_digest,
                planning_bytes: planning_bytes.map_err(|_| OpenSelectionFailure::Capacity)?,
                working_bytes: working_bytes.map_err(|_| OpenSelectionFailure::Capacity)?,
                quarantine_bytes: quarantine_bytes.map_err(|_| OpenSelectionFailure::Capacity)?,
                control_bytes: control_bytes.map_err(|_| OpenSelectionFailure::Capacity)?,
                control_ipc_bytes: control_ipc_bytes.map_err(|_| OpenSelectionFailure::Capacity)?,
                output_ipc_bytes: output_ipc_bytes.map_err(|_| OpenSelectionFailure::Capacity)?,
            },
        )
    }
}
