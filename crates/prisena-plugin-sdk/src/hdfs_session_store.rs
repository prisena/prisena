//! Original-funded Stage-F Sessions. Private strong owners retain actual data,
//! Arc and store-node backing through last alias; lookup removal is independent.
use crate::session_admission::{HdfsSessionAdmission, SessionAdmission, SessionId};
use prisena_format_worker_runtime::{
    AdapterReadPolicy, HdfsAllocationLoan, HdfsExecutionHandle, NativeHdfsBaseCensus,
    NativeHdfsBaseUse, NativeProjectionBaseUse, RetainedProjectionContext,
    source_range::HdfsCompletionFence,
};
use std::{
    alloc::Layout,
    ops::Deref,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsSessionError {
    Authority,
    Capacity,
    Identity,
    Closed,
    Duplicate,
    Admission,
    Invariant,
    UnknownSession,
    Foreign,
}
pub struct HdfsSessionPublishRefused<S> {
    pub error: HdfsSessionError,
    pub owner: HdfsUnpublishedSession<S>,
}
impl<S> std::fmt::Debug for HdfsSessionPublishRefused<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HdfsSessionPublishRefused")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}
/// An unpublished value and any logical admission acquired for it stay one
/// owner on every refusal. No extraction can refund admission ahead of S Drop.
pub struct HdfsUnpublishedSession<S> {
    owner: Option<Unpublished<S>>,
}
enum Unpublished<S> {
    Inline(S),
    Prepared(Box<Node<S>>),
}
impl<S> HdfsUnpublishedSession<S> {
    fn new(value: S) -> Self {
        Self {
            owner: Some(Unpublished::Inline(value)),
        }
    }
    fn prepared(node: Box<Node<S>>) -> Self {
        Self {
            owner: Some(Unpublished::Prepared(node)),
        }
    }
}
impl<S> AsRef<S> for HdfsUnpublishedSession<S> {
    fn as_ref(&self) -> &S {
        match self.owner.as_ref().expect("live unpublished value") {
            Unpublished::Inline(value) => value,
            Unpublished::Prepared(node) => &node.value,
        }
    }
}
impl<S> Drop for HdfsUnpublishedSession<S> {
    fn drop(&mut self) {
        match self.owner.take() {
            Some(Unpublished::Inline(value)) => {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(value)));
            }
            Some(Unpublished::Prepared(node)) => destroy_node(node),
            None => {}
        }
    }
}
pub struct HdfsSessionPublication<'a> {
    pub execution: &'a HdfsExecutionHandle,
    pub completion: &'a HdfsCompletionFence,
    pub native_base: &'a NativeHdfsBaseUse,
    pub admission_base: &'a NativeHdfsBaseUse,
    pub session_id: &'a str,
    pub window_id: &'a str,
    pub retained_bytes: u64,
    pub policy: AdapterReadPolicy,
}
struct Inner<S> {
    value: S,
    admission: HdfsSessionAdmission,
    payment: HdfsAllocationLoan,
}
/// No Arc/Weak, mutable Deref, Session token or raw permit extraction exists.
pub struct HdfsSession<S>(Option<Arc<Inner<S>>>);
impl<S> Clone for HdfsSession<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<S> Deref for HdfsSession<S> {
    type Target = S;
    fn deref(&self) -> &S {
        &self.0.as_ref().expect("live original Session").value
    }
}
impl<S> Drop for HdfsSession<S> {
    fn drop(&mut self) {
        let Some(inner) = self.0.take().and_then(Arc::into_inner) else {
            return;
        };
        // The real private Arc shell is physically gone before value/loans.
        let Inner {
            value,
            admission,
            payment,
        } = inner;
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(value))).is_err() {
            std::mem::forget(admission);
            std::mem::forget(payment);
            return;
        }
        drop(admission);
        drop(payment);
    }
}
struct Node<S> {
    next: Option<Box<Node<S>>>,
    id: SessionId,
    window: SessionId,
    value: HdfsSession<S>,
    payment: HdfsAllocationLoan,
}
struct State<S> {
    head: Option<Box<Node<S>>>,
    closed: bool,
}
pub struct HdfsSessionStore<S> {
    state: Mutex<State<S>>,
    admission: Arc<SessionAdmission>,
    initialized: AtomicBool,
    closed: AtomicBool,
    ever_published: AtomicBool,
}
impl<S> HdfsSessionStore<S> {
    /// Ordinary native factory construction creates only inline empty fields;
    /// no native lock backend or HDFS registry/entry is initialized here.
    pub fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            state: Mutex::new(State {
                head: None,
                closed: false,
            }),
            admission,
            initialized: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            ever_published: AtomicBool::new(false),
        }
    }
    pub fn native_base_components(
        &self,
        census: &mut NativeHdfsBaseCensus,
    ) -> Result<(), prisena_format_worker_runtime::HdfsExecutionError> {
        census.eager_or_lazy_native_mutex(&self.state)
    }
    /// Native caller has already funded S's original model/data/journal. This
    /// pays actual new Arc<S>, node and inline identity storage before allocation.
    /// Both actual native-root and independent Admission-root uses must match.
    pub fn publish(
        &self,
        publication: HdfsSessionPublication<'_>,
        value: S,
    ) -> Result<(), HdfsSessionPublishRefused<S>> {
        let HdfsSessionPublication {
            execution,
            completion: fence,
            native_base,
            admission_base,
            session_id,
            window_id,
            retained_bytes,
            policy,
        } = publication;
        let prepare = (|| {
            execution
                .validate_completion_fence(fence)
                .map_err(|_| HdfsSessionError::Authority)?;
            native_base
                .validate_mutex(execution, &self.state)
                .map_err(|_| HdfsSessionError::Foreign)?;
            admission_base
                .validate_root(execution, self.admission.as_ref())
                .map_err(|_| HdfsSessionError::Foreign)?;
            self.initialized.store(true, Ordering::SeqCst);
            if self.closed.load(Ordering::SeqCst) {
                return Err(HdfsSessionError::Closed);
            }
            let id = SessionId::parse(session_id).ok_or(HdfsSessionError::Identity)?;
            let window = SessionId::parse(window_id).ok_or(HdfsSessionError::Identity)?;
            let arc = Layout::new::<[usize; 2]>()
                .extend(Layout::new::<Inner<S>>())
                .map_err(|_| HdfsSessionError::Capacity)?
                .0
                .pad_to_align();
            let retained = retained_bytes
                .checked_add(
                    u64::try_from(
                        arc.size()
                            .checked_sub(std::mem::size_of::<S>())
                            .ok_or(HdfsSessionError::Invariant)?,
                    )
                    .map_err(|_| HdfsSessionError::Capacity)?,
                )
                .and_then(|n| n.checked_add(std::mem::size_of::<Node<S>>() as u64))
                .ok_or(HdfsSessionError::Capacity)?;
            let arc_payment = execution
                .reserve_retained(arc)
                .map_err(|_| HdfsSessionError::Capacity)?;
            let node_payment = execution
                .reserve_retained(Layout::new::<Node<S>>())
                .map_err(|_| HdfsSessionError::Capacity)?;
            // Repeat the genuine private completion/current fence before the
            // first store/admission side effect. No pending lookup is published.
            execution
                .validate_completion_fence(fence)
                .map_err(|_| HdfsSessionError::Authority)?;
            let state = self.state.lock().map_err(|_| HdfsSessionError::Invariant)?;
            if state.closed {
                return Err(HdfsSessionError::Closed);
            }
            let mut cursor = state.head.as_deref();
            while let Some(node) = cursor {
                if node.id == id {
                    return Err(HdfsSessionError::Duplicate);
                }
                cursor = node.next.as_deref();
            }
            // Never hold Store while reserve_hdfs validates/locks Account.
            drop(state);
            let admission = self
                .admission
                .reserve_hdfs(execution, admission_base, id, retained, policy)
                .map_err(|_| HdfsSessionError::Admission)?;
            Ok((id, window, admission, arc_payment, node_payment))
        })();
        let (id, window, admission, payment, node_payment) = match prepare {
            Ok(prepared) => prepared,
            Err(error) => {
                return Err(HdfsSessionPublishRefused {
                    error,
                    owner: HdfsUnpublishedSession::new(value),
                });
            }
        };
        let value = HdfsSession(Some(Arc::new(Inner {
            value,
            admission,
            payment,
        })));
        let mut node = Some(Box::new(Node {
            next: None,
            id,
            window,
            value,
            payment: node_payment,
        }));
        let commit = (|| {
            // All constructors, reservations and logical admission are complete
            // in this PRIVATE unpublished owner. Nothing is yet in a lookup.
            let guard = execution
                .begin_native_session_commit(fence)
                .map_err(|_| HdfsSessionError::Authority)?;
            let mut state = self.state.lock().map_err(|_| HdfsSessionError::Invariant)?;
            if state.closed || self.closed.load(Ordering::SeqCst) {
                return Err(HdfsSessionError::Closed);
            }
            guard
                .check_current()
                .map_err(|_| HdfsSessionError::Authority)?;
            let mut cursor = state.head.as_deref();
            while let Some(existing) = cursor {
                if existing.id == id {
                    return Err(HdfsSessionError::Duplicate);
                }
                cursor = existing.next.as_deref();
            }
            let mut published = node.take().ok_or(HdfsSessionError::Invariant)?;
            published.next = state.head.take();
            state.head = Some(published);
            self.ever_published.store(true, Ordering::SeqCst);
            guard.mark_published();
            Ok(())
        })();
        match commit {
            Ok(()) => Ok(()),
            Err(error) => {
                // Account/Store guards have physically left scope. Only now
                // may cleanup drop original loans or return logical admission.
                let owner = HdfsUnpublishedSession::prepared(
                    node.expect("no failed publication moved its node"),
                );
                Err(HdfsSessionPublishRefused { error, owner })
            }
        }
    }
    /// Already captured metadata only. The current source-free operation pays
    /// its native base use before this existing mutex or Session alias is used.
    pub fn get(
        &self,
        session_id: &str,
        current: &RetainedProjectionContext,
        base: &NativeProjectionBaseUse,
    ) -> Result<HdfsSession<S>, HdfsSessionError> {
        base.validate_mutex(current, &self.state)
            .map_err(|_| HdfsSessionError::Foreign)?;
        self.initialized.store(true, Ordering::SeqCst);
        if self.closed.load(Ordering::SeqCst) {
            return Err(HdfsSessionError::Closed);
        }
        let id = SessionId::parse(session_id).ok_or(HdfsSessionError::Identity)?;
        let state = self.state.lock().map_err(|_| HdfsSessionError::Invariant)?;
        if state.closed {
            return Err(HdfsSessionError::Closed);
        }
        let mut cursor = state.head.as_deref();
        while let Some(node) = cursor {
            if node.id == id {
                return Ok(node.value.clone());
            }
            cursor = node.next.as_deref();
        }
        Err(HdfsSessionError::UnknownSession)
    }
    /// Authenticated native Session/Window control only; no new source read or
    /// allocation occurs. Original persistent base debt remains independent.
    pub fn release_session(&self, session_id: &str) {
        self.remove(|id, _| id.as_str() == session_id);
    }
    pub fn release_window(&self, window_id: &str) {
        self.remove(|_, window| window.as_str() == window_id);
    }
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if !self.initialized.load(Ordering::SeqCst) {
            return;
        }
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
        }
        self.remove(|_, _| true);
    }
    fn remove(&self, select: impl Fn(&SessionId, &SessionId) -> bool) {
        if !self.initialized.load(Ordering::SeqCst) {
            return;
        }
        loop {
            let removed = {
                let Ok(mut state) = self.state.lock() else {
                    return;
                };
                let mut cursor = &mut state.head;
                loop {
                    if cursor
                        .as_ref()
                        .is_some_and(|node| select(&node.id, &node.window))
                    {
                        let Some(mut node) = cursor.take() else {
                            return;
                        };
                        *cursor = node.next.take();
                        break Some(node);
                    }
                    match cursor {
                        Some(node) => cursor = &mut node.next,
                        None => break None,
                    }
                }
            };
            let Some(node) = removed else {
                return;
            };
            destroy_node(node);
        }
    }
}
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
fn destroy_node<S>(node: Box<Node<S>>) {
    // Move out first: actual Box allocation dies before Session/own node fee.
    let Node {
        next,
        id: _,
        window: _,
        value,
        payment,
    } = unbox(node);
    drop(next);
    drop(value);
    drop(payment);
}
impl<S> Drop for HdfsSessionStore<S> {
    fn drop(&mut self) {
        let state = self
            .state
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while let Some(mut node) = state.head.take() {
            state.head = node.next.take();
            destroy_node(node);
        }
        // Root retirement separately destroys the actual native mutex/backing
        // and outer root Arc before returning original base-adoption fees.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_cleanup_and_global_close_before_first_hdfs_use_allocate_no_lazy_native_mutex() {
        let admission = Arc::new(SessionAdmission::default());
        let store = HdfsSessionStore::<()>::new(admission);
        let (_, stats) = crate::funding_test_alloc::measure(|| {
            store.release_session("ordinary-session");
            store.release_window("ordinary-window");
            store.close();
        });
        assert_eq!(stats.calls, 0);
        assert_eq!(stats.requested, 0);
        assert!(!stats.overflow);
        assert!(!store.initialized.load(Ordering::SeqCst));
        assert!(store.closed.load(Ordering::SeqCst));
    }
}
