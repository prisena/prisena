//! The checked per-consumer book shared by Query and optional local accounts.
//! Owners supply locking, aggregate admission, lifetime and fault policy.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReservationError {
    Capacity,
    Invariant,
}

#[derive(Default)]
pub(crate) struct ReservationBook {
    pub(crate) consumers: BTreeMap<u64, u64>,
    pub(crate) reserved: u64,
    pub(crate) peak: u64,
}

impl ReservationBook {
    pub(crate) fn register(&mut self, consumer: u64) -> Result<(), ReservationError> {
        if self.consumers.contains_key(&consumer) {
            return Err(ReservationError::Invariant);
        }
        self.consumers.insert(consumer, 0);
        Ok(())
    }
    pub(crate) fn unregister(&mut self, consumer: u64) -> Result<(), ReservationError> {
        if self.consumers.get(&consumer) != Some(&0) {
            return Err(ReservationError::Invariant);
        }
        self.consumers.remove(&consumer);
        Ok(())
    }
    pub(crate) fn grow(
        &mut self,
        consumer: u64,
        bytes: u64,
        limit: Option<u64>,
    ) -> Result<(), ReservationError> {
        let current = self
            .consumers
            .get_mut(&consumer)
            .ok_or(ReservationError::Invariant)?;
        let reserved = self
            .reserved
            .checked_add(bytes)
            .ok_or(ReservationError::Invariant)?;
        let consumer_total = current
            .checked_add(bytes)
            .ok_or(ReservationError::Invariant)?;
        if bytes > 0 && limit.is_some_and(|limit| reserved > limit) {
            return Err(ReservationError::Capacity);
        }
        *current = consumer_total;
        self.reserved = reserved;
        self.peak = self.peak.max(reserved);
        Ok(())
    }
    pub(crate) fn shrink(&mut self, consumer: u64, bytes: u64) -> Result<(), ReservationError> {
        let current = self
            .consumers
            .get_mut(&consumer)
            .ok_or(ReservationError::Invariant)?;
        let reserved = self
            .reserved
            .checked_sub(bytes)
            .ok_or(ReservationError::Invariant)?;
        let consumer_total = current
            .checked_sub(bytes)
            .ok_or(ReservationError::Invariant)?;
        *current = consumer_total;
        self.reserved = reserved;
        Ok(())
    }
}
