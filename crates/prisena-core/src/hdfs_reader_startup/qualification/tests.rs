//! Cross the actual selected inspect/require-complete interface. No fake
//! Authority, successful qualification, source grant, socket or credential.
use super::*;
use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
use crate::hdfs_account::HdfsAggregate;
use crate::hdfs_account::reading::FrozenReadingOperation;
use prisena_format_plugin_contract::hdfs_reader::{Budget, Operation};
use std::time::{Duration, Instant};

#[test]
fn queued_activation_never_refreshes_the_original_intent_deadline() {
    // A bounded request fixture is not an admitted account or qualification.
    let request = Budget {
        operation: Operation::Open,
        live_bytes: 8 * 1024 * 1024,
        kerberos_bytes: 1024 * 1024,
        decoded_dn_bytes: 1024,
        socket_stream_bytes: 4096,
        final_control_stream_bytes: 1024,
        ipc_live_bytes: 1024 * 1024,
        logical_calls_and_segments: 4,
        physical_attempts: 4,
        namenode_channels: 1,
        datanode_attempts: 1,
        queued_operations: 2,
        owned_tasks: 2,
        final_control_calls: 1,
        final_control_attempts: 1,
    };
    let wall = Duration::from_nanos(request.operation.wall_nanos());
    let original = Instant::now() - Duration::from_secs(1);
    let intention = freeze_reading_intent(original, request).unwrap();
    assert_eq!(intention.expires_at(), original + wall);
    let activation_accepted = Instant::now();
    let reading = intention.begin_after_activation().unwrap();
    assert!(reading.started_at() >= activation_accepted);
    assert_eq!(reading.deadline(), original + wall);
    assert!(reading.deadline() < reading.started_at() + wall);
    let expired = Instant::now() - wall - Duration::from_secs(1);
    assert!(matches!(
        freeze_reading_intent(expired, request),
        Err(crate::hdfs_account::BudgetFailure::Deadline)
    ));
}

#[test]
fn actual_selected_missing_owners_refuse_before_original_account_or_io_admission() {
    let _serial = TEST_LOCK.blocking_lock();
    let start = Instant::now();
    let frozen = FrozenReadingOperation::freeze(
        start,
        start + Duration::from_secs(60),
        Budget {
            operation: Operation::Open,
            live_bytes: 8 * 1024 * 1024,
            kerberos_bytes: 1024 * 1024,
            decoded_dn_bytes: 1024,
            socket_stream_bytes: 4096,
            final_control_stream_bytes: 1024,
            ipc_live_bytes: 1024 * 1024,
            logical_calls_and_segments: 4,
            physical_attempts: 4,
            namenode_channels: 1,
            datanode_attempts: 1,
            queued_operations: 2,
            owned_tasks: 2,
            final_control_calls: 1,
            final_control_attempts: 1,
        },
    )
    .unwrap();
    let aggregate = HdfsAggregate::global();
    let original = aggregate.begin_reading_operation(frozen).unwrap();
    let before = original.preparation_account().snapshot();
    let global_before = aggregate.snapshot();

    // Evaluate the same production interface at compile time: inspecting the
    // selected known/missing shapes cannot open a socket, task or credential.
    const REPORT: CensusReport = crate::hdfs_reader_startup::inspect_selected();
    let report = REPORT;
    assert_eq!(report.build_id(), BUILD_ID);
    // Known inline storage cannot be turned into a complete quote by summing
    // these values. The real production Adapter and all backing remain absent.
    assert!(
        report
            .known_layouts()
            .iter()
            .all(|item| item.layout().size() > 0)
    );
    assert!(
        report
            .known_layouts()
            .iter()
            .any(|item| item.storage() == KnownStorage::RunnerContextInline)
    );
    let missing = match report.require_complete() {
        Err(missing) => missing,
        Ok(_) => panic!("incomplete real native source must not qualify"),
    };
    assert_eq!(missing.build_id(), report.build_id());
    assert_eq!(missing.missing(), report.missing());
    for required in [
        Missing::NativeAuthority,
        Missing::AuthPreparation,
        Missing::PrivateSupply,
        Missing::RangeDelivery,
        Missing::ReaderExecutionBridge,
        Missing::PlatformCapacityPolicy,
    ] {
        assert!(missing.missing().contains(&required));
    }

    let after = original.preparation_account().snapshot();
    assert_eq!(after.live, before.live);
    assert_eq!(after.peak, before.peak);
    assert_eq!(after.spent, before.spent);
    assert_eq!(after.assigned, before.assigned);
    assert_eq!(after.admission_closed, before.admission_closed);
    assert_eq!(after.accounting_fault, before.accounting_fault);
    let global_after = aggregate.snapshot();
    assert_eq!(global_after.live, global_before.live);
    assert_eq!(global_after.peak, global_before.peak);
    assert_eq!(global_after.spent, global_before.spent);
    assert!(!global_after.accounting_fault);
    // No Qualification was produced, so no process/task/pair/credential
    // entrance is invoked. The inspecting module has no I/O dependency.
}
