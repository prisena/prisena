//! One actual local LiveRead's durable encoded output. No source/P/W owner may
//! enter this carrier. The original source and Arrow aliases still drain before
//! the callback returns and the runtime seals its independent local account.
use super::{Kind, PayloadMemoryError, PayloadMemoryOwner, PayloadOperation, PayloadPermit};
use crate::{AdapterPayload, AdapterResultPolicy, JobExecutionContext};
use std::alloc::Layout;
use std::fmt;
use std::io::{self, Write};
use std::sync::{Arc, atomic::AtomicUsize};

pub(crate) struct LiveReadResultMemoryOwner {
    pub(super) _inner: PayloadMemoryOwner,
}

/// Issued only by the actual runtime for a compiled local LiveRead callback.
/// Clones share one original aggregate operation and grant no source authority.
#[derive(Clone)]
pub struct LiveReadResultReceiver {
    pub(super) operation: PayloadOperation,
    pub(super) origin: Arc<crate::timing::WorkerStageTiming>,
    pub(super) bounds: AdapterResultPolicy,
}
impl LiveReadResultReceiver {
    pub(crate) fn same_execution(&self, timing: &Arc<crate::timing::WorkerStageTiming>) -> bool {
        Arc::ptr_eq(&self.origin, timing)
    }
    fn current(&self, context: &JobExecutionContext) -> Result<(), PayloadMemoryError> {
        let current = context
            .live_read_result_receiver()
            .ok_or(PayloadMemoryError::Foreign)?;
        if !Arc::ptr_eq(&self.operation.ledger, &current.operation.ledger)
            || self.operation.operation != current.operation.operation
            || self.operation.kind != Kind::LiveReadResult
        {
            return Err(PayloadMemoryError::Foreign);
        }
        self.operation.check_liveness()
    }
    /// The original dispatch's immutable output policy. The producer must also
    /// obey its row/cell/batch bounds using the existing typed Rows encoder.
    pub fn frozen_bounds(&self) -> AdapterResultPolicy {
        self.bounds
    }
    /// Whether this actual LiveRead runs with the admitted process allocator ceiling.
    pub fn worker_memory_ceiling_active(&self) -> bool {
        super::worker_memory_ceiling_active()
    }
    pub fn checkpoint(&self) -> Result<(), PayloadMemoryError> {
        self.operation.checkpoint()
    }
    pub fn reserve(&self, bytes: u64) -> Result<LiveReadResultPermit, PayloadMemoryError> {
        self.operation
            .reserve(bytes)
            .map(|inner| LiveReadResultPermit { inner })
    }
    pub fn validate_permit(&self, permit: &LiveReadResultPermit) -> Result<(), PayloadMemoryError> {
        self.operation.validate_permit(&permit.inner)
    }
    pub fn limit_bytes(&self) -> u64 {
        self.operation.limit_bytes()
    }
    /// Exact final Vec, actual shared owner and possible typed mint-refusal Box.
    /// Temporary encoder
    /// requests are separate original producer/framework invoices, never paid
    /// from an unmeasured gap in this amount.
    pub fn encoded_bytes_quote(&self, capacity: usize) -> Result<u64, PayloadMemoryError> {
        let bytes = u64::try_from(capacity).map_err(|_| PayloadMemoryError::Capacity)?;
        if capacity > isize::MAX as usize || bytes > self.bounds.payload_bytes {
            return Err(PayloadMemoryError::Capacity);
        }
        let owner = Layout::new::<[AtomicUsize; 2]>()
            .extend(Layout::new::<LiveReadResultPayload>())
            .map_err(|_| PayloadMemoryError::Invariant)?
            .0
            .pad_to_align()
            .size();
        bytes
            .checked_add(u64::try_from(owner).map_err(|_| PayloadMemoryError::Invariant)?)
            // A refused mint owns its opaque writer in one Box. Its original
            // permit stays OUTSIDE that Box and drops after its actual storage.
            .and_then(|n| n.checked_add(Layout::new::<LiveReadResultWriter>().size() as u64))
            .ok_or(PayloadMemoryError::Capacity)
    }
    /// A permit is acquired BEFORE this sole durable Vec constructor. Its
    /// capacity never grows, and no public API extracts its naked Vec.
    pub fn writer(
        &self,
        context: &JobExecutionContext,
        permit: LiveReadResultPermit,
        capacity: usize,
    ) -> Result<LiveReadResultWriter, LiveReadWriterRefused> {
        let admitted = self
            .current(context)
            .and_then(|()| self.validate_permit(&permit))
            .and_then(|()| self.encoded_bytes_quote(capacity))
            .and_then(|quote| {
                (permit.bytes() >= quote)
                    .then_some(())
                    .ok_or(PayloadMemoryError::Capacity)
            });
        if let Err(error) = admitted {
            return Err(LiveReadWriterRefused { error, permit });
        }
        Ok(LiveReadResultWriter {
            bytes: Vec::with_capacity(capacity),
            permit: Some(permit),
            receiver: self.clone(),
            capacity,
            failed: None,
        })
    }
    pub(crate) fn validate_payload(
        &self,
        payload: &LiveReadResultPayload,
    ) -> Result<(), PayloadMemoryError> {
        self.validate_permit(&payload.permit)?;
        if payload.bytes.len() as u64 > self.bounds.payload_bytes {
            return Err(PayloadMemoryError::Capacity);
        }
        Ok(())
    }
}

