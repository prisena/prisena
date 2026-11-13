//! The only native qualification owner lives beside the original Core payer.
//! Host exposes physical lifecycle facts and readonly measurements, not a
//! constructor accepting Core amounts, a type-name echo or an arbitrary closure.
use crate::connection_registry::hdfs_access::reader_runner::selected_runner_control_layouts;
use crate::hdfs_account::reading::{
    NativeReaderProcessPayment, NativeReaderRunnerPayment, NativeReaderValueSettlement,
};
use prisena_format_plugin_contract::BUILD_ID;
use prisena_format_plugin_contract::hdfs_reader_startup_shape::{
    HostStartupFrames, ReaderPreGrantFrames, ReaderProfileVerificationScratch,
};
use std::alloc::Layout;
mod selection;
pub(crate) use selection::visit_core_source_rows;

/// One actual inline Layout only. It is never a subsystem's complete backing
/// requirement, a price, or a successful qualification component.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum KnownStorage {
    HostStartupFrames,
    ReaderPreGrantFrames,
    ReaderProfileVerificationScratch,
    NativeProcessPaymentInline,
    NativeRunnerPaymentInline,
    NativeValueSettlementInline,
    RunnerControlInline,
    RunnerRegistryInline,
    RunnerContextInline,
    OriginalProducerDebtorInline,
    OriginalProducerStateInline,
    OriginalProducerOwnerInline,
    NativeMetadataOwnerInline,
    NativeMetadataPreparationInline,
    NativePreparedReaderJobInline,
    OriginalHostTaskDebtorInline,
    OriginalHostTaskStateInline,
    OriginalHostTaskOwnerInline,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct KnownLayout {
    storage: KnownStorage,
    layout: Layout,
}
impl KnownLayout {
    pub(crate) fn storage(&self) -> KnownStorage {
        self.storage
    }
    pub(crate) fn layout(&self) -> Layout {
        self.layout
    }
}

/// Whole native obligations not yet qualified. Concrete component code does
/// not close its caller/source/ownership/native cohort by existing or passing
/// isolated tests. No setter, descriptor or test Adapter can fill these gates.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Missing {
    NativeAuthority,
    OriginalSourceJobComposition,
    AuthPreparation,
    PrivateSupply,
    RangeDelivery,
    ReaderExecutionBridge,
    CompleteHostChildPhases,
    PlatformCapacityPolicy,
}
const MISSING: [Missing; 8] = [
    Missing::NativeAuthority,
    Missing::OriginalSourceJobComposition,
    Missing::AuthPreparation,
    Missing::PrivateSupply,
    Missing::RangeDelivery,
    Missing::ReaderExecutionBridge,
    Missing::CompleteHostChildPhases,
    Missing::PlatformCapacityPolicy,
];

