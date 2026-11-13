//! Consuming physical leaves. These proofs are private to the actual existing
//! descriptor driver. A numerical profile, callback return or EOF cannot mint
//! them. The independently paid epoch epilogue owns the final fixed report;
//! none of these values retains the current whose death it reports.
use super::*;

pub(crate) struct ClosedCurrent(Box<Pending>);
pub(crate) struct CurrentValuesProof<'a> {
    frame: &'a [u8; FRAME_BYTES],
}
pub(crate) struct CurrentControlProof<'a> {
    frame: &'a [u8; FRAME_BYTES],
}
impl CurrentValuesProof<'_> {
    pub(crate) fn encode(&self, output: &mut [u8; FRAME_BYTES]) -> Result<(), Error> {
        let mut frame = Frame::decode(self.frame.as_slice(), 0).map_err(|_| Error::Accounting)?;
        frame.kind = Kind::ValuesRetired;
        frame.ordinal = 1;
        frame.encode(output).map_err(|_| Error::Accounting)
    }
}
impl CurrentControlProof<'_> {
    pub(crate) fn encode(&self, output: &mut [u8; FRAME_BYTES]) -> Result<(), Error> {
        let mut frame = Frame::decode(self.frame.as_slice(), 0).map_err(|_| Error::Accounting)?;
        frame.kind = Kind::ControlRetired;
        frame.ordinal = 2;
        frame.encode(output).map_err(|_| Error::Accounting)
    }
}
impl ClosedCurrent {
    pub(crate) fn nonce(&self) -> Result<[u8; 32], Error> {
        Ok(Frame::decode(&self.0.frame, 0)
            .map_err(|_| Error::Accounting)?
            .current_nonce)
    }
    /// Real outside-source keeper destruction; false returns the SAME owning
    /// node. No decoder/adapter/destructor runs under RuntimeState's lock.
    pub(crate) fn quiesce(&mut self) -> Result<bool, Error> {
        if self.0.current.is_some()
            || !self.0.callback_attempted
            || !self.0.work_quiescent
            || self.0.detached_join.is_some()
        {
            return Err(Error::Accounting);
        }
        drop(self.0.native_cancellation.take());
        if let Some(keeper) = self.0.native_cancel_keeper.take()
            && let Err(keeper) = keeper.try_destroy()
        {
            self.0.native_cancel_keeper = Some(keeper);
            return Ok(false);
        }
        if let Some(keeper) = self.0.source_keeper.take()
            && let Err(keeper) = keeper.try_retire()
        {
            self.0.source_keeper = Some(keeper);
            return Ok(false);
        }
        // A detached SDK permit/additional future escrow may outlive all source
        // aliases. The actual SAME ledger must contain only this final future
        // lease, and that future may contain only this actual Pending Box fee.
        self.0
            .future
            .as_ref()
            .ok_or(Error::Accounting)?
            .can_retire_with_control(self.0.control.as_ref().ok_or(Error::Accounting)?)
            .map_err(memory)
    }
    pub(crate) fn values_proof(&self) -> Result<CurrentValuesProof<'_>, Error> {
        if !self.0.values_sent
            && self.0.source_keeper.is_none()
            && self.0.native_cancel_keeper.is_none()
            && self
                .0
                .future
                .as_ref()
                .ok_or(Error::Accounting)?
                .can_retire_with_control(self.0.control.as_ref().ok_or(Error::Accounting)?)
                .map_err(memory)?
        {
            Ok(CurrentValuesProof {
                frame: &self.0.frame,
            })
        } else {
            Err(Error::Accounting)
        }
    }
    pub(crate) fn finish_consuming<'a>(
        self,
        external_frozen: &'a mut [u8; FRAME_BYTES],
    ) -> Result<CurrentControlProof<'a>, Error> {
        if !self.0.values_sent {
            return Err(Error::Accounting);
        }
        if !self
            .0
            .future
            .as_ref()
            .ok_or(Error::Accounting)?
            .can_retire_with_control(self.0.control.as_ref().ok_or(Error::Accounting)?)
            .map_err(memory)?
        {
            self.0
                .future
                .as_ref()
                .expect("actual future")
                .poison_original();
            std::mem::forget(self);
            return Err(Error::Accounting);
        }
        let mut node = Pending::unbox(self.0);
        node.shell_retired = true;
        external_frozen.copy_from_slice(&node.frame);
        let future = node.future.take().expect("actual final future");
        let control = node.control.take().expect("actual final Box fee");
        drop(node);
        drop(control);
        future.finish_current_scope().map_err(memory)?;
        Ok(CurrentControlProof {
            frame: external_frozen,
        })
    }
}
impl PendingCurrents {
    /// Close one actual never-entered callback after real cancellation/deadline.
    /// Caller drops this SAME owner and decrements its one active slot outside
    /// the RuntimeState guard. No callback or Join fact is invented.
    pub(crate) fn take_ended_unstarted(
        &mut self,
        now: u64,
    ) -> Result<Option<(ProjectionMemoryOwner, [u8; 32])>, Error> {
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            let frame = Frame::decode(&node.frame, 0).map_err(|_| Error::Accounting)?;
            if node.current.is_some()
                && (now >= frame.absolute_deadline_ns
                    || node
                        .native_cancellation
                        .as_ref()
                        .is_some_and(|token| token.is_cancelled()))
            {
                node.callback_attempted = true;
                return Ok(node
                    .current
                    .take()
                    .map(|owner| (owner, frame.current_nonce)));
            }
            cursor = node.next.as_deref_mut();
        }
        Ok(None)
    }
    pub(crate) fn take_closed_candidate(&mut self) -> Option<ClosedCurrent> {
        let mut link = &mut self.head;
        while link.as_ref().is_some_and(|node| {
            node.current.is_some()
                || !node.callback_attempted
                || node.detached_join.is_some()
                || !node.ready_sent
                || !node.work_quiescent
        }) {
            link = &mut link.as_mut().expect("present current").next;
        }
        let mut node = link.take()?;
        *link = node.next.take();
        Some(ClosedCurrent(node))
    }
    pub(crate) fn restore_closed(&mut self, mut node: ClosedCurrent) {
        node.0.next = None;
        let mut link = &mut self.head;
        while let Some(tail) = link {
            link = &mut tail.next;
        }
        *link = Some(node.0);
    }
    pub(crate) fn values_sent(&mut self, nonce: &[u8; 32]) -> Result<(), Error> {
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            let frame = Frame::decode(&node.frame, 0).map_err(|_| Error::Accounting)?;
            if &frame.current_nonce == nonce {
                if node.values_sent {
                    return Err(Error::Replay);
                }
                node.values_sent = true;
                return Ok(());
            }
            cursor = node.next.as_deref_mut();
        }
        Err(Error::Identity)
    }
    pub(crate) fn closed_was_values_sent(node: &ClosedCurrent) -> bool {
        node.0.values_sent
    }
    pub(crate) fn completed_physical(&mut self) -> Result<(), Error> {
        self.count = self.count.checked_sub(1).ok_or(Error::Accounting)?;
        Ok(())
    }
    pub(crate) fn has_currents(&self) -> bool {
        self.head.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;
    use sha2::{Digest, Sha256};

    #[test]
    fn a_retiring_current_with_late_debt_does_not_block_the_next_projection() {
        let ledger = PayloadMemoryLedger::new(
            256 * 1024,
            4,
            CancellationToken::new(),
            Arc::new(tokio::sync::Notify::new()),
        );
        let raw = b"{}";
        let quick_look = Frame {
            kind: Kind::Prepare,
            ordinal: 0,
            worker_epoch: "financial-worker",
            window: "financial-window",
            operation: "parquet.quick-look.v1",
            session: "financial-session",
            transfer: "projection-7-1",
            current_nonce: [1; 32],
            current_profile_digest: [2; 32],
            absolute_deadline_ns: crate::source_range::monotonic_ns().unwrap() + 10_000_000_000,
            encoded_request_bytes: raw.len() as u64,
            encoded_request_sha256: Sha256::digest(raw).into(),
            live_predebited_bytes: 128 * 1024,
            ipc_predebited_bytes: 128 * 1024,
            connection_epoch: 7,
            reserved_stream_id: 3,
        };
        let projection = Frame {
            operation: "parquet.row-groups.v1",
            transfer: "projection-7-2",
            current_nonce: [3; 32],
            reserved_stream_id: 5,
            ..quick_look
        };
        fn actual(frame: Frame<'_>) -> ActualCurrent<'_> {
            ActualCurrent {
                worker_epoch: frame.worker_epoch,
                connection_epoch: frame.connection_epoch,
                window: frame.window,
                session: frame.session,
                operation: frame.operation,
            }
        }
        let shutdown = CancellationToken::new();
        let prepare = |pending: &mut PendingCurrents, frame: Frame<'static>, codec| {
            pending
                .prepare(
                    frame,
                    actual(frame),
                    NativeCurrentResourceProfile {
                        codec: Some(codec),
                        operation_key: frame.operation,
                        profile_digest: frame.current_profile_digest,
                        codec_future_live_bytes: 64 * 1024,
                        codec_future_ipc_bytes: 64 * 1024,
                        source_layouts: Some(|_, _| false),
                        compiled_operation: None,
                    },
                    &ledger,
                    &shutdown,
                )
                .unwrap();
        };

        let mut pending = PendingCurrents::default();
        let (_host, worker) = std::os::unix::net::UnixDatagram::pair().unwrap();
        let inbox = crate::descriptor_lane::DescriptorInbox::new(worker).unwrap();
        prepare(&mut pending, quick_look, NativeRetainedCodec::Projection);
        pending.flush_ready(&inbox).unwrap();
        pending
            .bind_actual_headers(7, &[0, 0, 0, 1, 4, 0, 0, 0, 3])
            .unwrap();
        pending.validate_actual_raw_message(7, 3, raw).unwrap();
        let cancel = pending
            .cancellation_for_callback(actual(quick_look), quick_look.transfer)
            .unwrap();
        let owner = pending
            .claim_for_callback(actual(quick_look), quick_look.transfer, cancel)
            .unwrap();
        let late = owner
            .context()
            .reserve_native_layout(Layout::new::<u64>(), 0)
            .unwrap();
        drop(owner);
        pending
            .mark_work_quiescent(&quick_look.current_nonce)
            .unwrap();
        let mut retiring = pending.take_closed_candidate().unwrap();
        assert!(!retiring.quiesce().unwrap());
        assert!(retiring.0.source_keeper.is_none());
        pending.restore_closed(retiring);

        prepare(&mut pending, projection, NativeRetainedCodec::Projection);
        pending.flush_ready(&inbox).unwrap();
        let scope = pending.canonical_scope_for_stream(7, 5).unwrap().unwrap();
        let routed = pending
            .route_for_scope(&scope, NativeRetainedCodec::Projection)
            .and_then(|route| Ok(route.frame()?.same_current(&projection)));
        assert!(
            pending
                .route_for_scope(&scope, NativeRetainedCodec::FetchResult)
                .is_err()
        );
        drop(scope);

        drop(late);
        assert_eq!(pending.take_unsubmitted().destroy().count(), 1);
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(ledger.usage().reserved, 0);
        assert_eq!(
            routed,
            Ok(true),
            "only the live projection's scope chooses its route"
        );
    }

    fn before_native_control_credit() {
        assert!(
            crate::hdfs_execution::tests::sender_deallocation::both_freed(),
            "Pending Box AND nativeEntry actually free before positive Control proof"
        );
    }
    #[test]
    fn actual_financial_current_values_then_control_proof_requires_pending_and_native_entry_system_free()
     {
        // Ordinary test harness supplies only serialization/Unix plumbing. The
        // real existing Worker ledger pays the actual current and physical leaf;
        // this is not an accepted native Session/Task/source qualification.
        let ledger = PayloadMemoryLedger::new(
            256 * 1024,
            4,
            CancellationToken::new(),
            Arc::new(tokio::sync::Notify::new()),
        );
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
            encoded_request_sha256: Sha256::digest(&request).into(),
            live_predebited_bytes: 128 * 1024,
            ipc_predebited_bytes: 128 * 1024,
            connection_epoch: 7,
            reserved_stream_id: 3,
        };
        let actual = || ActualCurrent {
            worker_epoch: frame.worker_epoch,
            connection_epoch: 7,
            window: frame.window,
            session: frame.session,
            operation: frame.operation,
        };
        let profile = NativeCurrentResourceProfile {
            codec: Some(NativeRetainedCodec::Projection),
            operation_key: "parquet.outline",
            profile_digest: [2; 32],
            codec_future_live_bytes: 64 * 1024,
            codec_future_ipc_bytes: 64 * 1024,
            source_layouts: Some(|_, _| false),
            compiled_operation: None,
        };
        let mut pending = PendingCurrents::default();
        pending
            .prepare(frame, actual(), profile, &ledger, &CancellationToken::new())
            .unwrap();
        let (host, worker) = std::os::unix::net::UnixDatagram::pair().unwrap();
        let inbox = crate::descriptor_lane::DescriptorInbox::new(worker).unwrap();
        pending.flush_ready(&inbox).unwrap();
        let mut received = [0; FRAME_BYTES];
        assert_eq!(host.recv(&mut received).unwrap(), FRAME_BYTES);
        assert_eq!(Frame::decode(&received, 0).unwrap().kind, Kind::Ready);
        pending
            .bind_actual_headers(7, &[0, 0, 0, 1, 4, 0, 0, 0, 3])
            .unwrap();
        pending.validate_actual_raw_message(7, 3, &request).unwrap();
        let cancellation = pending
            .cancellation_for_callback(actual(), frame.transfer)
            .unwrap();
        let owner = pending
            .claim_for_callback(actual(), frame.transfer, cancellation)
            .unwrap();
        let context = owner.context();
        let entry = ledger.test_native_current_address(&context);
        drop(context);
        drop(owner);
        // The fixture's actual branch never creates an adapter Task. It closes
        // the consumed issuer directly; no callback Join is manufactured.
        pending.mark_work_quiescent(&frame.current_nonce).unwrap();
        let mut candidate = pending.take_closed_candidate().unwrap();
        assert!(candidate.quiesce().unwrap());
        let mut work=prisena_format_plugin_contract::connection_control_base::MetadataEpilogueWorkingStorage{proof_frame:[0;FRAME_BYTES],encoded:[0;FRAME_BYTES]};
        candidate
            .values_proof()
            .unwrap()
            .encode(&mut work.encoded)
            .unwrap();
        assert_eq!(
            Frame::decode(&work.encoded, 0).unwrap().kind,
            Kind::ValuesRetired
        );
        assert!(inbox.send_native_reply(&work.encoded).unwrap());
        host.recv(&mut received).unwrap();
        pending.restore_closed(candidate);
        pending.values_sent(&frame.current_nonce).unwrap();
        let mut candidate = pending.take_closed_candidate().unwrap();
        assert!(candidate.quiesce().unwrap());
        let address = &*candidate.0 as *const Pending as usize;
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(address, entry);
        ledger.test_native_retire_observer(before_native_control_credit);
        let proof = candidate.finish_consuming(&mut work.proof_frame).unwrap();
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        proof.encode(&mut work.encoded).unwrap();
        let control = Frame::decode(&work.encoded, 0).unwrap();
        assert_eq!(control.kind, Kind::ControlRetired);
        assert!(control.same_current(&frame));
        pending.completed_physical().unwrap();
        assert!(!pending.has_currents());
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(ledger.usage().reserved, 0);
    }
}
