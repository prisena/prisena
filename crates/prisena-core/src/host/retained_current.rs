//! The real retained-Session ingress boundary for ADR-0260.
//! This slice owns only newly allocated Host request backing. Authenticated
//! Worker import and typed native response custody remain closed.
mod source_requirements;
pub use source_requirements::{
    visit_native_retained_core_source_layouts, visit_native_retained_host_source_layouts,
};
mod future_source;
mod native_projection;
mod native_receipt_replay;
pub(in crate::host) mod native_result;
pub(in crate::host) mod native_settlement;
mod source_scope;
use super::*;
use crate::hdfs_account::{HdfsAggregate, OperationAccount, Permit};
pub(crate) use future_source::verify_source_parts as verify_native_retained_future_source_parts;
pub use native_result::NativeBorrowedResultUri;
use prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES;
pub(crate) use source_scope::NativeScopePhysicalRetired;
use std::{alloc::Layout, io::Write};

const ID_BYTES: usize = 128;
const IDS: usize = 5;
/// Complete copied native URI capacity; a separate full IPC subdivision.
const NATIVE_URI_BYTES: usize = 8192;

struct RequestBacking {
    ids: [[u8; ID_BYTES]; IDS],
    id_lengths: [usize; IDS],
    json: [u8; CONTROL_ENCODED_MESSAGE_BYTES],
    json_length: usize,
    native_uri: [u8; NATIVE_URI_BYTES],
    native_uri_length: usize,
}

/// Move-only actual Host ingress owner. It cannot submit ordinary RPCs, export
/// raw bytes, create a Source, or manufacture a delegated Worker payment.
/// There is no Arc/Weak escape; the actual Box frees before its original loan.
pub struct PreparedRetainedProjectionIngress {
    backing: Option<Box<RequestBacking>>,
    control_payment: Option<Permit>,
    ipc_payment: Option<Permit>,
    original: OperationAccount,
    absolute_deadline_ns: u64,
    source_future: Option<crate::hdfs_account::RetainedFuturePlan>,
    result: Option<native_result::NativeResultInput>,
    result_profile: Option<prisena_format_plugin_host::NativeRetainedCurrentProfile>,
    projection: Option<native_projection::NativeProjectionInput>,
    #[cfg(test)]
    before_credit: Option<fn(&Self)>,
}
impl Drop for PreparedRetainedProjectionIngress {
    fn drop(&mut self) {
        self.original.close_admission();
        drop(self.projection.take());
        drop(self.result.take());
        drop(self.backing.take());
        self.original.retained_ui_request_box_gone();
        #[cfg(test)]
        if let Some(hook) = self.before_credit {
            hook(self);
        }
        drop(self.control_payment.take());
        drop(self.ipc_payment.take());
    }
}

