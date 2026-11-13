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
fn actual_instrumented_core_source_refuses_production_rows_without_original_or_io_admission() {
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
    // Inline storage alone cannot make a complete quote. The selected factory
    // independently matches the full source, caller, phases and platform.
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
    // The unit-test artifact deliberately has real injected owners that the
    // production table must NEVER price. Keep exact rejection; the example
    // binary separately invokes this same private factory in production Core.
    let mut different = Vec::new();
    visit_core_source_rows(|actual| {
        let expected = prisena_format_plugin_contract::native_source_layouts::ROWS
            .iter()
            .find(|row| row.family == actual.family && row.role == actual.role);
        if expected != Some(&actual) {
            different.push(actual.role);
        }
    })
    .unwrap();
    different.sort_unstable();
    match tokio::native_current_funding::native_parker_requested_layouts() {
        Ok(_) => {
            assert_eq!(
                different,
                [
                    "execution-authority",
                    "runner-bridge-future",
                    "runner-scope-arc"
                ]
            );
            assert!(matches!(
                selection::select_compiled(),
                Err(selection::SelectionFailure::Layout)
            ));
        }
        Err(bytes::native_funding::Error::ScopeMismatch) => {
            // On this macOS 64-bit source artifact the actual Parker getter
            // rejects parking_lot. Its Mutex-backed Notify changes exactly
            // these three additional Runner controls; reject the complete
            // production source before accepting any of these test rows.
            const { assert!(cfg!(all(target_os = "macos", target_pointer_width = "64"))) };
            assert_eq!(
                different,
                [
                    "execution-authority",
                    "runner-bridge-future",
                    "runner-control-arc",
                    "runner-control-inline",
                    "runner-registry-inline",
                    "runner-scope-arc"
                ]
            );
            assert!(matches!(
                selection::select_compiled(),
                Err(selection::SelectionFailure::Source)
            ));
        }
        Err(error) => panic!("unexpected actual native Parker source error: {error:?}"),
    }
    let missing = match report.require_complete() {
        Err(missing) => missing,
        Ok(_) => panic!("instrumented test source cannot forge a production selection"),
    };
    assert_eq!(missing.build_id(), report.build_id());
    assert_eq!(missing.missing(), report.missing());
    assert!(!missing.missing().is_empty());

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
    // Source qualification itself issues no money, process, task, pair or
    // credential. The same original/global ledgers remain untouched.
}

#[cfg(not(feature = "storage-browser-measurements"))]
#[test]
fn actual_closed_authority_and_core_source_visitors_create_no_owner_and_keep_payer_domains_disjoint()
 {
    use prisena_format_plugin_host::hdfs_reader_startup::ReaderStartupFundingDomain;
    let _serial = TEST_LOCK.blocking_lock();
    let before = crate::retained_ingress_allocator::allocations();
    let census = crate::host::selected_native_reader_startup_census().unwrap();
    let mut host = 0usize;
    let mut child = 0usize;
    let observation =
        prisena_format_plugin_contract::reader_test_observation::binding_working_layouts();
    let mut observation_seen = observation.map(|_| false);
    census.visit_source_parts(|part| {
        assert!(part.ipc_bytes() <= part.requested().size());
        assert!(part.max_simultaneous() > 0);
        match part.funding_domain() {
            ReaderStartupFundingDomain::Runner => {
                host += 1;
                if !part.role().starts_with("host-") {
                    let (index, (_, expected)) = observation
                        .iter()
                        .enumerate()
                        .find(|(_, (role, _))| *role == part.role())
                        .expect("only the exact shared observation helpers lack a Host prefix");
                    assert!(!observation_seen[index], "one original Host working value");
                    assert_eq!(part.requested(), *expected);
                    assert_eq!(part.ipc_bytes(), 0);
                    assert_eq!(part.max_simultaneous(), 1);
                    observation_seen[index] = true;
                }
            }
            ReaderStartupFundingDomain::Process => {
                child += 1;
                assert!(part.role().starts_with("child-"));
            }
        }
        assert!(
            !matches!(
                part.role(),
                "host-authority" | "host-supply" | "capsule" | "format"
            ),
            "already separately paid owners never become another startup price"
        );
    });
    assert!(
        observation_seen
            .iter()
            .all(|seen| *seen == cfg!(feature = "hdfs-reader-test-barriers"))
    );
    let mut core = 0usize;
    let mut scope = false;
    let mut node_ipc = false;
    visit_core_source_rows(|row| {
        core += 1;
        if row.role == "runner-scope-arc" {
            scope = true;
            assert!(row.requested.unwrap().0 > 0);
        }
        if row.role == "settlement-node" {
            node_ipc = true;
            assert_eq!(
                row.ipc_bytes,
                3 * prisena_format_plugin_contract::reader_retirement::RETIREMENT_FRAME_BYTES
            );
        }
    })
    .unwrap();
    assert_eq!(crate::retained_ingress_allocator::allocations(), before);
    assert!(host > 20 && child > 10 && core > 40 && scope && node_ipc);
    assert_eq!(census.spawn_action_count(), 10);
    assert!(census.host_ipc_bytes() <= census.host_rust_bytes());
    assert!(census.child_pregrant_ipc_bytes() <= census.child_pregrant_bytes());
    if !prisena_format_plugin_contract::native_source_layouts::MISSING_SOURCE_FAMILIES.is_empty() {
        assert!(inspect_selected().require_complete().is_err());
    }
}
