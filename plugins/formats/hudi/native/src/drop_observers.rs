//! Test-only observations AFTER real field destructors; no stand-in payload,
//! reservation/account or native source constructor. No runtime is in Session.
use prisena_capture::CaptureRuntime;
use prisena_format_worker_runtime::AdapterReadPolicy;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use std::{cell::RefCell, sync::Arc};
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct AfterPayloads {
    stage: Stage,
}
impl AfterPayloads {
    pub(crate) fn construction() -> Self {
        Self {
            stage: Stage::Construction,
        }
    }
    /// Move this SAME after-payload probe with the actual payloads; no phantom
    /// construction event may survive after its payload fields leave the owner.
    pub(crate) fn into_session(mut self) -> Self {
        self.stage = Stage::Session;
        self
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Stage {
    Construction,
    Session,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Event {
    pub stage: Stage,
    pub working: u64,
    pub retained: u64,
    pub admission_headroom: Option<u64>,
}
#[derive(Default)]
struct State {
    enabled: bool,
    actual: Option<CaptureRuntime>,
    admission: Option<Arc<SessionAdmission>>,
    policy: Option<AdapterReadPolicy>,
    events: Vec<Event>,
    overflow: bool,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
// Actual-caller hosted tests must enter this on the synchronous Open caller
// thread. The bounded observer Vec is allocated before any measured operation.
pub(crate) fn start() {
    STATE.with(|s| {
        assert!(!s.borrow().enabled, "drop observers cannot nest");
        *s.borrow_mut() = State {
            enabled: true,
            events: Vec::with_capacity(4),
            ..State::default()
        }
    });
}
pub(crate) fn actual_open(
    runtime: &CaptureRuntime,
    admission: &Arc<SessionAdmission>,
    policy: AdapterReadPolicy,
) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.enabled {
            s.actual = Some(runtime.clone());
            s.admission = Some(admission.clone());
            s.policy = Some(policy);
        }
    });
}
pub(crate) fn finish() -> Vec<Event> {
    let (events, overflow) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.enabled = false;
        s.actual = None;
        s.admission = None;
        s.policy = None;
        (std::mem::take(&mut s.events), s.overflow)
    });
    assert!(!overflow, "drop observation capacity exceeded");
    events
}
impl Drop for AfterPayloads {
    fn drop(&mut self) {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            if !s.enabled {
                return;
            }
            let Some(runtime) = s.actual.as_ref() else {
                return;
            };
            let p = runtime.progress();
            let headroom = s
                .admission
                .as_ref()
                .zip(s.policy)
                .and_then(|(a, p)| a.retained_headroom(p).ok());
            let event = Event {
                stage: self.stage,
                working: p.working_bytes,
                retained: p.retained_bytes,
                admission_headroom: headroom,
            };
            if s.events.len() < s.events.capacity() {
                s.events.push(event);
            } else {
                s.overflow = true;
            }
        });
    }
}
