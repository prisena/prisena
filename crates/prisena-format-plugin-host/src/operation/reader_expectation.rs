//! Read-only selected native expectations, never a description echo or Source,
//! money, registration, original account or qualification constructor.
use super::WorkerConnectionError;
use prisena_format_plugin_contract::{
    grpc_wire::ReaderImportLayouts,
    reader_metadata_header::ExecutionRequirements,
    reader_open_requirements::{self, ImportQuote, requested_layout},
};
pub use reader_open_requirements::BootstrapRequirements as NativeReaderBootstrapRequirements;
use std::alloc::Layout;
#[derive(Clone, Copy, Debug)]
pub struct NativeReaderImportLayouts {
    pub account: Layout,
    pub source: Layout,
    pub import_gate: Layout,
    pub readiness: Layout,
    pub source_retirement: Layout,
    pub import_retirement: Layout,
    pub format_retirement: Layout,
}
impl NativeReaderImportLayouts {
    fn descriptive(&self) -> ReaderImportLayouts {
        ReaderImportLayouts {
            account_fixed: Some(requested_layout(self.account)),
            source_fixed: Some(requested_layout(self.source)),
            import_gate: Some(requested_layout(self.import_gate)),
            readiness_fixed: Some(requested_layout(self.readiness)),
            source_retirement: Some(requested_layout(self.source_retirement)),
            import_retirement: Some(requested_layout(self.import_retirement)),
            format_retirement: Some(requested_layout(self.format_retirement)),
        }
    }
}
/// The genuine Core qualified source selects these independently before any
/// reading. Public data shape does not admit Source or assert that selection.
pub struct NativeReaderOpenExpectation<'a> {
    pub operation_key: &'a str,
    pub metadata_profile_digest: [u8; 32],
    pub execution: ExecutionRequirements,
    pub import_layouts: NativeReaderImportLayouts,
    pub bootstrap: NativeReaderBootstrapRequirements,
}
impl NativeReaderOpenExpectation<'_> {
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
    pub fn import_quote(
        &self,
        metadata_bytes: usize,
    ) -> Result<ImportQuote, WorkerConnectionError> {
        if !prisena_format_plugin_contract::grpc::valid_wire_id(self.operation_key, 128)
            || self.metadata_profile_digest == [0; 32]
            || self.execution.profile_digest == [0; 32]
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        reader_open_requirements::import_quote_with_bootstrap(
            &self.import_layouts.descriptive(),
            metadata_bytes,
            self.bootstrap,
        )
        .map_err(|_| WorkerConnectionError::CapacityExceeded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_expected_view_keeps_named_layouts_without_a_peer_reply_or_heap_clone() {
        let value = |n| Layout::from_size_align(n, 8).unwrap();
        let expected = NativeReaderOpenExpectation {
            operation_key: "selected.open",
            bootstrap: NativeReaderBootstrapRequirements {
                live_bytes: 32768,
                ipc_bytes: 16384,
            },
            metadata_profile_digest: [1; 32],
            execution: ExecutionRequirements {
                profile_digest: [2; 32],
                planning_bytes: 1024,
                working_bytes: 1024,
                quarantine_bytes: 512,
                control_bytes: 512,
                control_ipc_bytes: 512,
                output_ipc_bytes: 512,
            },
            import_layouts: NativeReaderImportLayouts {
                account: value(8),
                source: value(16),
                import_gate: value(24),
                readiness: value(32),
                source_retirement: value(40),
                import_retirement: value(48),
                format_retirement: value(56),
            },
        };
        let quote = expected.import_quote(128).unwrap();
        assert_eq!(quote.source_retirement_bytes, 40);
        assert_eq!(quote.import_retirement_bytes, 48);
        assert_eq!(quote.format_retirement_bytes, 56);
        assert_eq!(
            NativeReaderOpenExpectation::requested_layout(),
            Layout::new::<NativeReaderOpenExpectation<'_>>()
        );
        assert!(expected.import_quote(0).is_err());
    }
}