/// Bounded, allocation-free inspection of this selected source. There is no
/// total/subtotal, accepted flag, component mutation or conversion from wire.
pub(crate) struct CensusReport {
    build_id: &'static str,
    known: [KnownLayout; 18],
    missing: [Missing; 8],
}
const _: () = {
    // A fixed local report, not a heap-backed manifest or imported wire frame.
    assert!(!std::mem::needs_drop::<CensusReport>());
    assert!(std::mem::size_of::<CensusReport>() <= 512);
};
impl CensusReport {
    #[cfg(test)]
    pub(crate) fn build_id(&self) -> &'static str {
        self.build_id
    }
    pub(crate) fn known_layouts(&self) -> &[KnownLayout] {
        &self.known
    }
    #[cfg(test)]
    pub(crate) fn missing(&self) -> &[Missing] {
        if selection::select_compiled().is_ok() {
            &[]
        } else {
            &self.missing
        }
    }
    /// The real source-selected constructor path. It accepts no amounts,
    /// peer descriptions, adapter callbacks or success flags from the caller.
    pub(crate) fn require_complete(
        &self,
    ) -> Result<SelectedNativeStartupQualification, Unavailable> {
        selection::select_compiled().map_err(|_| Unavailable {
            build_id: self.build_id,
            missing: self.missing,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Unavailable {
    build_id: &'static str,
    missing: [Missing; 8],
}
impl Unavailable {
    #[cfg(test)]
    pub(crate) fn build_id(&self) -> &'static str {
        self.build_id
    }
    #[cfg(test)]
    pub(crate) fn missing(&self) -> &[Missing] {
        &self.missing
    }
}

const fn measured(storage: KnownStorage, layout: Layout) -> KnownLayout {
    KnownLayout { storage, layout }
}

pub(crate) const fn inspect_selected() -> CensusReport {
    let runner = selected_runner_control_layouts();
    let producer = crate::hdfs_account::reading::selected_producer_layouts();
    let [metadata_owner, metadata_preparation, prepared_reader] =
        crate::host::selected_metadata_layouts();
    let [host_task_debt, host_task_state, host_task_owner] =
        crate::hdfs_account::reading::selected_intention_task_layouts();
    CensusReport {
        build_id: BUILD_ID,
        known: [
            measured(
                KnownStorage::HostStartupFrames,
                Layout::new::<HostStartupFrames>(),
            ),
            measured(
                KnownStorage::ReaderPreGrantFrames,
                Layout::new::<ReaderPreGrantFrames>(),
            ),
            measured(
                KnownStorage::ReaderProfileVerificationScratch,
                Layout::new::<ReaderProfileVerificationScratch>(),
            ),
            measured(
                KnownStorage::NativeProcessPaymentInline,
                Layout::new::<NativeReaderProcessPayment>(),
            ),
            measured(
                KnownStorage::NativeRunnerPaymentInline,
                Layout::new::<NativeReaderRunnerPayment>(),
            ),
            measured(
                KnownStorage::NativeValueSettlementInline,
                Layout::new::<NativeReaderValueSettlement>(),
            ),
            measured(KnownStorage::RunnerControlInline, runner.control),
            measured(KnownStorage::RunnerRegistryInline, runner.registry),
            measured(KnownStorage::RunnerContextInline, runner.context),
            measured(KnownStorage::OriginalProducerDebtorInline, producer.debtor),
            measured(KnownStorage::OriginalProducerStateInline, producer.state),
            measured(KnownStorage::OriginalProducerOwnerInline, producer.owner),
            measured(KnownStorage::NativeMetadataOwnerInline, metadata_owner),
            measured(
                KnownStorage::NativeMetadataPreparationInline,
                metadata_preparation,
            ),
            measured(KnownStorage::NativePreparedReaderJobInline, prepared_reader),
            measured(KnownStorage::OriginalHostTaskDebtorInline, host_task_debt),
            measured(KnownStorage::OriginalHostTaskStateInline, host_task_state),
            measured(KnownStorage::OriginalHostTaskOwnerInline, host_task_owner),
        ],
        missing: MISSING,
    }
}

/// Moved from Host. Only this Core module may ever create a complete native
/// qualification, after all concrete source/cohort/phase/platform facts close.
/// Only the complete selected source factory below constructs it. An actual original account must separately
/// pay this selection before creation; qualification itself never owns credit.
pub(crate) struct SelectedNativeStartupQualification {
    // Selected from the complete compiled caller, never copied from a peer
    // description. Missing full-source input still refuses the private factory.
    pub(super) open: super::open::SelectedOpenProfile,
    retained: prisena_format_plugin_host::NativeRetainedSourceBinding,
    process_payment_layout: Layout,
    process_bytes: usize,
    process_ipc_bytes: usize,
    runner_bytes: usize,
    runner_ipc_bytes: usize,
    settlement_bytes: usize,
    settlement_ipc_bytes: usize,
    transport: crate::hdfs_account::reading::transport::ReaderTransportPlan,
    legacy_namenode: prisena_format_plugin_contract::hdfs_reader_source::LegacyNnShares,
    capsule_maximum_bytes: usize,
    reading_request: prisena_format_plugin_contract::hdfs_reader::Budget,
    reader_profile: prisena_format_plugin_contract::hdfs_reader_source::ReaderLayoutProfile,
}
impl SelectedNativeStartupQualification {
    /// Independent compiled same-child profile, checked before private supply.
    pub(crate) fn reader_layout_profile(
        &self,
    ) -> prisena_format_plugin_contract::hdfs_reader_source::ReaderLayoutProfile {
        self.reader_profile
    }
}
impl SelectedNativeStartupQualification {
    pub(crate) fn retained_source_binding(
        &self,
    ) -> &prisena_format_plugin_host::NativeRetainedSourceBinding {
        &self.retained
    }
    pub(crate) fn freeze_reading_intent(
        &self,
        started_at: std::time::Instant,
    ) -> crate::hdfs_account::BudgetResult<NativeReadingIntent> {
        freeze_reading_intent(started_at, self.reading_request)
    }
    pub(crate) fn reader_transport(
        &self,
    ) -> crate::hdfs_account::reading::transport::ReaderTransportPlan {
        self.transport
    }
    pub(crate) fn legacy_namenode(
        &self,
    ) -> prisena_format_plugin_contract::hdfs_reader_source::LegacyNnShares {
        self.legacy_namenode
    }
    pub(crate) fn capsule_maximum_bytes(&self) -> usize {
        self.capsule_maximum_bytes
    }
    pub(crate) fn process_payment_layout(&self) -> Layout {
        self.process_payment_layout
    }
    pub(crate) fn process_bytes(&self) -> usize {
        self.process_bytes
    }
    pub(crate) fn process_ipc_bytes(&self) -> usize {
        self.process_ipc_bytes
    }
    pub(crate) fn runner_bytes(&self) -> usize {
        self.runner_bytes
    }
    pub(crate) fn runner_ipc_bytes(&self) -> usize {
        self.runner_ipc_bytes
    }
    pub(crate) fn settlement_bytes(&self) -> usize {
        self.settlement_bytes
    }
    pub(crate) fn settlement_ipc_bytes(&self) -> usize {
        self.settlement_ipc_bytes
    }
    pub(crate) fn worker_format_retirement_bytes(&self) -> usize {
        self.open.import_layouts.format_retirement.size()
    }
}

/// A selected request and the original user intention's absolute expiry.
/// No Reading account, assigned credit or Activation spending is stored here.
pub(crate) struct NativeReadingIntent {
    request: prisena_format_plugin_contract::hdfs_reader::Budget,
    expires_at: std::time::Instant,
}
impl NativeReadingIntent {
    pub(crate) fn expires_at(&self) -> std::time::Instant {
        self.expires_at
    }
    /// Called only after the separate original Activation was accepted and the
    /// final Browser fence selected a new source rather than an existing Tab.
    pub(crate) fn begin_after_activation(
        self,
    ) -> crate::hdfs_account::BudgetResult<crate::hdfs_account::reading::FrozenReadingOperation>
    {
        let started_at = std::time::Instant::now();
        let class_deadline = started_at
            .checked_add(std::time::Duration::from_nanos(
                self.request.operation.wall_nanos(),
            ))
            .ok_or(crate::hdfs_account::BudgetFailure::Deadline)?;
        crate::hdfs_account::reading::FrozenReadingOperation::freeze(
            started_at,
            self.expires_at.min(class_deadline),
            self.request,
        )
    }
}
fn freeze_reading_intent(
    started_at: std::time::Instant,
    request: prisena_format_plugin_contract::hdfs_reader::Budget,
) -> crate::hdfs_account::BudgetResult<NativeReadingIntent> {
    request
        .validate()
        .map_err(|_| crate::hdfs_account::BudgetFailure::InvalidClaim)?;
    let now = std::time::Instant::now();
    let expires_at = started_at
        .checked_add(std::time::Duration::from_nanos(
            request.operation.wall_nanos(),
        ))
        .ok_or(crate::hdfs_account::BudgetFailure::Deadline)?;
    if started_at > now || expires_at <= now {
        return Err(crate::hdfs_account::BudgetFailure::Deadline);
    }
    Ok(NativeReadingIntent {
        request,
        expires_at,
    })
}

#[cfg(test)]
mod tests;

/// Read-only check of the actual private production factory. No qualification
/// token, original account, payer or authority escapes this inspection.
pub(crate) fn verify_compiled_source_selection() -> Result<(), &'static str> {
    selection::select_compiled()
        .map(drop)
        .map_err(|failure| match failure {
            selection::SelectionFailure::Table => "table",
            selection::SelectionFailure::Source => "source",
            selection::SelectionFailure::Layout => "layout",
            selection::SelectionFailure::Capacity => "capacity",
            selection::SelectionFailure::Profile => "profile",
            selection::SelectionFailure::Platform => "platform",
        })
}

/// Actual inline working held together by the production cold-runtime selector.
/// This descriptive getter constructs no qualification, source or payment.
pub(crate) const fn native_runtime_selection_working_layouts() -> [Layout; 2] {
    [
        Layout::new::<CensusReport>(),
        Layout::new::<Result<SelectedNativeStartupQualification, Unavailable>>(),
    ]
}
