//! Native initial metadata remains under its SAME original before Submit.
//! The list has no independent capacity: DescriptorInbox accounts every node
//! together with ordinary pending rights in its existing 64-entry limit.
use super::{NativePredecodeError as Error, PredecodedPlan};
use crate::{HdfsBootstrapLoan, HdfsBootstrapScope};
use prisena_format_plugin_contract::{
    native_ping_selector::{Expectation, Purpose, Selector},
    reader_preaccount::EndedPingStorage,
};
use sha2::{Digest, Sha256};
use std::alloc::Layout;

/// Field order is deliberate: release account-owning bootstrap aliases before
/// the admitted Plan's external initial NativeRoot custody is destroyed.
pub(crate) struct PreparedOpen {
    pub(crate) bootstrap: HdfsBootstrapScope,
    pub(crate) plan: PredecodedPlan,
    pub(crate) metadata_frozen_sha256: [u8; 32],
    native_events: Option<NativeEventSeed>,
}
pub(crate) struct NativeEventSeed {
    reference: Option<crate::NativeJobEventOriginal>,
    keeper: Option<crate::native_job_events::NativeJobEventKeeper>,
}
impl NativeEventSeed {
    pub(crate) fn into_owners(
        mut self,
    ) -> (
        crate::NativeJobEventOriginal,
        crate::native_job_events::NativeJobEventKeeper,
    ) {
        (
            self.reference.take().expect("canonical pre-ACK original"),
            self.keeper.take().expect("canonical pre-ACK keeper"),
        )
    }
}
impl Drop for NativeEventSeed {
    fn drop(&mut self) {
        // Actual source never began any event construction. This is a narrow
        // unpublished fact, not a fabricated End/ACK or producer-join receipt.
        if let Some(reference) = &self.reference {
            reference.close_if_never_started();
        }
        drop(self.reference.take());
        drop(self.keeper.take());
    }
}
impl PreparedOpen {
    pub(crate) fn bind(
        self,
        source: &str,
        window: &str,
        epoch: &str,
        operation: &str,
        profile: crate::HdfsOpenResourceProfile,
        actual_job: &str,
    ) -> Result<super::AdmittedPlan, Error> {
        let Self {
            bootstrap,
            plan,
            metadata_frozen_sha256: _,
            native_events,
        } = self;
        let mut admitted = plan.bind(source, window, epoch, operation, profile, actual_job)?;
        if let Some(seed) = &native_events
            && !seed
                .reference
                .as_ref()
                .expect("canonical original")
                .belongs_to(&admitted.execution.handle())
        {
            return Err(Error::Identity);
        }
        admitted.native_events = native_events;
        drop(bootstrap);
        Ok(admitted)
    }
}
#[derive(Clone, Copy)]
struct RawSubmitBinding {
    channel: u64,
    request: u64,
    body_bytes: u32,
    body_sha256: [u8; 32],
    reader_claimed: bool,
}
struct Node {
    next: Option<Box<Node>>,
    prepared: Option<PreparedOpen>,
    record: Option<crate::job::JobRecord>,
    ended_body: Option<crate::job::ended_body::EndedBodyOwner>,
    original: crate::HdfsExecutionHandle,
    metadata: prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
    metadata_frozen_sha256: [u8; 32],
    payment: HdfsBootstrapLoan,
    ready_sent: bool,
    quarantined: bool,
    metadata_ping: Expectation,
    base_ping: Option<Expectation>,
    raw_submit: Option<RawSubmitBinding>,
}
impl Node {
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn unbox(node: Box<Self>) -> Self {
        *node
    }
}
#[derive(Default)]
pub(crate) struct PendingPredecodedOpens {
    head: Option<Box<Node>>,
    native_preparation_closed: bool,
    // Actual ONE shared fixed field, paid by Host first-original epoch loan.
    epoch_ping_original: Option<EndedPingStorage>,
    epoch_raw_ticket: Option<[u8; 32]>,
    epoch_raw_header_sha256: Option<[u8; 32]>,
}
impl PendingPredecodedOpens {
    /// Exact SAME intrusive Node constructor shape, not another registry/Box.
    pub(crate) fn native_node_source_layout() -> Layout {
        Layout::new::<Node>()
    }

