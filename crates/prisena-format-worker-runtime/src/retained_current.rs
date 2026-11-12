//! Original source-free current preparation on the existing Worker issuer.
//! Fixed descriptors constrain the SAME ledger; they create no Host payment,
//! Source, codec installation, Ready or physical retirement qualification.
mod cancellation;
mod compiled_profile;
pub use compiled_profile::{
    NativeRetainedCompiledRequirements, NativeRetainedRequirementError,
    native_retained_compiled_requirements, native_retained_profile_for_operation,
    native_retained_profile_from_table, visit_native_retained_source_rows,
};
pub(crate) mod codec;
pub(crate) mod preparation;
pub use codec::NativeRetainedCodec;
pub(crate) mod retirement;
mod source_scope;
pub(crate) use cancellation::ProjectionCancellation;
use source_scope::CanonicalCurrentScope;
pub use source_scope::SourceLayoutValidator;

use crate::projection_memory::{PayloadMemoryLedger, ProjectionMemoryOwner};
use crate::{PayloadMemoryError, RetainedProjectionFutureLoan, RetainedProjectionFutureScope};
use prisena_format_plugin_contract::retained_current::{FRAME_BYTES, Frame, Kind};
use std::{alloc::Layout, sync::Arc};
use tokio_util::sync::CancellationToken;

pub(crate) const GRPC_STATUS_NAME: &[u8] = b"grpc-status";

