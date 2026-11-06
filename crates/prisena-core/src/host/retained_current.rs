//! The real retained-Session ingress boundary for ADR-0260.
//! This slice owns only newly allocated Host request backing. Authenticated
//! Worker import and typed native response custody remain closed.
mod source_scope;
use super::*;
use crate::hdfs_account::{HdfsAggregate, OperationAccount, Permit};
use prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES;
pub(crate) use source_scope::NativeScopePhysicalRetired;
use std::{alloc::Layout, io::Write};

const ID_BYTES: usize = 128;
const IDS: usize = 5;

struct RequestBacking {
    ids: [[u8; ID_BYTES]; IDS],
    id_lengths: [usize; IDS],
    json: [u8; CONTROL_ENCODED_MESSAGE_BYTES],
    json_length: usize,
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
    #[cfg(test)]
    before_credit: Option<fn(&Self)>,
}
impl Drop for PreparedRetainedProjectionIngress {
    fn drop(&mut self) {
        self.original.close_admission();
        drop(self.backing.take());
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
    fn encode(
        ids: [&str; IDS],
        object: &crate::host_api::PrivatePayloadObject,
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
            .reserve_owned(Layout::new::<RequestBacking>().size() - CONTROL_ENCODED_MESSAGE_BYTES)
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let ipc_payment = original
            .reserve_ipc_owned(CONTROL_ENCODED_MESSAGE_BYTES)
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut prepared = Self {
            backing: Some(Box::new(RequestBacking {
                ids: [[0; ID_BYTES]; IDS],
                id_lengths: [0; IDS],
                json: [0; CONTROL_ENCODED_MESSAGE_BYTES],
                json_length: extent.bytes,
            })),
            control_payment: Some(control_payment),
            ipc_payment: Some(ipc_payment),
            original,
            absolute_deadline_ns,
            source_future: None,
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
        let mut output = &mut backing.json[..backing.json_length];
        if ValueEncoder::new(&mut output).object(object, 0).is_err() || !output.is_empty() {
            return Err(current_error(SelectedHostErrorCode::InvalidState));
        }
        Ok(prepared)
    }

    /// No Prepare/Ready or response source hook is qualified yet. Consume the
    /// unpublished Host backing synchronously; this is not remote retirement.
    pub fn refuse_unqualified(self) -> SelectedHostError {
        drop(self);
        current_error(SelectedHostErrorCode::InvalidAuthority)
    }
}

fn current_error(code: SelectedHostErrorCode) -> SelectedHostError {
    SelectedHostError::new(code, "retained-current-unqualified")
}

impl Workbench {
    /// Borrow the actual retained record and the already decoded caller Map.
    /// Ordinary sources preserve their existing protocol. No route, Session ID
    /// or original caller allocation is adopted or cloned to classify a call.
    pub fn prepare_retained_projection_ingress(
        &self,
        operation_key: &str,
        session_handle: &str,
        object: &crate::host_api::PrivatePayloadObject,
    ) -> Result<Option<PreparedRetainedProjectionIngress>, SelectedHostError> {
        self.ensure_open()?;
        let state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        let session = state.sessions.get(session_handle).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
        })?;
        if session.source.retained_reader().is_none() && session.hdfs_funding.is_none() {
            return Ok(None);
        }
        if session.presentation.state != SessionPresentationState::Live
            || !session.route.connection.is_live()
        {
            return Err(current_error(SelectedHostErrorCode::WorkerEpochFailed));
        }
        PreparedRetainedProjectionIngress::encode(
            [
                &self.window_id,
                operation_key,
                session_handle,
                &session.worker_session_id,
                &session.route.worker.epoch_reference,
            ],
            object,
        )
        .map(Some)
    }
}

impl prisena_format_plugin_host::NativeRetainedCurrentFunding
    for PreparedRetainedProjectionIngress
{
    type Loan = crate::hdfs_account::CurrentNativeLoan;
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
    fn expected_profile(&self) -> Option<prisena_format_plugin_host::NativeRetainedCurrentProfile> {
        None
    }
    fn check_current(&self) -> Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        let now = prisena_format_plugin_host::diagnostic_monotonic_ns();
        if now == 0 || now >= self.absolute_deadline_ns {
            return Err(prisena_format_plugin_host::WorkerConnectionError::ControlTimeout);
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
impl prisena_format_plugin_host::NativeHostBasePayer for PreparedRetainedProjectionIngress {
    type Loan = crate::hdfs_account::CurrentNativeLoan;
    fn check_current(&self) -> Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        <Self as prisena_format_plugin_host::NativeRetainedCurrentFunding>::check_current(self)
    }
    fn matches(&self, loan: &dyn std::any::Any) -> bool {
        loan.downcast_ref::<Self::Loan>()
            .is_some_and(|loan| loan.belongs_to(&self.original))
    }
    fn reserve(
        &self,
        layout: std::alloc::Layout,
    ) -> Result<Self::Loan, prisena_format_plugin_host::WorkerConnectionError> {
        <Self as prisena_format_plugin_host::NativeHostBasePayer>::check_current(self)?;
        self.original
            .reserve_retained_current(layout, 0)
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::CapacityExceeded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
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
                CONTROL_ENCODED_MESSAGE_BYTES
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
            CONTROL_ENCODED_MESSAGE_BYTES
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
