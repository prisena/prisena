//! Borrow independent selected native Open expectations before any IPC.
//! No description echo, Layout subtotal or BUILD_ID constructs qualification.
use super::SelectedNativeStartupQualification;
#[cfg(test)]
use prisena_format_plugin_contract::grpc_wire::ReaderImportLayouts;
#[cfg(test)]
use prisena_format_plugin_contract::reader_open_requirements;
use prisena_format_plugin_contract::reader_open_requirements::ImportQuote;
use prisena_format_plugin_host::{
    NativeReaderBootstrapRequirements, NativeReaderImportLayouts, NativeReaderOpenExpectation,
    WorkerConnection,
};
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
    pub(super) bootstrap: NativeReaderBootstrapRequirements,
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
    fn native(&self) -> Result<NativeReaderImportLayouts, OpenSelectionFailure> {
        if [
            self.account,
            self.source,
            self.import_gate,
            self.readiness,
            self.source_retirement,
            self.import_retirement,
            self.format_retirement,
        ]
        .into_iter()
        .any(|layout| layout.size() == 0)
        {
            return Err(OpenSelectionFailure::Layout);
        }
        Ok(NativeReaderImportLayouts {
            account: self.account,
            source: self.source,
            import_gate: self.import_gate,
            readiness: self.readiness,
            source_retirement: self.source_retirement,
            import_retirement: self.import_retirement,
            format_retirement: self.format_retirement,
        })
    }
    #[cfg(test)]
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
/// unconstructible complete qualification. The exact native connection remains
/// borrowed so a later reserve checks the same live process owner.
pub(crate) struct SourceImportSelection<'a> {
    qualified: &'a SelectedNativeStartupQualification,
    connection: &'a Arc<WorkerConnection>,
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
    pub(crate) fn native_open_expectation(
        &self,
        operation_key: &str,
    ) -> Result<NativeReaderOpenExpectation<'_>, OpenSelectionFailure> {
        self.open.expectation(operation_key)
    }
    pub(crate) fn bind_source_import<'a>(
        &'a self,
        connection: &'a Arc<WorkerConnection>,
        operation_key: &str,
        metadata_bytes: usize,
    ) -> Result<SourceImportSelection<'a>, OpenSelectionFailure> {
        if !connection.is_live() || connection.process_epoch().is_none() {
            return Err(OpenSelectionFailure::Connection);
        }
        let expected = self.native_open_expectation(operation_key)?;
        let quote = expected
            .import_quote(metadata_bytes)
            .map_err(|_| OpenSelectionFailure::Capacity)?;
        Ok(SourceImportSelection {
            qualified: self,
            connection,
            quote,
            metadata_bytes,
        })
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
        if self.connection.is_live() && self.connection.process_epoch().is_some() {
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
impl SelectedOpenProfile {
    fn execution(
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
        ] = self.format_bytes.map(u64::try_from);
        Ok(
            prisena_format_plugin_contract::reader_metadata_header::ExecutionRequirements {
                profile_digest: self.execution_digest,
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

impl SelectedOpenProfile {
    fn expectation(
        &self,
        operation_key: &str,
    ) -> Result<NativeReaderOpenExpectation<'_>, OpenSelectionFailure> {
        if operation_key != self.operation {
            return Err(OpenSelectionFailure::Operation);
        }
        if self.metadata_digest == [0; 32] || self.execution_digest == [0; 32] {
            return Err(OpenSelectionFailure::Profile);
        }
        Ok(NativeReaderOpenExpectation {
            operation_key: self.operation,
            metadata_profile_digest: self.metadata_digest,
            execution: self.execution()?,
            import_layouts: self.import_layouts.native()?,
            bootstrap: self.bootstrap,
        })
    }
}
impl SelectedNativeStartupQualification {
    pub(crate) fn metadata_execution(
        &self,
    ) -> Result<
        prisena_format_plugin_contract::reader_metadata_header::ExecutionRequirements,
        OpenSelectionFailure,
    > {
        self.open.execution()
    }
}

/// Independent compiled Open selection. No Worker reply supplies these values.
pub(super) fn select_compiled_open() -> Result<SelectedOpenProfile, OpenSelectionFailure> {
    use prisena_format_plugin_contract::native_source_layouts as table;
    use sha2::{Digest, Sha256};
    table::check_target().map_err(|_| OpenSelectionFailure::Profile)?;
    let format = table::compiled_native_hdfs_format_source_requirements("parquet")
        .map_err(|_| OpenSelectionFailure::Profile)?;
    let runtime = table::compiled_native_hdfs_open_source_requirements("parquet")
        .map_err(|_| OpenSelectionFailure::Profile)?;
    let role = |role| -> Result<Layout, OpenSelectionFailure> {
        let mut matching = table::ROWS
            .iter()
            .filter(|row| row.family == "open-import" && row.role == role);
        let row = matching.next().ok_or(OpenSelectionFailure::Layout)?;
        if matching.next().is_some() || row.max_simultaneous != 1 || row.ipc_bytes != 0 {
            return Err(OpenSelectionFailure::Layout);
        }
        let (size, align) = row.requested.ok_or(OpenSelectionFailure::Layout)?;
        Layout::from_size_align(size, align).map_err(|_| OpenSelectionFailure::Layout)
    };
    let control = format
        .control_bytes
        .checked_add(runtime.control_bytes)
        .ok_or(OpenSelectionFailure::Capacity)?;
    let live = [
        format.planning_bytes,
        format.working_bytes,
        format.quarantine_bytes,
        control,
        runtime.bootstrap.live_bytes,
    ]
    .into_iter()
    .try_fold(0usize, |sum, n| {
        sum.checked_add(n).ok_or(OpenSelectionFailure::Capacity)
    })?;
    let ipc = [
        runtime.control_ipc_bytes,
        format.quarantine_bytes,
        runtime.output_ipc_bytes,
        runtime.bootstrap.ipc_bytes,
    ]
    .into_iter()
    .try_fold(0usize, |sum, n| {
        sum.checked_add(n).ok_or(OpenSelectionFailure::Capacity)
    })?;
    if live > 64 * 1024 * 1024
        || ipc > 64 * 1024 * 1024
        || runtime.control_ipc_bytes > control
        || format.metadata_digest == [0; 32]
        || runtime.digest == [0; 32]
    {
        return Err(OpenSelectionFailure::Profile);
    }
    let mut digest = Sha256::new();
    digest.update(b"prisena/parquet/hdfs/complete-open-profile/v1");
    digest.update(format.metadata_digest);
    digest.update(runtime.digest);
    for value in [
        runtime.bootstrap.live_bytes,
        runtime.bootstrap.ipc_bytes,
        format.planning_bytes,
        format.working_bytes,
        format.quarantine_bytes,
        control,
        runtime.control_ipc_bytes,
        runtime.output_ipc_bytes,
    ] {
        digest.update((value as u64).to_be_bytes());
    }
    Ok(SelectedOpenProfile {
        operation: "parquet.open.v1",
        metadata_digest: format.metadata_digest,
        execution_digest: digest.finalize().into(),
        import_layouts: SelectedImportLayouts {
            account: role("account")?,
            source: role("source")?,
            import_gate: role("import_gate")?,
            readiness: role("readiness")?,
            source_retirement: role("source_retirement")?,
            import_retirement: role("import_retirement")?,
            format_retirement: role("format_retirement")?,
        },
        format_bytes: [
            format.planning_bytes,
            format.working_bytes,
            format.quarantine_bytes,
            control,
            runtime.control_ipc_bytes,
            runtime.output_ipc_bytes,
        ],
        bootstrap: runtime.bootstrap,
    })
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
            let mut wrong = actual;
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

    #[test]
    fn native_expectation_borrows_the_selected_operation_and_preserves_every_named_share() {
        // Descriptive profile fixture only; no complete qualification, original
        // account, Source, connection, Job or IPC entrance is constructed.
        let layout = |bytes| Layout::from_size_align(bytes, 8).unwrap();
        let mut profile = SelectedOpenProfile {
            operation: "selected.open",
            metadata_digest: [1; 32],
            execution_digest: [2; 32],
            import_layouts: SelectedImportLayouts {
                account: layout(8),
                source: layout(16),
                import_gate: layout(24),
                readiness: layout(32),
                source_retirement: layout(40),
                import_retirement: layout(48),
                format_retirement: layout(56),
            },
            format_bytes: [1024, 2048, 4096, 8192, 1024, 2048],
            bootstrap: NativeReaderBootstrapRequirements {
                live_bytes: 16384,
                ipc_bytes: 8192,
            },
        };
        let expected = profile.expectation("selected.open").unwrap();
        assert_eq!(expected.operation_key.as_ptr(), profile.operation.as_ptr());
        assert_eq!(expected.metadata_profile_digest, [1; 32]);
        assert_eq!(
            [
                expected.import_layouts.account.size(),
                expected.import_layouts.source.size(),
                expected.import_layouts.import_gate.size(),
                expected.import_layouts.readiness.size(),
                expected.import_layouts.source_retirement.size(),
                expected.import_layouts.import_retirement.size(),
                expected.import_layouts.format_retirement.size()
            ],
            [8, 16, 24, 32, 40, 48, 56]
        );
        assert_eq!(
            [
                expected.execution.planning_bytes,
                expected.execution.working_bytes,
                expected.execution.quarantine_bytes,
                expected.execution.control_bytes,
                expected.execution.control_ipc_bytes,
                expected.execution.output_ipc_bytes
            ],
            [1024, 2048, 4096, 8192, 1024, 2048]
        );
        let quote = expected.import_quote(128).unwrap();
        assert_eq!(quote.bootstrap_values_bytes, 16384);
        assert_eq!(quote.bootstrap_ipc_bytes, 8192);
        assert_eq!(quote.format_retirement_bytes, 56);
        assert!(matches!(
            profile.expectation("other.open"),
            Err(OpenSelectionFailure::Operation)
        ));
        profile.metadata_digest = [0; 32];
        assert!(matches!(
            profile.expectation("selected.open"),
            Err(OpenSelectionFailure::Profile)
        ));
    }
}
