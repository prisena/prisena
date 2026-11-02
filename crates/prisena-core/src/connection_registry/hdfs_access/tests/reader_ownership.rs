//! Fictitious in-memory KDC only. Proves actual service output/payment moves and
//! retained Host capsule overlap; it runs no Reader, native sheet or network.
use super::*;
use crate::hdfs_account::reading::FrozenReadingOperation;
use crate::hdfs_reader_export::{HostCapsuleEnvelope, HostMember, encode_reserved};
use prisena_format_plugin_contract::hdfs_reader::{
    Bootstrap, BootstrapSpec, Budget, Correlation, Endpoint, EndpointRole,
    MAX_BOOTSTRAP_FRAME_BYTES, Operation, service_binding_fingerprint,
};
use prisena_format_plugin_contract::hdfs_reader_supply::Expected;
use prisena_hdfs_auth::reader_supply::Identity;

fn budget() -> Budget {
    Budget {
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
    }
}
fn correlation() -> Correlation {
    Correlation {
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
    }
}
fn require_owned<T: Send + 'static>(value: T) -> T {
    value
}

#[test]
fn reader_delivery_moves_paid_services_and_capsule_without_copying_keys_or_double_charging() {
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = TEST_LOCK.lock().await;
        let mut fixture = Fixture::new();
        let start = Instant::now();
        let reading = ledger::HdfsAggregate::global()
            .begin_reading_operation(
                FrozenReadingOperation::freeze(start, start + Duration::from_secs(60), budget())
                    .unwrap(),
            )
            .unwrap();
        let account = reading.preparation_account().clone();
        let startup = reading
            .reserve_reader_startup(correlation(), 4096, 1024, 1, 1)
            .unwrap();
        let before_envelope = account.snapshot().live;
        let envelope = HostCapsuleEnvelope::reserve(&reading, &startup, 64 * 1024).unwrap();
        let envelope_charge =
            account.snapshot().live.kerberos_bytes - before_envelope.kerberos_bytes;
        // Match the existing public begin/preparation entrance: its registry
        // query admits the current Binding's budget table before reservation.
        assert!(
            fixture
                .authority
                .hdfs_kdc_budget(
                    "alice",
                    "revision.alice",
                    HdfsAcquisitionKind::ForegroundDirect,
                )
                .unwrap()
                .refusal
                .is_none()
        );
        let mut operation = fixture
            .authority
            .reserve_hdfs_operation_until(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ForegroundDirect,
                account.clone(),
                start + Duration::from_secs(15),
            )
            .unwrap();
        operation.close_account_on_drain = false;
        let config_payment = account.reserve_kerberos_owned(256 * 1024).unwrap();
        let config = operation.config.clone();
        let io = peer::Peer::new("alice");
        let services = operation.acquire_services(&config, &io).await.unwrap();
        let credential = services.credential(0).unwrap();
        let pointers = (
            credential.service_parts().ticket.as_ptr() as usize,
            credential.service_parts().session_key.as_ptr() as usize,
        );
        let before_move = account.snapshot().live;
        let owned = require_owned(services.into_owned());
        assert_eq!(account.snapshot().live, before_move);
        drop(config);
        drop(config_payment);
        let credential = owned.credential(0).unwrap();
        assert_eq!(
            credential.service_parts().ticket.as_ptr() as usize,
            pointers.0
        );
        assert_eq!(
            credential.service_parts().session_key.as_ptr() as usize,
            pointers.1
        );
        assert_eq!(owned.len(), 1);
        assert!(owned.credential(1).is_none());
        let config = operation.config.config(); // the real native config owner remains live
        let numeric = operation.numeric_nn;
        let endpoints = [Endpoint {
            role: EndpointRole::NameNode,
            ordinal: 0,
            address: numeric,
            service_binding: service_binding_fingerprint(
                EndpointRole::NameNode,
                numeric,
                config.namenode().principal().as_str(),
            )
            .unwrap(),
        }];
        let spec = BootstrapSpec {
            correlation: correlation(),
            operation_deadline_ns: 60_000_000_000,
            generation_deadline_ns: 60_000_000_000,
            budget: budget(),
            endpoints: &endpoints,
        };
        let mut bootstrap_frame = [0; MAX_BOOTSTRAP_FRAME_BYTES];
        let bootstrap = Bootstrap::decode(spec.encode(&mut bootstrap_frame).unwrap(), 1).unwrap();
        let expected = Expected {
            bootstrap: &bootstrap,
            supply_nonce: [13; 32],
            local_deadline_ns: 60_000_000_000,
            minimum_issuer_endtime: peer::NOW as i64 + 1,
        };
        let reservation = envelope.bind(expected).unwrap();
        let parts = credential.service_parts();
        let client = Identity {
            canonical: config.client_principal().as_str(),
            principal: parts.client,
        };
        let members = [HostMember {
            credential,
            service: Identity {
                canonical: config.namenode().principal().as_str(),
                principal: parts.service,
            },
        }];
        let before_encoding = account.snapshot().live;
        let kdc_calls = io.calls.load(Ordering::SeqCst);
        let capsule = encode_reserved(
            &account,
            reservation,
            expected,
            client,
            &members,
            1,
            CheckedTime::new(peer::NOW as i64, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(
            account.snapshot().live,
            before_encoding,
            "capsule moves its original envelope payment"
        );
        assert_eq!(
            io.calls.load(Ordering::SeqCst),
            kdc_calls,
            "owning handoff performs no acquisition"
        );
        assert_eq!(fixture.vault.reads.load(Ordering::SeqCst), 1);
        assert!(!capsule.as_bytes().is_empty());
        assert!(
            account.snapshot().live.kerberos_bytes > envelope_charge,
            "issued service outputs and native config remain paid beside the encoded capsule"
        );
        // Simulated send lifetime ends here. This test claims no physical send.
        drop(capsule);
        assert_eq!(
            account.snapshot().live.kerberos_bytes,
            before_encoding.kerberos_bytes - envelope_charge
        );
        assert!(
            owned.credential(0).is_some(),
            "capsule retirement does not destroy original services"
        );
        drop(owned);
        let drain = operation.drain().await;
        assert!(drain.vault_owner_retired);
        drop(operation);
        drop(startup);
        drop(reading);
        assert_retired(&account);
    })
    .unwrap();
}