#[derive(Default)]
struct Extent {
    bytes: usize,
    exceeded: bool,
}
impl Write for Extent {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let Some(next) = self
            .bytes
            .checked_add(bytes.len())
            .filter(|next| *next <= CONTROL_ENCODED_MESSAGE_BYTES)
        else {
            // ErrorKind uses the allocation-free simple IO representation.
            // Stop the actual serializer immediately, while the Map is borrowed.
            self.exceeded = true;
            return Err(std::io::ErrorKind::WriteZero.into());
        };
        self.bytes = next;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum JsonFailure {
    Extent,
    Depth,
}
/// Borrowed Value traversal uses only public CompactFormatter primitives.
/// Its error is Copy; it never constructs serde_json::Error or serializes a
/// failure through serde_json::Serializer's private ErrorImpl Box.
struct ValueEncoder<'a, W> {
    writer: &'a mut W,
    #[cfg(test)]
    visited: usize,
}
impl<'a, W: Write> ValueEncoder<'a, W> {
    fn new(writer: &'a mut W) -> Self {
        Self {
            writer,
            #[cfg(test)]
            visited: 0,
        }
    }
    fn string(&mut self, value: &str) -> Result<(), JsonFailure> {
        use serde_json::ser::{CharEscape, CompactFormatter, Formatter};
        let mut format = CompactFormatter;
        format
            .begin_string(self.writer)
            .map_err(|_| JsonFailure::Extent)?;
        let mut start = 0;
        for (index, byte) in value.bytes().enumerate() {
            // Flush bounded UTF-8 fragments even in an enormous unescaped
            // string. Reaching the output limit stops visiting its tail.
            if index - start >= 256 && value.is_char_boundary(index) {
                format
                    .write_string_fragment(self.writer, &value[start..index])
                    .map_err(|_| JsonFailure::Extent)?;
                start = index;
            }
            let escape = match byte {
                b'"' => Some(CharEscape::Quote),
                b'\\' => Some(CharEscape::ReverseSolidus),
                b'\x08' => Some(CharEscape::Backspace),
                b'\x0c' => Some(CharEscape::FormFeed),
                b'\n' => Some(CharEscape::LineFeed),
                b'\r' => Some(CharEscape::CarriageReturn),
                b'\t' => Some(CharEscape::Tab),
                0..=0x1f => Some(CharEscape::AsciiControl(byte)),
                _ => None,
            };
            if let Some(escape) = escape {
                format
                    .write_string_fragment(self.writer, &value[start..index])
                    .map_err(|_| JsonFailure::Extent)?;
                format
                    .write_char_escape(self.writer, escape)
                    .map_err(|_| JsonFailure::Extent)?;
                start = index + 1;
            }
        }
        format
            .write_string_fragment(self.writer, &value[start..])
            .map_err(|_| JsonFailure::Extent)?;
        format
            .end_string(self.writer)
            .map_err(|_| JsonFailure::Extent)
    }
    fn value(&mut self, value: &serde_json::Value, depth: usize) -> Result<(), JsonFailure> {
        use serde_json::ser::{CompactFormatter, Formatter};
        #[cfg(test)]
        {
            self.visited += 1;
        }
        let mut format = CompactFormatter;
        match value {
            serde_json::Value::Null => format
                .write_null(self.writer)
                .map_err(|_| JsonFailure::Extent),
            serde_json::Value::Bool(value) => format
                .write_bool(self.writer, *value)
                .map_err(|_| JsonFailure::Extent),
            serde_json::Value::Number(value) => {
                // Number::Display uses the SAME stack itoa/zmij formatting as
                // Number::Serialize (or borrows the arbitrary-precision text).
                // fmt::Error is Copy; no String or private JSON error is made.
                struct NumberWriter<'b, W>(&'b mut W);
                impl<W: Write> std::fmt::Write for NumberWriter<'_, W> {
                    fn write_str(&mut self, text: &str) -> std::fmt::Result {
                        self.0
                            .write_all(text.as_bytes())
                            .map_err(|_| std::fmt::Error)
                    }
                }
                std::fmt::write(&mut NumberWriter(self.writer), format_args!("{value}"))
                    .map_err(|_| JsonFailure::Extent)
            }
            serde_json::Value::String(value) => self.string(value),
            serde_json::Value::Array(values) => {
                // The actual Tauri JSON deserializer already starts with 128
                // remaining recursion levels. Preserve that source boundary;
                // do not add an unbounded native Rust recursion path.
                if depth >= 128 {
                    return Err(JsonFailure::Depth);
                }
                format
                    .begin_array(self.writer)
                    .map_err(|_| JsonFailure::Extent)?;
                for (index, value) in values.iter().enumerate() {
                    format
                        .begin_array_value(self.writer, index == 0)
                        .map_err(|_| JsonFailure::Extent)?;
                    self.value(value, depth + 1)?;
                    format
                        .end_array_value(self.writer)
                        .map_err(|_| JsonFailure::Extent)?;
                }
                format
                    .end_array(self.writer)
                    .map_err(|_| JsonFailure::Extent)
            }
            serde_json::Value::Object(object) => self.object(object, depth),
        }
    }
    fn object(
        &mut self,
        object: &crate::host_api::PrivatePayloadObject,
        depth: usize,
    ) -> Result<(), JsonFailure> {
        use serde_json::ser::{CompactFormatter, Formatter};
        if depth >= 128 {
            return Err(JsonFailure::Depth);
        }
        let mut format = CompactFormatter;
        format
            .begin_object(self.writer)
            .map_err(|_| JsonFailure::Extent)?;
        for (index, (key, value)) in object.iter().enumerate() {
            format
                .begin_object_key(self.writer, index == 0)
                .map_err(|_| JsonFailure::Extent)?;
            self.string(key)?;
            format
                .end_object_key(self.writer)
                .map_err(|_| JsonFailure::Extent)?;
            format
                .begin_object_value(self.writer)
                .map_err(|_| JsonFailure::Extent)?;
            self.value(value, depth + 1)?;
            format
                .end_object_value(self.writer)
                .map_err(|_| JsonFailure::Extent)?;
        }
        format
            .end_object(self.writer)
            .map_err(|_| JsonFailure::Extent)
    }
}