#[derive(Clone, Copy, Debug)]
pub struct NativeCurrentResourceProfile {
    /// Independently compiled fixed actual RPC codec; absent remains closed.
    pub codec: Option<NativeRetainedCodec>,
    pub operation_key: &'static str,
    pub profile_digest: [u8; 32],
    /// Independently compiled complete codec/node future escrow requirements.
    /// These values do not prove actual codec/backing installation.
    pub codec_future_live_bytes: usize,
    pub codec_future_ipc_bytes: usize,
    /// Independently source-enumerated constructors. None remains closed.
    pub source_layouts: Option<SourceLayoutValidator>,
    /// Exact complete admitted source-row binding, including producer policy.
    /// Financial/legacy direct fixtures keep None; production never infers it.
    pub compiled_operation:
        Option<&'static prisena_format_plugin_contract::native_source_layouts::SourceOperationRow>,
}
/// The digest selects one independently compiled operation/kind row. It is
/// never original payment or source authority; the factory revalidates both.
pub type NativeCurrentProfileResolver = fn(&str, &[u8; 32]) -> Option<NativeCurrentResourceProfile>;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    Frame,
    Identity,
    Deadline,
    Replay,
    Capacity,
    Accounting,
    CodecUnavailable,
    RawBody,
}
fn memory(error: PayloadMemoryError) -> Error {
    match error {
        PayloadMemoryError::Capacity => Error::Capacity,
        _ => Error::Accounting,
    }
}
/// Borrowed independent actual caller state, never rebuilt from peer echoes.
pub(crate) struct ActualCurrent<'a> {
    pub worker_epoch: &'a str,
    pub connection_epoch: u64,
    pub window: &'a str,
    pub session: &'a str,
    pub operation: &'a str,
}
struct Pending {
    codec: Option<NativeRetainedCodec>,
    detached_join:
        Option<tokio::task::JoinHandle<crate::job::native_retained::NativeProjectionJoined>>,
    frame: [u8; FRAME_BYTES],
    current: Option<ProjectionMemoryOwner>,
    future: Option<RetainedProjectionFutureScope>,
    source_keeper: Option<CanonicalCurrentScope>,
    control: Option<RetainedProjectionFutureLoan>,
    next: Option<Box<Pending>>,
    shell_retired: bool,
    headers_bound: bool,
    ready_sent: bool,
    raw_body_validated: bool,
    callback_attempted: bool,
    work_quiescent: bool,
    values_sent: bool,
    rejected: bool,
    ping: prisena_format_plugin_contract::native_ping_selector::Expectation,
    native_cancellation: Option<tokio_util::sync::NativeCancellationToken>,
    native_cancel_keeper: Option<tokio_util::sync::NativeCancellationControlKeeper>,
}
impl Pending {
    fn layout() -> Layout {
        Layout::new::<Self>()
    }
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn unbox(value: Box<Self>) -> Self {
        *value
    }
    fn destroy(value: Box<Self>) {
        let mut actual = Self::unbox(value); // real Box before its actual loan
        actual.shell_retired = true;
        drop(actual);
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if !self.shell_retired || std::thread::panicking() {
            if let Some(scope) = &self.future {
                scope.poison_original();
            }
            // Unknown/destructor path cannot credit a not-yet-freed Box or
            // claim producer/codec retirement. Real sole Worker reap is separate.
            if let Some(value) = self.current.take() {
                std::mem::forget(value);
            }
            if let Some(value) = self.future.take() {
                std::mem::forget(value);
            }
            if let Some(value) = self.native_cancel_keeper.take() {
                std::mem::forget(value);
            }
            if let Some(value) = self.source_keeper.take() {
                std::mem::forget(value);
            }
            if let Some(value) = self.control.take() {
                std::mem::forget(value);
            }
        }
        if let Some(join) = self.detached_join.take() {
            // A still-running callback cannot be detached by node cleanup.
            if let Some(scope) = &self.future {
                scope.poison_original();
            }
            std::mem::forget(join);
        }
        // In the known consuming path, close seals this SAME current first;
        // prior escrow/aliases keep it and the global entry until physical free.
        drop(self.current.take());
        drop(self.native_cancellation.take());
        if let Some(keeper) = self.native_cancel_keeper.take()
            && let Err(keeper) = keeper.try_destroy()
        {
            std::mem::forget(keeper);
        }
        if let Some(keeper) = self.source_keeper.take()
            && let Err(keeper) = keeper.try_retire()
        {
            // Genuine outstanding source owners are not RPC retirement.
            std::mem::forget(keeper);
        }
        drop(self.future.take());
        drop(self.control.take());
    }
}
#[derive(Default)]
pub(crate) struct PendingCurrents {
    head: Option<Box<Pending>>,
    count: usize,
    // Canonical existing Host projection transfer sequence, burned on Prepare.
    // No separately allocated tombstone map or second identity issuer exists.
    high_water: u64,
    reserved_stream_high_water: u32,
}
fn sequence(frame: &Frame<'_>) -> Result<u64, Error> {
    let value = frame
        .transfer
        .strip_prefix("projection-")
        .ok_or(Error::Identity)?;
    let (epoch, sequence) = value.split_once('-').ok_or(Error::Identity)?;
    if (epoch.len() > 1 && epoch.starts_with('0'))
        || (sequence.len() > 1 && sequence.starts_with('0'))
    {
        return Err(Error::Identity);
    }
    let epoch: u64 = epoch.parse().map_err(|_| Error::Identity)?;
    let sequence: u64 = sequence.parse().map_err(|_| Error::Identity)?;
    if epoch != frame.connection_epoch || sequence == 0 {
        return Err(Error::Identity);
    }
    Ok(sequence)
}
impl PendingCurrents {
    /// Called while the existing RuntimeState serializes BOTH existing readers.
    /// The actual current issuer opens once here; callback routing must consume
    /// this owner rather than calling the old late `open` again.
    #[cfg(test)]
    pub(crate) fn prepare(
        &mut self,
        frame: Frame<'_>,
        actual: ActualCurrent<'_>,
        profile: NativeCurrentResourceProfile,
        ledger: &Arc<PayloadMemoryLedger>,
        shutdown: &CancellationToken,
    ) -> Result<(), Error> {
        let mut frozen = [0; FRAME_BYTES];
        frame.encode(&mut frozen).map_err(|_| Error::Frame)?;
        self.prepare_frozen(frame, &frozen, actual, profile, ledger, shutdown)
    }
    #[cfg(test)]
    pub(crate) fn prepare_frozen(
        &mut self,
        frame: Frame<'_>,
        frozen: &[u8],
        actual: ActualCurrent<'_>,
        profile: NativeCurrentResourceProfile,
        ledger: &Arc<PayloadMemoryLedger>,
        shutdown: &CancellationToken,
    ) -> Result<(), Error> {
        let fresh =
            self.begin_fresh(frame, frozen, actual.worker_epoch, actual.connection_epoch)?;
        self.install_fresh(fresh, actual, profile, ledger, shutdown)
            .map_err(|refusal| refusal.error)
    }
    pub(crate) fn matching_ping_count(&self, selector: &[u8; 8]) -> Result<usize, Error> {
        let selected =
            prisena_format_plugin_contract::native_ping_selector::Selector::from_wire(*selector)
                .map_err(|_| Error::Identity)?;
        let mut count = 0usize;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            count = count
                .checked_add(usize::from(node.ping.selector() == selected))
                .ok_or(Error::Accounting)?;
            cursor = node.next.as_deref();
        }
        Ok(count)
    }
    pub(crate) fn resolve_ping(
        &mut self,
        selector: &[u8; 8],
        epoch: &str,
        connection_epoch: u64,
    ) -> Result<tonic::transport::server::NativePingReadScope, Error> {
        use prisena_format_plugin_contract::native_ping_selector::{Purpose, Selector};
        use tonic::transport::server::NativePingReadScope;
        let selected = Selector::from_wire(*selector).map_err(|_| Error::Identity)?;
        let mut count = 0usize;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            count += usize::from(node.ping.selector() == selected);
            cursor = node.next.as_deref();
        }
        if count != 1 {
            return Err(Error::Identity);
        }
        let now = crate::source_range::monotonic_ns().map_err(|_| Error::Accounting)?;
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            if node.ping.selector() == selected {
                let frame = Frame::decode(&node.frame, 0).map_err(|_| Error::Accounting)?;
                if frame.worker_epoch != epoch || frame.connection_epoch != connection_epoch {
                    return Err(Error::Identity);
                }
                if node.headers_bound || node.callback_attempted {
                    return Err(Error::Replay);
                }
                node.ping
                    .consume(Purpose::BulkCurrent, selected)
                    .map_err(|_| Error::Replay)?;
                if now >= frame.absolute_deadline_ns
                    || node
                        .native_cancellation
                        .as_ref()
                        .is_some_and(|token| token.is_cancelled())
                {
                    return Ok(NativePingReadScope::Discard {
                        selector: *selector,
                    });
                }
                let scope = node
                    .source_keeper
                    .as_ref()
                    .ok_or(Error::Accounting)?
                    .ping_source_ref()
                    .map_err(|_| Error::CodecUnavailable)?;
                return Ok(NativePingReadScope::Bound {
                    selector: *selector,
                    scope,
                });
            }
            cursor = node.next.as_deref_mut();
        }
        Err(Error::Identity)
    }
    pub(crate) fn contains_actual_stream(
        &self,
        connection_epoch: u64,
        stream_id: u32,
    ) -> Result<bool, Error> {
        let mut pending = self.head.as_deref();
        while let Some(value) = pending {
            let frame = Frame::decode(&value.frame, 0).map_err(|_| Error::Accounting)?;
            if frame.reserved_stream_id == stream_id {
                if frame.connection_epoch != connection_epoch {
                    return Err(Error::Identity);
                }
                return Ok(true);
            }
            pending = value.next.as_deref();
        }
        Ok(false)
    }

    /// Read the SAME canonical actual source scope from the pre-decoding
    /// outside keeper. This is not a new issuer or an amount-created adapter.
    pub(crate) fn canonical_scope_for_stream(
        &self,
        connection_epoch: u64,
        stream_id: u32,
    ) -> Result<Option<bytes::native_funding::ScopeRef>, Error> {
        if !self.contains_actual_stream(connection_epoch, stream_id)? {
            return Ok(None);
        }
        let mut pending = self.head.as_deref();
        while let Some(value) = pending {
            let frame = Frame::decode(&value.frame, 0).map_err(|_| Error::Accounting)?;
            if frame.reserved_stream_id == stream_id {
                if frame.connection_epoch != connection_epoch {
                    return Err(Error::Identity);
                }
                return value
                    .source_keeper
                    .as_ref()
                    .ok_or(Error::Accounting)?
                    .source_ref()
                    .map(Some)
                    .map_err(|_| Error::CodecUnavailable);
            }
            pending = value.next.as_deref();
        }
        Ok(None)
    }
    /// Every actual source constructor/retirement path must be installed before
    /// frame payload or Prost construction, independent from scope identity.
    pub(crate) fn ready_write_for_stream(
        &self,
        connection_epoch: u64,
        stream_id: u32,
    ) -> Result<(), Error> {
        let mut pending = self.head.as_deref();
        while let Some(value) = pending {
            let frame = Frame::decode(&value.frame, 0).map_err(|_| Error::Accounting)?;
            if frame.reserved_stream_id == stream_id {
                if frame.connection_epoch != connection_epoch {
                    return Err(Error::Identity);
                }
                if !value.ready_sent {
                    return Err(Error::CodecUnavailable);
                }
                return self.ready(&frame.current_nonce);
            }
            pending = value.next.as_deref();
        }
        Err(Error::Identity)
    }

    pub(crate) fn ready_for_stream(
        &self,
        connection_epoch: u64,
        stream_id: u32,
    ) -> Result<(), Error> {
        self.ready_write_for_stream(connection_epoch, stream_id)?;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            let frame = Frame::decode(&node.frame, 0).map_err(|_| Error::Accounting)?;
            if frame.reserved_stream_id == stream_id {
                let now = crate::source_range::monotonic_ns().map_err(|_| Error::Accounting)?;
                if node.callback_attempted
                    || node.current.is_none()
                    || node
                        .native_cancellation
                        .as_ref()
                        .is_none_or(|token| token.is_cancelled())
                    || now >= frame.absolute_deadline_ns
                {
                    return Err(Error::Deadline);
                }
                return Ok(());
            }
            cursor = node.next.as_deref();
        }
        Err(Error::Identity)
    }
    pub(crate) fn ready_for_bound_frame(
        &self,
        connection_epoch: u64,
        stream_id: u32,
        frame_type: u8,
    ) -> Result<(), Error> {
        if matches!(frame_type, 0 | 1 | 9) {
            self.ready_for_stream(connection_epoch, stream_id)
        } else {
            self.ready_write_for_stream(connection_epoch, stream_id)
        }
    }
    /// Select the actual native current from this real connection and literal
    /// nine-byte HTTP/2 HEADERS header, before payload/HPACK constructors.
    /// Neither a first-pending node nor decoded message chooses the payer.
    /// This does not install SourceScope/backings or send Ready.
    pub(crate) fn bind_actual_headers(
        &mut self,
        actual_connection_epoch: u64,
        header: &[u8; 9],
    ) -> Result<Option<RetainedProjectionFutureScope>, Error> {
        if header[3] != 1 {
            return Err(Error::Frame);
        }
        let stream =
            u32::from_be_bytes(header[5..9].try_into().map_err(|_| Error::Frame)?) & 0x7fff_ffff;
        if stream == 0 || stream & 1 == 0 {
            return Err(Error::Identity);
        }
        let mut pending = self.head.as_deref_mut();
        while let Some(value) = pending {
            let frame = Frame::decode(&value.frame, 0).map_err(|_| Error::Frame)?;
            if frame.reserved_stream_id == stream {
                if frame.connection_epoch != actual_connection_epoch {
                    return Err(Error::Identity);
                }
                if value.headers_bound {
                    return Err(Error::Replay);
                }
                if value.codec.is_some() && !value.ready_sent {
                    return Err(Error::CodecUnavailable);
                }
                let now = crate::source_range::monotonic_ns().map_err(|_| Error::Accounting)?;
                if now >= frame.absolute_deadline_ns {
                    return Err(Error::Deadline);
                }
                value.headers_bound = true;
                return value
                    .future
                    .as_ref()
                    .cloned()
                    .map(Some)
                    .ok_or(Error::Accounting);
            }
            pending = value.next.as_deref_mut();
        }
        // Unknown IDs are not native merely because a current is pending.
        // Ordinary coexistence remains separate; selected h2 source enforces
        // actual stream sequencing. Caller must refuse an asserted native ID
        // when this exact binding is absent, before native constructors.
        Ok(None)
    }

    /// Validate the literal complete protobuf message extent/hash at the raw
    /// Tonic decoder boundary, BEFORE Prost decodes owned fields. Re-encoding a
    /// decoded ProjectRetainedRequest cannot satisfy this one-use check.
    pub(crate) fn validate_actual_raw_message(
        &mut self,
        actual_connection_epoch: u64,
        actual_stream_id: u32,
        raw: &[u8],
    ) -> Result<(), Error> {
        use sha2::{Digest, Sha256};
        let mut pending = self.head.as_deref_mut();
        while let Some(value) = pending {
            let frame = Frame::decode(&value.frame, 0).map_err(|_| Error::Frame)?;
            if frame.connection_epoch == actual_connection_epoch
                && frame.reserved_stream_id == actual_stream_id
            {
                if !value.headers_bound || value.raw_body_validated {
                    return Err(Error::Replay);
                }
                let now = crate::source_range::monotonic_ns().map_err(|_| Error::Accounting)?;
                if now >= frame.absolute_deadline_ns {
                    return Err(Error::Deadline);
                }
                let _hash_work = value
                    .future
                    .as_ref()
                    .ok_or(Error::Accounting)?
                    .reserve(Layout::new::<Sha256>(), 0)
                    .map_err(memory)?;
                if u64::try_from(raw.len()).map_err(|_| Error::RawBody)?
                    != frame.encoded_request_bytes
                    || <[u8; 32]>::from(Sha256::digest(raw)) != frame.encoded_request_sha256
                {
                    return Err(Error::RawBody);
                }
                value.raw_body_validated = true;
                return Ok(());
            }
            pending = value.next.as_deref_mut();
        }
        Err(Error::Identity)
    }

    pub(crate) fn cancellation_for_callback(
        &self,
        actual: ActualCurrent<'_>,
        transfer: &str,
    ) -> Result<ProjectionCancellation, Error> {
        let mut pending = self.head.as_deref();
        while let Some(value) = pending {
            let frame = Frame::decode(&value.frame, 0).map_err(|_| Error::Frame)?;
            if frame.transfer == transfer {
                if frame.worker_epoch != actual.worker_epoch
                    || frame.connection_epoch != actual.connection_epoch
                    || frame.window != actual.window
                    || frame.session != actual.session
                    || frame.operation != actual.operation
                {
                    return Err(Error::Identity);
                }
                if !value.headers_bound || !value.raw_body_validated || value.callback_attempted {
                    return Err(Error::Replay);
                }
                return value
                    .native_cancellation
                    .clone()
                    .map(ProjectionCancellation::Native)
                    .ok_or(Error::Accounting);
            }
            pending = value.next.as_deref();
        }
        Err(Error::Identity)
    }

    /// Consume the ONE original pre-decoding issuer at actual callback entry.
    /// Raw9B binding and literal raw-body validation already chose this payer;
    /// decoded IDs only cross-check the complete tuple, never issue new money.
    pub(crate) fn claim_for_callback(
        &mut self,
        actual: ActualCurrent<'_>,
        transfer: &str,
        cancellation: ProjectionCancellation,
    ) -> Result<ProjectionMemoryOwner, Error> {
        let mut pending = self.head.as_deref_mut();
        while let Some(value) = pending {
            let frame = Frame::decode(&value.frame, 0).map_err(|_| Error::Frame)?;
            if frame.transfer == transfer {
                if frame.worker_epoch != actual.worker_epoch
                    || frame.connection_epoch != actual.connection_epoch
                    || frame.window != actual.window
                    || frame.session != actual.session
                    || frame.operation != actual.operation
                {
                    return Err(Error::Identity);
                }
                if !value.headers_bound || !value.raw_body_validated {
                    return Err(Error::RawBody);
                }
                if value.callback_attempted {
                    return Err(Error::Replay);
                }
                match (&cancellation, value.native_cancellation.as_ref()) {
                    (ProjectionCancellation::Native(actual), Some(expected))
                        if actual.is_same_root(expected) => {}
                    _ => return Err(Error::Identity),
                }
                value.callback_attempted = true;
                let mut current = value.current.take().ok_or(Error::Replay)?;
                if let Err(error) =
                    current.bind_native_callback(cancellation, frame.absolute_deadline_ns)
                {
                    // This consumed attempt cannot retry. Keep its SAME original
                    // close capability on the prepared node for actual cleanup,
                    // rather than losing the already-counted active admission.
                    value.current = Some(current);
                    return Err(memory(error));
                }
                // Keep this existing paid pending node/keeper in the registry:
                // response encoding and persistent source owners still owe the
                // SAME original debt, independently of active callback count.
                return Ok(current);
            }
            pending = value.next.as_deref_mut();
        }
        Err(Error::Identity)
    }

    /// Resolve only the actual H2 binding's canonical source, before the
    /// router owns/copies the request. Equal peer IDs cannot select a payer.
    pub(crate) fn route_for_scope(
        &self,
        expected: &bytes::native_funding::ScopeRef,
        codec: NativeRetainedCodec,
    ) -> Result<NativeCallSource, Error> {
        let mut found = None;
        let mut pending = self.head.as_deref();
        while let Some(value) = pending {
            pending = value.next.as_deref();
            let Some(source) = value.source_keeper.as_ref() else {
                // An earlier call may have retired its source while its
                // original debt still keeps the record in the registry.
                if value.work_quiescent {
                    continue;
                }
                return Err(Error::Accounting);
            };
            if let Ok(scope) = source.source_ref()
                && scope.is_same_scope(expected)
            {
                let frame = Frame::decode(&value.frame, 0).map_err(|_| Error::Accounting)?;
                self.ready(&frame.current_nonce)?;
                if value.codec != Some(codec) || value.callback_attempted || found.is_some() {
                    return Err(Error::Identity);
                }
                found = Some(NativeCallSource {
                    frame: source.frame_ref().map_err(|_| Error::Accounting)?,
                    scope,
                    future: value.future.as_ref().ok_or(Error::Accounting)?.clone(),
                    cancellation: value
                        .native_cancellation
                        .as_ref()
                        .ok_or(Error::Accounting)?
                        .clone(),
                    codec,
                });
            }
        }
        found.ok_or(Error::Identity)
    }

    /// Actual same descriptor sender. No Ready is inferred from scope identity,
    /// callbacks, PING ACK or the absence of an error. Backpressure retains this
    /// same paid node; the existing channel/read cadence retries the write.
    pub(crate) fn flush_ready(
        &mut self,
        descriptors: &crate::descriptor_lane::DescriptorInbox,
    ) -> Result<(), Error> {
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            if !node.ready_sent && node.codec.is_some() {
                let frame = Frame::decode(&node.frame, 0).map_err(|_| Error::Accounting)?;
                let work = node
                    .future
                    .as_ref()
                    .ok_or(Error::Accounting)?
                    .reserve(Layout::new::<[u8; FRAME_BYTES]>(), FRAME_BYTES)
                    .map_err(memory)?;
                let mut reply = frame;
                let now = crate::source_range::monotonic_ns().map_err(|_| Error::Accounting)?;
                let rejected = now >= frame.absolute_deadline_ns
                    || node
                        .native_cancellation
                        .as_ref()
                        .is_some_and(|token| token.is_cancelled());
                reply.kind = if rejected {
                    Kind::Rejected
                } else {
                    Kind::Ready
                };
                reply.ordinal = 0;
                let mut encoded = [0; FRAME_BYTES];
                reply.encode(&mut encoded).map_err(|_| Error::Accounting)?;
                let sent = descriptors
                    .send_native_reply(&encoded)
                    .map_err(|_| Error::Accounting)?;
                drop(work);
                if !sent {
                    return Ok(());
                }
                node.ready_sent = true;
                node.rejected = rejected;
            }
            cursor = node.next.as_deref_mut();
        }
        Ok(())
    }

    pub(crate) fn mark_work_quiescent(&mut self, nonce: &[u8; 32]) -> Result<(), Error> {
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            let frame = Frame::decode(&node.frame, 0).map_err(|_| Error::Accounting)?;
            if &frame.current_nonce == nonce {
                if node.current.is_some() || !node.callback_attempted || node.work_quiescent {
                    return Err(Error::Accounting);
                }
                node.work_quiescent = true;
                return Ok(());
            }
            cursor = node.next.as_deref_mut();
        }
        Err(Error::Identity)
    }
    pub(crate) fn session_work_quiescent(
        &self,
        window: &str,
        session: &str,
    ) -> Result<bool, Error> {
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            let frame = Frame::decode(&node.frame, 0).map_err(|_| Error::Accounting)?;
            if frame.window == window
                && frame.session == session
                && (node.detached_join.is_some()
                    || (node.current.is_none() && node.callback_attempted && !node.work_quiescent))
            {
                return Ok(false);
            }
            cursor = node.next.as_deref();
        }
        Ok(true)
    }
    pub(crate) fn cancel_session(&self, window: &str, session: &str) -> Result<(), Error> {
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            let frame = Frame::decode(&node.frame, 0).map_err(|_| Error::Accounting)?;
            if frame.window == window && frame.session == session {
                node.native_cancellation
                    .as_ref()
                    .ok_or(Error::Accounting)?
                    .cancel();
            }
            cursor = node.next.as_deref();
        }
        Ok(())
    }
    pub(crate) fn park_join(
        &mut self,
        source: &NativeCallSource,
        join: tokio::task::JoinHandle<crate::job::native_retained::NativeProjectionJoined>,
    ) -> Result<(), tokio::task::JoinHandle<crate::job::native_retained::NativeProjectionJoined>>
    {
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            if &node.frame == source.frame.bytes()
                && node.callback_attempted
                && node.detached_join.is_none()
            {
                node.detached_join = Some(join);
                return Ok(());
            }
            cursor = node.next.as_deref_mut();
        }
        Err(join)
    }
    pub(crate) fn poll_parked_join(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> Result<Option<crate::job::native_retained::NativeProjectionJoined>, Error> {
        use std::future::Future;
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            if let Some(join) = node.detached_join.as_mut() {
                match std::pin::Pin::new(join).poll(cx) {
                    std::task::Poll::Pending => {}
                    std::task::Poll::Ready(outcome) => {
                        node.detached_join = None;
                        return outcome.map(Some).map_err(|_| {
                            if let Some(future) = &node.future {
                                future.poison_original();
                            }
                            Error::Accounting
                        });
                    }
                }
            }
            cursor = node.next.as_deref_mut();
        }
        Ok(None)
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, nonce: &[u8; 32]) -> bool {
        let mut pending = self.head.as_deref();
        while let Some(value) = pending {
            if Frame::decode(&value.frame, 0).is_ok_and(|frame| &frame.current_nonce == nonce) {
                return true;
            }
            pending = value.next.as_deref();
        }
        false
    }
    /// Only an installed fixed codec and the canonical closed source scope can
    /// prepare Ready. Numbers/peer echoes alone never install that source;
    /// actual descriptor send and before-header binding remain separate facts.
    pub(crate) fn ready(&self, nonce: &[u8; 32]) -> Result<(), Error> {
        let mut pending = self.head.as_deref();
        while let Some(value) = pending {
            let frame = Frame::decode(&value.frame, 0).map_err(|_| Error::Accounting)?;
            if &frame.current_nonce == nonce {
                if value.rejected {
                    return Err(Error::Deadline);
                }
                if value.codec.is_none() {
                    return Err(Error::CodecUnavailable);
                }
                // This is the canonical pre-read scope installed on the exact
                // pending stream before Ready. Every transport constructor must
                // still pass the selected source's closed layout validator.
                value
                    .source_keeper
                    .as_ref()
                    .ok_or(Error::Accounting)?
                    .source_ref()
                    .map_err(|_| Error::CodecUnavailable)?;
                value.future.as_ref().ok_or(Error::Accounting)?;
                return Ok(());
            }
            pending = value.next.as_deref();
        }
        Err(Error::Identity)
    }
    /// Physically destroy unsubmitted controls OUTSIDE RuntimeState's guard.
    /// This returns no Values/Control fact and no Host fee; aliases/reap remain
    /// independent, and the remaining scope pays every already-issued alias.
    pub(crate) fn take_unsubmitted(&mut self) -> UnsubmittedCurrents {
        // Keep the burned high-water mark in this SAME registry. Taking pending
        // values must not make an old Prepare a fresh current again.
        let mut active = 0usize;
        let mut pending = self.head.as_deref();
        while let Some(value) = pending {
            active += usize::from(value.current.is_some());
            pending = value.next.as_deref();
        }
        self.count = 0;
        UnsubmittedCurrents {
            head: self.head.take(),
            count: active,
        }
    }
}
/// Strong, data-only aliases to this SAME preclaimed current. It creates no
/// Runtime/Job/Session backedge and never opens another ledger operation.
#[derive(Clone)]
pub(crate) struct NativeCallSource {
    frame: source_scope::NativeSourceFrame,
    pub(crate) scope: bytes::native_funding::ScopeRef,
    pub(crate) future: RetainedProjectionFutureScope,
    pub(crate) cancellation: tokio_util::sync::NativeCancellationToken,
    pub(crate) codec: NativeRetainedCodec,
}
impl NativeCallSource {
    pub(crate) fn frame(&self) -> Result<Frame<'_>, Error> {
        Frame::decode(self.frame.bytes(), 0).map_err(|_| Error::Accounting)
    }
    pub(crate) fn check_live(&self) -> Result<(), Error> {
        let frame = self.frame()?;
        let now = crate::source_range::monotonic_ns().map_err(|_| Error::Accounting)?;
        if now >= frame.absolute_deadline_ns {
            return Err(Error::Deadline);
        }
        if self.cancellation.is_cancelled() {
            return Err(Error::Identity);
        }
        Ok(())
    }
    pub(crate) fn reserve(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> Result<RetainedProjectionFutureLoan, Error> {
        self.future.reserve(layout, ipc).map_err(memory)
    }
    pub(crate) fn poison(&self) {
        self.future.poison_original();
    }
}