#[must_use = "retain the original LiveRead result permit through encoded last Drop"]
pub struct LiveReadResultPermit {
    inner: PayloadPermit,
}
impl LiveReadResultPermit {
    pub fn bytes(&self) -> u64 {
        self.inner.bytes()
    }
}

/// Fixed-capacity sink for the existing Rows frame and Arrow IPC writers.
/// Source models/Arrow buffers retain their original P/W independently. This
/// sink retains only result memory, and successful mint strips its issuer.
pub struct LiveReadResultWriter {
    bytes: Vec<u8>,
    permit: Option<LiveReadResultPermit>,
    receiver: LiveReadResultReceiver,
    capacity: usize,
    failed: Option<PayloadMemoryError>,
}
impl LiveReadResultWriter {
    pub fn len(&self) -> usize {
        self.bytes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
    /// The precise typed reason behind an io::Write refusal. No error cause is
    /// stringified here; producers keep the original encoder error on failure.
    pub fn failure(&self) -> Option<PayloadMemoryError> {
        self.failed
    }
    pub fn mint(
        mut self,
        context: &JobExecutionContext,
    ) -> Result<AdapterPayload, LiveReadMintRefused> {
        let admitted = self
            .failed
            .map_or(Ok(()), Err)
            .and_then(|()| self.receiver.current(context))
            .and_then(|()| {
                self.receiver.validate_permit(
                    self.permit
                        .as_ref()
                        .expect("private writer owns its original permit"),
                )
            });
        if let Err(error) = admitted {
            let permit = self.permit.take().expect("private writer original permit");
            return Err(LiveReadMintRefused {
                error,
                writer: Box::new(self),
                permit,
            });
        }
        let permit = self.permit.take().expect("private writer original permit");
        let Self { bytes, .. } = self;
        // This exact Arc was included before the Vec and before encoder work.
        // No context, cancellation, timing, Task, source or P/W enters payload.
        Ok(AdapterPayload::from_live_read_result(Arc::new(
            LiveReadResultPayload { bytes, permit },
        )))
    }
    fn check_write(&mut self, bytes: usize) -> io::Result<()> {
        let admitted = self
            .failed
            .map_or(Ok(()), Err)
            .and_then(|()| self.receiver.checkpoint())
            .and_then(|()| {
                (bytes <= self.capacity.saturating_sub(self.bytes.len()))
                    .then_some(())
                    .ok_or(PayloadMemoryError::Capacity)
            });
        if let Err(error) = admitted {
            self.failed = Some(error);
            return Err(io::Error::from(match error {
                PayloadMemoryError::Capacity => io::ErrorKind::WriteZero,
                // Write::write_all retries Interrupted indefinitely; stop instead.
                PayloadMemoryError::Canceled | PayloadMemoryError::OperationMemoryLimit => {
                    io::ErrorKind::Other
                }
                _ => io::ErrorKind::BrokenPipe,
            }));
        }
        Ok(())
    }
}
impl Write for LiveReadResultWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.check_write(bytes.len())?;
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.check_write(0)
    }
}

pub(crate) struct LiveReadResultPayload {
    bytes: Vec<u8>,
    permit: LiveReadResultPermit,
}
impl AsRef<[u8]> for LiveReadResultPayload {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

/// Refusal occurs before the durable Vec constructor; original credit remains
/// inseparable and can be recovered only as the same nominal permit.
pub struct LiveReadWriterRefused {
    error: PayloadMemoryError,
    permit: LiveReadResultPermit,
}
impl LiveReadWriterRefused {
    pub fn error(&self) -> PayloadMemoryError {
        self.error
    }
    pub fn into_permit(self) -> LiveReadResultPermit {
        self.permit
    }
}
/// A refused mint retains the same encoded bytes and original result payment.
/// Recovery returns the opaque writer, never a naked Vec or source credit.
pub struct LiveReadMintRefused {
    error: PayloadMemoryError,
    writer: Box<LiveReadResultWriter>,
    // Box/Vec/issuer drop before their same original covering payment.
    permit: LiveReadResultPermit,
}
impl LiveReadMintRefused {
    pub fn error(&self) -> PayloadMemoryError {
        self.error
    }
    pub fn into_writer(self) -> LiveReadResultWriter {
        let Self {
            mut writer, permit, ..
        } = self;
        writer.permit = Some(permit);
        *writer
    }
}
macro_rules! refusal_error {
    ($ty:ty) => {
        impl fmt::Debug for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($ty))
                    .field("error", &self.error)
                    .finish_non_exhaustive()
            }
        }
        impl fmt::Display for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.error, f)
            }
        }
        impl std::error::Error for $ty {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.error)
            }
        }
    };
}
refusal_error!(LiveReadWriterRefused);
refusal_error!(LiveReadMintRefused);
