use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

use crate::StorageFailure;

const WAITING: u8 = 0;
const DISPATCHED: u8 = 1;
const WITHDRAWN: u8 = 2;

/// Correlates one Browser dispatch with the first physical attempt it admits.
/// The Browser can withdraw a queued call when its observation is rebound.
#[derive(Clone, Default)]
pub struct CallAdmission(Arc<AtomicU8>);

impl CallAdmission {
    pub fn withdraw_before_dispatch(&self) {
        let _ = self
            .0
            .compare_exchange(WAITING, WITHDRAWN, Ordering::AcqRel, Ordering::Acquire);
    }

    pub fn dispatched(&self) -> bool {
        self.0.load(Ordering::Acquire) == DISPATCHED
    }

    pub(crate) fn checkpoint(&self) -> Result<(), StorageFailure> {
        if self.0.load(Ordering::Acquire) == WITHDRAWN {
            return Err(StorageFailure::Canceled);
        }
        Ok(())
    }

    pub(crate) fn dispatch(&self) -> Result<(), StorageFailure> {
        if self
            .0
            .compare_exchange(WAITING, DISPATCHED, Ordering::AcqRel, Ordering::Acquire)
            == Err(WITHDRAWN)
        {
            return Err(StorageFailure::Canceled);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn withdrawing_an_observation_only_spares_an_admitted_attempt() {
        let queued = CallAdmission::default();
        queued.withdraw_before_dispatch();
        assert_eq!(queued.dispatch(), Err(StorageFailure::Canceled));
        assert!(!queued.dispatched());

        let in_flight = CallAdmission::default();
        in_flight.dispatch().unwrap();
        in_flight.withdraw_before_dispatch();
        assert!(in_flight.dispatched());
        assert_eq!(in_flight.checkpoint(), Ok(()));
    }
}
