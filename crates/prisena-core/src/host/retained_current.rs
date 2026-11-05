//! The real retained-Session ingress boundary for ADR-0260.
//! This slice owns only newly allocated Host request backing. Authenticated
//! Worker import and typed native response custody remain closed.
use super::*;
use crate::hdfs_account::{HdfsAggregate, OperationAccount, Permit};
use prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES;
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

impl PreparedRetainedProjectionIngress {
    fn encode(
        ids: [&str; IDS],
        object: &crate::host_api::PrivatePayloadObject,
    ) -> Result<Self, SelectedHostError> {
        if ids.into_iter().any(|id| !valid_wire_id(id, ID_BYTES)) {
            return Err(current_error(SelectedHostErrorCode::InvalidIdentity));
        }
        // Exactly one existing source-free account; no Root/Open/Reader loan.
        let original = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut extent = Extent::default();
        if serde_json::to_writer(&mut extent, object).is_err() {
            return Err(current_error(if extent.exceeded {
                SelectedHostErrorCode::PayloadTooLarge
            } else {
                SelectedHostErrorCode::InvalidState
            }));
        }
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
        if serde_json::to_writer(&mut output, object).is_err() || !output.is_empty() {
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
        use serde::ser::SerializeSeq;
        use std::sync::atomic::AtomicUsize;
        struct Hostile<'a>(&'a AtomicUsize);
        impl Serialize for Hostile<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                let mut sequence =
                    serializer.serialize_seq(Some(CONTROL_ENCODED_MESSAGE_BYTES * 16))?;
                for _ in 0..CONTROL_ENCODED_MESSAGE_BYTES * 16 {
                    self.0.fetch_add(1, Ordering::Relaxed);
                    sequence.serialize_element(&123456789u64)?;
                }
                sequence.end()
            }
        }
        let visited = AtomicUsize::new(0);
        let mut extent = Extent::default();
        assert!(serde_json::to_writer(&mut extent, &Hostile(&visited)).is_err());
        assert!(extent.exceeded);
        assert!(extent.bytes <= CONTROL_ENCODED_MESSAGE_BYTES);
        assert!(visited.load(Ordering::Relaxed) < CONTROL_ENCODED_MESSAGE_BYTES / 2);
    }
}
