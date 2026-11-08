//! Fixed metadata cleanup waits and an actual raw lifecycle Released fact.
//! This supplies no Source, original, allowance or generic-future adoption.
use super::{WorkerConnectionError as E, job_channel::HostChannelJob, retirement::NativeId};
use bytes::native_funding::{
    AllocationRequest, Charge, IpcCharge, RequestedLayout, Role, ScopeRef, SourceAllocationRequest,
    SourceOperation,
};
use std::{
    alloc::Layout,
    future::Future,
    mem::ManuallyDrop,
    sync::atomic::{AtomicU8, Ordering},
    time::Duration,
};
use tokio::sync::Notify;

/// Passive bits attached to the SAME original RunnerControl allocation.
/// Setting a bit conveys no delivery, cleanup, payment or retirement receipt.
pub struct NativeMetadataLifecycleSignal {
    bits: AtomicU8,
}
impl NativeMetadataLifecycleSignal {
    /// An empty inline signal; no synchronization object is constructed.
    pub const fn new() -> Self {
        Self {
            bits: AtomicU8::new(0),
        }
    }
    /// Called only at the actual Source post-Submitted test cut.
    pub fn mark_cut(&self) {
        self.bits.fetch_or(1, Ordering::Release);
    }
    /// Describes real native terminal-generation retirement OR known recipient
    /// closure. The caller separately retains which fact actually occurred.
    pub fn mark_terminal_or_closed(&self) {
        self.bits.fetch_or(2, Ordering::Release);
    }
    fn ready(&self, phase: NativeMetadataLifecyclePhase) -> bool {
        let bits = self.bits.load(Ordering::Acquire);
        match phase {
            NativeMetadataLifecyclePhase::Cut => bits & 3 != 0,
            NativeMetadataLifecyclePhase::TerminalOrClosed => bits & 2 != 0,
        }
    }
}
impl Default for NativeMetadataLifecycleSignal {
    fn default() -> Self {
        Self::new()
    }
}
/// Which existing test-lifecycle edge the fixed borrowed future awaits.
#[derive(Clone, Copy)]
pub enum NativeMetadataLifecyclePhase {
    Cut,
    TerminalOrClosed,
}
struct WaitWork<'a> {
    signal: &'a NativeMetadataLifecycleSignal,
    changed: &'a Notify,
    phase: NativeMetadataLifecyclePhase,
    timeout: Duration,
}
async fn wait_inner(work: Option<WaitWork<'_>>) -> Result<(), E> {
    let work = work.ok_or(E::FailedPrecondition)?;
    tokio::time::timeout(work.timeout, async {
        loop {
            let changed = work.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if work.signal.ready(work.phase) {
                return;
            }
            changed.await;
        }
    })
    .await
    .map_err(|_| E::ControlTimeout)
}
/// Actual complete fixed wait working; no arbitrary F or callback is accepted.
pub fn native_metadata_lifecycle_wait_working_requested_layouts() -> [RequestedLayout; 3] {
    [
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::for_value(&wait_inner(None)),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<WaitWork<'static>>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<Result<(), E>>(),
        },
    ]
}
/// Exact Parker and the concrete wait's optional threshold Box.
pub fn native_metadata_lifecycle_wait_parker_requested_layouts()
-> Result<([RequestedLayout; 4], usize), E> {
    fn optional<F: Future>(_: &F) -> Option<RequestedLayout> {
        tokio::native_current_funding::native_block_on_future_box_requested_layout::<F>()
    }
    let fixed = tokio::native_current_funding::native_parker_requested_layouts()
        .map_err(|_| E::CapacityExceeded)?;
    let extra = optional(&wait_inner(None));
    Ok((
        [fixed[0], fixed[1], fixed[2], extra.unwrap_or(fixed[2])],
        if extra.is_some() { 4 } else { 3 },
    ))
}
fn same(actual: &[RequestedLayout], expected: &[RequestedLayout]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
}
pub(super) fn matches(source: SourceAllocationRequest<'_>) -> bool {
    if source.request().ipc != IpcCharge::Control {
        return false;
    }
    let actual = source.request().actual;
    match source.operation() {
        SourceOperation::HostMetadataLifecycleCleanup => {
            same(
                actual,
                &native_metadata_lifecycle_wait_working_requested_layouts(),
            ) || same(actual, &native_metadata_release_fact_requested_layouts())
        }
        SourceOperation::TokioNativeParker => {
            native_metadata_lifecycle_wait_parker_requested_layouts()
                .is_ok_and(|(rows, n)| same(actual, &rows[..n]))
        }
        _ => false,
    }
}

