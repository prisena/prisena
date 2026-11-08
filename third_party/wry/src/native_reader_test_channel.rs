//! One actual existing Channel counter and fixed native phase gate. This code
//! allocates no queue, task, counter alias backing or money. Source callers
//! still owe complete same-original capture adoption before native use.
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const SHIFT: usize = usize::BITS as usize - 3;
const ACTIVE: usize = (1usize << SHIFT) - 1;
const ORDINARY: usize = 0;
const PENDING: usize = 1;
const EMITTING: usize = 2;
const DELIVERED: usize = 3;
const REFUSED: usize = 4;
const UNKNOWN: usize = 5;
const JS_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
fn mode(state: usize) -> usize {
    state >> SHIFT
}
fn state(mode: usize, active: usize) -> usize {
    (mode << SHIFT) | active
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReaderTestCounterError {
    Closed,
    Capacity,
    Invariant,
}

/// Constructed inline at the actual ordinary Channel counter source. The
/// selected source must price its actual Arc header/full Layout at adoption.
/// No Arc/Weak/raw ownership escapes from the private Channel owner.
pub struct ReaderTestChannelCounter {
    index: AtomicUsize,
    gate: AtomicUsize,
}
impl ReaderTestChannelCounter {
    pub fn ordinary() -> Self {
        Self {
            index: AtomicUsize::new(0),
            gate: AtomicUsize::new(state(ORDINARY, 0)),
        }
    }
    pub fn current(&self) -> usize {
        self.index.load(Ordering::Acquire)
    }
    /// Acquire BEFORE `IpcResponse::body` can allocate a String/Vec. Ordinary
    /// sends may coexist; native pause is an exclusive zero-active transition.
    pub fn begin_ordinary(&self) -> Result<ReaderTestOrdinarySend<'_>, ReaderTestCounterError> {
        self.gate
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                if !matches!(mode(value), ORDINARY | DELIVERED | REFUSED) {
                    return None;
                }
                let active = (value & ACTIVE).checked_add(1).filter(|n| *n <= ACTIVE)?;
                Some(state(mode(value), active))
            })
            .map_err(|_| ReaderTestCounterError::Closed)?;
        Ok(ReaderTestOrdinarySend {
            counter: self,
            committed: false,
        })
    }
    /// Pause exactly one named event on the same counter, only while every
    /// ordinary send has left the gate. A refusal mutates no index or phase.
    ///
    /// # Safety
    /// Actual selected Channel source has already acquired its genuine original
    /// adoption/capture loans and reserved all controlled native constructors.
    /// This counter is that Channel's actual one; the index is not wire money.
    pub unsafe fn pause_native(
        self: &Arc<Self>,
    ) -> Result<ReaderTestIndexLease, ReaderTestCounterError> {
        let index = self.current();
        if u64::try_from(index).map_or(true, |n| n >= JS_SAFE_INTEGER) {
            return Err(ReaderTestCounterError::Capacity);
        }
        // Every later named phase uses the same original counter and gate.
        // Unknown/emitting/pending states never reopen or roll back an index.
        self.gate.fetch_update(Ordering::AcqRel,Ordering::Acquire,|old|{
            (matches!(mode(old),ORDINARY|DELIVERED|REFUSED)&&(old&ACTIVE)==0)
                .then_some(state(PENDING,0))
        }).map_err(|_|ReaderTestCounterError::Closed)?;
        // A sender might have completed between the first observation and CAS.
        // The exclusive transition freezes the actual value used by the script.
        let index = self.current();
        if u64::try_from(index).map_or(true, |n| n >= JS_SAFE_INTEGER) {
            self.gate.store(state(REFUSED, 0), Ordering::Release);
            return Err(ReaderTestCounterError::Capacity);
        }
        Ok(ReaderTestIndexLease {
            counter: Arc::clone(self),
            index,
            finished: false,
        })
    }
}
pub struct ReaderTestOrdinarySend<'a> {
    counter: &'a ReaderTestChannelCounter,
    committed: bool,
}
impl ReaderTestOrdinarySend<'_> {
    pub fn commit_index(&mut self) -> Result<usize, ReaderTestCounterError> {
        if self.committed {
            return Err(ReaderTestCounterError::Invariant);
        }
        let index = self
            .counter
            .index
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
            .map_err(|_| ReaderTestCounterError::Capacity)?;
        self.committed = true;
        Ok(index)
    }
}
impl Drop for ReaderTestOrdinarySend<'_> {
    fn drop(&mut self) {
        if self
            .counter
            .gate
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                (value & ACTIVE)
                    .checked_sub(1)
                    .map(|active| state(mode(value), active))
            })
            .is_err()
        {
            self.counter
                .gate
                .store(state(UNKNOWN, 0), Ordering::Release);
        }
    }
}

