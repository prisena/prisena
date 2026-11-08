//! Existing Job driver, bounded native reverse sends and actual role teardown.
//! No gRPC retirement DTO, detached cleanup task, new FD or replacement payer.
use super::native_retained_retirement::CurrentAdvance;
use super::*;
use crate::NativeJobEventError;
use prisena_format_plugin_contract::connection_control_base::MetadataEpilogueSlotStorage as Slot;
use prisena_format_plugin_contract::reader_retirement::Role;

impl JobRuntime {
    pub(crate) fn send_native_retirement(
        &self,
        frame: &[u8; prisena_format_plugin_contract::reader_retirement::RETIREMENT_FRAME_BYTES],
    ) -> Result<bool, Status> {
        self.descriptors
            .send_retirement(frame)
            .map_err(|_| Status::unavailable("native retirement lane lost"))
    }
    pub(crate) fn drive_retirements(&self, channel: u64) -> Result<bool, Status> {
        self.drive_native_retirements(channel)
            .map_err(|_| Status::unavailable("native retirement lane lost"))
    }
    pub(crate) fn drive_native_retirements(
        &self,
        channel: u64,
    ) -> Result<bool, NativeJobEventError> {
        if !self.retirement_pending.load(Ordering::Acquire) {
            return Ok(false);
        }
        let mut budget = 8usize;
        loop {
            if budget == 0 {
                return Ok(true);
            }
            match self.advance_current_epilogue(channel, &mut budget)? {
                CurrentAdvance::Blocked => return Ok(true),
                CurrentAdvance::Progress => continue,
                CurrentAdvance::Idle => {}
            }
            let control = {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| NativeJobEventError::Invariant)?;
                match state.retirement_control.as_ref() {
                    Some(Slot::Reader { channel: owner, .. }) if *owner == channel => {
                        state.retirement_control.take()
                    }
                    Some(_) => return Ok(true),
                    None => None,
                }
            };
            if let Some(Slot::Reader {
                channel: owner,
                frame,
            }) = control
            {
                // The independently paid fixed epilogue slot is empty before
                // Control can leave. A full socket restores the exact unsent
                // frame; success is never queued or sent a second time.
                match self.descriptors.send_retirement(&frame) {
                    Ok(true) => {
                        budget -= 1;
                        if budget == 0 {
                            return Ok(true);
                        }
                    }
                    Ok(false) => {
                        self.state
                            .lock()
                            .map_err(|_| NativeJobEventError::Invariant)?
                            .retirement_control = Some(Slot::Reader {
                            channel: owner,
                            frame,
                        });
                        return Ok(true);
                    }
                    Err(_) => {
                        self.state
                            .lock()
                            .map_err(|_| NativeJobEventError::Invariant)?
                            .retirement_control = Some(Slot::Reader {
                            channel: owner,
                            frame,
                        });
                        return Err(NativeJobEventError::Original);
                    }
                }
            }
            let mut progress = false;
            let mut blocked = false;
            let mut values_pending = false;
            let mut state = self
                .state
                .lock()
                .map_err(|_| NativeJobEventError::Invariant)?;
            for index in 0..state.reader_retirements.len() {
                let Some(group) = state.reader_retirements[index]
                    .as_mut()
                    .filter(|g| g.channel == channel)
                else {
                    continue;
                };
                for role in [Role::OpenImport, Role::Format, Role::SourceRoot] {
                    let Some(actor) = group.actor(role).filter(|actor| actor.channel() == channel)
                    else {
                        continue;
                    };
                    values_pending |= actor
                        .reap_value()
                        .map_err(|_| NativeJobEventError::Invariant)?;
                    values_pending |= actor
                        .reap_native_events()
                        .map_err(|_| NativeJobEventError::Invariant)?;
                    values_pending |= actor
                        .reap_initial_cancellation()
                        .map_err(|_| NativeJobEventError::Invariant)?;
                    if let Some(frame) = actor
                        .peek_frame(channel)
                        .map_err(|_| NativeJobEventError::Invariant)?
                    {
                        // All sends are DONTWAIT and the DescriptorInbox never
                        // enters this runtime lock. No syscall waits or allocates
                        // another payload under the Source account.
                        match self.descriptors.send_retirement(&frame) {
                            Ok(true) => {
                                actor
                                    .sent(&frame)
                                    .map_err(|_| NativeJobEventError::Invariant)?;
                                progress = true;
                                budget -= 1;
                            }
                            Ok(false) => {
                                blocked = true;
                                break;
                            }
                            Err(_) => {
                                return Err(NativeJobEventError::Original);
                            }
                        }
                        if budget == 0 {
                            return Ok(true);
                        }
                    }
                    let ready = group.actor(role).is_some_and(|actor| {
                        actor.ready()
                            && Arc::strong_count(actor) == 1
                            && Arc::weak_count(actor) == 0
                    });
                    if ready {
                        if role == Role::OpenImport && group.format.is_none() {
                            // Original producer really retired; no Format key
                            // or controller was ever constructed. The reserved
                            // future slot creates no phantom Format receipt.
                            group.format_reserved = false;
                        }
                        let actor = group.slot(role).take().expect("sole ready original sender");
                        let actor = Arc::into_inner(actor).expect("sole role without Weak backing");
                        let frame = actor.finish().map_err(|_| NativeJobEventError::Invariant)?;
                        state.retirement_control = Some(Slot::Reader { channel, frame });
                        progress = true;
                        break;
                    }
                }
                if state.reader_retirements[index]
                    .as_ref()
                    .is_some_and(retirement_group::RetirementGroup::empty)
                {
                    state.reader_retirements[index] = None;
                }
                if blocked || state.retirement_control.is_some() {
                    break;
                }
            }
            let current_live = state.native_currents.has_currents();
            let pending = current_live
                || values_pending
                || blocked
                || state.retirement_control.is_some()
                || state.reader_retirements.iter().flatten().any(|group| {
                    group.channel == channel
                        && [Role::SourceRoot, Role::OpenImport, Role::Format]
                            .into_iter()
                            .any(|role| group.actor(role).is_some_and(|actor| actor.ready()))
                });
            let live = current_live
                || state.retirement_control.is_some()
                || state.reader_retirements.iter().any(Option::is_some);
            self.retirement_pending.store(live, Ordering::Release);
            drop(state);
            if !progress || blocked {
                return Ok(pending);
            }
        }
    }
}