pub(super) fn wait(
    owner: &HostChannelJob,
    scope: ScopeRef,
    signal: &NativeMetadataLifecycleSignal,
    changed: &Notify,
    phase: NativeMetadataLifecyclePhase,
    timeout: Duration,
) -> Result<(), E> {
    if signal.ready(phase) {
        return Ok(());
    }
    let actual = native_metadata_lifecycle_wait_working_requested_layouts();
    // SAFETY: this is the one closed fixed future above on the actual Job's
    // authenticated original scope, whose complete family was prepaid before Submit.
    let work = scope
        .reserve_source_request(unsafe {
            SourceAllocationRequest::from_source(
                SourceOperation::HostMetadataLifecycleCleanup,
                AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Control,
                },
            )
        })
        .map_err(|_| E::CapacityExceeded)?;
    let proof = super::host_native_base::host_native_seed_proof(
        &owner.connection.inner,
        owner.channel.native_cleanup_runtime().handle(),
    )?;
    // SAFETY: actual fixed F/captures, same original bank, and the existing
    // independently paid control Runtime's own seed proof are used unchanged.
    let result = unsafe {
        owner
            .channel
            .native_cleanup_runtime()
            .handle()
            .block_on_native(
                wait_inner(Some(WaitWork {
                    signal,
                    changed,
                    phase,
                    timeout,
                })),
                &scope,
                &proof,
            )
    }
    .map_err(|_| E::CapacityExceeded)?;
    drop(work);
    result
}

