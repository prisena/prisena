//! Source-bound use of the SAME epoch's single metadata epilogue slot. Only
//! private physical proofs construct positive Current variants. Neither peer
//! bytes nor a cleared slot/EOF/callback can become a Control receipt.
use super::*;
use crate::NativeJobEventError;
use crate::projection_memory::NativeMetadataEpiloguePermit;
use prisena_format_plugin_contract::{
    connection_control_base::{
        MetadataEpilogueSlotStorage as Slot, MetadataEpilogueWorkingStorage as Work,
    },
    retained_current::Frame,
};
pub(super) enum CurrentAdvance {
    Idle,
    Progress,
    Blocked,
}
fn slot_owner(slot: &Slot) -> u64 {
    match slot {
        Slot::Reader { channel, .. }
        | Slot::CurrentBusy { channel, .. }
        | Slot::CurrentValues { channel, .. }
        | Slot::CurrentControl { channel, .. }
        | Slot::NoImportAwaitPing { channel, .. }
        | Slot::NoImportRejected { channel, .. }
        | Slot::NoImportValues { channel, .. }
        | Slot::NoImportControl { channel, .. } => *channel,
    }
}
impl JobRuntime {
    pub(super) fn metadata_epilogue_permit_locked(
        &self,
        state: &RuntimeState,
    ) -> Result<NativeMetadataEpiloguePermit, NativeJobEventError> {
        let sink = state
            .native_origin_sink
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .ok_or(NativeJobEventError::Original)?;
        // This closed source-sink method only borrows its actual binding/base;
        // it invokes no adapter, IO, new reservation or RuntimeState callback.
        let permit = sink
            .metadata_epilogue_permit(self as *const Self as usize, &self.context)
            .map_err(|_| NativeJobEventError::Original)?;
        drop(sink); // all temporary binding/source guards end before currency.
        permit
            .validate(self as *const Self as usize, &self.context)
            .map_err(|_| NativeJobEventError::Original)?;
        permit
            .validate_runtime(&self.payload_memory, &self.context)
            .map_err(|_| NativeJobEventError::Original)?;
        Ok(permit)
    }
    fn metadata_epilogue_permit(
        &self,
    ) -> Result<NativeMetadataEpiloguePermit, NativeJobEventError> {
        let sink = {
            let state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            state
                .native_origin_sink
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .ok_or(NativeJobEventError::Original)?
        };
        let permit = sink
            .metadata_epilogue_permit(self as *const Self as usize, &self.context)
            .map_err(|_| NativeJobEventError::Original)?;
        drop(sink);
        permit
            .validate(self as *const Self as usize, &self.context)
            .map_err(|_| NativeJobEventError::Original)?;
        permit
            .validate_runtime(&self.payload_memory, &self.context)
            .map_err(|_| NativeJobEventError::Original)?;
        Ok(permit)
    }
    pub(super) fn resolve_native_current_ping_locked(
        &self,
        state: &mut RuntimeState,
        selector: &[u8; 8],
    ) -> Result<tonic::transport::server::NativePingReadScope, crate::retained_current::Error> {
        use crate::retained_current::Error;
        use prisena_format_plugin_contract::native_ping_selector::{Purpose, Selector};
        let epoch = self
            .context
            .worker_epoch
            .as_deref()
            .ok_or(Error::Identity)?;
        let no_import = match state.retirement_control.as_ref() {
            Some(
                Slot::NoImportAwaitPing { frame, .. }
                | Slot::NoImportRejected { frame, .. }
                | Slot::NoImportValues { frame, .. }
                | Slot::NoImportControl { frame, .. },
            ) => {
                let expected = Frame::decode(frame, 0).map_err(|_| Error::Accounting)?;
                if expected.worker_epoch != epoch
                    || expected.connection_epoch != self.context.connection_epoch
                {
                    return Err(Error::Identity);
                }
                Selector::derive(Purpose::BulkCurrent, frame)
                    .map_err(|_| Error::Accounting)?
                    .as_bytes()
                    == selector
            }
            _ => false,
        };
        if no_import {
            if state.native_currents.matching_ping_count(selector)? != 0 {
                return Err(Error::Identity);
            }
            let slot = state.retirement_control.take().ok_or(Error::Accounting)?;
            match slot {
                Slot::NoImportAwaitPing { channel, frame } => {
                    state.retirement_control = Some(Slot::NoImportRejected { channel, frame });
                    self.retirement_pending.store(true, Ordering::Release);
                    self.state_changed.notify_waiters();
                    return Ok(tonic::transport::server::NativePingReadScope::Discard {
                        selector: *selector,
                    });
                }
                slot => {
                    state.retirement_control = Some(slot);
                    return Err(Error::Replay);
                }
            }
        }
        state
            .native_currents
            .resolve_ping(selector, epoch, self.context.connection_epoch)
    }
    pub(super) fn no_import_stream_locked(
        &self,
        state: &RuntimeState,
        stream: u32,
    ) -> Result<bool, crate::retained_current::Error> {
        use crate::retained_current::Error;
        match state.retirement_control.as_ref() {
            Some(
                Slot::NoImportAwaitPing { frame, .. }
                | Slot::NoImportRejected { frame, .. }
                | Slot::NoImportValues { frame, .. }
                | Slot::NoImportControl { frame, .. },
            ) => {
                let frame = Frame::decode(frame, 0).map_err(|_| Error::Accounting)?;
                if frame.connection_epoch != self.context.connection_epoch {
                    return Err(Error::Identity);
                }
                Ok(frame.reserved_stream_id == stream)
            }
            _ => Ok(false),
        }
    }
    pub(super) fn advance_current_epilogue(
        &self,
        channel: u64,
        budget: &mut usize,
    ) -> Result<CurrentAdvance, NativeJobEventError> {
        let any = {
            let state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            state.native_currents.has_currents()
                || matches!(
                    state.retirement_control,
                    Some(
                        Slot::CurrentBusy { .. }
                            | Slot::CurrentValues { .. }
                            | Slot::CurrentControl { .. }
                            | Slot::NoImportAwaitPing { .. }
                            | Slot::NoImportRejected { .. }
                            | Slot::NoImportValues { .. }
                            | Slot::NoImportControl { .. }
                    )
                )
        };
        if !any {
            return Ok(CurrentAdvance::Idle);
        }
        let permit = self.metadata_epilogue_permit()?;
        // Independent original Shared source was installed before first native
        // use. It pays these ACTUAL common fields, not a per-current future.
        let mut work = Work {
            proof_frame: [0; 1024],
            encoded: [0; 1024],
        };
        let outgoing = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            match state.retirement_control.as_ref() {
                Some(Slot::CurrentBusy { .. } | Slot::NoImportAwaitPing { .. }) => {
                    return Ok(CurrentAdvance::Blocked);
                }
                Some(
                    Slot::CurrentValues {
                        channel: owner,
                        frame,
                    }
                    | Slot::CurrentControl {
                        channel: owner,
                        frame,
                    }
                    | Slot::NoImportRejected {
                        channel: owner,
                        frame,
                    }
                    | Slot::NoImportValues {
                        channel: owner,
                        frame,
                    }
                    | Slot::NoImportControl {
                        channel: owner,
                        frame,
                    },
                ) if *owner == channel => {
                    let nonce = Frame::decode(frame, 0)
                        .map_err(|_| NativeJobEventError::Invariant)?
                        .current_nonce;
                    let slot = state.retirement_control.take().expect("actual single slot");
                    state.retirement_control = Some(Slot::CurrentBusy { channel, nonce });
                    Some((slot, nonce))
                }
                Some(slot) if slot_owner(slot) != channel => return Ok(CurrentAdvance::Blocked),
                Some(Slot::Reader { .. }) => return Ok(CurrentAdvance::Idle),
                _ => None,
            }
        };
        if let Some((slot, nonce)) = outgoing {
            let (frame, values, no_import) = match &slot {
                Slot::CurrentValues { frame, .. } => (frame, true, None),
                Slot::CurrentControl { frame, .. } => (frame, false, None),
                Slot::NoImportRejected { frame, .. } => (
                    frame,
                    false,
                    Some(prisena_format_plugin_contract::retained_current::Kind::Rejected),
                ),
                Slot::NoImportValues { frame, .. } => (
                    frame,
                    false,
                    Some(prisena_format_plugin_contract::retained_current::Kind::ValuesRetired),
                ),
                Slot::NoImportControl { frame, .. } => (
                    frame,
                    false,
                    Some(prisena_format_plugin_contract::retained_current::Kind::ControlRetired),
                ),
                _ => return Err(NativeJobEventError::Invariant),
            };
            let sent = if let Some(kind) = no_import {
                // The slot keeps the immutable PREPARE for actual selector and
                // tuple matching. Only this private typed phase selects a reply;
                // received kind/magic can never advance physical authority.
                let mut reply =
                    Frame::decode(frame, 0).map_err(|_| NativeJobEventError::Invariant)?;
                if reply.kind != prisena_format_plugin_contract::retained_current::Kind::Prepare {
                    return Err(NativeJobEventError::Invariant);
                }
                reply.kind = kind;
                reply.ordinal = match kind {
                    prisena_format_plugin_contract::retained_current::Kind::ValuesRetired => 1,
                    prisena_format_plugin_contract::retained_current::Kind::ControlRetired => 2,
                    _ => 0,
                };
                reply
                    .encode(&mut work.encoded)
                    .map_err(|_| NativeJobEventError::Invariant)?;
                self.descriptors.send_native_reply(&work.encoded)
            } else {
                self.descriptors.send_native_reply(frame)
            };
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            if !matches!(state.retirement_control.as_ref(),Some(Slot::CurrentBusy{channel:owner,nonce:actual}) if *owner==channel&&*actual==nonce)
            {
                return Err(NativeJobEventError::Invariant);
            }
            match sent {
                Ok(true) => {
                    state.retirement_control = match slot {
                        Slot::NoImportRejected { channel, frame } => {
                            Some(Slot::NoImportValues { channel, frame })
                        }
                        Slot::NoImportValues { channel, frame } => {
                            Some(Slot::NoImportControl { channel, frame })
                        }
                        Slot::NoImportControl { .. } => None,
                        other => {
                            {
                                let _ended_slot = other;
                            }
                            None
                        }
                    };
                    if values {
                        state
                            .native_currents
                            .values_sent(&nonce)
                            .map_err(|_| NativeJobEventError::Invariant)?;
                    }
                    *budget = budget
                        .checked_sub(1)
                        .ok_or(NativeJobEventError::Invariant)?;
                    drop(state);
                    {
                        let _ended_work = work;
                    }
                    drop(permit);
                    return Ok(CurrentAdvance::Progress);
                }
                Ok(false) => {
                    state.retirement_control = Some(slot);
                    return Ok(CurrentAdvance::Blocked);
                }
                Err(_) => {
                    state.retirement_control = Some(slot);
                    return Err(NativeJobEventError::Original);
                }
            }
        }
        // A genuine canceled/expired prepared call whose owner never moved to
        // an adapter closes exactly once. This is known no-callback cleanup,
        // never a fabricated callback Join or positive result.
        loop {
            let ended = {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| NativeJobEventError::Invariant)?;
                let now = crate::source_range::monotonic_ns()
                    .map_err(|_| NativeJobEventError::Invariant)?;
                state
                    .native_currents
                    .take_ended_unstarted(now)
                    .map_err(|_| NativeJobEventError::Invariant)?
            };
            let Some((owner, nonce)) = ended else {
                break;
            };
            drop(owner);
            self.native_retained_callback_closed(&nonce);
        }
        let candidate = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            if state.retirement_control.is_some() {
                return Ok(CurrentAdvance::Blocked);
            }
            let Some(candidate) = state.native_currents.take_closed_candidate() else {
                return Ok(CurrentAdvance::Idle);
            };
            let nonce = candidate
                .nonce()
                .map_err(|_| NativeJobEventError::Invariant)?;
            state.retirement_control = Some(Slot::CurrentBusy { channel, nonce });
            (candidate, nonce)
        };
        let (mut candidate, nonce) = candidate;
        let quiet = candidate
            .quiesce()
            .map_err(|_| NativeJobEventError::Invariant)?;
        if !quiet {
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            if !matches!(state.retirement_control.as_ref(),Some(Slot::CurrentBusy{channel:owner,nonce:actual}) if *owner==channel&&*actual==nonce)
            {
                return Err(NativeJobEventError::Invariant);
            }
            state.native_currents.restore_closed(candidate);
            state.retirement_control = None;
            return Ok(CurrentAdvance::Idle);
        }
        let control = crate::retained_current::PendingCurrents::closed_was_values_sent(&candidate);
        if control {
            let proof = candidate
                .finish_consuming(&mut work.proof_frame)
                .map_err(|_| NativeJobEventError::Invariant)?;
            // Only this successful consuming leaf crossed all actual System
            // frees, including source/bridge/Pending/future/native ledgerEntry.
            proof
                .encode(&mut work.encoded)
                .map_err(|_| NativeJobEventError::Invariant)?;
        } else {
            let proof = candidate
                .values_proof()
                .map_err(|_| NativeJobEventError::Invariant)?;
            proof
                .encode(&mut work.encoded)
                .map_err(|_| NativeJobEventError::Invariant)?;
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            state.native_currents.restore_closed(candidate);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| NativeJobEventError::Invariant)?;
        if !matches!(state.retirement_control.as_ref(),Some(Slot::CurrentBusy{channel:owner,nonce:actual}) if *owner==channel&&*actual==nonce)
        {
            return Err(NativeJobEventError::Invariant);
        }
        state.retirement_control = Some(if control {
            state
                .native_currents
                .completed_physical()
                .map_err(|_| NativeJobEventError::Invariant)?;
            Slot::CurrentControl {
                channel,
                frame: work.encoded,
            }
        } else {
            Slot::CurrentValues {
                channel,
                frame: work.encoded,
            }
        });
        self.retirement_pending.store(true, Ordering::Release);
        Ok(CurrentAdvance::Progress)
    }
}