    pub(super) fn financial_bootstrap_requirements() -> Result<
        prisena_format_plugin_contract::reader_open_requirements::BootstrapRequirements,
        crate::HdfsExecutionError,
    > {
        let mut live = crate::HdfsBootstrapScope::requested_layout()?
            .size()
            .checked_add(Layout::new::<Node>().size())
            .ok_or(crate::HdfsExecutionError::Capacity)?;
        for layout in super::ping_scope::CanonicalBootstrapPingScope::source_control_layouts()? {
            live = live
                .checked_add(layout.size())
                .ok_or(crate::HdfsExecutionError::Capacity)?;
        }
        let metadata_ready =
            size_of::<prisena_format_plugin_contract::reader_pregrant::PregrantFrame>()
                .checked_add(size_of::<
                    prisena_format_plugin_contract::reader_preaccount::PregrantWireStorage,
                >())
                .ok_or(crate::HdfsExecutionError::Capacity)?;
        let scratch = metadata_ready.max(crate::job::DeferredNativeBase::actual_layout().size());
        let ping =
            tonic::transport::server::NativeConnectionOrigin::native_ping_source_requested_layouts(
            )[1][0]
                .layout
                .size()
                .checked_add(
                    super::ping_scope::CanonicalBootstrapPingScope::charge_owner_layout().size(),
                )
                .ok_or(crate::HdfsExecutionError::Capacity)?;
        // Original Node actual16 expected-selector capacity, then the largest
        // existing synchronous temporary. Both two actual PING cells can still
        // overlap; observed ACK is never previous allocation's free proof.
        live = live
            .checked_add(scratch)
            .and_then(|n| n.checked_add(ping.checked_mul(2)?))
            .ok_or(crate::HdfsExecutionError::Capacity)?;
        let ipc = 16 + prisena_format_plugin_contract::connection_control_base::FRAME_BYTES + 2 * 8;
        Ok(
            prisena_format_plugin_contract::reader_open_requirements::BootstrapRequirements {
                live_bytes: live,
                ipc_bytes: ipc,
            },
        )
    }
    pub(crate) fn contains_source_reference(&self, source: &str) -> bool {
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if node
                .prepared
                .as_ref()
                .is_some_and(|prepared| prepared.plan.admitted.info.source_reference == source)
                || node
                    .original
                    .event_source_identity()
                    .is_ok_and(|identity| identity.source == source)
            {
                return true;
            }
            cursor = node.next.as_deref();
        }
        false
    }
    pub(crate) fn contains_ticket(&self, ticket: &[u8; 32]) -> bool {
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if &node.metadata.ticket == ticket {
                return true;
            }
            cursor = node.next.as_deref();
        }
        false
    }
    #[cfg(test)]
    pub(crate) fn insert(&mut self, plan: PredecodedPlan) -> Result<(), Error> {
        let mut frozen = [0; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES];
        plan.frame()
            .encode(&mut frozen)
            .map_err(|_| Error::Identity)?;
        self.insert_frozen(plan, &frozen)
    }
    pub(crate) fn insert_frozen(
        &mut self,
        plan: PredecodedPlan,
        frozen: &[u8],
    ) -> Result<(), Error> {
        self.insert_frozen_mode(plan, frozen, false)
    }
    pub(crate) fn insert_frozen_for_raw(
        &mut self,
        plan: PredecodedPlan,
        frozen: &[u8],
    ) -> Result<(), Error> {
        self.insert_frozen_mode(plan, frozen, true)
    }
    fn insert_frozen_mode(
        &mut self,
        mut plan: PredecodedPlan,
        frozen: &[u8],
        raw_mode: bool,
    ) -> Result<(), Error> {
        let decoded =
            prisena_format_plugin_contract::reader_pregrant::PregrantFrame::decode(frozen, 1)
                .map_err(|_| Error::Identity)?;
        if &decoded != plan.frame() {
            return Err(Error::Identity);
        }
        let selector =
            Selector::derive(Purpose::ControlMetadata, frozen).map_err(|_| Error::Identity)?;
        if self.native_preparation_closed {
            return Err(Error::Ended);
        }
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if node.metadata.ticket == plan.frame().ticket
                || node.metadata.operation_pregrant == plan.frame().operation_pregrant
            {
                return Err(Error::Identity);
            }
            cursor = node.next.as_deref();
        }
        let bootstrap = plan
            .original()
            .bootstrap_scope()
            .map_err(|error| match error {
                crate::HdfsExecutionError::Authority | crate::HdfsExecutionError::Deadline => {
                    Error::Ended
                }
                crate::HdfsExecutionError::Capacity => Error::Capacity,
                crate::HdfsExecutionError::Invariant => Error::Accounting,
            })?;
        // Actual complete intrusive node, including Plan and its control fields,
        // is paid from this original's sealed bootstrap BEFORE Box construction.
        let payment = bootstrap
            .reserve(Layout::new::<Node>(), 16)
            .map_err(|_| Error::Capacity)?;
        let scope = super::ping_scope::CanonicalBootstrapPingScope::new(&bootstrap)
            .map_err(|_| Error::Capacity)?;
        let original = plan.original();
        plan.admitted
            .cancellation_control
            .as_mut()
            .ok_or(Error::Accounting)?
            .attach_ping_scope(&original, scope)
            .map_err(|_| Error::Accounting)?;
        let metadata_frozen_sha256 = Sha256::digest(frozen).into();
        let native_events = if plan.is_financial_only() {
            None
        } else {
            let (reference, keeper) = crate::NativeJobEventOriginal::new(
                bootstrap.clone(),
                *plan.frame(),
                metadata_frozen_sha256,
                plan.original(),
            )
            .map_err(|_| Error::Capacity)?;
            Some(NativeEventSeed {
                reference: Some(reference),
                keeper: Some(keeper),
            })
        };
        let ended_body = if raw_mode {
            if plan.is_financial_only() {
                return Err(Error::Identity);
            }
            Some(
                crate::job::ended_body::EndedBodyOwner::new_before_cancel(
                    &bootstrap,
                    &plan.original(),
                )
                .map_err(|_| Error::Capacity)?,
            )
        } else {
            None
        };
        self.head = Some(Box::new(Node {
            next: self.head.take(),
            original: plan.original(),
            metadata: *plan.frame(),
            metadata_frozen_sha256,
            record: None,
            ended_body,
            prepared: Some(PreparedOpen {
                bootstrap,
                plan,
                metadata_frozen_sha256,
                native_events,
            }),
            payment,
            ready_sent: false,
            quarantined: false,
            metadata_ping: Expectation::new(Purpose::ControlMetadata, selector),
            base_ping: None,
            raw_submit: None,
        }));
        Ok(())
    }
    pub(crate) fn flush_metadata_ready(
        &mut self,
        inbox: &crate::descriptor_lane::DescriptorInbox,
    ) -> std::io::Result<()> {
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            let Some(prepared) = node.prepared.as_mut() else {
                cursor = node.next.as_deref_mut();
                continue;
            };
            if !node.quarantined && prepared.plan.original().check_current().is_err() {
                node.quarantined = true;
                prepared.plan.quarantine();
                self.native_preparation_closed = true;
            }
            if !node.ready_sent && !node.quarantined {
                let live = Layout::new::<
                    prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
                >()
                .size()
                .checked_add(
                    Layout::new::<
                        prisena_format_plugin_contract::reader_preaccount::PregrantWireStorage,
                    >()
                    .size(),
                )
                .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
                let temporary = prepared
                    .bootstrap
                    .reserve(
                        Layout::from_size_align(live, 1)
                            .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?,
                        prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES,
                    )
                    .map_err(|_| std::io::Error::from(std::io::ErrorKind::PermissionDenied))?;
                let sent = send_metadata_ready(inbox, prepared.plan.frame());
                drop(temporary); // actual helper wire/Frame stack has ended
                if !sent? {
                    return Ok(());
                }
                node.ready_sent = true;
            }
            cursor = node.next.as_deref_mut();
        }
        Ok(())
    }
    pub(crate) fn record_validated_epoch_original(
        &mut self,
        frozen: &[u8],
        deadline: u64,
    ) -> Result<(), Error> {
        if self.epoch_ping_original.is_none() {
            let frame =
                prisena_format_plugin_contract::reader_pregrant::PregrantFrame::decode(frozen, 1)
                    .map_err(|_| Error::Identity)?;
            self.epoch_raw_ticket = Some(frame.ticket);
            // The actual kernel-send order, admitted by the existing ordinal
            // highwater, identifies remote sponsor1. A later first-pending
            // record or a failed/uncommitted ordinal1 cannot replace it.
            if frame.dispatch_ordinal == 1 {
                self.epoch_raw_header_sha256 = Some(frame.header_sha256);
            }
            let selector =
                Selector::derive(Purpose::ControlMetadata, frozen).map_err(|_| Error::Identity)?;
            self.epoch_ping_original = Some(EndedPingStorage {
                frozen_metadata_sha256: Sha256::digest(frozen).into(),
                selector: *selector.as_bytes(),
                immutable_deadline_ns: deadline,
                phase: 1,
                consumed: false,
            });
        }
        Ok(())
    }
    pub(crate) fn remote_raw_stage_sponsor(&self) -> Result<([u8; 32], u64), Error> {
        let first = self.epoch_ping_original.as_ref().ok_or(Error::Identity)?;
        let header = self.epoch_raw_header_sha256.ok_or(Error::Identity)?;
        if header == [0; 32]
            || first.immutable_deadline_ns == 0
            || first.frozen_metadata_sha256 == [0; 32]
            || self.epoch_raw_ticket.is_none()
        {
            return Err(Error::Identity);
        }
        // record_validated_epoch_original is called only AFTER full independent
        // immutable Header/original/profile checks, including ended attribution.
        // HeaderSHA is correlation, not a reserve or a claim on body currency.
        Ok((header, first.immutable_deadline_ns))
    }
    pub(crate) fn raw_epoch_original(
        &self,
        actual_epoch: &str,
    ) -> Result<crate::NativeJobEventOriginal, Error> {
        let first = self.epoch_ping_original.as_ref().ok_or(Error::Identity)?;
        let ticket = self.epoch_raw_ticket.as_ref().ok_or(Error::Identity)?;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if &node.metadata.ticket == ticket {
                let identity = node
                    .original
                    .event_source_identity()
                    .map_err(|_| Error::Identity)?;
                if node.metadata_frozen_sha256 != first.frozen_metadata_sha256
                    || identity.worker_epoch != actual_epoch
                    || identity.deadline_ns != first.immutable_deadline_ns
                    || node.quarantined
                {
                    return Err(Error::Identity);
                }
                if let Some(prepared) = &node.prepared {
                    return prepared
                        .native_events
                        .as_ref()
                        .and_then(|seed| seed.reference.as_ref())
                        .cloned()
                        .ok_or(Error::Accounting);
                }
                return node
                    .record
                    .as_ref()
                    .and_then(crate::job::JobRecord::native_store_event_original)
                    .cloned()
                    .ok_or(Error::Accounting);
            }
            cursor = node.next.as_deref();
        }
        Err(Error::Identity)
    }
    pub(crate) fn epoch_ping_original(&self) -> Option<&EndedPingStorage> {
        self.epoch_ping_original.as_ref()
    }
    pub(crate) fn register_base_ping(
        &mut self,
        frame: &prisena_format_plugin_contract::connection_control_base::Frame<'_>,
        frozen: &[u8],
    ) -> Result<(), Error> {
        if prisena_format_plugin_contract::connection_control_base::Frame::decode(frozen, 0, false)
            .map_err(|_| Error::Identity)?
            != *frame
        {
            return Err(Error::Identity);
        }
        let selector =
            Selector::derive(Purpose::ControlBase, frozen).map_err(|_| Error::Identity)?;
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            let Some(prepared) = node.prepared.as_mut() else {
                cursor = node.next.as_deref_mut();
                continue;
            };
            if prepared.plan.frame().operation_pregrant == frame.preparation_nonce {
                if prepared.plan.admitted.info.worker_epoch != frame.worker_epoch
                    || prepared.plan.admitted.info.operation_deadline_ns
                        != frame.preparation_deadline_ns
                    || node.base_ping.is_some()
                {
                    return Err(Error::Identity);
                }
                node.base_ping = Some(Expectation::new(Purpose::ControlBase, selector));
                return Ok(());
            }
            cursor = node.next.as_deref_mut();
        }
        Err(Error::Identity)
    }
    pub(crate) fn resolve_ping(
        &mut self,
        selector: &[u8; 8],
        epoch: &str,
    ) -> Result<tonic::transport::server::NativePingReadScope, Error> {
        use tonic::transport::server::NativePingReadScope;
        let selected = Selector::from_wire(*selector).map_err(|_| Error::Identity)?;
        let mut count = 0usize;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            let Some(_prepared) = node.prepared.as_ref() else {
                cursor = node.next.as_deref();
                continue;
            };
            count += usize::from(node.metadata_ping.selector() == selected);
            count += usize::from(
                node.base_ping
                    .as_ref()
                    .is_some_and(|phase| phase.selector() == selected),
            );
            cursor = node.next.as_deref();
        }
        if let Some(first) = &self.epoch_ping_original
            && first.selector == *selector
        {
            let mut cursor = self.head.as_deref();
            while let Some(node) = cursor {
                let Some(prepared) = node.prepared.as_ref() else {
                    cursor = node.next.as_deref();
                    continue;
                };
                if node.metadata_ping.selector() == selected
                    && prepared.metadata_frozen_sha256 != first.frozen_metadata_sha256
                {
                    return Err(Error::Identity);
                }
                cursor = node.next.as_deref();
            }
        }
        if count > 1 {
            return Err(Error::Identity);
        }
        if count == 0 {
            if self.native_preparation_closed
                && let Some(ended) = self
                    .epoch_ping_original
                    .as_mut()
                    .filter(|record| record.selector == *selector)
            {
                if ended.consumed || ended.phase != 1 || ended.frozen_metadata_sha256 == [0; 32] {
                    return Err(Error::Identity);
                }
                ended.consumed = true;
                return Ok(NativePingReadScope::Discard {
                    selector: *selector,
                });
            }
            return Err(Error::Identity);
        }
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            let Some(prepared) = node.prepared.as_mut() else {
                cursor = node.next.as_deref_mut();
                continue;
            };
            let phase = if node.metadata_ping.selector() == selected {
                Some((&mut node.metadata_ping, Purpose::ControlMetadata))
            } else {
                node.base_ping
                    .as_mut()
                    .filter(|phase| phase.selector() == selected)
                    .map(|phase| (phase, Purpose::ControlBase))
            };
            if let Some((phase, purpose)) = phase {
                if prepared.plan.admitted.info.worker_epoch != epoch {
                    return Err(Error::Identity);
                }
                phase
                    .consume(purpose, selected)
                    .map_err(|_| Error::Identity)?;
                if purpose == Purpose::ControlMetadata
                    && let Some(first) = &mut self.epoch_ping_original
                    && first.selector == *selector
                {
                    first.consumed = true;
                }
                let ended = match prepared.plan.original().check_current() {
                    Ok(()) => false,
                    Err(
                        crate::HdfsExecutionError::Authority | crate::HdfsExecutionError::Deadline,
                    ) => true,
                    Err(_) => return Err(Error::Accounting),
                };
                if node.quarantined || ended {
                    node.quarantined = true;
                    prepared.plan.quarantine();
                    self.native_preparation_closed = true;
                    return Ok(NativePingReadScope::Discard {
                        selector: *selector,
                    });
                }
                let scope = prepared
                    .plan
                    .admitted
                    .cancellation_control
                    .as_ref()
                    .ok_or(Error::Accounting)?
                    .ping_source_ref()
                    .map_err(|_| Error::Accounting)?;
                return Ok(NativePingReadScope::Bound {
                    selector: *selector,
                    scope,
                });
            }
            cursor = node.next.as_deref_mut();
        }
        Err(Error::Identity)
    }
    pub(crate) fn seal_preparation(&mut self) {
        self.native_preparation_closed = true;
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            let Some(prepared) = node.prepared.as_mut() else {
                cursor = node.next.as_deref_mut();
                continue;
            };
            node.quarantined = true;
            prepared.plan.quarantine();
            cursor = node.next.as_deref_mut();
        }
    }
    pub(crate) fn preparation_closed(&self) -> bool {
        self.native_preparation_closed
    }
    /// A normal cancel/deadline preserves the SAME already-admitted node as a
    /// bounded quarantine custodian. It never cancels the shared Worker token.
    pub(crate) fn native_submit_was_claimed(
        &self,
        channel: u64,
        request: u64,
        ticket: &str,
    ) -> bool {
        let mut node = self.head.as_deref();
        while let Some(value) = node {
            if value.metadata.ticket.as_slice() == ticket.as_bytes() {
                return value.prepared.is_some()
                    && value.record.is_none()
                    && value.raw_submit.is_some_and(|binding| {
                        binding.channel == channel
                            && binding.request == request
                            && binding.reader_claimed
                    });
            }
            node = value.next.as_deref();
        }
        false
    }
    pub(crate) fn prepared_connection_revision(&self, ticket: &str) -> Option<&str> {
        let mut node = self.head.as_deref();
        while let Some(value) = node {
            if value.metadata.ticket.as_slice() == ticket.as_bytes() {
                return value
                    .prepared
                    .as_ref()
                    .map(|prepared| prepared.plan.admitted.info.connection_revision.as_str());
            }
            node = value.next.as_deref();
        }
        None
    }
    pub(crate) fn claim_for_submit(&mut self, ticket: &str) -> Result<Option<PreparedOpen>, Error> {
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            if node.metadata.ticket.as_slice() == ticket.as_bytes() {
                let prepared = node.prepared.as_mut().ok_or(Error::Identity)?;
                if prepared.plan.is_financial_only() {
                    return Err(Error::Identity);
                }
                if node.quarantined || prepared.plan.original().check_current().is_err() {
                    node.quarantined = true;
                    prepared.plan.quarantine();
                    self.native_preparation_closed = true;
                    return Err(Error::Ended);
                }
                return Ok(node.prepared.take());
            }
            cursor = node.next.as_deref_mut();
        }
        Ok(None)
    }
    /// Only unlink under RuntimeState. The caller physically consumes this Box
    /// after releasing RuntimeState, before the original node subloan credits.
    pub(crate) fn take(&mut self, ticket: &str) -> Option<DetachedPredecodedOpen> {
        let mut cursor = &mut self.head;
        loop {
            let node = cursor.as_ref()?;
            if node.metadata.ticket.as_slice() == ticket.as_bytes() && node.prepared.is_some() {
                let mut node = cursor.take()?;
                *cursor = node.next.take();
                return Some(DetachedPredecodedOpen { node: Some(node) });
            }
            cursor = &mut cursor.as_mut()?.next;
        }
    }
    /// Select the real prior Reading Node by its complete pregrant ticket.
    /// Binding is inline in that SAME already-paid Node, once only; it is not a
    /// received source role, a new registration map or a synthesized original.
    pub(crate) fn bind_raw_submit(
        &mut self,
        channel: u64,
        prefix: &prisena_format_plugin_contract::native_job_request_prefix::Prefix<'_>,
        actual_context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<crate::NativeJobEventOriginal, Error> {
        use prisena_format_plugin_contract::native_job_request_prefix::Selector;
        if channel == 0
            || prefix.selector != Selector::NativeSubmit
            || prefix.connection_epoch != actual_context.connection_epoch
            || actual_context.connection_epoch == 0
            || self.native_preparation_closed
        {
            return Err(Error::Identity);
        }
        let ticket = prefix.metadata_ticket.ok_or(Error::Identity)?;
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            let Some(prepared) = node.prepared.as_mut() else {
                cursor = node.next.as_deref_mut();
                continue;
            };
            let plan = &prepared.plan;
            if plan.frame().ticket.as_slice() == ticket.as_bytes() {
                if node.raw_submit.is_some()
                    || node.quarantined
                    || plan.is_financial_only()
                    || Some(plan.admitted.info.worker_epoch.as_str())
                        != actual_context.worker_epoch.as_deref()
                    || plan.original().check_current().is_err()
                {
                    return Err(Error::Identity);
                }
                let original = prepared
                    .native_events
                    .as_ref()
                    .and_then(|seed| seed.reference.as_ref())
                    .ok_or(Error::Accounting)?
                    .clone();
                node.raw_submit = Some(RawSubmitBinding {
                    channel,
                    request: prefix.request,
                    body_bytes: prefix.body_bytes,
                    body_sha256: prefix.body_sha256,
                    reader_claimed: false,
                });
                return Ok(original);
            }
            cursor = node.next.as_deref_mut();
        }
        Err(Error::Identity)
    }
    pub(crate) fn claim_raw_submit(
        &mut self,
        channel: u64,
        prefix: &prisena_format_plugin_contract::native_job_request_prefix::Prefix<'_>,
    ) -> Result<crate::NativeJobEventOriginal, Error> {
        if !self.matches_raw_submit(channel, prefix) {
            return Err(Error::Identity);
        }
        let ticket = prefix.metadata_ticket.ok_or(Error::Identity)?;
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            let Some(prepared) = node.prepared.as_mut() else {
                cursor = node.next.as_deref_mut();
                continue;
            };
            if prepared.plan.frame().ticket.as_slice() == ticket.as_bytes() {
                let binding = node.raw_submit.as_mut().ok_or(Error::Identity)?;
                if binding.reader_claimed {
                    return Err(Error::Identity);
                }
                let original = prepared
                    .native_events
                    .as_ref()
                    .and_then(|seed| seed.reference.as_ref())
                    .ok_or(Error::Accounting)?
                    .clone();
                original.check_request_current().map_err(|_| Error::Ended)?;
                binding.reader_claimed = true;
                return Ok(original);
            }
            cursor = node.next.as_deref_mut();
        }
        Err(Error::Identity)
    }
    pub(crate) fn matches_raw_submit(
        &self,
        channel: u64,
        prefix: &prisena_format_plugin_contract::native_job_request_prefix::Prefix<'_>,
    ) -> bool {
        let Some(ticket) = prefix.metadata_ticket else {
            return false;
        };
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            let Some(prepared) = node.prepared.as_ref() else {
                cursor = node.next.as_deref();
                continue;
            };
            if prepared.plan.frame().ticket.as_slice() == ticket.as_bytes() {
                return node.raw_submit.is_some_and(|bound| {
                    bound.channel == channel
                        && bound.request == prefix.request
                        && bound.body_bytes == prefix.body_bytes
                        && bound.body_sha256 == prefix.body_sha256
                });
            }
            cursor = node.next.as_deref();
        }
        false
    }
    pub(crate) fn native_event_for_submit(
        &self,
        request_id: u64,
        request: &prisena_format_plugin_contract::grpc_wire::SubmitJobRequest,
        actual_context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<Option<crate::NativeJobEventOriginal>, Error> {
        use prisena_format_plugin_contract::grpc_wire::source_authority;
        let Some(authority) = request.source_authority.as_ref() else {
            return Ok(None);
        };
        let Some(source_authority::Scope::ReaderRange(reader)) = authority.scope.as_ref() else {
            return Ok(None);
        };
        if request_id == 0
            || actual_context.connection_epoch == 0
            || request.context.as_ref() != Some(actual_context)
        {
            return Err(Error::Identity);
        }
        let ticket = reader
            .metadata_descriptor_ticket
            .as_deref()
            .ok_or(Error::Identity)?;
        let mut cursor = self.head.as_deref();
        let mut selected = None;
        while let Some(node) = cursor {
            let Some(prepared) = node.prepared.as_ref() else {
                cursor = node.next.as_deref();
                continue;
            };
            let plan = &prepared.plan;
            if plan.frame().ticket.as_slice() == ticket.as_bytes() {
                let info = &plan.admitted.info;
                if selected.is_some()
                    || plan.is_financial_only()
                    || request.connection_revision.is_some()
                    || request.session.is_some()
                    || request.output_authority.is_some()
                    || request.query_settings_json.is_some()
                    || request.owner.as_ref().is_none_or(|owner| {
                        owner.kind
                            != prisena_format_plugin_contract::grpc_wire::OwnerKind::Open as i32
                            || owner.owner_id.as_deref().is_none_or(|id| {
                                !prisena_format_plugin_contract::grpc::valid_wire_id(id, 128)
                            })
                    })
                    || request
                        .context
                        .as_ref()
                        .and_then(|v| v.worker_epoch.as_deref())
                        != Some(info.worker_epoch.as_str())
                    || authority.source_reference.as_deref() != Some(info.source_reference.as_str())
                    || request.source_reference.as_deref() != Some(info.source_reference.as_str())
                    || request.owner.as_ref().and_then(|v| v.window_id.as_deref())
                        != Some(info.window.as_str())
                    || request.operation_key.as_deref()
                        != std::str::from_utf8(&plan.operation[..plan.operation_len]).ok()
                {
                    return Err(Error::Identity);
                }
                selected = Some(
                    prepared
                        .native_events
                        .as_ref()
                        .ok_or(Error::Accounting)?
                        .reference
                        .as_ref()
                        .ok_or(Error::Accounting)?
                        .clone(),
                );
            }
            cursor = node.next.as_deref();
        }
        selected.ok_or(Error::Identity).map(Some)
    }
    pub(crate) fn borrow_preparation(
        &mut self,
        nonce: &[u8; 32],
        actual_epoch: &str,
        deadline: u64,
    ) -> Result<OriginalPreparationBorrow<'_>, Error> {
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            let Some(prepared) = node.prepared.as_mut() else {
                cursor = node.next.as_deref_mut();
                continue;
            };
            let plan = &prepared.plan;
            if &plan.frame().operation_pregrant == nonce {
                let info = &plan.admitted.info;
                if info.worker_epoch != actual_epoch || info.operation_deadline_ns != deadline {
                    return Err(Error::Identity);
                }
                if node.quarantined {
                    return Err(Error::Ended);
                }
                if plan.original().check_current().is_err() {
                    node.quarantined = true;
                    prepared.plan.quarantine();
                    self.native_preparation_closed = true;
                    return Err(Error::Ended);
                }
                return Ok(OriginalPreparationBorrow {
                    bootstrap: &prepared.bootstrap,
                    original: &prepared.plan.admitted.execution,
                });
            }
            cursor = node.next.as_deref_mut();
        }
        Err(Error::Identity)
    }
}
#[inline(never)]
fn send_metadata_ready(
    inbox: &crate::descriptor_lane::DescriptorInbox,
    original: &prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
) -> std::io::Result<bool> {
    let mut reply = *original;
    reply.kind = prisena_format_plugin_contract::reader_pregrant::Kind::Ready;
    let mut wire = prisena_format_plugin_contract::reader_preaccount::PregrantWireStorage::new();
    reply
        .encode(&mut wire)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
    inbox.send_native_reply(&wire[..])
}

