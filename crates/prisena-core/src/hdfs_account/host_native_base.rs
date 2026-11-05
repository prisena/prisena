//! Ledger-owned adapters for the actual native Host base keeper. These move
//! genuine original loans; they issue no Source, Job or release acknowledgement.
use super::*;
use prisena_format_plugin_host::{NativeHostBaseLoan, NativeHostBasePayer, WorkerConnectionError};
use std::{
    alloc::Layout,
    any::Any,
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) enum OriginalHostBasePayer<'a> {
    Source(&'a RootAccount),
    Operation(&'a OperationAccount),
}
enum OriginalLoan {
    Source(RootReservation),
    Operation(Permit),
}
pub(crate) struct OriginalHostBaseLoan {
    loan: Option<OriginalLoan>,
    unresolved: AtomicBool,
}
impl NativeHostBaseLoan for OriginalHostBaseLoan {
    fn poison_original(&self) {
        self.unresolved.store(true, Ordering::Release);
        match self.loan.as_ref().expect("actual original Host base loan") {
            OriginalLoan::Source(payment) => {
                let mut aggregate = lock(&payment.root.0.aggregate.state);
                let mut root = lock(&payment.root.0.state);
                aggregate.fault = true;
                root.fault = true;
            }
            OriginalLoan::Operation(payment) => {
                let mut aggregate = lock(&payment.operation.0.aggregate.state);
                let mut operation = lock(&payment.operation.0.state);
                aggregate.fault = true;
                operation.fault = true;
            }
        }
    }
}
impl Drop for OriginalHostBaseLoan {
    fn drop(&mut self) {
        if self.unresolved.load(Ordering::Acquire) {
            // No real physical-free proof arrived. Retain the exact original
            // debit even when the framework destroys its failed keeper shell.
            std::mem::forget(self.loan.take());
        }
    }
}
impl NativeHostBasePayer for OriginalHostBasePayer<'_> {
    type Loan = OriginalHostBaseLoan;
    fn check_current(&self) -> Result<(), WorkerConnectionError> {
        match self {
            Self::Source(original) => {
                let aggregate = lock(&original.0.aggregate.state);
                let root = lock(&original.0.state);
                if aggregate.fault || root.fault {
                    return Err(WorkerConnectionError::ProtocolFailure);
                }
                Ok(())
            }
            Self::Operation(original) => original
                .checkpoint()
                .map_err(|_| WorkerConnectionError::InvalidRequest),
        }
    }
    fn matches(&self, loan: &dyn Any) -> bool {
        let Some(loan) = loan.downcast_ref::<OriginalHostBaseLoan>() else {
            return false;
        };
        match (self, loan.loan.as_ref()) {
            (Self::Source(original), Some(OriginalLoan::Source(payment))) => {
                payment.belongs_to(original)
            }
            (Self::Operation(original), Some(OriginalLoan::Operation(payment))) => {
                payment.belongs_to(original)
            }
            _ => false,
        }
    }
    fn reserve(&self, requested: Layout) -> Result<Self::Loan, WorkerConnectionError> {
        self.check_current()?;
        if requested.size() == 0 {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let loan = match self {
            Self::Source(original) => OriginalLoan::Source(
                original
                    .reserve_owned(requested.size())
                    .map_err(|_| WorkerConnectionError::CapacityExceeded)?,
            ),
            Self::Operation(original) => OriginalLoan::Operation(
                original
                    .reserve_owned(requested.size())
                    .map_err(|_| WorkerConnectionError::CapacityExceeded)?,
            ),
        };
        Ok(OriginalHostBaseLoan {
            loan: Some(loan),
            unresolved: AtomicBool::new(false),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
    #[test]
    fn original_native_base_loans_match_only_their_actual_original_payer() {
        let _serial = TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let parent = aggregate.snapshot().live;
        let a = aggregate.begin_root().unwrap();
        let b = aggregate.begin_root().unwrap();
        let original = OriginalHostBasePayer::Source(&a);
        let foreign = OriginalHostBasePayer::Source(&b);
        let baseline = a.retained();
        // Pure original-loan fixture: no native connection body or physical
        // retirement proof is constructed by this accounting-only test.
        let loan = original.reserve(Layout::new::<[u8; 1024]>()).unwrap();
        assert!(original.matches(&loan));
        assert!(!foreign.matches(&loan));
        assert!(!original.matches(&1024usize));
        assert!(a.retained().bytes > baseline.bytes);
        drop(loan);
        assert_eq!(a.retained(), baseline);
        drop((a, b));
        assert_eq!(aggregate.snapshot().live, parent);
    }
    #[test]
    fn physically_retired_original_loan_does_not_require_live_admission() {
        let _serial = TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let parent = aggregate.snapshot().live;
        let original = aggregate
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let baseline = original.snapshot().live;
        let payer = OriginalHostBasePayer::Operation(&original);
        let loan = payer.reserve(Layout::new::<[u8; 1024]>()).unwrap();
        assert!(payer.matches(&loan));
        original.close_admission();
        assert!(payer.check_current().is_err());
        // Accounting-only stand-in for the genuine keeper's later physical
        // destruction; no live check may obstruct return of its actual loan.
        drop(loan);
        assert_eq!(original.snapshot().live, baseline);
        drop(original);
        assert_eq!(aggregate.snapshot().live, parent);
    }
    #[test]
    fn unknown_native_base_loan_keeps_its_real_original_debit() {
        const MODE: &str = "PRISENA_ORIGINAL_HOST_BASE_LOSS";
        if std::env::var_os(MODE).is_some() {
            let _serial = TEST_LOCK.blocking_lock();
            let aggregate = HdfsAggregate::global();
            let original = aggregate
                .begin_host_operation(Instant::now() + Duration::from_secs(15))
                .unwrap();
            let payer = OriginalHostBasePayer::Operation(&original);
            let loan = payer.reserve(Layout::new::<[u8; 1024]>()).unwrap();
            let held = original.snapshot().live;
            loan.poison_original();
            assert!(payer.check_current().is_err());
            drop(loan);
            assert_eq!(original.snapshot().live, held);
            assert!(original.snapshot().accounting_fault);
            assert!(aggregate.snapshot().accounting_fault);
            return;
        }
        let mut child=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","hdfs_account::host_native_base::tests::unknown_native_base_loan_keeps_its_real_original_debit","--test-threads=1"])
            .env(MODE,"1").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "isolated original native-base debt case");
                break;
            }
            if Instant::now() >= until {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("native-base debt subprocess timed out");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