impl PreparedRetainedProjectionIngress {
    #[cfg(test)]
    fn encode(
        ids: [&str; IDS],
        object: &crate::host_api::PrivatePayloadObject,
    ) -> Result<Self, SelectedHostError> {
        Self::encode_native(ids, object, None)
    }
    fn encode_native(
        ids: [&str; IDS],
        object: &crate::host_api::PrivatePayloadObject,
        native_uri: Option<&http::Uri>,
    ) -> Result<Self, SelectedHostError> {
        if ids.into_iter().any(|id| !valid_wire_id(id, ID_BYTES)) {
            return Err(current_error(SelectedHostErrorCode::InvalidIdentity));
        }
        // Exactly one existing source-free account; no Root/Open/Reader loan.
        let absolute_start = prisena_format_plugin_host::diagnostic_monotonic_ns();
        if absolute_start == 0 {
            return Err(current_error(SelectedHostErrorCode::InvalidState));
        }
        let absolute_deadline_ns = absolute_start
            .checked_add(15_000_000_000)
            .ok_or_else(|| current_error(SelectedHostErrorCode::InvalidState))?;
        let original = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut extent = Extent::default();
        ValueEncoder::new(&mut extent)
            .object(object, 0)
            .map_err(|error| {
                current_error(match error {
                    JsonFailure::Extent => SelectedHostErrorCode::PayloadTooLarge,
                    JsonFailure::Depth => SelectedHostErrorCode::InvalidState,
                })
            })?;
        original
            .checkpoint()
            .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
        // Price the exact fixed Box layout requested below, including every ID,
        // header and output byte. JSON length is solely an extent check.
        let control_payment = original
            .reserve_owned(
                Layout::new::<RequestBacking>().size()
                    - CONTROL_ENCODED_MESSAGE_BYTES
                    - NATIVE_URI_BYTES,
            )
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let ipc_payment = original
            .reserve_ipc_owned(CONTROL_ENCODED_MESSAGE_BYTES + NATIVE_URI_BYTES)
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut prepared = Self {
            backing: Some(Box::new(RequestBacking {
                ids: [[0; ID_BYTES]; IDS],
                id_lengths: [0; IDS],
                json: [0; CONTROL_ENCODED_MESSAGE_BYTES],
                json_length: extent.bytes,
                native_uri: [0; NATIVE_URI_BYTES],
                native_uri_length: 0,
            })),
            control_payment: Some(control_payment),
            ipc_payment: Some(ipc_payment),
            original,
            absolute_deadline_ns,
            source_future: selected_native_ui_future_plan(prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind::Projection, ids[1]),
            result: None,
            result_profile: None,
            projection: None,
            #[cfg(test)]
            before_credit: None,
        };
        let backing = prepared
            .backing
            .as_deref_mut()
            .expect("actual paid backing");
        for (index, id) in ids.into_iter().enumerate() {
            backing.ids[index][..id.len()].copy_from_slice(id.as_bytes());
            backing.id_lengths[index] = id.len();
        }
        if let Some(uri) = native_uri {
            struct UriWriter<'a> {
                destination: &'a mut [u8],
                used: usize,
            }
            impl std::fmt::Write for UriWriter<'_> {
                fn write_str(&mut self, value: &str) -> std::fmt::Result {
                    let end = self.used.checked_add(value.len()).ok_or(std::fmt::Error)?;
                    let target = self
                        .destination
                        .get_mut(self.used..end)
                        .ok_or(std::fmt::Error)?;
                    target.copy_from_slice(value.as_bytes());
                    self.used = end;
                    Ok(())
                }
            }
            let mut writer = UriWriter {
                destination: &mut backing.native_uri,
                used: 0,
            };
            // Actual qualified caller passes the ORIGINAL borrowed http::Uri.
            // Uri::Display borrows its components; no rebuilt cmd-based URL,
            // String, ErrorImpl or second JSON object enters this copy boundary.
            std::fmt::write(&mut writer, format_args!("{uri}"))
                .map_err(|_| current_error(SelectedHostErrorCode::PayloadTooLarge))?;
            backing.native_uri_length = writer.used;
        }
        let mut output = &mut backing.json[..backing.json_length];
        if ValueEncoder::new(&mut output).object(object, 0).is_err() || !output.is_empty() {
            return Err(current_error(SelectedHostErrorCode::InvalidState));
        }
        Ok(prepared)
    }

    /// Install only this source's independently selected ONE prior future
    /// plan, before controller/task construction. Unknown plans stay closed.
    pub fn prepay_native_ui_future(&mut self) -> Result<(), crate::hdfs_account::BudgetFailure> {
        let plan = self
            .source_future
            .ok_or(crate::hdfs_account::BudgetFailure::InvalidClaim)?;
        self.original.install_retained_ui_future(plan)
    }
    pub fn reserve_native_runner(
        &self,
        actual: Layout,
    ) -> Result<NativeRetainedRunnerPayment, crate::hdfs_account::BudgetFailure> {
        let backing = self
            .backing
            .as_deref()
            .ok_or(crate::hdfs_account::BudgetFailure::Closed)?;
        let payment = self.original.reserve_task(actual.size())?;
        Ok(NativeRetainedRunnerPayment {
            original: self.original.clone(),
            payment: Some(payment),
            window: backing.ids[0],
            window_len: backing.id_lengths[0],
        })
    }
    pub(crate) fn native_dispatch_ids(&self) -> Option<(&str, &str)> {
        let b = self.backing.as_deref()?;
        Some((
            std::str::from_utf8(&b.ids[1][..b.id_lengths[1]]).ok()?,
            std::str::from_utf8(&b.ids[2][..b.id_lengths[2]]).ok()?,
        ))
    }
    pub fn reserve_native_controller(
        &self,
        actual: Layout,
    ) -> Result<NativeRetainedControllerLoan, crate::hdfs_account::BudgetFailure> {
        let payment = self.original.reserve_retained_current(actual, 0)?;
        self.original.retained_ui_controller_expected()?;
        Ok(NativeRetainedControllerLoan {
            original: self.original.clone(),
            payment: Some(payment),
            stage: ControllerStage::Unconstructed,
        })
    }
    /// Borrow the exact owned URI copy; this does not export original input
    /// storage or a raw byte owner. Empty means this was not the native entry.
    pub fn native_uri(&self) -> Option<&str> {
        let backing = self.backing.as_deref()?;
        if backing.native_uri_length == 0 {
            return None;
        }
        std::str::from_utf8(&backing.native_uri[..backing.native_uri_length]).ok()
    }

    /// No Prepare/Ready or response source hook is qualified yet. Consume the
    /// unpublished Host backing synchronously; this is not remote retirement.
    pub fn refuse_unqualified(self) -> SelectedHostError {
        drop(self);
        current_error(SelectedHostErrorCode::InvalidAuthority)
    }
}

