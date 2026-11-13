//! Fixed actual-source layout export for independently compiled Host/Core expectations.
//! This report grants no currency, Source, profile, permission or qualification.
use prisena_format_worker_runtime::{
    native_open_execution_source_layouts, native_retained_source_layouts,
};
use serde_json::{Value, json};
use std::alloc::Layout;
fn row(family: &str, role: &str, layout: Layout) -> Value {
    json!({"family": family, "role": role, "size": layout.size(), "align": layout.align()})
}
fn optional(family: &str, role: &str, layout: Option<Layout>) -> Value {
    layout.map_or_else(
        || json!({"family":family,"role":role,"absent":true}),
        |l| row(family, role, l),
    )
}
pub(super) fn report_json() -> Result<String, super::NativeWorkerError> {
    let open = native_open_execution_source_layouts().expect("selected closed source layouts");
    let retained = native_retained_source_layouts();
    let mut rows = Vec::new();
    macro_rules! open_rows { ($($name:ident),+ $(,)?) => { $(rows.push(row("open-execution", stringify!($name), open.$name));)+ }; }
    open_rows!(
        prejob_node,
        record_working,
        record_id_working,
        adapter_job_working,
        context_working,
        execution_record_working,
        scope_arc,
        task_charge_owner,
        monitor_working,
        callback_working,
        timing_arc,
        progress_arc,
        digest_working,
        result_data_working,
        request_invoice_arc,
        request_validation_working,
        request_construction_working
    );
    for (name, layout) in ["raw", "validation", "decode"]
        .into_iter()
        .zip(open.ended_body)
    {
        rows.push(row("open-ended-body", name, layout));
    }
    for (name, task) in [
        ("unit-current", open.unit_current),
        ("unit-multi", open.unit_multi),
    ] {
        rows.push(row(name, "cell", task.cell.layout));
        rows.push(row(name, "invoice", task.invoice.layout));
        rows.push(optional(
            name,
            "future-box",
            task.future_box.map(|x| x.layout),
        ));
    }
    for (name, task) in [
        ("open-blocking", open.blocking),
        ("retained-blocking", retained.projection_callback),
    ] {
        rows.push(row(name, "cell", task.cell.layout));
        rows.push(row(name, "invoice", task.invoice.layout));
        rows.push(optional(
            name,
            "closure-box",
            task.closure_box.map(|x| x.layout),
        ));
    }
    macro_rules! retained_rows { ($($name:ident),+ $(,)?) => { $(rows.push(row("retained-caller", stringify!($name), retained.$name));)+ }; }
    retained_rows!(
        router,
        call,
        output,
        frame,
        envelope_work,
        borrowed_validation_work
    );
    for (role, layout) in ["request_reader", "events_body", "run_jobs_router"]
        .into_iter()
        .zip(prisena_format_worker_runtime::native_raw_job_channel_source_layouts())
    {
        rows.push(row("open-raw-channel", role, layout));
    }
    for (role, layout) in [
        "account",
        "source",
        "import_gate",
        "readiness",
        "source_retirement",
        "import_retirement",
        "format_retirement",
    ]
    .into_iter()
    .zip(
        prisena_format_worker_runtime::native_hdfs_import_source_layouts()
            .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "import"))?,
    ) {
        rows.push(row("open-import", role, layout));
    }
    let fixed = prisena_format_worker_runtime::native_worker_fixed_epoch_stage_requirements();
    for (role, layout, ipc) in [
        ("raw", fixed.raw_stage, fixed.raw_stage_ipc),
        ("ping", fixed.ping_stage, fixed.ping_stage_ipc),
        ("highwater", fixed.highwater, 0),
    ] {
        let mut entry = row("worker-fixed-epoch", role, layout);
        entry["ipcBytes"] = json!(ipc);
        rows.push(entry);
    }
    for (family, requirements) in [
        (
            "worker-control",
            prisena_format_worker_runtime::native_control_server_task_requirements(),
        ),
        (
            "worker-bulk",
            prisena_format_worker_runtime::native_bulk_server_task_requirements(),
        ),
    ] {
        rows.push(row(
            family,
            "connection-constructor",
            requirements.connection.constructor().layout,
        ));
        rows.push(row(
            family,
            "stream-constructor",
            requirements.stream_constructor,
        ));
        for (scheduler, tasks) in [
            ("connection", requirements.connection.tasks()),
            ("stream", requirements.stream_tasks),
        ] {
            for (index, task) in tasks.into_iter().enumerate() {
                let prefix = format!("{scheduler}-{index}");
                rows.push(row(family, &format!("{prefix}-cell"), task.cell.layout));
                rows.push(row(
                    family,
                    &format!("{prefix}-invoice"),
                    task.invoice.layout,
                ));
                rows.push(optional(
                    family,
                    &format!("{prefix}-future-box"),
                    task.future_box.map(|part| part.layout),
                ));
            }
        }
    }
    // These are independent build-tool measurements from the actual Core
    // exporter, never prices received from a running peer or source authority.
    use std::io::Read;
    let mut host_input = String::new();
    std::io::stdin()
        .read_to_string(&mut host_input)
        .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "host-input"))?;
    let host: serde_json::Value = serde_json::from_str(&host_input)
        .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "host-json"))?;
    if host["schemaVersion"] != "prisena-native-host-source-layout-input-v1"
        || host["target"]["os"] != std::env::consts::OS
        || host["target"]["arch"] != std::env::consts::ARCH
        || host["target"]["pointerBytes"] != std::mem::size_of::<usize>()
    {
        return Err(super::NativeWorkerError::new(
            "sourceQuantities",
            "host-cohort",
        ));
    }
    let host_rows = host["rows"]
        .as_array()
        .ok_or_else(|| super::NativeWorkerError::new("sourceQuantities", "host-rows"))?;
    let mut layouts = Vec::new();
    for index in 0..10 {
        let role = format!("part-{index}");
        let mut selected = host_rows
            .iter()
            .filter(|row| row["family"] == "process.host-root" && row["role"] == role);
        let source = selected
            .next()
            .ok_or_else(|| super::NativeWorkerError::new("sourceQuantities", "host-role"))?;
        if selected.next().is_some() {
            return Err(super::NativeWorkerError::new(
                "sourceQuantities",
                "host-duplicate",
            ));
        }
        let size = source["size"]
            .as_u64()
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| super::NativeWorkerError::new("sourceQuantities", "host-size"))?;
        let align = source["align"]
            .as_u64()
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| super::NativeWorkerError::new("sourceQuantities", "host-align"))?;
        layouts.push(
            Layout::from_size_align(size, align)
                .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "host-layout"))?,
        );
    }
    let host_layouts: [Layout; 10] = layouts
        .try_into()
        .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "host-count"))?;
    #[cfg(all(feature = "plugin-parquet", feature = "hdfs-funded-capture"))]
    {
        let platform = super::native_platform();
        let plugin = super::compiled_plugins()
            .into_iter()
            .find(|plugin| plugin.id() == "parquet")
            .ok_or_else(|| super::NativeWorkerError::new("sourceQuantities", "factory"))?;
        let assembly = plugin.assemble(&platform)?;
        let factories = assembly
            .native_factory_layouts()
            .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "factory"))?;
        for (family, layout) in [
            "process.factory-outer",
            "process.factory-adapter",
            "process.factory-admission",
        ]
        .into_iter()
        .zip(factories)
        {
            rows.push(row(family, "retained", layout.retained));
            rows.push(row(family, "working", layout.constructor_working));
        }
    }
    let process_raw = prisena_format_worker_runtime::native_worker_process_source_raw_inputs()
        .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "process-raw"))?;
    for (role, layout) in ["builder-value", "default-name-closure-arc"]
        .into_iter()
        .zip(process_raw.runtime_builder_working)
    {
        rows.push(row("process.worker-builder", role, layout));
    }
    for (index, part) in process_raw.pool.shutdown_working.into_iter().enumerate() {
        rows.push(row(
            "process.worker-shutdown",
            &format!("working-{index}"),
            part.layout,
        ));
    }
    let process_requirements = process_raw
        .requirements_with_host_source(host_layouts)
        .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "process-composition"))?;
    let child = prisena_format_worker_runtime::native_reader_child_source_requirements()
        .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "reader-child"))?;
    let profile = child.profile;
    let child_profile = json!({
        "layouts":{
            "payment":{"bytes":profile.layouts.payment.bytes,"alignment":profile.layouts.payment.alignment},
            "nnFunding":{"bytes":profile.layouts.nn_funding.bytes,"alignment":profile.layouts.nn_funding.alignment},
            "locatedReply":{"bytes":profile.layouts.located_reply.bytes,"alignment":profile.layouts.located_reply.alignment},
            "partition":{"bytes":profile.layouts.partition.bytes,"alignment":profile.layouts.partition.alignment}},
        "finalReservation":{"bytes":profile.final_reservation.bytes,"kerberosBytes":profile.final_reservation.kerberos_bytes}
    });
    prisena_format_worker_runtime::visit_native_reader_child_source_rows(
        "reader.child.control",
        |source| {
            if let Some((size, align)) = source.requested {
                rows.push(json!({"family":source.family,"role":source.role,"size":size,"align":align,"ipcBytes":source.ipc_bytes,"maxSimultaneous":source.max_simultaneous}));
            }
        },
    );
    for (role, source) in [
        ("payment", profile.layouts.payment),
        ("nn_funding", profile.layouts.nn_funding),
        ("located_reply", profile.layouts.located_reply),
        ("partition", profile.layouts.partition),
    ] {
        rows.push(row(
            "reader.child.profile",
            role,
            source
                .layout()
                .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "reader-layout"))?,
        ));
    }
    let description = super::describe_worker()?;
    let mut operations = Vec::new();
    for plugin in description
        .plugins
        .iter()
        .filter(|plugin| plugin.id == "parquet")
    {
        for declaration in &plugin.operation_catalog.operations {
            use prisena_format_plugin_contract::{
                OperationClassV1, retained_current::NativeRetainedOperationKind as Kind,
            };
            let projection = declaration.class == OperationClassV1::RetainedProjection;
            let fetch = matches!(
                declaration.class,
                OperationClassV1::Open
                    | OperationClassV1::RetainedProjection
                    | OperationClassV1::LiveRead
            );
            for (enabled, kind, base, host) in [
                (
                    projection,
                    Kind::Projection,
                    "retained.worker.projection",
                    "retained.host.projection",
                ),
                (
                    fetch,
                    Kind::FetchResult,
                    "retained.worker.fetch_result",
                    "retained.host.fetch_result",
                ),
            ] {
                if !enabled {
                    continue;
                }
                let family = format!("{base}/{}", declaration.operation_key);
                let quantity =
                    prisena_format_worker_runtime::native_retained_compiled_requirements(
                        kind,
                        declaration.max_request_bytes as usize,
                        declaration.max_response_bytes as usize,
                    )
                    .map_err(|error| {
                        super::NativeWorkerError::new(
                            "sourceQuantities",
                            format!("retained/{kind:?}/{}/{error:?}", declaration.operation_key),
                        )
                    })?;
                prisena_format_worker_runtime::visit_native_retained_source_rows(base,kind,declaration.max_request_bytes as usize,declaration.max_response_bytes as usize,|source|{
                    let mut value=json!({"family":family,"role":source.role,"ipcBytes":source.ipc_bytes,"maxSimultaneous":source.max_simultaneous});
                    if let Some((size,align))=source.requested {value["size"]=json!(size);value["align"]=json!(align);}else{value["absent"]=json!(true);}
                    rows.push(value);
                }).map_err(|error|super::NativeWorkerError::new("sourceQuantities",format!("retained-rows/{kind:?}/{}/{error:?}",declaration.operation_key)))?;
                operations.push(json!({"operation":declaration.operation_key,"kind":kind as u8,"maxRequestBytes":declaration.max_request_bytes,"maxResponseBytes":declaration.max_response_bytes,"hostFamily":format!("{host}/{}",declaration.operation_key),"workerFamily":family,"producerCapacityBytes":quantity.producer_capacity_bytes}));
            }
        }
    }
    #[cfg(not(all(feature = "plugin-parquet", feature = "hdfs-funded-capture")))]
    let format = serde_json::Value::Null;
    #[cfg(all(feature = "plugin-parquet", feature = "hdfs-funded-capture"))]
    let format = {
        let requirements = prisena_plugin_parquet::parquet_hdfs_format_source_requirements()
            .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "parquet"))?;
        json!({
            "pluginId":"parquet", "metadataDigest":requirements.metadata_digest,
            "planningBytes":requirements.planning_bytes, "workingBytes":requirements.working_bytes,
            "quarantineBytes":requirements.quarantine_bytes,"controlBytes":requirements.control_bytes
        })
    };
    #[cfg(all(feature = "plugin-parquet", feature = "hdfs-funded-capture"))]
    let mut open_source_requirements: Vec<serde_json::Value> = Vec::new();
    #[cfg(not(all(feature = "plugin-parquet", feature = "hdfs-funded-capture")))]
    let open_source_requirements: Vec<serde_json::Value> = Vec::new();
    #[cfg(all(feature = "plugin-parquet", feature = "hdfs-funded-capture"))]
    {
        let actual_format = prisena_plugin_parquet::parquet_hdfs_format_source_requirements()
            .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "format-source"))?;
        let raw = prisena_format_worker_runtime::native_hdfs_open_source_raw_inputs()
            .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "open-raw"))?;
        raw.visit(|source| {
            use prisena_format_worker_runtime::NativeOpenSourceDomain as Domain;
            let family = match source.domain {Domain::SourceRoot=>"open.source-root",Domain::OpenImport=>"open.import",Domain::Bootstrap=>"open.bootstrap",Domain::FormatControl=>"open.format-control"};
            rows.push(json!({"family":family,"role":source.role,"size":source.layout.size(),"align":source.layout.align(),"ipcBytes":source.ipc_bytes,"maxSimultaneous":source.max_simultaneous}));
        }).map_err(|_|super::NativeWorkerError::new("sourceQuantities","open-rows"))?;
        let values = actual_format
            .planning_bytes
            .checked_add(actual_format.working_bytes)
            .ok_or_else(|| super::NativeWorkerError::new("sourceQuantities", "format-values"))?;
        let requirement = raw
            .requirements_with_format_values_limit(values)
            .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "open-composition"))?;
        open_source_requirements.push(json!({"pluginId":"parquet","bootstrapLiveBytes":requirement.bootstrap.live_bytes,"bootstrapIpcBytes":requirement.bootstrap.ipc_bytes,"controlBytes":requirement.control_bytes,"controlIpcBytes":requirement.control_ipc_bytes,"outputIpcBytes":requirement.output_ipc_bytes,"digest":requirement.digest}));
    }
    // These five implementation families have their actual original-payment,
    // constructor, physical-retirement and closed-caller gates. Keep every
    // other selection unavailable. This source-only marker is neither native
    // acceptance nor a runtime peer/profile/payment assertion.
    let missing_source_families: &[&str] = if cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        feature = "plugin-parquet",
        feature = "query",
        feature = "query-test-controls",
        feature = "generate",
        feature = "hdfs-funded-capture",
    )) && description.plugins.len() == 1
        && description
            .plugins
            .first()
            .is_some_and(|plugin| plugin.id == "parquet")
    {
        &[]
    } else {
        &[
            "cold-pool-and-threads",
            "complete-parquet-capture-and-sdk",
            "complete-h2-http-and-process-base",
            "reader-startup-and-platform",
            "retained-complete-current-and-source-validators",
        ]
    };
    let report = json!({
        "schemaVersion":"prisena-native-source-layout-input-v1",
        "target":{"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"pointerBytes":std::mem::size_of::<usize>()},
        "authority":"quantities-only; no Source/profile/payment/qualification",
        "workerDescription":description, "parquetFormatRequirements":format,
        "processSourceRequirements":[{"pluginId":"parquet","digest":process_requirements.digest,"parts":process_requirements.parts,"sharedIpcBytes":process_requirements.shared_ipc_bytes}],
        "readerChildSource":{"layoutProfile":child_profile,"partitionControlBytes":child.partition_control_bytes,"runtimeControlBytes":child.runtime_control_bytes,"runtimeControlIpcBytes":child.runtime_control_ipc_bytes,"serveFutureBytes":child.serve_future.size(),"serveFutureIpcBytes":child.serve_future_ipc_bytes,"finalWriteFutureBytes":child.final_write_future.size(),"initialObservations":child.initial_observations,"observationsPerSuccessfulRange":child.observations_per_successful_range,"finalObservations":child.final_observations,"nnAttemptsPerObservation":child.nn_attempts_per_observation,"dnAttemptsPerSegment":child.dn_attempts_per_segment,"nnLogicalBytesPerAttempt":child.nn_logical_bytes_per_attempt,"nnStreamBytesPerAttemptCeiling":child.nn_stream_bytes_per_attempt_ceiling},
        "workerJobPolicySchemaSha256":prisena_format_plugin_contract::worker_job_policy_schema_sha256_v1().0,
        "sourceFeatureCohort":{"hdfsReaderTestBarriers":cfg!(feature="hdfs-reader-test-barriers"),"query":cfg!(feature="query"),"queryTestControls":cfg!(feature="query-test-controls"),"generate":cfg!(feature="generate"),"hdfsFundedCapture":cfg!(feature="hdfs-funded-capture")},
        "binding":"BUILD_ID intentionally excluded from value table to avoid self-hashing; source/target/feature/artifact binding is an independent generator input",
        "rows":rows,
        "operations":operations,
        "openSourceRequirements":open_source_requirements,
        "actualIdentifierBounds":{"job":open.max_actual_job_id_bytes,"result":open.max_actual_result_id_bytes,"session":open.max_actual_session_id_bytes,"sha256":open.actual_result_sha256_bytes},
        "missingSourceFamilies":missing_source_families
    });
    serde_json::to_string_pretty(&report)
        .map_err(|_| super::NativeWorkerError::new("sourceQuantities", "serialization"))
}