impl Drop for PendingPredecodedOpens {
    fn drop(&mut self) {
        while let Some(mut node) = self.head.take() {
            self.head = node.next.take();
            let Node {
                prepared,
                record,
                ended_body,
                original,
                payment,
                ..
            } = Node::unbox(node);
            drop(record);
            drop(ended_body);
            drop(prepared);
            drop(original);
            drop(payment);
        }
    }
}
pub(crate) struct DetachedPredecodedOpen {
    node: Option<Box<Node>>,
}
impl DetachedPredecodedOpen {
    pub(crate) fn consume(mut self) -> PreparedOpen {
        let Node {
            prepared,
            ended_body,
            payment,
            ..
        } = Node::unbox(self.node.take().expect("detached native Open"));
        drop(ended_body);
        drop(payment); // actual Node Box and raw storage physically freed
        prepared.expect("detached preparation, never accepted record")
    }
}
impl Drop for DetachedPredecodedOpen {
    fn drop(&mut self) {
        if let Some(node) = self.node.take() {
            let Node {
                prepared,
                ended_body,
                payment,
                ..
            } = Node::unbox(node);
            drop(ended_body);
            drop(prepared);
            drop(payment);
        }
    }
}
pub(crate) struct OriginalPreparationBorrow<'a> {
    bootstrap: &'a HdfsBootstrapScope,
    original: &'a crate::hdfs_execution::HdfsExecutionOwner,
}
impl OriginalPreparationBorrow<'_> {
    pub(crate) fn original_handle(&self) -> crate::HdfsExecutionHandle {
        self.original.handle()
    }
    pub(crate) fn check_current(&self) -> Result<(), crate::HdfsExecutionError> {
        self.original.handle().check_current()
    }
    pub(crate) fn scope(&self) -> &HdfsBootstrapScope {
        self.bootstrap
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{compiled_predecode, pregrant_fixture};
    use super::*;
    use tokio_util::sync::CancellationToken;
    #[test]
    fn more_than64_sequential_prejobs_consume_same_plan_original_and_native_job_token() {
        let info = crate::hdfs_execution::tests::info();
        let worker = CancellationToken::new();
        let mut registry = PendingPredecodedOpens::default();
        let mut highwater =
            prisena_format_plugin_contract::reader_pregrant::DispatchHighWater::default();
        for ordinal in 1..=130 {
            let (fd, mut frame) = pregrant_fixture();
            frame.dispatch_ordinal = ordinal;
            highwater.admit(ordinal).unwrap();
            let plan = crate::source_metadata::Plan::predecode(
                fd,
                frame,
                &info.worker_epoch,
                compiled_predecode,
                worker.clone(),
                worker.clone(),
            )
            .unwrap();
            let original = plan.original();
            let original_id = original.original_identity();
            registry.insert(plan).unwrap();
            assert!(registry.contains_ticket(&frame.ticket));
            let ticket = std::str::from_utf8(&frame.ticket).unwrap();
            let prepared = registry.take(ticket).unwrap().consume();
            assert!(registry.take(ticket).is_none());
            assert!(!registry.contains_ticket(&frame.ticket));
            let PreparedOpen {
                bootstrap,
                plan,
                metadata_frozen_sha256,
                native_events,
            } = prepared;
            let mut canonical_metadata =
                [0u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES];
            frame.encode(&mut canonical_metadata).unwrap();
            assert_eq!(
                metadata_frozen_sha256,
                <[u8; 32]>::from(Sha256::digest(canonical_metadata))
            );
            drop(native_events);
            drop(bootstrap);
            let admitted = plan
                .bind(
                    &info.source_reference,
                    &info.window,
                    &info.worker_epoch,
                    "fixture.open",
                    crate::hdfs_execution::tests::profile(),
                    "actual-job",
                )
                .unwrap();
            assert_eq!(admitted.execution.handle().original_identity(), original_id);
            let cancellation = admitted.execution.prejob_cancellation();
            cancellation.cancel();
            assert!(original.check_current().is_err());
            assert!(!worker.is_cancelled());
            // External native aliases free before the original custody owner.
            drop(cancellation);
            drop(original);
            drop(admitted);
            assert!(highwater.admit(ordinal).is_err());
        }
    }
    #[test]
    fn native_pre_ack_lookup_checks_complete_original_before_claim_and_moves_same_owner_on_bind() {
        use prisena_format_plugin_contract::grpc_wire::{
            CallContext, OwnerReference, ReaderRangeSourceAuthority, SourceAuthority,
            SubmitJobRequest, source_authority,
        };
        let info = crate::hdfs_execution::tests::info();
        let (fd, frame) = pregrant_fixture();
        let plan = crate::source_metadata::Plan::predecode(
            fd,
            frame,
            &info.worker_epoch,
            compiled_predecode,
            CancellationToken::new(),
            CancellationToken::new(),
        )
        .unwrap();
        let handle = plan.original();
        let mut registry = PendingPredecodedOpens::default();
        registry.insert(plan).unwrap();
        let request = SubmitJobRequest {
            context: Some(CallContext {
                worker_epoch: Some(info.worker_epoch.clone()),
                connection_epoch: 1,
            }),
            owner: Some(OwnerReference {
                kind: prisena_format_plugin_contract::grpc_wire::OwnerKind::Open as i32,
                window_id: Some(info.window.clone()),
                owner_id: Some("open-original".into()),
            }),
            operation_key: Some("fixture.open".into()),
            source_reference: Some(info.source_reference.clone()),
            source_authority: Some(SourceAuthority {
                source_reference: Some(info.source_reference.clone()),
                scope: Some(source_authority::Scope::ReaderRange(Box::new(
                    ReaderRangeSourceAuthority {
                        metadata_descriptor_ticket: Some(
                            std::str::from_utf8(&frame.ticket).unwrap().into(),
                        ),
                    },
                ))),
            }),
            ..Default::default()
        };
        let actual_context = request.context.clone().unwrap();
        assert!(
            registry
                .native_event_for_submit(0, &SubmitJobRequest::default(), &actual_context)
                .unwrap()
                .is_none()
        );
        assert!(
            registry
                .native_event_for_submit(0, &request, &actual_context)
                .is_err()
        );
        let original = registry
            .native_event_for_submit(1, &request, &actual_context)
            .unwrap()
            .unwrap();
        assert!(original.belongs_to(&handle));
        assert!(
            matches!(
                original.prepare_ack(
                    1,
                    crate::NativeJobAckOutcome::Accepted {
                        disposition: 1,
                        revision: "job"
                    }
                ),
                Err(crate::NativeJobEventError::Original)
            ),
            "no accepted ACK before actual Job binding"
        );
        for field in 0..9 {
            let mut foreign = request.clone();
            match field {
                0 => foreign.context.as_mut().unwrap().worker_epoch = Some("foreign".into()),
                1 => foreign.source_reference = Some("foreign".into()),
                2 => {
                    foreign.source_authority.as_mut().unwrap().source_reference =
                        Some("foreign".into())
                }
                3 => foreign.owner.as_mut().unwrap().window_id = Some("foreign".into()),
                4 => foreign.operation_key = Some("foreign".into()),
                5 => foreign.context.as_mut().unwrap().connection_epoch += 1,
                6 => foreign.connection_revision = Some("foreign".into()),
                7 => {
                    foreign.owner.as_mut().unwrap().kind =
                        prisena_format_plugin_contract::grpc_wire::OwnerKind::Session as i32
                }
                _ => foreign.owner.as_mut().unwrap().owner_id = None,
            }
            assert!(
                registry
                    .native_event_for_submit(1, &foreign, &actual_context)
                    .is_err()
            );
        }
        let prepared = registry
            .take(std::str::from_utf8(&frame.ticket).unwrap())
            .unwrap()
            .consume();
        let mut admitted = prepared
            .bind(
                &info.source_reference,
                &info.window,
                &info.worker_epoch,
                "fixture.open",
                crate::hdfs_execution::tests::profile(),
                "actual-job",
            )
            .unwrap();
        let (moved, mut keeper) = admitted.native_events.take().unwrap().into_owners();
        assert_eq!(
            original.source_owner_identity(),
            moved.source_owner_identity(),
            "Submit moves the canonical earlier Arc, not another same-type owner"
        );
        let ack = original
            .prepare_ack(
                2,
                crate::NativeJobAckOutcome::Accepted {
                    disposition: 1,
                    revision: "job",
                },
            )
            .unwrap();
        let raw = ack.into_encoded().unwrap();
        original.seal_producer();
        drop(original);
        drop(moved);
        assert!(
            !keeper.try_retire(),
            "real raw alias retains earlier original"
        );
        drop(raw);
        assert!(keeper.try_retire());
        drop(admitted);
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert!(!handle.usage().fault);
    }
    #[test]
    fn full_original_preparation_borrow_rejects_foreign_epoch_deadline_nonce() {
        let info = crate::hdfs_execution::tests::info();
        let (fd, frame) = pregrant_fixture();
        let plan = crate::source_metadata::Plan::predecode(
            fd,
            frame,
            &info.worker_epoch,
            compiled_predecode,
            CancellationToken::new(),
            CancellationToken::new(),
        )
        .unwrap();
        // info() samples a fresh monotonic deadline on every invocation. This
        // fixture's original header owns its independently sampled exact value.
        let actual_deadline = plan.admitted.info.operation_deadline_ns;
        let mut registry = PendingPredecodedOpens::default();
        registry.insert(plan).unwrap();
        assert!(
            registry
                .borrow_preparation(&frame.operation_pregrant, "foreign", actual_deadline)
                .is_err()
        );
        assert!(
            registry
                .borrow_preparation(
                    &frame.operation_pregrant,
                    &info.worker_epoch,
                    actual_deadline + 1
                )
                .is_err()
        );
        assert!(
            registry
                .borrow_preparation(&[9; 32], &info.worker_epoch, actual_deadline)
                .is_err()
        );
        let genuine = registry
            .borrow_preparation(
                &frame.operation_pregrant,
                &info.worker_epoch,
                actual_deadline,
            )
            .unwrap();
        let paid = genuine
            .scope()
            .reserve(Layout::new::<[u8; 512]>(), 512)
            .unwrap();
        drop(paid);
    }
    #[test]
    fn cancelled_prejob_quarantines_same_original_node_and_preserves_worker_and_shared_slot() {
        let info = crate::hdfs_execution::tests::info();
        let worker = CancellationToken::new();
        let (fd, frame) = pregrant_fixture();
        let plan = crate::source_metadata::Plan::predecode(
            fd,
            frame,
            &info.worker_epoch,
            compiled_predecode,
            worker.clone(),
            worker.clone(),
        )
        .unwrap();
        let token = plan.native_cancellation().unwrap();
        let mut registry = PendingPredecodedOpens::default();
        registry.insert(plan).unwrap();
        let ticket = std::str::from_utf8(&frame.ticket).unwrap();
        token.cancel();
        assert!(matches!(
            registry.claim_for_submit(ticket),
            Err(Error::Ended)
        ));
        assert!(
            registry.contains_ticket(&frame.ticket),
            "same admitted custodian cannot be evicted/refunded"
        );
        assert!(registry.preparation_closed());
        assert!(
            !worker.is_cancelled(),
            "normal preJob cancel preserves Local/S3 Worker sessions"
        );
        let node = registry.head.as_ref().unwrap();
        assert!(node.quarantined);
        assert!(
            node.prepared
                .as_ref()
                .unwrap()
                .plan
                .admitted
                .plan
                .descriptor
                .is_none(),
            "actual metadata FD closes"
        );
        assert!(matches!(
            registry.claim_for_submit(ticket),
            Err(Error::Ended)
        ));
        drop(token);
    }
    #[test]
    fn ended_base_borrow_quarantines_same_original_without_worker_shutdown_or_fresh_scope() {
        let info = crate::hdfs_execution::tests::info();
        let worker = CancellationToken::new();
        let (fd, frame) = pregrant_fixture();
        let plan = crate::source_metadata::Plan::predecode(
            fd,
            frame,
            &info.worker_epoch,
            compiled_predecode,
            worker.clone(),
            worker.clone(),
        )
        .unwrap();
        let deadline = plan.admitted.info.operation_deadline_ns;
        let token = plan.native_cancellation().unwrap();
        let mut registry = PendingPredecodedOpens::default();
        registry.insert(plan).unwrap();
        token.cancel();
        assert!(matches!(
            registry.borrow_preparation(&frame.operation_pregrant, &info.worker_epoch, deadline),
            Err(Error::Ended)
        ));
        assert!(registry.preparation_closed());
        assert!(registry.contains_ticket(&frame.ticket));
        assert!(
            registry
                .head
                .as_ref()
                .unwrap()
                .prepared
                .as_ref()
                .unwrap()
                .plan
                .admitted
                .plan
                .descriptor
                .is_none()
        );
        assert!(!worker.is_cancelled());
        drop(token);
    }
    #[test]
    fn actual_original_ping_is_once_unknown_and_forced_cross_phase_collision_refuse() {
        let info = crate::hdfs_execution::tests::info();
        let (fd, frame) = pregrant_fixture();
        let plan = crate::source_metadata::Plan::predecode(
            fd,
            frame,
            &info.worker_epoch,
            compiled_predecode,
            CancellationToken::new(),
            CancellationToken::new(),
        )
        .unwrap();
        let deadline = plan.admitted.info.operation_deadline_ns;
        let mut frozen = [0; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES];
        frame.encode(&mut frozen).unwrap();
        let selector = Selector::derive(Purpose::ControlMetadata, &frozen).unwrap();
        let mut registry = PendingPredecodedOpens::default();
        registry
            .record_validated_epoch_original(&frozen, deadline)
            .unwrap();
        registry.insert_frozen(plan, &frozen).unwrap();
        assert!(registry.resolve_ping(&[0; 8], &info.worker_epoch).is_err());
        assert!(registry.resolve_ping(&[9; 8], &info.worker_epoch).is_err());
        // Fault injection into the real one-node phase storage: collision must
        // reject before choosing either phase or returning an actual Scope.
        registry.head.as_mut().unwrap().base_ping =
            Some(Expectation::new(Purpose::ControlBase, selector));
        assert!(
            registry
                .resolve_ping(selector.as_bytes(), &info.worker_epoch)
                .is_err()
        );
        registry.head.as_mut().unwrap().base_ping = None;
        let bound = registry
            .resolve_ping(selector.as_bytes(), &info.worker_epoch)
            .unwrap();
        assert!(matches!(
            bound,
            tonic::transport::server::NativePingReadScope::Bound { .. }
        ));
        assert!(
            registry
                .resolve_ping(selector.as_bytes(), &info.worker_epoch)
                .is_err()
        );
        assert!(registry.epoch_ping_original.as_ref().unwrap().consumed);
    }
    #[test]
    fn actual_cancelled_ping_discards_same_original_without_new_scope_or_worker_shutdown() {
        let info = crate::hdfs_execution::tests::info();
        let worker = CancellationToken::new();
        let (fd, frame) = pregrant_fixture();
        let plan = crate::source_metadata::Plan::predecode(
            fd,
            frame,
            &info.worker_epoch,
            compiled_predecode,
            worker.clone(),
            worker.clone(),
        )
        .unwrap();
        let cancellation = plan.native_cancellation().unwrap();
        let mut frozen = [0; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES];
        frame.encode(&mut frozen).unwrap();
        let selector = Selector::derive(Purpose::ControlMetadata, &frozen).unwrap();
        let mut registry = PendingPredecodedOpens::default();
        registry.insert_frozen(plan, &frozen).unwrap();
        cancellation.cancel();
        let before = crate::hdfs_execution::prejob_account_constructions_for_test();
        assert!(
            matches!(registry.resolve_ping(selector.as_bytes(),&info.worker_epoch).unwrap(),
            tonic::transport::server::NativePingReadScope::Discard{selector:got} if got==*selector.as_bytes())
        );
        assert_eq!(
            crate::hdfs_execution::prejob_account_constructions_for_test(),
            before
        );
        assert!(registry.contains_ticket(&frame.ticket));
        assert!(!worker.is_cancelled());
        assert!(
            registry
                .resolve_ping(selector.as_bytes(), &info.worker_epoch)
                .is_err()
        );
    }
}