/// A real same-current task debit. Only the existing sole runner can retire
/// it after enter/exit, join and actual owned control/Box/Notify destruction.
pub struct NativeRetainedRunnerPayment {
    original: OperationAccount,
    payment: Option<Permit>,
    window: [u8; 128],
    window_len: usize,
}
impl NativeRetainedRunnerPayment {
    #[cfg(test)]
    pub(crate) fn test_reserve(
        original: &OperationAccount,
        window: &str,
        actual: Layout,
    ) -> crate::hdfs_account::BudgetResult<Self> {
        let payment = original.reserve_task(actual.size())?;
        let mut copied = [0; 128];
        copied[..window.len()].copy_from_slice(window.as_bytes());
        Ok(Self {
            original: original.clone(),
            payment: Some(payment),
            window: copied,
            window_len: window.len(),
        })
    }

    pub(crate) fn checkpoint(&self) -> Result<(), crate::hdfs_account::BudgetFailure> {
        self.original.checkpoint()
    }
    pub(crate) fn check_response_delivery(&self) -> Result<(), crate::hdfs_account::BudgetFailure> {
        self.original.check_retained_response_delivery()
    }
    pub(crate) fn deadline(&self) -> Instant {
        self.original.deadline()
    }
    pub(crate) fn belongs_to(&self, original: &OperationAccount) -> bool {
        self.payment
            .as_ref()
            .is_some_and(|p| p.belongs_to(original))
    }
    pub(crate) fn window_matches(&self, window: &str) -> bool {
        &self.window[..self.window_len] == window.as_bytes()
    }
    pub(crate) fn cancel(&self) {
        self.original.close_admission();
    }
    pub(crate) fn physically_retired(mut self) {
        drop(self.payment.take());
    }
}
impl Drop for NativeRetainedRunnerPayment {
    fn drop(&mut self) {
        if self.payment.is_some() {
            self.original.poison_retained_current();
            std::mem::forget(self.payment.take());
        }
    }
}
enum ControllerStage {
    Unconstructed,
    Constructed,
    Freed,
}
/// A real original controller debit; no public constructor or amount importer.
pub struct NativeRetainedControllerLoan {
    original: OperationAccount,
    payment: Option<crate::hdfs_account::CurrentNativeLoan>,
    stage: ControllerStage,
}
impl NativeRetainedControllerLoan {
    /// # Safety
    /// The exact quoted source controller Box was just constructed, before
    /// publication. No other Box/layout may be substituted.
    pub unsafe fn controller_constructed(&mut self) {
        self.stage = ControllerStage::Constructed;
    }
    /// # Safety
    /// A consuming source helper has physically unboxed that exact controller.
    /// Captures and their own actual loans remain independently controlled.
    pub unsafe fn controller_box_freed(&mut self) {
        self.stage = ControllerStage::Freed;
        self.original.retained_ui_controller_box_gone();
    }
}
impl Drop for NativeRetainedControllerLoan {
    fn drop(&mut self) {
        if std::thread::panicking() || matches!(self.stage, ControllerStage::Constructed) {
            self.original.poison_retained_current();
            std::mem::forget(self.payment.take());
            return;
        }
        if matches!(self.stage, ControllerStage::Unconstructed) {
            self.original.retained_ui_controller_box_gone();
        }
        drop(self.payment.take());
    }
}
fn current_error(code: SelectedHostErrorCode) -> SelectedHostError {
    SelectedHostError {
        code,
        subject: String::new(),
        operation_failure: None,
    }
}