pub(crate) struct UnsubmittedCurrents {
    head: Option<Box<Pending>>,
    count: usize,
}
pub(crate) struct UnsubmittedDestroyed {
    count: usize,
}
impl UnsubmittedDestroyed {
    pub(crate) fn count(&self) -> usize {
        self.count
    }
}
impl UnsubmittedCurrents {
    pub(crate) fn destroy(mut self) -> UnsubmittedDestroyed {
        while let Some(mut node) = self.head.take() {
            self.head = node.next.take();
            Pending::destroy(node);
        }
        UnsubmittedDestroyed { count: self.count }
    }
}

#[cfg(test)]
pub(crate) struct FinancialCurrentFixture {
    pub(crate) ledger: Arc<PayloadMemoryLedger>,
    current: Option<ProjectionMemoryOwner>,
    source: Option<NativeCallSource>,
    keeper: Option<CanonicalCurrentScope>,
    cancel_keeper: Option<tokio_util::sync::NativeCancellationControlKeeper>,
}
#[cfg(test)]
impl FinancialCurrentFixture {
    pub(crate) fn new() -> Self {
        Self::new_on_ledger(Self::ledger())
    }
    pub(crate) fn new_with_compiled_header_layouts() -> Self {
        Self::new_on_ledger_with_layouts(Self::ledger(), compiled_profile::projection_source)
    }
    fn ledger() -> Arc<PayloadMemoryLedger> {
        PayloadMemoryLedger::new(
            512 * 1024,
            4,
            CancellationToken::new(),
            Arc::new(tokio::sync::Notify::new()),
        )
    }
    pub(crate) fn new_on_ledger(ledger: Arc<PayloadMemoryLedger>) -> Self {
        Self::new_on_ledger_with_layouts(ledger, |_, _| false)
    }
    fn new_on_ledger_with_layouts(
        ledger: Arc<PayloadMemoryLedger>,
        source_layouts: SourceLayoutValidator,
    ) -> Self {
        let current = ledger
            .open_native_current(CancellationToken::new(), 256 * 1024, 256 * 1024)
            .unwrap();
        let future = current
            .context()
            .reserve_future_scope(Layout::array::<u8>(128 * 1024).unwrap(), 128 * 1024)
            .unwrap();
        // Ordinary test-harness serialization supplies a genuinely canonical
        // fixed request extent/digest. It is not a native caller/source grant.
        use prost::Message;
        use sha2::Digest;
        let request = prisena_format_plugin_contract::grpc_wire::ProjectRetainedRequest {
            context: Some(prisena_format_plugin_contract::grpc_wire::CallContext {
                worker_epoch: Some("financial-worker".into()),
                connection_epoch: 7,
            }),
            session: Some(
                prisena_format_plugin_contract::grpc_wire::SessionReference {
                    session_id: Some("financial-session".into()),
                },
            ),
            operation_key: Some("parquet.outline".into()),
            inline_private_json: b"{}".to_vec(),
            staged_input: None,
            transfer_id: Some("projection-7-1".into()),
        }
        .encode_to_vec();
        let request_sha: [u8; 32] = sha2::Sha256::digest(&request).into();
        let frame = Frame {
            kind: Kind::Prepare,
            ordinal: 0,
            worker_epoch: "financial-worker",
            window: "financial-window",
            operation: "parquet.outline",
            session: "financial-session",
            transfer: "projection-7-1",
            current_nonce: [1; 32],
            current_profile_digest: [2; 32],
            absolute_deadline_ns: crate::source_range::monotonic_ns().unwrap() + 10_000_000_000,
            encoded_request_bytes: request.len() as u64,
            encoded_request_sha256: request_sha,
            live_predebited_bytes: 256 * 1024,
            ipc_predebited_bytes: 256 * 1024,
            connection_epoch: 7,
            reserved_stream_id: 3,
        };
        let mut frozen = [0; FRAME_BYTES];
        frame.encode(&mut frozen).unwrap();
        let keeper = CanonicalCurrentScope::new(&future, Some(source_layouts), &frozen).unwrap();
        let (cancellation, cancel_keeper) = cancellation::from_current(&future).unwrap();
        let source = NativeCallSource {
            frame: keeper.frame_ref().unwrap(),
            scope: keeper.source_ref().unwrap(),
            future,
            cancellation,
            codec: NativeRetainedCodec::Projection,
        };
        // Only fixed output ownership is exercised; this helper cannot provide
        // a native request, SDK Session, source profile or accepted caller.
        Self {
            ledger,
            current: Some(current),
            source: Some(source),
            keeper: Some(keeper),
            cancel_keeper: Some(cancel_keeper),
        }
    }
    pub(crate) fn source(&self) -> NativeCallSource {
        self.source.as_ref().unwrap().clone()
    }
    pub(crate) fn close(&mut self) {
        drop(self.current.take());
    }
    pub(crate) fn observe_credit(&self, observer: fn()) {
        self.current
            .as_ref()
            .unwrap()
            .context()
            .test_release_observer(Some(observer));
    }
    pub(crate) fn try_finish(&mut self) -> bool {
        drop(self.source.take());
        if let Some(keeper) = self.cancel_keeper.take() {
            match keeper.try_destroy() {
                Ok(()) => {}
                Err(keeper) => {
                    self.cancel_keeper = Some(keeper);
                    return false;
                }
            }
        }
        let Some(keeper) = self.keeper.take() else {
            return true;
        };
        match keeper.try_retire() {
            Ok(()) => true,
            Err(keeper) => {
                self.keeper = Some(keeper);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Notify;
    fn profile() -> NativeCurrentResourceProfile {
        NativeCurrentResourceProfile {
            codec: None,
            operation_key: "retained.outline",
            profile_digest: [2; 32],
            codec_future_live_bytes: 32 * 1024,
            codec_future_ipc_bytes: 32 * 1024,
            source_layouts: None,
            compiled_operation: None,
        }
    }
    fn frame<'a>(transfer: &'a str) -> Frame<'a> {
        Frame {
            kind: Kind::Prepare,
            ordinal: 0,
            worker_epoch: "worker-current",
            window: "window-current",
            operation: "retained.outline",
            session: "session-current",
            transfer,
            current_nonce: [1; 32],
            current_profile_digest: [2; 32],
            absolute_deadline_ns: crate::source_range::monotonic_ns().unwrap() + 10_000_000_000,
            encoded_request_bytes: 2,
            encoded_request_sha256: [3; 32],
            live_predebited_bytes: 64 * 1024,
            ipc_predebited_bytes: 64 * 1024,
            connection_epoch: 7,
            reserved_stream_id: 3,
        }
    }
    fn actual() -> ActualCurrent<'static> {
        ActualCurrent {
            worker_epoch: "worker-current",
            connection_epoch: 7,
            window: "window-current",
            session: "session-current",
            operation: "retained.outline",
        }
    }
    fn ledger() -> Arc<PayloadMemoryLedger> {
        PayloadMemoryLedger::new(
            64 * 1024,
            4,
            CancellationToken::new(),
            Arc::new(Notify::new()),
        )
    }
    #[test]
    fn native_prepare_uses_one_existing_issuer_and_actual_paid_pending_but_never_fakes_ready() {
        let ledger = ledger();
        let shutdown = CancellationToken::new();
        let mut pending = PendingCurrents::default();
        pending
            .prepare(
                frame("projection-7-1"),
                actual(),
                profile(),
                &ledger,
                &shutdown,
            )
            .unwrap();
        assert_eq!(ledger.usage().operations, 1);
        assert!(pending.contains(&[1; 32]));
        assert_eq!(
            pending.ready(&[1; 32]),
            Err(Error::CodecUnavailable),
            "funded amounts and typed tuple do not install actual codec backing"
        );
        let before = ledger.usage();
        assert_eq!(
            pending.prepare(
                frame("projection-7-1"),
                actual(),
                profile(),
                &ledger,
                &shutdown
            ),
            Err(Error::Replay)
        );
        assert_eq!(ledger.usage(), before);
        let unsubmitted = pending.take_unsubmitted();
        assert_eq!(
            ledger.usage(),
            before,
            "unlink alone cannot return original fees"
        );
        let physical = unsubmitted.destroy();
        assert_eq!(physical.count(), 1);
        assert_eq!(ledger.usage().reserved, 0);
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(
            pending.prepare(
                frame("projection-7-1"),
                actual(),
                profile(),
                &ledger,
                &shutdown
            ),
            Err(Error::Replay),
            "physical cleanup never resets the same producer high-water mark"
        );
    }
    #[test]
    fn native_prepare_rejects_foreign_tuple_profile_deadline_and_noncanonical_transfer_without_open()
     {
        for case in 0..6 {
            let ledger = ledger();
            let mut pending = PendingCurrents::default();
            let mut frame = frame("projection-7-1");
            match case {
                0 => frame.worker_epoch = "foreign-worker",
                1 => frame.window = "foreign-window",
                2 => frame.current_profile_digest = [9; 32],
                3 => frame.absolute_deadline_ns = 1,
                4 => frame.transfer = "projection-07-1",
                _ => frame.transfer = "projection-8-1",
            }
            assert!(
                pending
                    .prepare(
                        frame,
                        actual(),
                        profile(),
                        &ledger,
                        &CancellationToken::new()
                    )
                    .is_err()
            );
            assert_eq!(ledger.usage().operations, 0);
            assert_eq!(ledger.usage().reserved, 0);
        }
    }
    #[test]
    fn v2_actual_header_selects_matching_stream_before_literal_raw_body_check() {
        use sha2::{Digest, Sha256};
        let ledger = PayloadMemoryLedger::new(
            256 * 1024,
            4,
            CancellationToken::new(),
            Arc::new(Notify::new()),
        );
        let mut pending = PendingCurrents::default();
        let mut first = frame("projection-7-1");
        first.encoded_request_bytes = 3;
        first.encoded_request_sha256 = Sha256::digest([8, 1, 0]).into();
        pending
            .prepare(
                first,
                actual(),
                profile(),
                &ledger,
                &CancellationToken::new(),
            )
            .unwrap();
        let mut second = frame("projection-7-2");
        second.reserved_stream_id = 5;
        second.current_nonce = [4; 32];
        second.encoded_request_bytes = 3;
        second.encoded_request_sha256 = Sha256::digest([8, 2, 0]).into();
        pending
            .prepare(
                second,
                actual(),
                profile(),
                &ledger,
                &CancellationToken::new(),
            )
            .unwrap();
        let headers = [0, 0, 0, 1, 4, 0, 0, 0, 3];
        assert!(matches!(
            pending.bind_actual_headers(8, &headers),
            Err(Error::Identity)
        ));
        assert!(pending.bind_actual_headers(7, &headers).unwrap().is_some());
        assert!(matches!(
            pending.bind_actual_headers(7, &headers),
            Err(Error::Replay)
        ));
        assert_eq!(
            pending.validate_actual_raw_message(7, 3, &[8, 2, 0]),
            Err(Error::RawBody)
        );
        assert_eq!(
            pending.validate_actual_raw_message(7, 3, &[8, 1]),
            Err(Error::RawBody)
        );
        pending
            .validate_actual_raw_message(7, 3, &[8, 1, 0])
            .unwrap();
        assert_eq!(
            pending.validate_actual_raw_message(7, 3, &[8, 1, 0]),
            Err(Error::Replay)
        );
        let headers_second = [0, 0, 0, 1, 4, 0, 0, 0, 5];
        assert!(
            pending
                .bind_actual_headers(7, &headers_second)
                .unwrap()
                .is_some()
        );
        pending
            .validate_actual_raw_message(7, 5, &[8, 2, 0])
            .unwrap();
        assert_eq!(
            ledger.usage().operations,
            2,
            "no second current issuer at raw decode"
        );
        let before = pending
            .head
            .as_deref()
            .unwrap()
            .next
            .as_deref()
            .unwrap()
            .current
            .as_ref()
            .unwrap()
            .context();
        let cancellation = pending
            .cancellation_for_callback(actual(), "projection-7-1")
            .unwrap();
        let native = pending
            .claim_for_callback(actual(), "projection-7-1", cancellation.clone())
            .unwrap();
        assert!(
            before.is_same_operation(&native.context()),
            "actual callback reuses original issuer"
        );
        assert!(matches!(
            pending.claim_for_callback(actual(), "projection-7-1", cancellation),
            Err(Error::Replay)
        ));
        assert_eq!(ledger.usage().operations, 2);
        drop(native);
        assert_eq!(
            ledger.usage().operations,
            2,
            "closed issuer does not free held original future/control principals"
        );

        let _ = pending.take_unsubmitted().destroy();
        assert_eq!(ledger.usage().operations, 0);
    }

    #[test]
    fn actual_pending_box_physically_frees_before_original_current_node_and_escrow_credit() {
        let ledger = ledger();
        let mut pending = PendingCurrents::default();
        pending
            .prepare(
                frame("projection-7-1"),
                actual(),
                profile(),
                &ledger,
                &CancellationToken::new(),
            )
            .unwrap();
        fn before_actual_original_credit() {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::both_freed(),
                "pending Box must actually free before original current fee"
            );
        }
        pending
            .head
            .as_deref()
            .unwrap()
            .current
            .as_ref()
            .unwrap()
            .context()
            .test_release_observer(Some(before_actual_original_credit));
        let address = pending.head.as_deref().unwrap() as *const Pending as usize;
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(address, address);
        let unsubmitted = pending.take_unsubmitted();
        assert!(!crate::hdfs_execution::tests::sender_deallocation::both_freed());
        let _physical = unsubmitted.destroy();
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        assert_eq!(ledger.usage().reserved, 0);
        assert_eq!(ledger.usage().operations, 0);
    }
}
