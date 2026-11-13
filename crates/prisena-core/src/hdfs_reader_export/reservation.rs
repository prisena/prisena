//! Original Host capsule envelope, before any private delivery. This owns one
//! actual crypto+IPC Permit; binding and encoding only MOVE that payment.
use super::{Failure, HostCapsule};
use crate::hdfs_account::reading::{ReaderStartupDebit, ReadingOperationAccount};
use crate::hdfs_account::{OperationAccount, Permit};
use prisena_format_plugin_contract::hdfs_reader::{Budget, Correlation};
use prisena_format_plugin_contract::hdfs_reader_supply::{Expected, MAX_CAPSULE_BYTES};

/// The native source-derived plan prepays its possible Host capsule overlap
/// before startup/acquisition. A descriptive amount or unrelated Permit cannot
/// create this owner. It is not credentials, source authority or a Reader loan.
pub struct HostCapsuleEnvelope {
    correlation: Correlation,
    requested_reader_budget: Budget,
    maximum_frame_bytes: usize,
    payment: Permit,
}
impl HostCapsuleEnvelope {
    /// Actual same-constructor envelope/wrapper quote; descriptive only, never
    /// an original permit, capsule constructor or a source qualification.
    pub fn requested_live_bytes(maximum_frame_bytes: usize) -> Result<usize, Failure> {
        if !(4..=MAX_CAPSULE_BYTES).contains(&maximum_frame_bytes) {
            return Err(Failure::Funding);
        }
        maximum_frame_bytes
            .checked_add(std::mem::size_of::<HostCapsule>())
            .and_then(|n| n.checked_add(std::mem::size_of::<Self>()))
            .and_then(|n| n.checked_add(std::mem::size_of::<HostCapsuleReservation>()))
            .ok_or(Failure::Funding)
    }

    pub fn reserve(
        original: &ReadingOperationAccount,
        startup: &ReaderStartupDebit,
        maximum_frame_bytes: usize,
    ) -> Result<Self, Failure> {
        let correlation = *startup.correlation();
        if !startup.matches(original.preparation_account(), &correlation) {
            return Err(Failure::Identity);
        }
        if !(4..=MAX_CAPSULE_BYTES).contains(&maximum_frame_bytes) {
            return Err(Failure::Funding);
        }
        let quote = Self::requested_live_bytes(maximum_frame_bytes)?;
        let payment = original
            .preparation_account()
            .reserve_kerberos_ipc_owned(quote)
            .map_err(|_| Failure::Funding)?;
        Ok(Self {
            correlation,
            requested_reader_budget: original.frozen().requested_reader_budget(),
            maximum_frame_bytes,
            payment,
        })
    }

    /// Bind the one post-confined Start exchange, without minting or recharging
    /// storage. Native source/current authority still precedes actual encoding.
    pub fn bind(self, expected: Expected<'_>) -> Result<HostCapsuleReservation, Failure> {
        if self.correlation != *expected.bootstrap.correlation()
            || self.requested_reader_budget != expected.bootstrap.budget()
            || expected.supply_nonce == [0; 32]
            || expected.local_deadline_ns == 0
            || expected.local_deadline_ns > expected.bootstrap.operation_deadline_ns()
            || expected.local_deadline_ns > expected.bootstrap.generation_deadline_ns()
            || expected.minimum_issuer_endtime <= 0
        {
            return Err(Failure::Identity);
        }
        Ok(HostCapsuleReservation {
            bootstrap_digest: expected.bootstrap.digest(),
            supply_nonce: expected.supply_nonce,
            local_deadline_ns: expected.local_deadline_ns,
            minimum_issuer_endtime: expected.minimum_issuer_endtime,
            envelope: self,
        })
    }
}