fn retained_request_ids<'a>(
    [window, operation, owner, session]: [&'a str; IDS - 1],
    route: &'a RoutedOperation,
) -> Result<[&'a str; IDS], SelectedHostError> {
    // The presentation reference names the directory entry and the epoch.
    // The retained wire request is bound to the epoch on this connection.
    let epoch = route
        .connection
        .process_epoch()
        .ok_or_else(|| current_error(SelectedHostErrorCode::WorkerEpochFailed))?;
    let ids = [window, operation, owner, session, epoch];
    if ids.iter().any(|id| !valid_wire_id(id, ID_BYTES)) {
        return Err(current_error(SelectedHostErrorCode::InvalidIdentity));
    }
    Ok(ids)
}

/// Independent compiled plan selector. Missing complete source/caller cohort
/// remains closed; declaration/peer/user amounts cannot fill this plan.
fn selected_native_ui_future_plan(
    kind: prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind,
    operation: &str,
) -> Option<crate::hdfs_account::RetainedFuturePlan> {
    future_source::select(kind, operation)
}
impl Workbench {
    pub fn native_retained_ui_eligible(&self, operation: &str, handle: &str) -> bool {
        if self.closed.load(Ordering::Acquire)
            || selected_native_ui_future_plan(prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind::Projection, operation).is_none()
        {
            return false;
        }
        let Ok(state) = self.state.lock() else {
            return false;
        };
        state.session(handle).is_some_and(|session| {
            session.presentation.state == SessionPresentationState::Live
                && (session.source.retained_reader().is_some() || session.hdfs_funding.is_some())
                && session.route.connection.is_live()
                && session
                    .route
                    .connection
                    .native_retained_current_profile(operation)
                    .is_some()
        })
    }

    /// Borrow the actual retained record and the already decoded caller Map.
    /// Ordinary sources preserve their existing protocol. No route, Session ID
    /// or original caller allocation is adopted or cloned to classify a call.
    pub fn prepare_retained_projection_ingress(
        &self,
        operation_key: &str,
        session_handle: &str,
        object: &crate::host_api::PrivatePayloadObject,
    ) -> Result<Option<PreparedRetainedProjectionIngress>, SelectedHostError> {
        self.prepare_retained_projection_ingress_impl(operation_key, session_handle, object, None)
    }
    /// Native pre-callback entry. The selected source caller must borrow the
    /// actual original http::Uri. No generic formatter or rebuilt URI enters.
    pub fn prepare_native_retained_projection_ingress(
        &self,
        operation_key: &str,
        session_handle: &str,
        object: &crate::host_api::PrivatePayloadObject,
        original_uri: &http::Uri,
    ) -> Result<Option<PreparedRetainedProjectionIngress>, SelectedHostError> {
        self.prepare_retained_projection_ingress_impl(
            operation_key,
            session_handle,
            object,
            Some(original_uri),
        )
    }
    fn prepare_retained_projection_ingress_impl(
        &self,
        operation_key: &str,
        session_handle: &str,
        object: &crate::host_api::PrivatePayloadObject,
        original_uri: Option<&http::Uri>,
    ) -> Result<Option<PreparedRetainedProjectionIngress>, SelectedHostError> {
        self.ensure_open()?;
        let state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        let session = state.session(session_handle).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
        })?;
        if session.requires_native_output_custody() {
            // Native uses only the before-owned borrowed HTTP source below;
            // a decoded Map cannot adopt unknown caller backing retroactively.
            return Err(current_error(SelectedHostErrorCode::InvalidAuthority));
        }
        if session.source.retained_reader().is_none() && session.hdfs_funding.is_none() {
            return Ok(None);
        }
        if session.presentation.state != SessionPresentationState::Live
            || !session.route.connection.is_live()
        {
            return Err(current_error(SelectedHostErrorCode::WorkerEpochFailed));
        }
        PreparedRetainedProjectionIngress::encode_native(
            [
                &self.window_id,
                operation_key,
                session_handle,
                &session.worker_session_id,
                &session.route.worker.epoch_reference,
            ],
            object,
            original_uri,
        )
        .map(Some)
    }
}