#[cfg(test)]
mod raw_submit_tests {
    use super::*;
    use crate::source_metadata::tests::{compiled_predecode, pregrant_fixture};
    use prisena_format_plugin_contract::{
        grpc_wire::CallContext,
        native_job_request_prefix::{Prefix, Selector},
    };
    use tokio_util::sync::CancellationToken;
    #[test]
    fn actual_raw_submit_binds_same_prior_node_once_full_ticket_channel_and_body() {
        let info = crate::hdfs_execution::tests::info();
        let (fd, frame) = pregrant_fixture();
        let plan = crate::source_metadata::Plan::predecode(
            fd,
            frame,
            &info.worker_epoch,
            compiled_predecode,
            CancellationToken::new(),
            CancellationToken::new(),
        )
        .unwrap();
        let original = plan.original();
        let mut registry = PendingPredecodedOpens::default();
        registry.insert(plan).unwrap();
        let context = CallContext {
            worker_epoch: Some(info.worker_epoch.clone()),
            connection_epoch: 1,
        };
        let prefix = Prefix {
            selector: Selector::NativeSubmit,
            request: 9,
            connection_epoch: 1,
            body_bytes: 51,
            body_sha256: [3; 32],
            metadata_ticket: Some(std::str::from_utf8(&frame.ticket).unwrap()),
            registered_id: None,
        };
        let mut wrong = prefix;
        wrong.connection_epoch = 2;
        assert!(registry.bind_raw_submit(1, &wrong, &context).is_err());
        assert!(registry.bind_raw_submit(0, &prefix, &context).is_err());
        wrong = prefix;
        wrong.metadata_ticket = Some("00000000000000000000000000000000");
        assert!(registry.bind_raw_submit(1, &wrong, &context).is_err());
        let selected = registry.bind_raw_submit(1, &prefix, &context).unwrap();
        assert!(selected.belongs_to(&original));
        assert!(registry.matches_raw_submit(1, &prefix));
        assert!(!registry.matches_raw_submit(2, &prefix));
        for field in 0..3 {
            let mut wrong = prefix;
            match field {
                0 => wrong.request += 1,
                1 => wrong.body_bytes += 1,
                _ => wrong.body_sha256[0] ^= 1,
            }
            assert!(!registry.matches_raw_submit(1, &wrong));
        }
        assert!(registry.bind_raw_submit(1, &prefix, &context).is_err());
        assert!(registry.bind_raw_submit(2, &prefix, &context).is_err());
        assert!(!original.usage().fault);
    }
}

