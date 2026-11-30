//! Every root type that crosses the WebView boundary. A type reached from a
//! root needs no entry of its own; its schema is part of each root's file.
//!
//! Outputs are what the frontend receives and validates: command responses,
//! the envelopes of framed raw responses, Channel messages, event payloads,
//! the Worker's private payloads and the index of the Browser Mock's
//! recordings of those payloads. Inputs are what the frontend constructs:
//! command requests and the Worker's private requests. Commands with scalar
//! parameters keep their parameters in the Tauri package.

use prisena_core::application_preferences::ApplicationSettingsView;
use prisena_core::connection_registry::{
    ConnectionMutationRequest, ConnectionMutationResponse, ConnectionRegistryChanged,
    ConnectionRegistryRuntime, FtpsCertificateActionResponse, FtpsCertificateRequest,
    FtpsConnectionCheck, FtpsCredentialSaveResponse, FtpsTrustChanged, FtpsTrustView,
    HdfsKeytabSaveResponse, PortableSettingsTransferResponse, S3CredentialSaveResponse,
    SftpConnectionCheck, SftpCredentialSaveResponse, SftpHostKeyActionResponse, SftpHostKeyRequest,
    SftpTrustChanged, SftpTrustView,
};
use prisena_core::hdfs_checks::{
    HdfsCheckCancelRequest, HdfsCheckCancelResponse, HdfsConnectionCheckRequest,
    HdfsConnectionCheckResponse, HdfsRootCheckRequest, HdfsRootCheckResponse,
    OpenHdfsMountedRootRequest,
};
use prisena_core::hdfs_settings::import::HdfsConfigurationImport;
use prisena_core::host_api::{
    BrowserOpenTarget, BrowserSourceRequest, CredentialVaultAction, CredentialVaultOutcome,
    CredentialVaultProjection, EditorWindowScreenPoint, EditorWindowTabOffset, EngineOptionView,
    FinderOpenClaimRequest, FinderOpenState, FinderOpenStateRequest, FocusWorkspaceWindowRequest,
    FormatDispatchRequest, FormatDispatchResponse, FormatGenerationRequest, FormatJobEvent,
    FormatJobEvidenceChunkEnvelope, FormatJobIdRequest, FormatJobReceipt, FormatJobResultEnvelope,
    FormatJobResultRequest, FormatQueryRequest, LocalOpenSourceCancelRequest,
    LocalOpenSourceCancelResponse, LocalOpenSourceRequest, LocalOpenSourceResponse,
    LocalPluginDefaultView, NativeHoverRequest, NativeMenuEventTarget, NewPluginOperationKind,
    NewPluginOperationSelection, PickGenerationDirectoryResponse, PickWorkspaceRootResponse,
    PluginPerformanceSnapshot, PreferenceMutationRequest, PublishedGenerationDirectoryRequest,
    PublishedGenerationOutputRequest, QueryMenuEvent, QueryMenuStateRequest,
    RetainedProjectionEnvelope, RetainedProjectionRequest, RetryFormatCapabilityEntryRequest,
    SessionPresentationResponse, SessionSourceReopenRequest, WorkspaceWindowEvent,
    WorkspaceWindowGeometry,
};
use prisena_core::workbench_state::{
    PresentationChoiceChanged, RememberPresentationChoiceRequest, RememberWorkbenchLayoutRequest,
    WorkbenchStateView,
};
use prisena_core::workspace_browser::wire::{
    BrowserAckRequest, BrowserAdvanceRequest, BrowserCommandReceipt, BrowserCoverage, BrowserEvent,
    BrowserFreshness, BrowserIssue, BrowserObserveRequest, BrowserOpenSelection,
    BrowserReleaseRequest, BrowserResetRequest,
};
use prisena_core::workspace_root::WorkspaceRootSummary;
use prisena_core::workspace_root::{
    FtpsMountedRootRequest, FtpsPathCheck, OpenS3MountedRootRequest, SftpMountedRootRequest,
    SftpPathCheck,
};
use prisena_format_plugin_contract::{
    CapabilityDirectoryInvalidationV1, FormatCapabilityDirectoryV1,
};
use prisena_model::browser_mock::BrowserMockDocumentIndexV1;
use prisena_model::document::{
    DocumentBytesRequestV1, DocumentBytesWindowV1, DocumentOutlineResultV1, DocumentPageResultV1,
    DocumentRowsHeaderV1, DocumentRowsRequestV1, OpenDocumentResultV1,
};
use prisena_model::query_result::{QueryRequestV1, QueryRunResultHeaderV3};
use prisena_model::run_evidence::RunEvidenceRecordV1;
use prisena_plugin_paimon_wire::{PaimonOpenRequest, PaimonPageRequest, PaimonPreviewRequest};
use prisena_plugin_parquet_wire::quick_look::{
    QuickLookAccount, QuickLookRequest, QuickLookSeedV1,
};