impl prisena_format_plugin_host::NativeRetainedCurrentFunding
    for PreparedRetainedProjectionIngress
{
    type Loan = crate::hdfs_account::CurrentNativeLoan;
    fn visit_native_future_source_layouts(
        kind: prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind,
        maximum_response_bytes: usize,
        mut visitor: impl FnMut(prisena_format_plugin_host::NativeRetainedHostSourceRow),
    ) -> Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        if maximum_response_bytes == 0
            || maximum_response_bytes as u64
                > prisena_format_plugin_contract::grpc::MAX_TRANSFER_OBJECT_BYTES
        {
            return Err(prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded);
        }
        let success =
            super::native_retained_response::source_output_layout(kind, maximum_response_bytes)
                .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded)?;
        let failure = super::native_retained_error::source_output_layout()
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded)?;
        // One actual mutually exclusive outcome byte destination. This bound
        // is derived by the same real encoders, not the old direct output Vec.
        let bytes = success.size().max(failure.size());
        let requested = Layout::array::<u8>(bytes)
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded)?;
        visitor(prisena_format_plugin_host::NativeRetainedHostSourceRow {
            role: "caller-output-future",
            requested,
            ipc_bytes: bytes,
            max_simultaneous: 1,
        });
        Ok(())
    }
    fn native_response_uri(&self) -> Option<&str> {
        self.native_uri()
    }

    fn request(&self) -> prisena_format_plugin_host::NativeRetainedCurrentRequest<'_> {
        let backing = self
            .backing
            .as_deref()
            .expect("actual paid retained request");
        let id = |index: usize| {
            std::str::from_utf8(&backing.ids[index][..backing.id_lengths[index]])
                .expect("validated copied UTF8 ID")
        };
        prisena_format_plugin_host::NativeRetainedCurrentRequest {
            worker_epoch: id(4),
            window: id(0),
            operation: id(1),
            session: id(3),
            private_json: &backing.json[..backing.json_length],
        }
    }
    fn absolute_deadline_ns(&self) -> u64 {
        self.absolute_deadline_ns
    }
    fn retained_request(&self) -> prisena_format_plugin_host::NativeRetainedCurrentInput<'_> {
        match self.result.as_ref() {
            Some(result) => prisena_format_plugin_host::NativeRetainedCurrentInput::FetchResult {
                common: self.request(),
                result: result.reference(),
                evidence_chunk: result.chunk,
            },
            None => {
                prisena_format_plugin_host::NativeRetainedCurrentInput::Projection(self.request())
            }
        }
    }
    fn check_result_reference(
        &self,
        reference: &ResultReference,
    ) -> Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        self.result
            .as_ref()
            .ok_or(prisena_format_plugin_host::WorkerConnectionError::FailedPrecondition)?
            .check_reference(reference)
    }
    fn expected_profile(&self) -> Option<prisena_format_plugin_host::NativeRetainedCurrentProfile> {
        self.result_profile
    }
    fn check_current(&self) -> Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        let now = prisena_format_plugin_host::diagnostic_monotonic_ns();
        if now == 0 || now >= self.absolute_deadline_ns {
            return Err(prisena_format_plugin_host::WorkerConnectionError::ControlTimeout);
        }
        if let Some(result) = self.result.as_ref() {
            result.check_reference(result.reference())?;
        }
        if let Some(projection) = self.projection.as_ref() {
            projection.check(self)?;
        }
        self.original
            .checkpoint()
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::FailedPrecondition)
    }
    fn reserve_host(
        &self,
        layout: std::alloc::Layout,
        ipc: usize,
    ) -> Result<Self::Loan, prisena_format_plugin_host::WorkerConnectionError> {
        <Self as prisena_format_plugin_host::NativeRetainedCurrentFunding>::check_current(self)?;
        self.original
            .reserve_retained_current(layout, ipc)
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded)
    }
    fn reserve_worker(
        &self,
        live: usize,
        ipc: usize,
    ) -> Result<Self::Loan, prisena_format_plugin_host::WorkerConnectionError> {
        let layout = std::alloc::Layout::from_size_align(live, 1)
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded)?;
        <Self as prisena_format_plugin_host::NativeRetainedCurrentFunding>::check_current(self)?;
        self.original
            .reserve_retained_current(layout, ipc)
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded)
    }
    fn reserve_future_host(
        &self,
        layout: std::alloc::Layout,
        ipc: usize,
    ) -> Result<Self::Loan, prisena_format_plugin_host::WorkerConnectionError> {
        self.original
            .reserve_retained_future(layout, ipc)
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded)
    }
    fn seal_new_reservations(&mut self) {
        self.original.close_admission();
        if let Some(input) = self.result.as_mut() {
            drop(input.funding.take());
        }
        drop(self.projection.take());
    }
    fn poison_original(&self) {
        self.original.poison_retained_current();
    }
    fn prepare_source_scope(
        &self,
        physical: prisena_format_plugin_host::NativeRetainedCurrentHostScope<Self::Loan>,
    ) -> Result<
        prisena_format_plugin_host::NativeRetainedCurrentSourceScope,
        (
            prisena_format_plugin_host::WorkerConnectionError,
            prisena_format_plugin_host::NativeRetainedCurrentHostScope<Self::Loan>,
        ),
    > {
        // No static source/profile has been independently qualified yet. No
        // profile/escrow is minted from descriptors, peers or desired amounts.
        if self.expected_profile().is_none() {
            return Err((
                prisena_format_plugin_host::WorkerConnectionError::FailedPrecondition,
                physical,
            ));
        }
        if let Err(error) =
            <Self as prisena_format_plugin_host::NativeRetainedCurrentFunding>::check_current(self)
        {
            return Err((error, physical));
        }
        let Some(plan) = self.source_future else {
            return Err((
                prisena_format_plugin_host::WorkerConnectionError::FailedPrecondition,
                physical,
            ));
        };
        source_scope::prepare(&self.original, plan, physical)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
    #[test]
    fn retained_request_uses_the_bound_process_epoch() {
        let (connection, runtime) = crate::host::tests::connected_copy_worker();
        let route = RoutedOperation {
            worker: WorkerPresentationBinding {
                worker_group_id: "test.parquet.worker".into(),
                entry_reference: "copy-entry".into(),
                epoch_reference: "copy-entry:copy-epoch".into(),
            },
            declaration: connection.operation_declarations().next().unwrap().clone(),
            connection: Arc::clone(&connection),
        };
        let epoch = retained_request_ids(
            ["window", "lifecycle.open", "host-job", "worker-session"],
            &route,
        )
        .map(|ids| ids[4].to_owned());
        connection.shutdown().unwrap();
        runtime.join().unwrap().unwrap();
        assert_eq!(epoch.unwrap(), "copy-epoch");
    }

    #[test]
    fn paid_uri_copy_survives_original_input_drop_without_reencoding_map() {
        let _serial = TEST_LOCK.blocking_lock();
        let uri: http::Uri = "ipc://localhost/project_retained_format_evidence?original=%2F%C3%A9"
            .parse()
            .unwrap();
        let object = crate::host_api::PrivatePayloadObject::new();
        let ingress =
            PreparedRetainedProjectionIngress::encode_native(ids(), &object, Some(&uri)).unwrap();
        drop(object);
        drop(uri);
        assert_eq!(
            ingress.native_uri(),
            Some("ipc://localhost/project_retained_format_evidence?original=%2F%C3%A9")
        );
        assert_eq!(
            ingress.original.snapshot().live.ipc_bytes,
            CONTROL_ENCODED_MESSAGE_BYTES + NATIVE_URI_BYTES
        );
        drop(ingress);
    }
    #[test]
    fn oversized_borrowed_uri_refuses_and_retires_unpublished_exact_backing() {
        let _serial = TEST_LOCK.blocking_lock();
        let baseline = HdfsAggregate::global().snapshot().live;
        let uri: http::Uri = format!("ipc://localhost/{}", "x".repeat(NATIVE_URI_BYTES))
            .parse()
            .unwrap();
        let object = crate::host_api::PrivatePayloadObject::new();
        assert!(
            PreparedRetainedProjectionIngress::encode_native(ids(), &object, Some(&uri)).is_err()
        );
        assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    }
    fn ids() -> [&'static str; IDS] {
        [
            "window",
            "parquet.document",
            "handle",
            "worker-session",
            "epoch",
        ]
    }
    #[test]
    #[cfg(not(feature = "storage-browser-measurements"))]
    fn exact_paid_host_ingress_copies_borrowed_ids_and_json_and_frees_before_credit() {
        let _serial = TEST_LOCK.blocking_lock();
        let original_live = HdfsAggregate::global().snapshot().live;
        let mut object = crate::host_api::PrivatePayloadObject::new();
        object.insert("path".into(), serde_json::json!(["é", "quote\"", 3]));
        let expected = serde_json::to_vec(&object).unwrap();
        let mut ingress = PreparedRetainedProjectionIngress::encode(ids(), &object).unwrap();
        crate::retained_ingress_allocator::watch(
            &**ingress.backing.as_ref().unwrap() as *const RequestBacking as usize,
            Layout::new::<RequestBacking>(),
        );
        ingress.before_credit = Some(|actual| {
            // The actual System oracle captures this allocation's watch BEFORE
            // freeing it, and reports completion only AFTER System.dealloc.
            assert!(crate::retained_ingress_allocator::watched_allocation_freed());
            assert!(actual.backing.is_none());
            assert!(actual.original.snapshot().admission_closed);
            assert_eq!(
                actual.original.snapshot().live.ipc_bytes,
                CONTROL_ENCODED_MESSAGE_BYTES + NATIVE_URI_BYTES
            );
            assert_eq!(
                actual.control_payment.as_ref().unwrap().claim().ipc_bytes,
                0
            );
            assert!(
                actual
                    .ipc_payment
                    .as_ref()
                    .unwrap()
                    .belongs_to(&actual.original)
            );
            assert!(
                actual
                    .control_payment
                    .as_ref()
                    .unwrap()
                    .belongs_to(&actual.original)
            );
        });
        let baseline = ingress.original.snapshot().live;
        let backing = ingress.backing.as_ref().unwrap();
        assert_eq!(&backing.json[..backing.json_length], expected);
        assert_eq!(
            ingress.ipc_payment.as_ref().unwrap().claim().ipc_bytes,
            CONTROL_ENCODED_MESSAGE_BYTES + NATIVE_URI_BYTES
        );
        assert!(baseline.ipc_bytes <= 64 * 1024 * 1024);
        for (index, expected) in ids().into_iter().enumerate() {
            assert_eq!(
                &backing.ids[index][..backing.id_lengths[index]],
                expected.as_bytes()
            );
        }
        assert_eq!(object.len(), 1); // Original caller Map remains borrowed.
        drop(ingress);
        assert_eq!(HdfsAggregate::global().snapshot().live, original_live);
        crate::retained_ingress_allocator::clear();
    }
    #[test]
    fn current_inline_extent_refuses_before_backing_copy_and_preserves_caller_map() {
        let _serial = TEST_LOCK.blocking_lock();
        let baseline = HdfsAggregate::global().snapshot().live;
        let mut object = crate::host_api::PrivatePayloadObject::new();
        object.insert(
            "large".into(),
            serde_json::Value::String("x".repeat(CONTROL_ENCODED_MESSAGE_BYTES)),
        );
        let result = PreparedRetainedProjectionIngress::encode(ids(), &object);
        assert!(matches!(
            result,
            Err(SelectedHostError {
                code: SelectedHostErrorCode::PayloadTooLarge,
                ..
            })
        ));
        assert_eq!(
            object["large"].as_str().unwrap().len(),
            CONTROL_ENCODED_MESSAGE_BYTES
        );
        assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    }
    #[test]
    fn actual_json_serializer_stops_before_visiting_an_oversized_tail() {
        let mut object = crate::host_api::PrivatePayloadObject::new();
        object.insert(
            "large".into(),
            serde_json::Value::Array(vec![
                serde_json::json!(123456789u64);
                CONTROL_ENCODED_MESSAGE_BYTES
            ]),
        );
        let mut extent = Extent::default();
        let mut encoder = ValueEncoder::new(&mut extent);
        assert_eq!(encoder.object(&object, 0), Err(JsonFailure::Extent));
        let visited = encoder.visited;
        assert!(visited < CONTROL_ENCODED_MESSAGE_BYTES / 2);
        assert!(extent.exceeded);
        assert!(extent.bytes <= CONTROL_ENCODED_MESSAGE_BYTES);
    }
    #[test]
    #[cfg(not(feature = "storage-browser-measurements"))]
    fn bounded_value_count_and_encoding_make_no_success_or_failure_error_box() {
        let _serial = TEST_LOCK.blocking_lock();
        let mut object = crate::host_api::PrivatePayloadObject::new();
        object.insert("values".into(), serde_json::json!([null, true, false, -9223372036854775808i64, 18446744073709551615u64, -0.0, 1.0, 1e-300, 1e30, "é🦀\\\"\n\t\u{0}\u{1f}", {"nested":[0]}]));
        object.insert(
            "all-controls".into(),
            serde_json::Value::String((0u8..=31).map(char::from).collect()),
        );
        let expected = serde_json::to_vec(&object).unwrap();
        let mut extent = Extent::default();
        let before = crate::retained_ingress_allocator::allocations();
        assert_eq!(ValueEncoder::new(&mut extent).object(&object, 0), Ok(()));
        let mut storage = [0u8; CONTROL_ENCODED_MESSAGE_BYTES];
        let mut output = &mut storage[..extent.bytes];
        assert_eq!(ValueEncoder::new(&mut output).object(&object, 0), Ok(()));
        assert!(output.is_empty());
        let after = crate::retained_ingress_allocator::allocations();
        assert_eq!(after, before, "successful primitive formatting allocated");
        assert_eq!(&storage[..extent.bytes], expected);
        object.insert(
            "oversized".into(),
            serde_json::Value::String("x".repeat(CONTROL_ENCODED_MESSAGE_BYTES * 16)),
        );
        let before = crate::retained_ingress_allocator::allocations();
        let mut extent = Extent::default();
        assert_eq!(
            ValueEncoder::new(&mut extent).object(&object, 0),
            Err(JsonFailure::Extent)
        );
        let mut short_storage = [0u8; 4];
        let mut output = &mut short_storage[..];
        assert_eq!(
            ValueEncoder::new(&mut output).object(&object, 0),
            Err(JsonFailure::Extent)
        );
        let after = crate::retained_ingress_allocator::allocations();
        assert_eq!(
            after, before,
            "bounded failure constructed a hidden error allocation"
        );
    }
}

#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
mod financial_test;
#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
pub use financial_test::NativeRetainedUiFinancialOriginal;
