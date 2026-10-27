//! Engine-free, authoritative reservation accounting for one Worker's Queries.
//!
//! The engine calls these methods from its MemoryPool wrapper. There is no
//! second runtime counter for memory: admission, status and cleanup read this
//! same ledger. No ledger lock may call back into the runtime or perform I/O.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::Notify;

use crate::reservation_book::{ReservationBook as Account, ReservationError};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueryMemoryError {
    Capacity,
    Invariant,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct QueryMemoryUsage {
    pub reserved: u64,
    pub peak: u64,
    pub accounts: usize,
    pub registrations: usize,
    pub overcommitted: bool,
    pub fault: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QueryMemoryPeaks {
    pub query: u64,
    pub cohort: u64,
}

impl From<ReservationError> for QueryMemoryError {
    fn from(error: ReservationError) -> Self {
        match error {
            ReservationError::Capacity => Self::Capacity,
            ReservationError::Invariant => Self::Invariant,
        }
    }
}

#[derive(Default)]
struct Ledger {
    limit: Option<u64>,
    reserved: u64,
    peak: u64,
    fault: bool,
    accounts: BTreeMap<String, Account>,
}

#[derive(Default)]
pub struct QueryMemoryLedger {
    ledger: Mutex<Ledger>,
    changed: Notify,
}

#[derive(Clone)]
pub struct QueryMemoryAccount {
    ledger: Arc<QueryMemoryLedger>,
    job: String,
}

impl QueryMemoryLedger {
    fn lock(&self) -> MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap_or_else(|poison| {
            let mut state = poison.into_inner();
            state.fault = true;
            state
        })
    }

    pub fn changed(&self) -> &Notify {
        &self.changed
    }

    pub fn usage(&self) -> QueryMemoryUsage {
        let state = self.lock();
        QueryMemoryUsage {
            reserved: state.reserved,
            peak: state.peak,
            accounts: state.accounts.len(),
            registrations: state.accounts.values().map(|a| a.consumers.len()).sum(),
            overcommitted: state.limit.is_some_and(|limit| state.reserved > limit),
            fault: state.fault,
        }
    }

    /// Only the scheduler's empty-cohort transition may change capacity.
    pub fn activate(&self, limit: Option<u64>) -> Result<(), QueryMemoryError> {
        let mut state = self.lock();
        if state.fault || state.reserved != 0 || !state.accounts.is_empty() {
            state.fault = true;
            return Err(QueryMemoryError::Invariant);
        }
        state.limit = limit;
        state.peak = 0;
        Ok(())
    }

    pub fn open(self: &Arc<Self>, job: &str) -> Result<QueryMemoryAccount, QueryMemoryError> {
        let mut state = self.lock();
        if state.fault || state.accounts.contains_key(job) {
            state.fault = true;
            return Err(QueryMemoryError::Invariant);
        }
        state.accounts.insert(job.into(), Account::default());
        Ok(QueryMemoryAccount {
            ledger: Arc::clone(self),
            job: job.into(),
        })
    }

    pub fn poison(&self) {
        self.lock().fault = true;
        self.changed.notify_one();
    }
}

impl QueryMemoryAccount {
    /// Read-only identity of this original ledger/account, including aliases.
    /// This does not open, clone, reserve or retire an account.
    pub fn is_same_account(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.ledger, &other.ledger) && self.job == other.job
    }

    /// The original scheduler account must still be active for this Job.
    /// A retired handle cannot authenticate a later Query or recreate credit.
    pub fn belongs_to(&self, job_id: &str) -> bool {
        let state = self.ledger.lock();
        self.job == job_id && !state.fault && state.accounts.contains_key(job_id)
    }

    pub fn limit(&self) -> Option<u64> {
        self.ledger.lock().limit
    }

    pub fn poison(&self) {
        self.ledger.poison();
    }

    fn update<T>(
        &self,
        f: impl FnOnce(&mut Ledger, &str) -> Result<T, QueryMemoryError>,
    ) -> Result<T, QueryMemoryError> {
        let (result, notify) = {
            let mut state = self.ledger.lock();
            let was_overcommitted = state.limit.is_some_and(|limit| state.reserved > limit);
            let was_fault = state.fault;
            let result = if state.fault {
                Err(QueryMemoryError::Invariant)
            } else {
                let result = f(&mut state, &self.job);
                if matches!(&result, Err(QueryMemoryError::Invariant)) {
                    state.fault = true;
                }
                result
            };
            let overcommitted = state.limit.is_some_and(|limit| state.reserved > limit);
            (
                result,
                was_overcommitted != overcommitted || was_fault != state.fault,
            )
        };
        // Only admission-relevant transitions wake scheduling. The disabled
        // default does not schedule a runtime wake on each engine reservation.
        if notify {
            self.ledger.changed.notify_one();
        }
        result
    }

    pub fn register(&self, consumer: u64) -> Result<(), QueryMemoryError> {
        self.update(|state, job| {
            state
                .accounts
                .get_mut(job)
                .ok_or(QueryMemoryError::Invariant)?
                .register(consumer)
                .map_err(Into::into)
        })
    }

    pub fn unregister(&self, consumer: u64) -> Result<(), QueryMemoryError> {
        self.update(|state, job| {
            state
                .accounts
                .get_mut(job)
                .ok_or(QueryMemoryError::Invariant)?
                .unregister(consumer)
                .map_err(Into::into)
        })
    }

    /// Infallible engine grow also uses this transaction, without the capacity
    /// check. Integer/lifetime violations preserve the last trustworthy counts.
    pub fn grow(&self, consumer: u64, bytes: u64, fallible: bool) -> Result<(), QueryMemoryError> {
        self.update(|state, job| {
            let account = state
                .accounts
                .get_mut(job)
                .ok_or(QueryMemoryError::Invariant)?;
            // Preserve validation order and Query aggregate capacity semantics:
            // consumer/account arithmetic is checked before capacity refusal.
            let current = account
                .consumers
                .get(&consumer)
                .ok_or(QueryMemoryError::Invariant)?;
            let total = state
                .reserved
                .checked_add(bytes)
                .ok_or(QueryMemoryError::Invariant)?;
            account
                .reserved
                .checked_add(bytes)
                .ok_or(QueryMemoryError::Invariant)?;
            current
                .checked_add(bytes)
                .ok_or(QueryMemoryError::Invariant)?;
            if fallible && bytes > 0 && state.limit.is_some_and(|limit| total > limit) {
                return Err(QueryMemoryError::Capacity);
            }
            // All aggregate checks precede this one book commit; nothing
            // fallible follows it. Query retains its existing overcommit rule.
            account.grow(consumer, bytes, None)?;
            state.reserved = total;
            state.peak = state.peak.max(total);
            Ok(())
        })
    }

    pub fn shrink(&self, consumer: u64, bytes: u64) -> Result<(), QueryMemoryError> {
        self.update(|state, job| {
            let account = state
                .accounts
                .get_mut(job)
                .ok_or(QueryMemoryError::Invariant)?;
            let total = state
                .reserved
                .checked_sub(bytes)
                .ok_or(QueryMemoryError::Invariant)?;
            account.shrink(consumer, bytes)?;
            state.reserved = total;
            Ok(())
        })
    }

    pub fn reserved(&self) -> u64 {
        self.ledger
            .lock()
            .accounts
            .get(&self.job)
            .map_or(0, |account| account.reserved)
    }

    pub fn verify_zero(&self) -> Result<(), QueryMemoryError> {
        self.update(|state, job| {
            let account = state.accounts.get(job).ok_or(QueryMemoryError::Invariant)?;
            if account.reserved != 0 || !account.consumers.is_empty() {
                return Err(QueryMemoryError::Invariant);
            }
            Ok(())
        })
    }

    /// Peak in the same authoritative successful-grow transaction, not RSS.
    pub fn peak(&self) -> Option<u64> {
        let state = self.ledger.ledger.lock().ok()?;
        (!state.fault)
            .then(|| state.accounts.get(&self.job).map(|a| a.peak))
            .flatten()
    }

    /// Retire once after cleanup; stale handles cannot recreate registration.
    pub fn close(&self) -> Result<(), QueryMemoryError> {
        self.close_with_peaks().map(|_| ())
    }
    /// Snapshot the authoritative peaks in the already-required close
    /// transaction, without another diagnostic lock or account scan.
    pub fn close_with_peaks(&self) -> Result<QueryMemoryPeaks, QueryMemoryError> {
        self.update(|state, job| {
            let account = state.accounts.get(job).ok_or(QueryMemoryError::Invariant)?;
            if account.reserved != 0 || !account.consumers.is_empty() {
                return Err(QueryMemoryError::Invariant);
            }
            let peaks = QueryMemoryPeaks {
                query: account.peak,
                cohort: state.peak,
            };
            state.accounts.remove(job);
            Ok(peaks)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn borrowed_identity_distinguishes_jobs_ledgers_and_closed_accounts() {
        let ledger = Arc::new(QueryMemoryLedger::default());
        let other_ledger = Arc::new(QueryMemoryLedger::default());
        let original = ledger.open("original").unwrap();
        let alias = original.clone();
        let other_job = ledger.open("other").unwrap();
        let same_name = other_ledger.open("original").unwrap();
        assert!(original.belongs_to("original"));
        assert!(!original.belongs_to("other"));
        assert!(original.is_same_account(&alias));
        assert!(!original.is_same_account(&other_job));
        assert!(!original.is_same_account(&same_name));
        original.close().unwrap();
        assert!(!alias.belongs_to("original"));
        assert!(original.is_same_account(&alias));
        other_job.close().unwrap();
        same_name.close().unwrap();
    }

    #[test]
    fn close_snapshots_query_and_cohort_peaks_from_the_authoritative_transaction() {
        let ledger = Arc::new(QueryMemoryLedger::default());
        ledger.activate(Some(230)).unwrap();
        let a = ledger.open("a").unwrap();
        let b = ledger.open("b").unwrap();
        a.register(1).unwrap();
        b.register(2).unwrap();
        a.grow(1, 150, true).unwrap();
        b.grow(2, 80, true).unwrap();
        assert_eq!(a.grow(1, 1, true), Err(QueryMemoryError::Capacity));
        a.shrink(1, 150).unwrap();
        a.unregister(1).unwrap();
        assert_eq!(
            a.close_with_peaks().unwrap(),
            QueryMemoryPeaks {
                query: 150,
                cohort: 230
            }
        );
        assert_eq!(a.peak(), None);
        b.shrink(2, 80).unwrap();
        b.unregister(2).unwrap();
        assert_eq!(
            b.close_with_peaks().unwrap(),
            QueryMemoryPeaks {
                query: 80,
                cohort: 230
            }
        );
        assert_eq!(ledger.usage().accounts, 0);
        assert_eq!(ledger.usage().reserved, 0);
        assert_eq!(a.close_with_peaks(), Err(QueryMemoryError::Invariant));
    }

    #[test]
    fn competing_queries_share_one_capacity_and_failed_growth_changes_no_counts() {
        let ledger = Arc::new(QueryMemoryLedger::default());
        ledger.activate(Some(100)).unwrap();
        let accounts = [ledger.open("a").unwrap(), ledger.open("b").unwrap()];
        let gate = Arc::new(std::sync::Barrier::new(2));
        let results = std::thread::scope(|scope| {
            let handles = accounts
                .iter()
                .enumerate()
                .map(|(id, account)| {
                    let gate = Arc::clone(&gate);
                    scope.spawn(move || {
                        account.register(id as u64).unwrap();
                        gate.wait();
                        let result = account.grow(id as u64, 80, true);
                        gate.wait();
                        if result.is_ok() {
                            account.shrink(id as u64, 80).unwrap();
                        }
                        account.unregister(id as u64).unwrap();
                        account.verify_zero().unwrap();
                        account.close().unwrap();
                        result
                    })
                })
                .collect::<Vec<_>>();
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert!(results.contains(&Err(QueryMemoryError::Capacity)));
        assert_eq!(
            ledger.usage(),
            QueryMemoryUsage {
                peak: 80,
                ..Default::default()
            }
        );
        ledger.activate(None).unwrap();
    }

    #[test]
    fn infallible_growth_reports_overcommit_and_shrink_restores_capacity() {
        let ledger = Arc::new(QueryMemoryLedger::default());
        ledger.activate(Some(100)).unwrap();
        let account = ledger.open("a").unwrap();
        account.register(7).unwrap();
        account.grow(7, 150, false).unwrap();
        assert!(ledger.usage().overcommitted);
        assert_eq!(account.grow(7, 1, true), Err(QueryMemoryError::Capacity));
        assert_eq!(account.reserved(), 150);
        assert_eq!(account.peak(), Some(150));
        account.shrink(7, 75).unwrap();
        assert!(!ledger.usage().overcommitted);
        account.grow(7, 25, true).unwrap();
        account.shrink(7, 100).unwrap();
        assert_eq!(account.peak(), Some(150));
        account.unregister(7).unwrap();
        account.close().unwrap();
        assert_eq!(ledger.usage().reserved, 0);
        assert!(!ledger.usage().fault);
        assert_eq!(account.peak(), None);
        ledger.activate(Some(100)).unwrap();
        assert_eq!(ledger.usage().peak, 0);
        let fresh = ledger.open("new").unwrap();
        assert_eq!(fresh.peak(), Some(0));
        fresh.close().unwrap();
    }

    #[test]
    fn registration_leaks_underflow_and_stale_handles_are_fatal_not_capacity_errors() {
        for mode in ["leak", "underflow", "duplicate", "retired"] {
            let ledger = Arc::new(QueryMemoryLedger::default());
            let account = ledger.open("a").unwrap();
            account.register(1).unwrap();
            account.grow(1, 40, true).unwrap();
            let result = match mode {
                "leak" => account.verify_zero(),
                "underflow" => account.shrink(1, 41),
                "duplicate" => account.register(1),
                "retired" => {
                    account.shrink(1, 40).unwrap();
                    account.unregister(1).unwrap();
                    account.close().unwrap();
                    account.register(2)
                }
                _ => unreachable!(),
            };
            assert_eq!(result, Err(QueryMemoryError::Invariant));
            assert!(ledger.usage().fault);
            assert_eq!(
                ledger.usage().reserved,
                if mode == "retired" { 0 } else { 40 }
            );
            assert_eq!(ledger.activate(None), Err(QueryMemoryError::Invariant));
        }
    }
}