struct ReleasedFact {
    channel: std::sync::Weak<super::job_channel::JobChannel>,
    job: NativeId,
    prepared: u64,
    request: u64,
    succeeded_observed: bool,
}
fn released_matches(
    fact: &ReleasedFact,
    channel: &std::sync::Weak<super::job_channel::JobChannel>,
    job: &str,
    prepared: u64,
) -> bool {
    fact.request != 0
        && fact.prepared != 0
        && fact.prepared == prepared
        && fact.job.get() == job
        && std::sync::Weak::ptr_eq(&fact.channel, channel)
}
/// Actual same-channel native Accepted Released. No public constructor,
/// Clone, Default or wire decoding can manufacture this confirmation.
/// Its original working loan remains live through the value's actual end.
pub struct NativeJobReleasedConfirmation {
    fact: Option<ReleasedFact>,
    scope: ManuallyDrop<Option<ScopeRef>>,
    charge: ManuallyDrop<Option<Charge>>,
}
impl NativeJobReleasedConfirmation {
    /// True only for the exact channel object, prepared source and Job named
    /// by the actual Released response; text or a settled snapshot is insufficient.
    pub fn is_for_job(&self, job: &HostChannelJob) -> bool {
        self.fact.as_ref().is_some_and(|fact| {
            released_matches(
                fact,
                &std::sync::Arc::downgrade(&job.channel),
                &job.job_id,
                job.prepared_sequence,
            )
        })
    }
    /// Actual increasing raw lifecycle request ordinal.
    pub fn request_ordinal(&self) -> u64 {
        self.fact
            .as_ref()
            .expect("live Released confirmation")
            .request
    }
    /// Whether a genuine pushed snapshot already reported Succeeded before
    /// release. False means no such observation, not proof of non-completion.
    pub fn succeeded_observed_before_release(&self) -> bool {
        self.fact
            .as_ref()
            .expect("live Released confirmation")
            .succeeded_observed
    }
    pub(super) fn new(
        job: &HostChannelJob,
        request: u64,
        succeeded_observed: bool,
        scope: ScopeRef,
        charge: Charge,
    ) -> Result<Self, E> {
        if request == 0 || job.prepared_sequence == 0 {
            return Err(E::PermissionDenied);
        }
        Ok(Self {
            fact: Some(ReleasedFact {
                channel: std::sync::Arc::downgrade(&job.channel),
                job: NativeId::new(&job.job_id)?,
                prepared: job.prepared_sequence,
                request,
                succeeded_observed,
            }),
            scope: ManuallyDrop::new(Some(scope)),
            charge: ManuallyDrop::new(Some(charge)),
        })
    }
}
impl Drop for NativeJobReleasedConfirmation {
    fn drop(&mut self) {
        drop(self.fact.take()); // real routing Weak and complete POD end first
        if std::thread::panicking() {
            if let Some(scope) = self.scope.as_ref() {
                let _ = scope.mark_source_fault();
            }
            return; // unknown ownership preserves both original obligations
        }
        // SAFETY: unique initialized confirmation consumes each field once,
        // after its fact/routing values ended; no raw source escapes.
        drop(unsafe { ManuallyDrop::take(&mut self.scope) });
        // SAFETY: same consuming order; the actual data value's lifetime ended
        // before this independently owned original working loan is returned.
        drop(unsafe { ManuallyDrop::take(&mut self.charge) });
    }
}
/// Actual confirmation value and its pre-construction fixed fact overlap.
pub fn native_metadata_release_fact_requested_layouts() -> [RequestedLayout; 2] {
    [
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<NativeJobReleasedConfirmation>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<ReleasedFact>(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dedicated_cleanup_recipe_rejects_a_parker_label_for_release_fact_working() {
        let actual = native_metadata_release_fact_requested_layouts();
        let request = AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Control,
        };
        // SAFETY: pure source-recipe comparator only; no Scope, allocation,
        // currency, native call or receipt is constructed by this fixture.
        let selected = unsafe {
            SourceAllocationRequest::from_source(
                SourceOperation::HostMetadataLifecycleCleanup,
                request,
            )
        };
        assert!(matches(selected));
        // SAFETY: same pure negative comparison; a coincident Role/amount or
        // different source constructor label must not select cleanup working.
        let wrong = unsafe {
            SourceAllocationRequest::from_source(SourceOperation::TokioNativeParker, request)
        };
        assert!(!matches(wrong));
    }
    #[test]
    fn actual_inline_signal_retains_cut_and_independent_terminal_or_close_edges() {
        let signal = NativeMetadataLifecycleSignal::new();
        assert!(!signal.ready(NativeMetadataLifecyclePhase::Cut));
        assert!(!signal.ready(NativeMetadataLifecyclePhase::TerminalOrClosed));
        signal.mark_cut();
        assert!(signal.ready(NativeMetadataLifecyclePhase::Cut));
        assert!(!signal.ready(NativeMetadataLifecyclePhase::TerminalOrClosed));
        signal.mark_terminal_or_closed();
        assert!(signal.ready(NativeMetadataLifecyclePhase::TerminalOrClosed));
        let closed = NativeMetadataLifecycleSignal::new();
        closed.mark_terminal_or_closed();
        assert!(closed.ready(NativeMetadataLifecyclePhase::Cut));
    }
    #[test]
    fn descriptive_matcher_refuses_zero_request_foreign_job_and_prepared_ordinal() {
        let weak = std::sync::Weak::new();
        let mut fact = ReleasedFact {
            channel: weak.clone(),
            job: NativeId::new("job-real").unwrap(),
            prepared: 9,
            request: 7,
            succeeded_observed: false,
        };
        assert!(released_matches(&fact, &weak, "job-real", 9));
        assert!(!released_matches(&fact, &weak, "job-foreign", 9));
        assert!(!released_matches(&fact, &weak, "job-real", 10));
        fact.request = 0;
        assert!(!released_matches(&fact, &weak, "job-real", 9));
        fact.request = 7;
        fact.prepared = 0;
        assert!(!released_matches(&fact, &weak, "job-real", 0));
        // This is a matcher fixture, not a manufactured native confirmation.
    }
}