/// A single-use exact original binding. No Clone, arbitrary-Permit constructor,
/// independent number-to-credit conversion or public refund operation exists.
pub struct HostCapsuleReservation {
    bootstrap_digest: [u8; 32],
    supply_nonce: [u8; 32],
    local_deadline_ns: u64,
    minimum_issuer_endtime: i64,
    envelope: HostCapsuleEnvelope,
}
impl HostCapsuleReservation {
    pub(super) fn into_payment(
        self,
        original: &OperationAccount,
        expected: Expected<'_>,
        frame_bytes: usize,
        complete_backing_bytes: usize,
    ) -> Result<Permit, Failure> {
        if !self.envelope.payment.belongs_to(original)
            || self.envelope.correlation != *expected.bootstrap.correlation()
            || self.envelope.requested_reader_budget != expected.bootstrap.budget()
            || self.bootstrap_digest != expected.bootstrap.digest()
            || self.supply_nonce != expected.supply_nonce
            || self.local_deadline_ns != expected.local_deadline_ns
            || self.minimum_issuer_endtime != expected.minimum_issuer_endtime
        {
            return Err(Failure::Identity);
        }
        let actual = self.envelope.payment.claim();
        if frame_bytes > self.envelope.maximum_frame_bytes
            || complete_backing_bytes
                < std::mem::size_of::<HostCapsule>()
                    .checked_add(frame_bytes)
                    .ok_or(Failure::Funding)?
            || actual.bytes < complete_backing_bytes
            || actual.kerberos_bytes < complete_backing_bytes
            || actual.ipc_bytes < complete_backing_bytes
        {
            return Err(Failure::Funding);
        }
        original.checkpoint().map_err(|_| Failure::Funding)?;
        Ok(self.envelope.payment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdfs_account::{HdfsAggregate, reading::FrozenReadingOperation};
    use prisena_format_plugin_contract::hdfs_reader::{
        Bootstrap, BootstrapSpec, Endpoint, EndpointRole, MAX_BOOTSTRAP_FRAME_BYTES, Operation,
    };
    use std::time::{Duration, Instant};

    fn setup() -> (ReadingOperationAccount, ReaderStartupDebit, Bootstrap) {
        let budget = Budget {
            operation: Operation::Open,
            live_bytes: 64 * 1024 * 1024,
            kerberos_bytes: 14 * 1024 * 1024,
            ipc_live_bytes: 8 * 1024 * 1024,
            decoded_dn_bytes: 1024,
            socket_stream_bytes: 4096,
            final_control_stream_bytes: 1024,
            logical_calls_and_segments: 4,
            physical_attempts: 4,
            namenode_channels: 1,
            datanode_attempts: 1,
            queued_operations: 2,
            owned_tasks: 2,
            final_control_calls: 1,
            final_control_attempts: 1,
        };
        let correlation = Correlation {
            launch_nonce: [1; 32],
            reader_epoch: [2; 32],
            format_worker_epoch: [3; 32],
            format_worker_readiness: [4; 32],
            job: [5; 32],
            connection: [6; 32],
            binding: [7; 32],
            source: [8; 32],
            source_readiness: [9; 32],
            witness_fingerprint: [10; 32],
            credential_generation: [11; 32],
            funding_partition: [12; 32],
            connection_revision: 1,
        };
        let start = Instant::now();
        let reading = HdfsAggregate::global()
            .begin_reading_operation(
                FrozenReadingOperation::freeze(start, start + Duration::from_secs(60), budget)
                    .unwrap(),
            )
            .unwrap();
        let startup = reading
            .reserve_reader_startup(correlation, 4096, 1024, 1, 1)
            .unwrap();
        let endpoints = [Endpoint {
            role: EndpointRole::NameNode,
            ordinal: 0,
            address: "127.0.0.1:18020".parse().unwrap(),
            service_binding: [1; 32],
        }];
        let spec = BootstrapSpec {
            correlation,
            operation_deadline_ns: 60_000_000_000,
            generation_deadline_ns: 60_000_000_000,
            budget,
            endpoints: &endpoints,
        };
        let mut bytes = [0; MAX_BOOTSTRAP_FRAME_BYTES];
        let bootstrap = Bootstrap::decode(spec.encode(&mut bytes).unwrap(), 1).unwrap();
        (reading, startup, bootstrap)
    }
    fn expected(bootstrap: &Bootstrap) -> Expected<'_> {
        Expected {
            bootstrap,
            supply_nonce: [13; 32],
            local_deadline_ns: 60_000_000_000,
            minimum_issuer_endtime: 100,
        }
    }

    #[test]
    fn capsule_reservation_rejects_foreign_account_nonce_and_one_less_frame_without_repayment() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let (original, startup, bootstrap) = setup();
        let account = original.preparation_account();
        let baseline = account.snapshot().live;
        let (foreign, foreign_startup, _) = setup();
        assert!(matches!(
            HostCapsuleEnvelope::reserve(&original, &foreign_startup, 128),
            Err(Failure::Identity)
        ));
        assert_eq!(account.snapshot().live, baseline);
        for case in 0..3 {
            let request = expected(&bootstrap);
            let envelope = HostCapsuleEnvelope::reserve(&original, &startup, 128).unwrap();
            let reservation = envelope.bind(request).unwrap();
            let mut presented = request;
            if case == 0 {
                presented.supply_nonce = [14; 32];
            }
            let receiver = if case == 1 {
                foreign.preparation_account()
            } else {
                account
            };
            let length = if case == 2 { 129 } else { 128 };
            let result = reservation.into_payment(
                receiver,
                presented,
                length,
                std::mem::size_of::<HostCapsule>() + length,
            );
            assert_eq!(
                result.err(),
                Some(if case == 2 {
                    Failure::Funding
                } else {
                    Failure::Identity
                })
            );
            assert_eq!(
                account.snapshot().live,
                baseline,
                "refusal frees only unused actual envelope"
            );
        }
        let envelope = HostCapsuleEnvelope::reserve(&original, &startup, 128).unwrap();
        let paid = account.snapshot().live;
        let payment = envelope
            .bind(expected(&bootstrap))
            .unwrap()
            .into_payment(
                account,
                expected(&bootstrap),
                128,
                std::mem::size_of::<HostCapsule>() + 128,
            )
            .unwrap();
        assert_eq!(
            account.snapshot().live,
            paid,
            "binding and consumption cannot debit the capsule twice"
        );
        assert!(payment.claim().kerberos_bytes >= 128 + std::mem::size_of::<HostCapsule>());
        assert!(payment.claim().ipc_bytes >= 128 + std::mem::size_of::<HostCapsule>());
        drop(payment);
        assert_eq!(account.snapshot().live, baseline);
    }
}
