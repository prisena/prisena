//! One burned fresh metadata attempt, then either the actual original current
//! or a physical no-import proof. Peer syntax/echoes never create a current.
use super::*;
use prisena_format_plugin_contract::native_ping_selector::{Expectation, Purpose, Selector};

pub(crate) struct FreshCurrent<'a> {
    frame: Frame<'a>,
    frozen: &'a [u8],
}
pub(crate) struct NoImportProof<'a> {
    frozen: &'a [u8],
}
pub(crate) struct PrepareRefusal<'a> {
    pub(crate) error: Error,
    pub(crate) physical: Option<NoImportProof<'a>>,
}
impl<'a> FreshCurrent<'a> {
    /// This token has never entered install_fresh, so no current/child ctor
    /// could run. It is move-only and cannot coexist with an imported owner.
    pub(crate) fn refuse(self) -> NoImportProof<'a> {
        NoImportProof {
            frozen: self.frozen,
        }
    }
}
impl NoImportProof<'_> {
    pub(crate) fn encode_prepare(&self, output: &mut [u8; FRAME_BYTES]) -> Result<(), Error> {
        if self.frozen.len() != FRAME_BYTES {
            return Err(Error::Accounting);
        }
        let frame = Frame::decode(self.frozen, 0).map_err(|_| Error::Accounting)?;
        if frame.kind != Kind::Prepare || frame.ordinal != 0 {
            return Err(Error::Accounting);
        }
        output.copy_from_slice(self.frozen);
        Ok(())
    }
}
struct Construction {
    current: Option<ProjectionMemoryOwner>,
    future: Option<RetainedProjectionFutureScope>,
    source: Option<CanonicalCurrentScope>,
    control: Option<RetainedProjectionFutureLoan>,
    cancellation: Option<tokio_util::sync::NativeCancellationToken>,
    cancel_keeper: Option<tokio_util::sync::NativeCancellationControlKeeper>,
    identity: Option<crate::projection_memory::NativePreparationIdentity>,
}
impl Construction {
    fn empty() -> Self {
        Self {
            current: None,
            future: None,
            source: None,
            control: None,
            cancellation: None,
            cancel_keeper: None,
            identity: None,
        }
    }
    fn retire_failed(mut self) -> bool {
        drop(self.cancellation.take());
        if let Some(keeper) = self.cancel_keeper.take()
            && let Err(keeper) = keeper.try_destroy()
        {
            self.cancel_keeper = Some(keeper);
            self.retain_unknown();
            return false;
        }
        if let Some(keeper) = self.source.take()
            && let Err(keeper) = keeper.try_retire()
        {
            self.source = Some(keeper);
            self.retain_unknown();
            return false;
        }
        // No Pending Box has been constructed on this failed branch. These
        // prior constructor loans can release only after real child frees.
        drop(self.control.take());
        drop(self.future.take());
        drop(self.current.take());
        self.identity
            .take()
            .is_none_or(|identity| identity.physically_retired())
    }
    fn retain_unknown(mut self) {
        if let Some(identity) = self.identity.as_ref() {
            identity.poison();
        }
        std::mem::forget(self.current.take());
        std::mem::forget(self.future.take());
        std::mem::forget(self.source.take());
        std::mem::forget(self.control.take());
        std::mem::forget(self.cancellation.take());
        std::mem::forget(self.cancel_keeper.take());
    }
}
impl Drop for Construction {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(identity) = self.identity.as_ref() {
                identity.poison();
            }
            std::mem::forget(self.current.take());
            std::mem::forget(self.future.take());
            std::mem::forget(self.source.take());
            std::mem::forget(self.control.take());
            std::mem::forget(self.cancellation.take());
            std::mem::forget(self.cancel_keeper.take());
        }
    }
}
impl PendingCurrents {
    pub(crate) fn begin_fresh<'a>(
        &mut self,
        frame: Frame<'a>,
        frozen: &'a [u8],
        epoch: &str,
        connection_epoch: u64,
    ) -> Result<FreshCurrent<'a>, Error> {
        if frame.kind != Kind::Prepare || frame.ordinal != 0 {
            return Err(Error::Frame);
        }
        if frame.worker_epoch != epoch || frame.connection_epoch != connection_epoch {
            return Err(Error::Identity);
        }
        if Frame::decode(frozen, 0).map_err(|_| Error::Frame)? != frame {
            return Err(Error::Identity);
        }
        let sequence = sequence(&frame)?;
        if sequence <= self.high_water
            || frame.reserved_stream_id <= self.reserved_stream_high_water
        {
            return Err(Error::Replay);
        }
        // Nonce reuse cannot manufacture a zero-import proof for a LIVE current
        // merely by changing transfer/stream numbers. No extra tombstone map.
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            let actual = Frame::decode(&node.frame, 0).map_err(|_| Error::Accounting)?;
            if actual.current_nonce == frame.current_nonce {
                return Err(Error::Replay);
            }
            cursor = node.next.as_deref();
        }
        self.high_water = sequence;
        self.reserved_stream_high_water = frame.reserved_stream_id;
        Ok(FreshCurrent { frame, frozen })
    }
    pub(crate) fn install_fresh<'a>(
        &mut self,
        fresh: FreshCurrent<'a>,
        actual: ActualCurrent<'_>,
        profile: NativeCurrentResourceProfile,
        ledger: &Arc<PayloadMemoryLedger>,
        shutdown: &CancellationToken,
    ) -> Result<(), PrepareRefusal<'a>> {
        let frame = fresh.frame;
        let early = (|| {
            if frame.worker_epoch != actual.worker_epoch
                || frame.connection_epoch != actual.connection_epoch
                || frame.window != actual.window
                || frame.session != actual.session
                || frame.operation != actual.operation
                || frame.operation != profile.operation_key
                || profile.profile_digest == [0; 32]
                || frame.current_profile_digest != profile.profile_digest
            {
                return Err(Error::Identity);
            }
            let now = crate::source_range::monotonic_ns().map_err(|_| Error::Accounting)?;
            if frame.absolute_deadline_ns <= now
                || frame.absolute_deadline_ns
                    > now.checked_add(15_000_000_000).ok_or(Error::Deadline)?
            {
                return Err(Error::Deadline);
            }
            if let Some(operation) = profile.compiled_operation {
                let kind = profile.codec.ok_or(Error::CodecUnavailable)?;
                if operation.operation != frame.operation
                    || operation.kind != kind
                    || operation.source_digest != profile.profile_digest
                {
                    return Err(Error::Identity);
                }
                let complete = super::compiled_profile::native_retained_compiled_requirements(
                    kind,
                    operation.max_request_bytes,
                    operation.max_response_bytes,
                )
                .map_err(|_| Error::Capacity)?;
                if frame.live_predebited_bytes != complete.delegated_live_bytes as u64
                    || frame.ipc_predebited_bytes != complete.delegated_ipc_bytes as u64
                    || frame.encoded_request_bytes > complete.native_encoded_request_bytes as u64
                    || operation.producer_capacity_bytes != complete.producer_capacity_bytes
                {
                    return Err(Error::Identity);
                }
            }
            let token_control = cancellation::requested_bytes().map_err(memory)?;
            let source_control = CanonicalCurrentScope::requested_layouts()
                .map_err(memory)?
                .iter()
                .try_fold(0usize, |sum, layout| {
                    sum.checked_add(layout.size()).ok_or(Error::Capacity)
                })?;
            let needed = RetainedProjectionFutureScope::requested_layout()
                .map_err(memory)?
                .size()
                .checked_add(Pending::layout().size())
                .and_then(|n| n.checked_add(source_control))
                .and_then(|n| n.checked_add(token_control))
                .ok_or(Error::Capacity)?;
            if profile.codec_future_live_bytes < needed
                || profile.codec_future_ipc_bytes
                    < Pending::layout()
                        .size()
                        .checked_add(CanonicalCurrentScope::frame_ipc_bytes())
                        .ok_or(Error::Capacity)?
                || profile.codec_future_ipc_bytes > profile.codec_future_live_bytes
            {
                return Err(Error::Capacity);
            }
            Selector::derive(Purpose::BulkCurrent, fresh.frozen).map_err(|_| Error::Frame)
        })();
        let selector = match early {
            Ok(selector) => selector,
            Err(error) => {
                return Err(PrepareRefusal {
                    error,
                    physical: Some(fresh.refuse()),
                });
            }
        };
        let mut construction = Construction::empty();
        let constructed = (|| {
            let current = ledger
                .open_native_current(
                    shutdown.clone(),
                    frame.live_predebited_bytes,
                    frame.ipc_predebited_bytes,
                )
                .map_err(memory)?;
            construction.identity = Some(current.preparation_identity());
            construction.current = Some(current);
            construction.future = Some(
                construction
                    .current
                    .as_ref()
                    .expect("actual current")
                    .context()
                    .reserve_future_scope(
                        Layout::array::<u8>(profile.codec_future_live_bytes)
                            .map_err(|_| Error::Capacity)?,
                        profile.codec_future_ipc_bytes,
                    )
                    .map_err(memory)?,
            );
            let future = construction.future.as_ref().expect("actual future");
            construction.control = Some(
                future
                    .reserve(Pending::layout(), Pending::layout().size())
                    .map_err(memory)?,
            );
            construction.source = Some(
                CanonicalCurrentScope::new(future, profile.source_layouts, fresh.frozen)
                    .map_err(memory)?,
            );
            if profile.source_layouts.is_some() {
                construction
                    .source
                    .as_ref()
                    .expect("actual source")
                    .source_ref()
                    .map_err(|_| Error::CodecUnavailable)?;
            }
            let (token, keeper) = cancellation::from_current(future).map_err(memory)?;
            construction.cancellation = Some(token);
            construction.cancel_keeper = Some(keeper);
            Ok(())
        })();
        if let Err(error) = constructed {
            let physical = construction.retire_failed().then(|| fresh.refuse());
            return Err(PrepareRefusal { error, physical });
        }
        let count = match self.count.checked_add(1) {
            Some(count) => count,
            None => {
                let physical = construction.retire_failed().then(|| fresh.refuse());
                return Err(PrepareRefusal {
                    error: Error::Accounting,
                    physical,
                });
            }
        };
        let mut frozen = [0; FRAME_BYTES];
        frozen.copy_from_slice(fresh.frozen);
        // Every fallible constructor is complete. The actual Box is paid before
        // this last infallible ownership move, and success stores its ONE issuer.
        self.head = Some(Box::new(Pending {
            codec: profile.codec,
            detached_join: None,
            frame: frozen,
            current: construction.current.take(),
            future: construction.future.take(),
            source_keeper: construction.source.take(),
            control: construction.control.take(),
            next: self.head.take(),
            shell_retired: false,
            headers_bound: false,
            ready_sent: false,
            raw_body_validated: false,
            callback_attempted: false,
            work_quiescent: false,
            values_sent: false,
            rejected: false,
            ping: Expectation::new(Purpose::BulkCurrent, selector),
            native_cancellation: construction.cancellation.take(),
            native_cancel_keeper: construction.cancel_keeper.take(),
        }));
        self.count = count;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    thread_local! {static RETIRED:Cell<usize>=const{Cell::new(0)};}
    fn observed_physical_retire() {
        RETIRED.with(|value| value.set(value.get() + 1));
    }
    fn frame() -> Frame<'static> {
        Frame {
            kind: Kind::Prepare,
            ordinal: 0,
            worker_epoch: "worker-current",
            window: "window-current",
            operation: "retained.outline",
            session: "session-current",
            transfer: "projection-7-1",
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
    fn profile() -> NativeCurrentResourceProfile {
        NativeCurrentResourceProfile {
            codec: Some(NativeRetainedCodec::Projection),
            operation_key: "retained.outline",
            profile_digest: [2; 32],
            codec_future_live_bytes: 32 * 1024,
            codec_future_ipc_bytes: 32 * 1024,
            source_layouts: Some(|_, _| false),
            compiled_operation: None,
        }
    }
    fn wire(frame: &Frame<'_>) -> [u8; FRAME_BYTES] {
        let mut encoded = [0; FRAME_BYTES];
        frame.encode(&mut encoded).unwrap();
        encoded
    }
    #[test]
    fn actual_fresh_burn_refusal_has_zero_import_and_replay_cannot_refund_live_or_old_attempt() {
        let ledger = PayloadMemoryLedger::new(
            128 * 1024,
            4,
            CancellationToken::new(),
            Arc::new(tokio::sync::Notify::new()),
        );
        let mut pending = PendingCurrents::default();
        let frame = frame();
        let encoded = wire(&frame);
        let fresh = pending
            .begin_fresh(frame, &encoded, "worker-current", 7)
            .unwrap();
        let mut no_import = [0; FRAME_BYTES];
        fresh.refuse().encode_prepare(&mut no_import).unwrap();
        assert_eq!(no_import, encoded);
        assert!(matches!(
            pending.begin_fresh(frame, &encoded, "worker-current", 7),
            Err(Error::Replay)
        ));
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(ledger.usage().reserved, 0);
        let mut next = frame;
        next.transfer = "projection-7-2";
        next.reserved_stream_id = 5;
        next.current_nonce = [4; 32];
        let next_wire = wire(&next);
        let fresh = pending
            .begin_fresh(next, &next_wire, "worker-current", 7)
            .unwrap();
        assert!(
            pending
                .install_fresh(
                    fresh,
                    actual(),
                    profile(),
                    &ledger,
                    &CancellationToken::new()
                )
                .is_ok()
        );
        let mut reuse = next;
        reuse.transfer = "projection-7-3";
        reuse.reserved_stream_id = 7;
        let reused = wire(&reuse);
        assert!(
            matches!(
                pending.begin_fresh(reuse, &reused, "worker-current", 7),
                Err(Error::Replay)
            ),
            "a fresh sequence cannot turn a LIVE nonce into no-import"
        );
        assert_eq!(ledger.usage().operations, 1);
        let _ = pending.take_unsubmitted().destroy();
        assert_eq!(ledger.usage().operations, 0);
    }
    #[test]
    fn actual_partial_current_constructor_physically_retires_entry_before_no_import_proof() {
        let ledger = PayloadMemoryLedger::new(
            128 * 1024,
            4,
            CancellationToken::new(),
            Arc::new(tokio::sync::Notify::new()),
        );
        ledger.test_native_retire_observer(observed_physical_retire);
        RETIRED.with(|value| value.set(0));
        let mut pending = PendingCurrents::default();
        let mut frame = frame();
        // The actual Entry constructor fits, but the independently quoted full
        // future cannot also fit inside this SAME original delegated live bound.
        frame.live_predebited_bytes = 32 * 1024;
        frame.ipc_predebited_bytes = 32 * 1024;
        let encoded = wire(&frame);
        let fresh = pending
            .begin_fresh(frame, &encoded, "worker-current", 7)
            .unwrap();
        let refusal = match pending.install_fresh(
            fresh,
            actual(),
            profile(),
            &ledger,
            &CancellationToken::new(),
        ) {
            Ok(_) => panic!("real refused future ctor"),
            Err(refusal) => refusal,
        };
        assert_eq!(refusal.error, Error::Capacity);
        assert_eq!(
            RETIRED.with(Cell::get),
            1,
            "actual nativeEntry physical destroy callback ran before proof"
        );
        let mut original = [0; FRAME_BYTES];
        refusal
            .physical
            .expect("known physical no-import")
            .encode_prepare(&mut original)
            .unwrap();
        assert_eq!(original, encoded);
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(ledger.usage().reserved, 0);
        assert!(!ledger.usage().fault);
    }
    #[test]
    fn actual_shared_quota_refusal_creates_no_native_entry_and_preserves_other_current_debt() {
        let ledger = PayloadMemoryLedger::new(
            128 * 1024,
            4,
            CancellationToken::new(),
            Arc::new(tokio::sync::Notify::new()),
        );
        let other = ledger.open(CancellationToken::new()).unwrap();
        let permit = other.context().reserve(128 * 1024).unwrap();
        ledger.test_native_retire_observer(observed_physical_retire);
        RETIRED.with(|value| value.set(0));
        let mut pending = PendingCurrents::default();
        let frame = frame();
        let encoded = wire(&frame);
        let before = ledger.usage();
        let fresh = pending
            .begin_fresh(frame, &encoded, "worker-current", 7)
            .unwrap();
        let refusal = match pending.install_fresh(
            fresh,
            actual(),
            profile(),
            &ledger,
            &CancellationToken::new(),
        ) {
            Ok(_) => panic!("shared quota refusal"),
            Err(refusal) => refusal,
        };
        assert_eq!(refusal.error, Error::Capacity);
        assert!(refusal.physical.is_some());
        assert_eq!(RETIRED.with(Cell::get), 0, "zero nativeEntry ctor/retire");
        assert_eq!(ledger.usage().operations, before.operations);
        assert_eq!(ledger.usage().reserved, before.reserved);
        drop(other);
        assert_eq!(ledger.usage().operations, 1);
        drop(permit);
        assert_eq!(ledger.usage().operations, 0);
    }
}