impl PendingPredecodedOpens {
    pub(crate) fn job(&self, id: &str) -> Option<&crate::job::JobRecord> {
        self.jobs()
            .find(|record| record.native_store_id().as_str() == id)
    }
    pub(crate) fn job_mut(&mut self, id: &str) -> Option<&mut crate::job::JobRecord> {
        self.jobs_mut()
            .find(|record| record.native_store_id().as_str() == id)
    }
    pub(crate) fn jobs(&self) -> NativeJobs<'_> {
        NativeJobs {
            next: self.head.as_deref(),
        }
    }
    pub(crate) fn jobs_mut(&mut self) -> NativeJobsMut<'_> {
        NativeJobsMut {
            next: self.head.as_deref_mut(),
        }
    }
    pub(crate) fn install_job(
        &mut self,
        record: crate::job::JobRecord,
    ) -> Result<(), NativeStoreError> {
        let Some(original) = record.native_store_original() else {
            return Err(refuse_record(record));
        };
        if !original
            .event_identity()
            .is_ok_and(|identity| identity.job == record.native_store_id().as_str())
        {
            return Err(refuse_record(record));
        }
        let mut cursor = &mut self.head;
        let mut node = loop {
            let Some(node) = cursor.as_ref() else {
                return Err(refuse_record(record));
            };
            if node.original.is_same_original(&original) {
                if node.prepared.is_some() || node.record.is_some() {
                    return Err(refuse_record(record));
                }
                let mut node = cursor.take().expect("same live node");
                *cursor = node.next.take();
                break node;
            }
            cursor = &mut cursor.as_mut().expect("same live node").next;
        };
        node.record = Some(record);
        // Reorder the SAME Box within the SAME list. Pending Node order is not
        // scheduler order; accepted record iteration exactly matches BTree IDs.
        let mut cursor = &mut self.head;
        loop {
            let before = cursor
                .as_ref()
                .and_then(|other| other.record.as_ref())
                .is_some_and(|other| {
                    other.native_store_id()
                        > node
                            .record
                            .as_ref()
                            .expect("accepted record")
                            .native_store_id()
                });
            if before || cursor.is_none() {
                node.next = cursor.take();
                *cursor = Some(node);
                return Ok(());
            }
            cursor = &mut cursor.as_mut().expect("same list node").next;
        }
    }
    pub(crate) fn remove_job(&mut self, id: &str) -> Option<crate::job::JobRecord> {
        let mut cursor = &mut self.head;
        loop {
            let node = cursor.as_ref()?;
            if node
                .record
                .as_ref()
                .is_some_and(|record| record.native_store_id().as_str() == id)
            {
                let mut node = cursor.take()?;
                *cursor = node.next.take();
                // Real Box is physically freed by unbox BEFORE its own fee.
                // All moved Record children keep their independent invoices.
                let Node {
                    record,
                    prepared,
                    ended_body,
                    original,
                    payment,
                    ..
                } = Node::unbox(node);
                drop(ended_body);
                drop(prepared);
                drop(original);
                drop(payment);
                return record;
            }
            cursor = &mut cursor.as_mut()?.next;
        }
    }
}
pub(crate) struct NativeJobs<'a> {
    next: Option<&'a Node>,
}
impl<'a> Iterator for NativeJobs<'a> {
    type Item = &'a crate::job::JobRecord;
    fn next(&mut self) -> Option<Self::Item> {
        while let Some(node) = self.next.take() {
            self.next = node.next.as_deref();
            if let Some(record) = node.record.as_ref() {
                return Some(record);
            }
        }
        None
    }
}
pub(crate) struct NativeJobsMut<'a> {
    next: Option<&'a mut Node>,
}
impl<'a> Iterator for NativeJobsMut<'a> {
    type Item = &'a mut crate::job::JobRecord;
    fn next(&mut self) -> Option<Self::Item> {
        while let Some(node) = self.next.take() {
            self.next = node.next.as_deref_mut();
            if let Some(record) = node.record.as_mut() {
                return Some(record);
            }
        }
        None
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NativeStoreError;
fn refuse_record(record: crate::job::JobRecord) -> NativeStoreError {
    if let Some(original) = record.native_store_original() {
        original.poison_account();
    }
    drop(record);
    NativeStoreError
}

#[cfg(test)]
impl PendingPredecodedOpens {
    pub(crate) fn test_node_address(&self, ticket: &[u8; 32]) -> Option<usize> {
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if &node.metadata.ticket == ticket {
                return Some(node as *const Node as usize);
            }
            cursor = node.next.as_deref();
        }
        None
    }
    pub(crate) fn test_node_layout(&self) -> Layout {
        Layout::new::<Node>()
    }
}

impl PendingPredecodedOpens {
    pub(crate) fn check_prepared_raw_submit_current(
        &self,
        channel: u64,
        prefix: &prisena_format_plugin_contract::native_job_request_prefix::Prefix<'_>,
        expected: &bytes::native_funding::ScopeRef,
    ) -> Result<crate::NativeJobEventOriginal, Error> {
        if !self.matches_raw_submit(channel, prefix) {
            return Err(Error::Identity);
        }
        let ticket = prefix.metadata_ticket.ok_or(Error::Identity)?;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if node.metadata.ticket.as_slice() == ticket.as_bytes() {
                if node.quarantined {
                    return Err(Error::Ended);
                }
                let prepared = node.prepared.as_ref().ok_or(Error::Identity)?;
                let original = prepared
                    .native_events
                    .as_ref()
                    .and_then(|seed| seed.reference.as_ref())
                    .ok_or(Error::Identity)?;
                if !original.native_scope().is_same_scope(expected) {
                    return Err(Error::Identity);
                }
                return Ok(original.clone());
            }
            cursor = node.next.as_deref();
        }
        Err(Error::Identity)
    }
}

impl PendingPredecodedOpens {
    pub(crate) fn ended_body_for_job_mut(
        &mut self,
        id: &str,
    ) -> Option<&mut crate::job::ended_body::EndedBodyOwner> {
        let mut cursor = self.head.as_deref_mut();
        while let Some(node) = cursor {
            if node
                .record
                .as_ref()
                .is_some_and(|record| record.native_store_id().as_str() == id)
            {
                return node.ended_body.as_mut();
            }
            cursor = node.next.as_deref_mut();
        }
        None
    }
}

#[cfg(test)]
impl PendingPredecodedOpens {
    pub(crate) fn test_actual_bootstrap(
        &self,
        ticket: &[u8; 32],
    ) -> Option<crate::HdfsBootstrapScope> {
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if &node.metadata.ticket == ticket {
                return node
                    .prepared
                    .as_ref()
                    .map(|prepared| prepared.bootstrap.clone());
            }
            cursor = node.next.as_deref();
        }
        None
    }
}