/// Owns only an alias of the actual preexisting counter. Its adoption loan
/// must outlive this alias and the actual final Arc backing free. No Weak/raw
/// Arc getter, new counter or account is exposed.
pub struct ReaderTestIndexLease {
    counter: Arc<ReaderTestChannelCounter>,
    index: usize,
    finished: bool,
}
impl ReaderTestIndexLease {
    pub fn index(&self) -> usize {
        self.index
    }
    pub fn refuse_before_eval(&mut self) -> Result<(), ReaderTestCounterError> {
        self.counter
            .gate
            .compare_exchange(
                state(PENDING, 0),
                state(REFUSED, 0),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| ReaderTestCounterError::Invariant)?;
        self.finished = true;
        Ok(())
    }
    /// Only UI perform calls this after native scope validation and after the
    /// exact paid script/CFString exists, immediately before actual WK eval.
    pub fn commit_for_eval(&mut self) -> Result<ReaderTestEvalCommit<'_>, ReaderTestCounterError> {
        self.counter
            .gate
            .compare_exchange(
                state(PENDING, 0),
                state(EMITTING, 0),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| ReaderTestCounterError::Invariant)?;
        let next = self
            .index
            .checked_add(1)
            .ok_or(ReaderTestCounterError::Capacity)?;
        if self
            .counter
            .index
            .compare_exchange(self.index, next, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            self.counter
                .gate
                .store(state(UNKNOWN, 0), Ordering::Release);
            self.finished = true;
            return Err(ReaderTestCounterError::Invariant);
        }
        Ok(ReaderTestEvalCommit {
            lease: self,
            complete: false,
        })
    }
}
impl Drop for ReaderTestIndexLease {
    fn drop(&mut self) {
        if !self.finished {
            // Only a still-pending lease can be a known pre-eval refusal.
            // A committed/unknown index is never rolled back or reissued.
            if self.refuse_before_eval().is_err() {
                self.counter
                    .gate
                    .store(state(UNKNOWN, 0), Ordering::Release);
            }
        }
    }
}
pub struct ReaderTestEvalCommit<'a> {
    lease: &'a mut ReaderTestIndexLease,
    complete: bool,
}
impl ReaderTestEvalCommit<'_> {
    pub fn complete(mut self) {
        self.lease
            .counter
            .gate
            .store(state(DELIVERED, 0), Ordering::Release);
        self.lease.finished = true;
        self.complete = true;
    }
}
impl Drop for ReaderTestEvalCommit<'_> {
    fn drop(&mut self) {
        if !self.complete {
            self.lease
                .counter
                .gate
                .store(state(UNKNOWN, 0), Ordering::Release);
            self.lease.finished = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pending_blocks_every_alias_and_known_refusal_leaves_no_index_gap() {
        let counter = Arc::new(ReaderTestChannelCounter::ordinary());
        let alias = Arc::clone(&counter);
        let mut pause = unsafe { counter.pause_native() }.unwrap();
        assert!(alias.begin_ordinary().is_err());
        assert_eq!(counter.current(), 0);
        pause.refuse_before_eval().unwrap();
        let mut ordinary = alias.begin_ordinary().unwrap();
        assert_eq!(ordinary.commit_index(), Ok(0));
        drop(ordinary);
        assert_eq!(counter.current(), 1); // end index 1 closes after message 0
    }
    #[test]
    fn actual_eval_commit_keeps_all_senders_paused_until_eval_finishes() {
        let counter = Arc::new(ReaderTestChannelCounter::ordinary());
        let mut pause = unsafe { counter.pause_native() }.unwrap();
        assert_eq!(pause.index(), 0);
        let commit = pause.commit_for_eval().unwrap();
        assert!(counter.begin_ordinary().is_err());
        commit.complete();
        let mut next = counter.begin_ordinary().unwrap();
        assert_eq!(next.commit_index(), Ok(1));
        assert_eq!(counter.current(), 2);
    }
    #[test]
    fn unknown_after_cas_does_not_rollback_or_claim_a_clean_end() {
        let counter = Arc::new(ReaderTestChannelCounter::ordinary());
        let mut pause = unsafe { counter.pause_native() }.unwrap();
        drop(pause.commit_for_eval().unwrap());
        assert_eq!(counter.current(), 1);
        assert!(counter.begin_ordinary().is_err());
        assert!(pause.refuse_before_eval().is_err());
        assert_eq!(counter.current(), 1);
    }
    #[test]
    fn active_ordinary_send_refuses_native_transition_without_mutation() {
        let counter = Arc::new(ReaderTestChannelCounter::ordinary());
        let mut ordinary = counter.begin_ordinary().unwrap();
        assert!(unsafe { counter.pause_native() }.is_err());
        assert_eq!(ordinary.commit_index(), Ok(0));
        drop(ordinary);
        let pause = unsafe { counter.pause_native() }.unwrap();
        assert_eq!(pause.index(), 1);
    }
    #[test]
    fn repeated_paid_native_phases_reuse_only_the_next_actual_index(){
        let counter=Arc::new(ReaderTestChannelCounter::ordinary());
        for index in 0..3{
            let mut phase=unsafe{counter.pause_native()}.unwrap();assert_eq!(phase.index(),index);assert!(counter.begin_ordinary().is_err());
            phase.commit_for_eval().unwrap().complete();drop(phase);assert_eq!(counter.current(),index+1);
        }
        let mut known=unsafe{counter.pause_native()}.unwrap();assert_eq!(known.index(),3);known.refuse_before_eval().unwrap();drop(known);
        let mut same=unsafe{counter.pause_native()}.unwrap();assert_eq!(same.index(),3);let unknown=same.commit_for_eval().unwrap();drop(unknown);drop(same);
        assert_eq!(counter.current(),4);assert!(unsafe{counter.pause_native()}.is_err());assert!(counter.begin_ordinary().is_err());
    }

}