/// Run the real production Runtime's exact table selectors, without a Runtime,
/// original, task, scope, source authority or credential construction.
pub(super) fn verify_source_profiles_json() -> Result<String, super::NativeWorkerError> {
    use prisena_format_plugin_contract::native_source_layouts as table;
    let description = super::describe_worker()?;
    if !cfg!(feature = "query-test-controls")
        || table::SOURCE_QUERY_TEST_CONTROLS != cfg!(feature = "query-test-controls")
        || description.plugins.len() != 1
        || description.plugins[0].id != "parquet"
        || !table::MISSING_SOURCE_FAMILIES.is_empty()
        || table::SOURCE_TEST_BARRIERS != cfg!(feature = "hdfs-reader-test-barriers")
    {
        return Err(super::NativeWorkerError::new(
            "sourceSelection",
            "unsupported-cohort",
        ));
    }
    let mut selected = 0;
    for row in table::OPERATIONS {
        let actual = prisena_format_worker_runtime::native_retained_profile_from_table(
            row.operation,
            row.kind,
        )
        .ok_or_else(|| {
            super::NativeWorkerError::new(
                "sourceSelection",
                format!("{}:{:?}", row.operation, row.kind),
            )
        })?;
        if actual.codec != Some(row.kind)
            || actual.operation_key != row.operation
            || actual.profile_digest != row.source_digest
            || actual.source_layouts.is_none()
            || table::operation_source_digest(row).ok() != Some(row.source_digest)
        {
            return Err(super::NativeWorkerError::new(
                "sourceSelection",
                "profile-source-mismatch",
            ));
        }
        let routed = prisena_format_worker_runtime::native_retained_profile_for_operation(
            row.operation,
            &row.source_digest,
        )
        .ok_or_else(|| super::NativeWorkerError::new("sourceSelection", "profile-route"))?;
        if routed.codec != Some(row.kind) {
            return Err(super::NativeWorkerError::new(
                "sourceSelection",
                "kind-route",
            ));
        }
        let mut foreign = row.source_digest;
        foreign[0] ^= 1;
        if prisena_format_worker_runtime::native_retained_profile_for_operation(
            row.operation,
            &foreign,
        )
        .is_some()
        {
            return Err(super::NativeWorkerError::new(
                "sourceSelection",
                "foreign-digest",
            ));
        }
        selected += 1;
    }
    if selected != 14 {
        return Err(super::NativeWorkerError::new(
            "sourceSelection",
            "operation-count",
        ));
    }
    serde_json::to_string(&json!({
        "schemaVersion":"prisena-production-worker-source-selection-v1",
        "marker":"ACTUAL_PRODUCTION_RUNTIME_SOURCE_PROFILES_SELECTED",
        "buildId":prisena_format_plugin_contract::BUILD_ID,
        "sourceDataSha256":table::SOURCE_DATA_SHA256,
        "sourceTestBarriers":cfg!(feature="hdfs-reader-test-barriers"),
        "queryTestControls":cfg!(feature="query-test-controls"),
        "selectedOperationKindCount":selected,
        "authority":"source inspection only; no original/account/credential/IO or native acceptance"
    }))
    .map_err(|_| super::NativeWorkerError::new("sourceSelection", "serialization"))
}
