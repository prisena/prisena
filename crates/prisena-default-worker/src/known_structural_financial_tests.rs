//! Actual Core aggregate + actual Host root/Origins + independently compiled
//! Worker partition. This finite pair exercises financial construction only.
//! The wire case performs the actual paid 144/PING1/512/PING2 flow; refusal
//! cases verify genuine original custody before any successful native publication.
//! Each case runs in its own child test process because no genuine supervised
//! Worker-process reap exists in this same-process transport fixture. Unknown
//! whole Host debt MUST remain; thread join/drop cannot manufacture credit.
use prisena_core::hdfs_account::{HdfsAggregate, OperationAccount, Permit};
use prisena_core::{HostConnectionControlLoan, HostConnectionControlPayer};
use prisena_format_plugin_contract::{
    connection_control_base::{
        HOST_AGGREGATE_CEILING, StructuralChargeStorage, StructuralRecordStorage,
        StructuralScopeStorage,
    },
    grpc_wire::CallContext,
    lifecycle_test_operation_catalog_v1, managed_operation_protocol_policy_v1,
};
use prisena_format_plugin_host::{
    NativeSameProcessFinancialHostRoot, WorkerConnection, WorkerConnectionConfig,
    WorkerConnectionError,
};
use prisena_format_worker_runtime::{GrpcWorkerRuntime, GrpcWorkerRuntimeConfig};
use std::{
    alloc::Layout,
    collections::BTreeSet,
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

const CHILD_MODE: &str = "PRISENA_KNOWN_FINANCIAL_PAIR_CHILD";
const TEST: &str = "known_structural_financial_tests::core_host_genuine_prior_fee_and_one_attempt_are_source_bound";
fn original(aggregate: &'static HdfsAggregate) -> (OperationAccount, Permit) {
    let original = aggregate
        .begin_host_operation(Instant::now() + Duration::from_secs(10))
        .unwrap();
    // Real original owned control, not an amount passed to the structural
    // payer. It remains alive through its NativeMetadataOwner callback phase.
    let paid = original
        .reserve_owned(Layout::new::<CallContext>().size())
        .unwrap();
    (original, paid)
}
fn selected_worker_parts() -> [usize; 3] {
    let scope = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<StructuralScopeStorage>())
        .unwrap()
        .0
        .pad_to_align();
    let mut lane = scope.size();
    lane += size_of::<StructuralChargeStorage>();
    lane += WorkerConnection::known_h2_inner_control_requested_layouts()
        .unwrap()
        .iter()
        .map(|part| part.layout.size())
        .sum::<usize>();
    for capacity in [4, 8] {
        lane += size_of::<StructuralChargeStorage>();
        lane += WorkerConnection::known_worker_stream_store_requested_layouts(capacity)
            .unwrap()
            .iter()
            .map(|part| part.layout.size())
            .sum::<usize>();
        lane += size_of::<StructuralChargeStorage>();
        lane += WorkerConnection::known_frame_buffer_requested_layouts(capacity)
            .unwrap()
            .iter()
            .map(|part| part.layout.size())
            .sum::<usize>();
        lane += size_of::<StructuralChargeStorage>();
        lane += WorkerConnection::known_send_frame_buffer_requested_layouts(capacity)
            .unwrap()
            .iter()
            .map(|part| part.layout.size())
            .sum::<usize>();
    }
    [
        lane,
        lane,
        size_of::<StructuralRecordStorage>()
            + scope.size()
            + WorkerConnection::known_worker_shared_root_requested_layouts()
                .unwrap()
                .iter()
                .map(|layout| layout.size())
                .sum::<usize>(),
    ]
}