use crate::Root;
use prisena_core::performance_capture::*;

pub fn roots() -> Vec<Root> {
    vec![
        // Worker private payloads: the Inspection Document, its rows windows
        // and its byte windows.
        Root::output::<OpenDocumentResultV1>(),
        Root::output::<DocumentPageResultV1>(),
        Root::output::<DocumentOutlineResultV1>(),
        Root::output::<DocumentRowsHeaderV1>(),
        Root::input::<DocumentRowsRequestV1>(),
        Root::output::<DocumentBytesWindowV1>(),
        Root::input::<DocumentBytesRequestV1>(),
        // Worker private payloads: Query.
        Root::output::<QueryRunResultHeaderV3<'static>>(),
        // One line of a Query Run's evidence segment (ADR-0181).
        Root::output::<RunEvidenceRecordV1<'static>>(),
        Root::input::<QueryRequestV1>(),
        // Worker private payloads: the Parquet plugin's Quick Look block.
        Root::output::<QuickLookSeedV1>(),
        Root::output::<QuickLookAccount>(),
        Root::input::<QuickLookRequest>(),
        Root::input::<PaimonOpenRequest>(),
        Root::input::<PaimonPageRequest>(),
        Root::input::<PaimonPreviewRequest>(),
        // Worker Jobs, their Channel events and framed results, and retained projections.
        Root::input::<FormatDispatchRequest>(),
        Root::input::<FormatQueryRequest>(),
        Root::input::<FormatGenerationRequest>(),
        Root::input::<FormatJobIdRequest>(),
        Root::input::<FormatJobResultRequest>(),
        Root::input::<RetainedProjectionRequest>(),
        Root::output::<FormatDispatchResponse>(),
        Root::output::<FormatJobEvent>(),
        // The closed Host Open Copy subset of the extensible Job failure codes.
        Root::output::<prisena_core::SelectedHostError>(),
        Root::output::<FormatJobResultEnvelope>(),
        // One chunk of a Query Run's evidence segment (ADR-0181).
        Root::output::<FormatJobEvidenceChunkEnvelope>(),
        Root::output::<FormatJobReceipt>(),
        Root::output::<RetainedProjectionEnvelope>(),
        // The Format Capability Directory.
        Root::output::<FormatCapabilityDirectoryV1>(),
        Root::output::<CapabilityDirectoryInvalidationV1>(),
        Root::input::<RetryFormatCapabilityEntryRequest>(),
        Root::input::<prisena_core::host_api::WorkerLogReadRequest>(),
        Root::output::<prisena_core::host_api::WorkerLogWindowV1>(),
        Root::output::<prisena_core::host_api::WorkerLogExportOutcomeV1>(),
        // Workspace Roots, sources, Sessions and generation outputs.
        Root::output::<PickWorkspaceRootResponse>(),
        Root::output::<WorkspaceRootSummary>(),
        // Accepted Storage Browser contract (ADR-0235, WP0); no commands wired yet.
        Root::input::<BrowserObserveRequest>(),
        Root::input::<BrowserAdvanceRequest>(),
        Root::input::<BrowserReleaseRequest>(),
        Root::input::<BrowserAckRequest>(),
        Root::input::<BrowserResetRequest>(),
        Root::input::<BrowserOpenSelection>(),
        Root::output::<BrowserCommandReceipt>(),
        Root::output::<BrowserEvent>(),
        Root::output::<BrowserCoverage>(),
        Root::output::<BrowserFreshness>(),
        Root::output::<BrowserIssue>(),
        Root::input::<BrowserSourceRequest>(),
        Root::output::<BrowserOpenTarget>(),
        Root::input::<LocalOpenSourceRequest>(),
        Root::input::<LocalOpenSourceCancelRequest>(),
        Root::output::<LocalOpenSourceCancelResponse>(),
        Root::output::<LocalOpenSourceResponse>(),
        Root::input::<FinderOpenClaimRequest>(),
        Root::input::<FinderOpenStateRequest>(),
        Root::output::<FinderOpenState>(),
        Root::input::<NewPluginOperationKind>(),
        Root::output::<NewPluginOperationSelection>(),
        Root::output::<SessionPresentationResponse>(),
        Root::output::<prisena_core::SourceAcceptance>(),
        Root::input::<SessionSourceReopenRequest>(),
        Root::output::<PickGenerationDirectoryResponse>(),
        Root::input::<PublishedGenerationOutputRequest>(),
        Root::input::<PublishedGenerationDirectoryRequest>(),
        Root::output::<NativeMenuEventTarget>(),
        // The native Query menu (#658): its greyed entries and its commands.
        Root::input::<QueryMenuStateRequest>(),
        Root::output::<QueryMenuEvent>(),
        // Settings.
        Root::output::<ApplicationSettingsView>(),
        Root::input::<PreferenceMutationRequest>(),
        Root::output::<LocalPluginDefaultView>(),
        Root::output::<EngineOptionView>(),
        Root::output::<ConnectionRegistryRuntime>(),
        Root::input::<ConnectionMutationRequest>(),
        Root::output::<ConnectionMutationResponse>(),
        Root::output::<HdfsKeytabSaveResponse>(),
        Root::output::<S3CredentialSaveResponse>(),
        Root::output::<SftpCredentialSaveResponse>(),
        Root::input::<SftpHostKeyRequest>(),
        Root::output::<SftpHostKeyActionResponse>(),
        Root::output::<SftpTrustView>(),
        Root::output::<SftpConnectionCheck>(),
        Root::output::<SftpTrustChanged>(),
        Root::output::<FtpsCredentialSaveResponse>(),
        Root::input::<FtpsCertificateRequest>(),
        Root::output::<FtpsCertificateActionResponse>(),
        Root::output::<FtpsTrustChanged>(),
        Root::output::<FtpsTrustView>(),
        Root::output::<FtpsConnectionCheck>(),
        Root::output::<HdfsConfigurationImport>(),
        Root::output::<ConnectionRegistryChanged>(),
        Root::input::<CredentialVaultAction>(),
        Root::output::<CredentialVaultProjection>(),
        Root::output::<CredentialVaultOutcome>(),
        Root::input::<HdfsConnectionCheckRequest>(),
        Root::output::<HdfsConnectionCheckResponse>(),
        Root::input::<HdfsRootCheckRequest>(),
        Root::output::<HdfsRootCheckResponse>(),
        Root::input::<HdfsCheckCancelRequest>(),
        Root::output::<HdfsCheckCancelResponse>(),
        Root::input::<OpenHdfsMountedRootRequest>(),
        Root::input::<OpenS3MountedRootRequest>(),
        Root::input::<SftpMountedRootRequest>(),
        Root::output::<SftpPathCheck>(),
        Root::input::<FtpsMountedRootRequest>(),
        Root::output::<FtpsPathCheck>(),
        Root::output::<PortableSettingsTransferResponse>(),
        // The Workbench State Document: the remembered layout and presentation choices.
        Root::output::<WorkbenchStateView>(),
        Root::input::<RememberWorkbenchLayoutRequest>(),
        Root::input::<RememberPresentationChoiceRequest>(),
        Root::output::<PresentationChoiceChanged>(),
        // Workspace windows.
        Root::input::<NativeHoverRequest>(),
        Root::input::<FocusWorkspaceWindowRequest>(),
        Root::output::<WorkspaceWindowGeometry>(),
        Root::output::<WorkspaceWindowEvent>(),
        Root::input::<EditorWindowScreenPoint>(),
        Root::input::<EditorWindowTabOffset>(),
        // Opt-in diagnostics.
        Root::input::<PerformanceSegmentRequestV1>(),
        Root::output::<PerformanceEditorProjectionV1>(),
        Root::input::<PerformanceCaptureControlRequestV1>(),
        Root::input::<PerformanceCaptureTokenRequestV1>(),
        Root::input::<PerformanceClockProbeRequestV1>(),
        Root::output::<PluginPerformanceCode>(),
        Root::output::<PerformanceSegmentReceiptV1>(),
        Root::output::<PerformanceCaptureStateView>(),
        Root::output::<PerformanceCaptureFlushV1>(),
        Root::output::<PerformanceClockProbeReplyV1>(),
        Root::output::<PerformanceCapturePreviewV1>(),
        Root::output::<PerformanceExportOutcomeV1>(),
        Root::output::<PerformanceCaptureRecordV1>(),
        Root::output::<prisena_core::performance_capture_file::PerformanceCaptureFileV1>(),
        Root::output::<
            prisena_format_plugin_contract::performance_baseline::PerformanceBaselineFileV1,
        >(),
        Root::output::<prisena_format_plugin_contract::performance_baseline::PerformanceBuildProofV1>(
        ),
        Root::input::<PluginPerformanceSnapshot>(),
        Root::output::<prisena_format_plugin_contract::WorkerDescriptionV1>(),
        // The browser development realm's recording index; never in production.
        Root::output::<BrowserMockDocumentIndexV1>(),
    ]
}
