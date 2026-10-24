//! Own the original adapter panic and its original payment through last Drop.
//! This does not wrap or replace the payload, or grant native source authority.
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use super::{AdapterFailure, AdapterResult};
use crate::local_execution::UnwindEscrow;

type AdapterOutcome = std::thread::Result<Result<AdapterResult, AdapterFailure>>;

pub(super) struct AdapterExecutionOutcome {
    outcome: Option<AdapterOutcome>,
    escrow: Option<Arc<UnwindEscrow>>,
}
impl AdapterExecutionOutcome {
    pub(super) fn capture(
        escrow: Option<Arc<UnwindEscrow>>,
        run: impl FnOnce() -> Result<AdapterResult, AdapterFailure>,
    ) -> Self {
        let outcome = if escrow.is_some() {
            catch_unwind(AssertUnwindSafe(run))
        } else {
            // Non-local jobs keep the existing Tokio catch path unchanged.
            Ok(run())
        };
        Self {
            outcome: Some(outcome),
            escrow,
        }
    }
    pub(super) fn panicked(&self) -> bool {
        matches!(self.outcome, Some(Err(_)))
    }
    pub(super) fn failed(&self) -> bool {
        !matches!(self.outcome, Some(Ok(Ok(_))))
    }
    pub(super) fn into_result(
        mut self,
        panicked: &mut bool,
    ) -> Result<AdapterResult, AdapterFailure> {
        match self
            .outcome
            .take()
            .expect("actual outcome is consumed once")
        {
            Ok(result) => result,
            Err(payload) => {
                *panicked = true;
                // Exact original Any payload dies before Self's escrow cleanup.
                drop(payload);
                Err(AdapterFailure::new("adapterPanic", "operation"))
            }
        }
    }
}
impl Drop for AdapterExecutionOutcome {
    fn drop(&mut self) {
        // This also covers a timed-out/detached Tokio output, without relying
        // on Tokio's private JoinError/output field destruction order.
        drop(self.outcome.take());
        if let Some(escrow) = self.escrow.take() {
            escrow.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_execution::{
        LocalExecutionHandle, LocalExecutionOwner, LocalExecutionResourceProfile,
    };
    use std::sync::Weak;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio_util::sync::CancellationToken;

    struct Payment {
        account: LocalExecutionHandle,
    }
    impl Drop for Payment {
        fn drop(&mut self) {
            self.account.shrink(1, 8).unwrap();
            self.account.unregister(1).unwrap();
        }
    }
    struct OriginalPayload {
        payment: Weak<Payment>,
        drops: Arc<AtomicUsize>,
    }
    impl Drop for OriginalPayload {
        fn drop(&mut self) {
            assert!(
                self.payment.upgrade().is_some(),
                "same original payment covers payload Drop"
            );
            self.drops.fetch_add(1, Ordering::AcqRel);
        }
    }
    fn actual_outcome() -> (
        LocalExecutionOwner,
        LocalExecutionHandle,
        AdapterExecutionOutcome,
        Arc<AtomicUsize>,
    ) {
        let owner = LocalExecutionOwner::new(
            LocalExecutionResourceProfile::new(8, 1).unwrap(),
            "job-1",
            "worker",
            "epoch",
            CancellationToken::new(),
        );
        let mut account = owner.launch().unwrap();
        let escrow = account.prepare_unwind_escrow();
        account.register(1).unwrap();
        account.grow(1, 8, true).unwrap();
        let payment = Arc::new(Payment {
            account: account.clone(),
        });
        let weak = Arc::downgrade(&payment);
        let drops = Arc::new(AtomicUsize::new(0));
        let payload_drops = drops.clone();
        let retained = account.clone();
        let outcome = AdapterExecutionOutcome::capture(Some(escrow), move || {
            retained.retain_unwind_payment(payment.clone()).unwrap();
            let _callback_owner = payment;
            std::panic::panic_any(OriginalPayload {
                payment: weak,
                drops: payload_drops,
            });
        });
        assert!(
            outcome
                .outcome
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap_err()
                .is::<OriginalPayload>()
        );
        assert_eq!(account.usage().reserved, 8);
        assert_eq!(drops.load(Ordering::Acquire), 0);
        (owner, account, outcome, drops)
    }
    #[test]
    fn original_payload_identity_and_last_drop_precede_original_payment_refund() {
        let (owner, account, outcome, drops) = actual_outcome();
        let mut panicked = false;
        assert_eq!(
            outcome.into_result(&mut panicked).unwrap_err().code,
            "adapterPanic"
        );
        assert!(panicked);
        assert_eq!(drops.load(Ordering::Acquire), 1);
        assert_eq!(account.usage().reserved, 0);
        assert_eq!(account.usage().registrations, 0);
        owner.seal_zero().unwrap();
        owner.close().unwrap();
    }
    #[test]
    fn abandoned_output_still_drops_original_payload_before_escrow() {
        let (owner, account, outcome, drops) = actual_outcome();
        drop(outcome);
        assert_eq!(drops.load(Ordering::Acquire), 1);
        assert_eq!(account.usage().reserved, 0);
        assert_eq!(account.usage().registrations, 0);
        owner.seal_zero().unwrap();
        owner.close().unwrap();
    }

    #[tokio::test]
    async fn actual_tokio_timeout_and_abandoned_blocking_output_keep_payment_through_payload_drop()
    {
        let owner = LocalExecutionOwner::new(
            LocalExecutionResourceProfile::new(8, 1).unwrap(),
            "timed-out-job",
            "worker",
            "epoch",
            CancellationToken::new(),
        );
        let mut account = owner.launch().unwrap();
        let escrow = account.prepare_unwind_escrow();
        account.register(1).unwrap();
        account.grow(1, 8, true).unwrap();
        let payment = Arc::new(Payment {
            account: account.clone(),
        });
        let weak = Arc::downgrade(&payment);
        let drops = Arc::new(AtomicUsize::new(0));
        let payload_drops = drops.clone();
        let retained = account.clone();
        let (ready, started) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::sync_channel(1);
        let mut task = tokio::task::spawn_blocking(move || {
            let outcome = AdapterExecutionOutcome::capture(Some(escrow), move || {
                retained.retain_unwind_payment(payment.clone()).unwrap();
                let _callback_owner = payment;
                ready.send(()).unwrap();
                wait.recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap();
                std::panic::panic_any(OriginalPayload {
                    payment: weak,
                    drops: payload_drops,
                });
            });
            assert!(
                outcome
                    .outcome
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unwrap_err()
                    .is::<OriginalPayload>()
            );
            outcome
        });
        started.await.unwrap();
        assert_eq!(account.usage().reserved, 8);
        assert_eq!(drops.load(Ordering::Acquire), 0);
        // The callback is explicitly gated, so this cannot finish before timeout.
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(1), &mut task)
                .await
                .is_err()
        );
        drop(task); // Actual detached Tokio output, not a synthetic direct Drop.
        release.send(()).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let usage = account.usage();
                if drops.load(Ordering::Acquire) == 1
                    && (usage.reserved, usage.registrations, usage.fault) == (0, 0, false)
                {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await
        .unwrap();
        let usage = account.usage();
        assert_eq!(
            (usage.reserved, usage.registrations, usage.fault),
            (0, 0, false)
        );
        owner.seal_zero().unwrap();
        owner.close().unwrap();
    }
}