#[test]
fn core_host_genuine_prior_fee_and_one_attempt_are_source_bound() {
    let Ok(mode) = std::env::var(CHILD_MODE) else {
        for mode in [
            "positive",
            "foreign",
            "pressure",
            "wire",
            "wire-foreign",
            "wire-pressure",
            "wire-expired",
            "wire-future",
            "wire-epoch",
            "wire-digest",
            "wire-execution",
            "wire-no-observer",
            "wire-original-expired",
            "wire-truncated",
        ] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
                .env(CHILD_MODE, mode)
                .status()
                .unwrap();
            assert!(status.success(), "isolated true financial pair case {mode}");
        }
        return;
    };
    let aggregate = HdfsAggregate::global();
    let baseline = aggregate.snapshot().live;
    let catalog = lifecycle_test_operation_catalog_v1(&crate::native_platform());
    let (host_control, worker_control) = UnixStream::pair().unwrap();
    let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
    let (host_descriptors, worker_descriptors) = std::os::unix::net::UnixDatagram::pair().unwrap();
    let runtime = GrpcWorkerRuntime::new(
        worker_control,
        worker_bulk,
        GrpcWorkerRuntimeConfig {
            operation_contract: catalog.operation_contract.clone(),
            operation_catalog: catalog.clone(),
            worker_group_id: "test.financial-pair".into(),
            launch_nonce: "1".repeat(64),
            process_epoch: "financial-pair-epoch".into(),
            connection_epoch: 1,
        },
    )
    .unwrap()
    // Only install genuine server-Origin capture. This resolver selects
    // NO Open/source profile and cannot admit an HDFS metadata descriptor.
    .with_descriptor_lane(worker_descriptors);
    let runtime = if mode.starts_with("wire") {
        runtime.with_known_structural_preparation()
    } else {
        runtime.with_native_predecode_profile(|_| None)
    };
    let actor = std::thread::spawn(move || runtime.run());
    let selected_function_ids = catalog
        .operations
        .iter()
        .map(|operation| operation.function_id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let connection = WorkerConnection::connect(
        host_control,
        host_bulk,
        WorkerConnectionConfig {
            expected_worker_pid: Some(std::process::id()),
            operation_contract: catalog.operation_contract.clone(),
            selected_function_ids,
            operation_catalog: catalog,
            launch_nonce: "1".repeat(64),
            process_epoch: "financial-pair-epoch".into(),
            connection_epoch: 1,
            policy: managed_operation_protocol_policy_v1(),
        },
    )
    .unwrap();
    connection.attach_descriptor_lane(host_descriptors);
    if mode.starts_with("wire") && mode != "wire-no-observer" {
        // Actual existing sole observer starts only in proved ordinary phase0,
        // before nativeRoot/Hostfee/scope/original/attempt/FDmetadata delivery.
        connection
            .initialize_ordinary_job_channel_for_financial_test()
            .unwrap();
    }
    // Actual ordinary two-IO/Hello/WatchLane/sourceOrigin capture above; this
    // owner invokes the same native root constructor, never a numeric identity.
    let owner = NativeSameProcessFinancialHostRoot::new(connection).unwrap();
    let connection = owner.alias();
    let identity = connection.native_connection_control_identity().unwrap();
    let payer = HostConnectionControlPayer::from_authenticated_identity(identity);
    drop(HostConnectionControlPayer::prepare_connection(&connection).unwrap());
    let broad = WorkerConnection::host_native_base_layout::<HostConnectionControlLoan>()
        .unwrap()
        .size();
    assert!(aggregate.snapshot().live.bytes >= baseline.bytes + broad);
    assert!(
        connection.native_ready_connection_control_scope().is_err(),
        "named financial scopes cannot grant full Reader Ready"
    );
    if mode.starts_with("wire-") {
        use std::os::fd::AsRawFd;
        let before_original = aggregate.snapshot().live;
        let (operation, paid) = if mode == "wire-original-expired" {
            let operation = aggregate
                .begin_host_operation(Instant::now() + Duration::from_millis(100))
                .unwrap();
            let paid = operation
                .reserve_owned(Layout::new::<CallContext>().size())
                .unwrap();
            (operation, paid)
        } else {
            original(aggregate)
        };
        let requirements =
            prisena_format_worker_runtime::known_structural_preparation_requirements().unwrap();
        let fixture_bytes = financial_fixture_layouts()
            .iter()
            .map(|layout| layout.size())
            .sum();
        let fixture_payment = operation.reserve_owned(fixture_bytes).unwrap();
        let descriptor = financial_metadata_descriptor(&connection, requirements, &mode);
        if mode == "wire-execution" {
            assert!(
                descriptor.is_none(),
                "actual FinancialPrepare header refuses nonzero format execution before any FD exists"
            );
            drop((fixture_payment, paid, operation));
            assert_eq!(aggregate.snapshot().live, before_original);
            assert!(!aggregate.snapshot().accounting_fault);
            assert!(connection.native_ready_connection_control_scope().is_err());
            connection
                .begin_native_worker_base_attempt(identity)
                .unwrap();
            assert!(matches!(
                connection.begin_native_worker_base_attempt(identity),
                Err(WorkerConnectionError::Conflict)
            ));
            assert_eq!(aggregate.snapshot().live, before_original);
            connection.abort();
            let _ = actor.join().unwrap();
            drop(connection);
            drop(owner);
            assert_eq!(aggregate.snapshot().live, baseline);
            assert!(!aggregate.snapshot().accounting_fault);
            return;
        }
        let descriptor = descriptor.unwrap();
        let raw = descriptor.as_raw_fd();
        drop(fixture_payment);
        let foreign = if mode == "wire-foreign" {
            Some(original(aggregate))
        } else {
            None
        };
        let (foreign_original, control) = if let Some((foreign_original, foreign_control)) = foreign
        {
            drop(paid);
            (Some(foreign_original), foreign_control)
        } else {
            (None, paid)
        };
        let pressure = if mode == "wire-pressure" {
            let limit =
                prisena_format_plugin_contract::reader_open_requirements::OPERATION_BYTE_LIMIT;
            Some(
                operation
                    .reserve_owned(limit - operation.snapshot().live.bytes - size_of::<Permit>())
                    .unwrap(),
            )
        } else {
            None
        };
        // Clone only the SAME real existing original account; this creates no
        // account/control allocation or capacity and never enters production.
        let observed_original = operation.clone();
        let before_peak = observed_original.snapshot().peak;
        if mode == "wire-original-expired" {
            // Wait for this actual immutable original deadline, not an encoded
            // deadline, mock clock, refreshed operation or new native timer.
            while Instant::now() < operation.deadline() {
                std::thread::yield_now();
            }
        }
        let result = payer.prepare_known_structural_metadata_for_financial_test(
            &connection,
            operation,
            control,
            descriptor,
            requirements,
        );
        let expected = match mode.as_str() {
            "wire-no-observer" => {
                let prepared = result.expect("valid genuine original before observer gate");
                prepared.prepare(&connection).map(|_| ())
            }
            _ => {
                result.map(|_| panic!("negative actual original must refuse before prepared owner"))
            }
        };
        assert!(
            matches!(
                (&*mode, expected),
                (
                    "wire-foreign" | "wire-epoch" | "wire-digest",
                    Err(WorkerConnectionError::PermissionDenied)
                ) | (
                    "wire-pressure",
                    Err(WorkerConnectionError::CapacityExceeded)
                ) | (
                    "wire-expired" | "wire-future",
                    Err(WorkerConnectionError::ControlTimeout)
                ) | (
                    "wire-no-observer" | "wire-original-expired",
                    Err(WorkerConnectionError::FailedPrecondition)
                ) | ("wire-truncated", Err(WorkerConnectionError::InvalidRequest))
            ),
            "exact whole financial refusal category: {mode}"
        );
        assert_eq!(
            unsafe { libc::fcntl(raw, libc::F_GETFD) },
            -1,
            "consumed original unnamed descriptor must actually close on refusal"
        );
        if mode == "wire-foreign" || mode == "wire-original-expired" {
            assert_eq!(
                observed_original.snapshot().peak,
                before_peak,
                "invalid original refuses before any new original validation/scope loan"
            );
        }
        drop((pressure, foreign_original, observed_original));
        assert_eq!(
            aggregate.snapshot().live,
            before_original,
            "no unpublished validation/owner/worker fee can survive a refused original"
        );
        assert!(!aggregate.snapshot().accounting_fault);
        assert!(connection.native_ready_connection_control_scope().is_err());
        connection
            .begin_native_worker_base_attempt(identity)
            .unwrap();
        assert!(matches!(
            connection.begin_native_worker_base_attempt(identity),
            Err(WorkerConnectionError::Conflict)
        ));
        assert_eq!(
            aggregate.snapshot().live,
            before_original,
            "early refusal cannot silently publish a structural payer or debit"
        );
        connection.abort();
        let _ = actor.join().unwrap();
        drop(connection);
        drop(owner);
        assert_eq!(aggregate.snapshot().live, baseline);
        assert!(!aggregate.snapshot().accounting_fault);
        return;
    }
    if mode == "wire" {
        let (operation, paid) = original(aggregate);
        let requirements =
            prisena_format_worker_runtime::known_structural_preparation_requirements().unwrap();
        let fixture_bytes = financial_fixture_layouts()
            .iter()
            .map(|layout| layout.size())
            .sum();
        let fixture_payment = operation.reserve_owned(fixture_bytes).unwrap();
        let descriptor = financial_metadata_descriptor(&connection, requirements, "wire").unwrap();
        drop(fixture_payment); // helper frame/buffers gone; original FD then owned by actualCore ctor

        let prepared = payer
            .prepare_known_structural_metadata_for_financial_test(
                &connection,
                operation,
                paid,
                descriptor,
                requirements,
            )
            .unwrap();
        let _unavailable = prepared
            .prepare(&connection)
            .expect("actual144/PING1ACK/512/PING2ACK/correlatedUnavailable");
        assert!(
            connection.native_ready_connection_control_scope().is_err(),
            "financial-only completion cannot enable Source/Reader Ready"
        );
        let held = aggregate.snapshot().live;
        assert!(held.bytes > baseline.bytes);
        assert!(
            !aggregate.snapshot().accounting_fault,
            "actual original money and full partial handshake stay healthy before unknown epoch end"
        );
        // Prepared is consumed by prepare(self), so replaying its original
        // File/owner is impossible by type. The actual connection once gate
        // ALSO refuses a second epoch attempt before any new Core constructor.
        assert!(
            matches!(
                connection.begin_native_worker_base_attempt(identity),
                Err(WorkerConnectionError::Conflict)
            ),
            "same genuine epoch cannot begin another preparation or refinance original debt"
        );
        assert_eq!(aggregate.snapshot().live, held);
        connection.abort();
        let _ = actor.join().unwrap();
        drop(connection);
        drop(owner);
        assert!(
            aggregate.snapshot().live.bytes > baseline.bytes,
            "actual sent Worker/control/stage obligations stay held without genuine process reap"
        );
        assert!(
            aggregate.snapshot().accounting_fault,
            "unknown whole actual Registry policy poisons original rather than crediting on join/drop"
        );
        return;
    }
    let (operation, paid) = original(aggregate);
    connection
        .begin_native_worker_base_attempt(identity)
        .unwrap();
    let before = aggregate.snapshot().live;
    match mode.as_str() {
        "positive" => {
            let lease = payer
                .prepare_worker_partition_for_financial_test(&connection, &operation, &paid)
                .unwrap();
            assert!(
                lease.profile().is_none(),
                "quote remains closed before actual Host loan match"
            );
            let funding = connection
                .install_worker_financial_partition_for_test(lease)
                .unwrap_or_else(|_| {
                    panic!("actual retained Host loan must bind actual Core lease")
                });
            assert_eq!(funding.host_bytes, broad as u64);
            assert_eq!(
                [
                    funding.worker_control,
                    funding.worker_bulk,
                    funding.worker_shared
                ],
                selected_worker_parts().map(|part| part as u64)
            );
            assert_ne!(funding.digest, [0; 32]);
            assert!(
                aggregate.snapshot().live.bytes
                    > before.bytes + selected_worker_parts().iter().sum::<usize>(),
                "same aggregate pays actual Worker partitions AND actual owning lease Box"
            );
            let held = aggregate.snapshot().live;
            assert!(matches!(
                connection.begin_native_worker_base_attempt(identity),
                Err(WorkerConnectionError::Conflict)
            ));
            assert_eq!(
                aggregate.snapshot().live,
                held,
                "same epoch cannot begin another constructor/debit"
            );
            assert!(connection.native_ready_connection_control_scope().is_err());
        }
        "foreign" => {
            let (foreign, foreign_paid) = original(aggregate);
            let held = aggregate.snapshot().live;
            assert!(matches!(
                payer.prepare_worker_partition_for_financial_test(
                    &connection,
                    &operation,
                    &foreign_paid
                ),
                Err(WorkerConnectionError::PermissionDenied)
            ));
            assert_eq!(
                aggregate.snapshot().live,
                held,
                "same-type foreign original Permit cannot construct a Worker lease"
            );
            assert!(matches!(
                connection.begin_native_worker_base_attempt(identity),
                Err(WorkerConnectionError::Conflict)
            ));
            drop((foreign_paid, foreign));
            assert_eq!(aggregate.snapshot().live, before);
        }
        "pressure" => {
            let first = aggregate
                .begin_host_operation(Instant::now() + Duration::from_secs(10))
                .unwrap();
            let second = aggregate
                .begin_host_operation(Instant::now() + Duration::from_secs(10))
                .unwrap();
            let control = selected_worker_parts()[0];
            // reserve_owned also pays each actual inline Permit. Count those
            // two real controllers before calculating exact capacity pressure.
            let permit = size_of::<Permit>();
            let fill = HOST_AGGREGATE_CEILING as usize
                - aggregate.snapshot().live.bytes
                - control
                - 2 * permit;
            let per_operation =
                prisena_format_plugin_contract::reader_open_requirements::OPERATION_BYTE_LIMIT;
            let first_bytes = fill.min(per_operation - first.snapshot().live.bytes - permit);
            let second_bytes = fill - first_bytes;
            assert!(second_bytes <= per_operation - second.snapshot().live.bytes - permit);
            let first_fill = first.reserve_owned(first_bytes).unwrap();
            let second_fill = second.reserve_owned(second_bytes).unwrap();
            let filled = aggregate.snapshot().live;
            // The exact source-derived Control prefix fits, Bulk refuses.
            assert!(matches!(
                payer.prepare_worker_partition_for_financial_test(&connection, &operation, &paid),
                Err(WorkerConnectionError::CapacityExceeded)
            ));
            assert_eq!(
                aggregate.snapshot().live,
                filled,
                "only genuinely unused unpublished prefix returns, no lease Box was created"
            );
            drop((first_fill, second_fill, first, second));
            assert_eq!(aggregate.snapshot().live, before);
            assert!(
                matches!(
                    connection.begin_native_worker_base_attempt(identity),
                    Err(WorkerConnectionError::Conflict)
                ),
                "free capacity cannot reopen the actual consumed epoch attempt"
            );
            assert_eq!(aggregate.snapshot().live, before);
        }
        _ => panic!("unknown isolated case"),
    }
    assert!(
        !aggregate.snapshot().accounting_fault,
        "genuine financial construction stays healthy before unknown teardown"
    );
    drop((paid, operation));
    connection.abort();
    let _actor_outcome = actor.join().unwrap();
    // A joined same-process actor is not a supervised Worker-process reap.
    // Retain the genuine whole Host owner/debt on its normal unknown path.
    drop(connection);
    drop(owner);
    if mode == "positive" {
        assert!(
            aggregate.snapshot().live.bytes > baseline.bytes,
            "actual retained Worker lease is not refunded by actor join or Guard Drop"
        );
        assert!(
            aggregate.snapshot().accounting_fault,
            "actual unknown detached Registry protects whole debt and poisons its original Host fee"
        );
    } else {
        // No Core Worker lease was ever constructed, nor144/scalar/staging
        // delivered. Actual Host Task/Handle/Scope/Root/Registry/finalWeak
        // retirement is sufficient to settle those real Host-body fees.
        assert_eq!(
            aggregate.snapshot().live,
            baseline,
            "foreign/pressure cases have only physically retired unused Host controls"
        );
    }
    if mode != "positive" {
        assert!(!aggregate.snapshot().accounting_fault);
    }
}

fn financial_metadata_descriptor(
    connection: &WorkerConnection,
    requirements:prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements,
    mode: &str,
) -> Option<std::fs::File> {
    use prisena_format_plugin_contract::reader_metadata_header::{
        ExecutionRequirements, HeaderSpec, OperationHeaderSpec, ReadingOperation, SourceHeaderSpec,
    };
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use std::os::fd::FromRawFd;
    // Real original is frozen10s above; this immutable9s header never refreshes
    // it and never constructs a Source, credential or Reader authority.
    let deadline = prisena_format_plugin_host::diagnostic_monotonic_ns() + 9_000_000_000;
    let witness = *b"FINANCE1";
    let mut spec=HeaderSpec{source:SourceHeaderSpec{source_reference:"financial-original",connection_revision:"financial-revision",
        connection_id:"financial-connection",credential_binding_id:"financial-no-credentials",worker_epoch:connection.process_epoch().unwrap(),
        source_correlation_epoch:1,source_readiness:[2;32],release_nonce:[3;32],initial_source_pregrant_nonce:[4;32],
        metadata_profile_digest:requirements.digest(),witness_fingerprint:Sha256::digest(witness).into(),
        display_name:"Financial preparation",display_path:"financial-only"},
        operation:OperationHeaderSpec{window_id:"financial-window",operation_key:prisena_format_plugin_contract::reader_open_requirements::KNOWN_STRUCTURAL_PREPARATION_OPERATION,
            operation:ReadingOperation::FinancialPrepare,operation_pregrant_nonce:[4;32],absolute_deadline_ns:deadline,
            witness_predebited_bytes:requirements.metadata_control_bytes() as u64,import_control_predebited_bytes:requirements.initial_control_bytes() as u64,
            bootstrap_values_predebited_bytes:requirements.bootstrap().live_bytes as u64,bootstrap_ipc_predebited_bytes:requirements.bootstrap().ipc_bytes as u64,
            execution:ExecutionRequirements{profile_digest:[0;32],planning_bytes:0,working_bytes:0,quarantine_bytes:0,control_bytes:0,control_ipc_bytes:0,output_ipc_bytes:0}}};
    match mode {
        "wire-expired" => spec.operation.absolute_deadline_ns = 1,
        "wire-future" => spec.operation.absolute_deadline_ns = deadline + 2_000_000_000,
        "wire-epoch" => spec.source.worker_epoch = "foreign-financial-epoch",
        "wire-digest" => spec.source.metadata_profile_digest[0] ^= 1,
        "wire-execution" => spec.operation.execution.working_bytes = 1,
        _ => {}
    }
    let mut header = [0; prisena_format_plugin_contract::reader_metadata_header::MAX_HEADER_BYTES];
    if mode == "wire-execution" {
        assert_eq!(
            spec.encoded_header_len(),
            Err(prisena_format_plugin_contract::reader_metadata_header::Error::Profile)
        );
        return None;
    }
    let len = spec.encoded_header_len().unwrap();
    spec.encode_header(&mut header[..len], witness.len())
        .unwrap();
    let mut template = *b"/tmp/prisena-financial-XXXXXX\0";
    let raw = unsafe { libc::mkstemp(template.as_mut_ptr().cast()) };
    assert!(raw >= 0);
    let mut writer = unsafe { std::fs::File::from_raw_fd(raw) };
    if mode == "wire-truncated" {
        // Actual read-only unlinked FD, whose real read_exact_at fails before a
        // complete prefix exists. It is not a mocked decoder/IO return value.
        writer
            .write_all(
                &header[..prisena_format_plugin_contract::reader_metadata_header::PREFIX_BYTES - 1],
            )
            .unwrap();
    } else {
        writer.write_all(&header[..len]).unwrap();
        writer.write_all(&witness).unwrap();
    }
    drop(writer);
    let readonly =
        unsafe { libc::open(template.as_ptr().cast(), libc::O_RDONLY | libc::O_CLOEXEC) };
    assert!(readonly >= 0);
    let descriptor = unsafe { std::fs::File::from_raw_fd(readonly) };
    assert_eq!(unsafe { libc::unlink(template.as_ptr().cast()) }, 0);
    Some(descriptor)
}
fn financial_fixture_layouts() -> [Layout; 6] {
    [
        Layout::new::<[u8; prisena_format_plugin_contract::reader_metadata_header::MAX_HEADER_BYTES]>(
        ),
        Layout::new::<[u8; 30]>(),
        Layout::new::<prisena_format_plugin_contract::reader_metadata_header::HeaderSpec<'static>>(
        ),
        Layout::new::<[std::fs::File; 2]>(),
        Layout::new::<sha2::Sha256>(),
        Layout::new::<[u8; 32]>(),
    ]
}
