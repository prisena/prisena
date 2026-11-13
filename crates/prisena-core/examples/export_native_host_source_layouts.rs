//! Build-time quantities from the actual private Core retained ingress caller.
//! Input is the selected compiled Worker's --describe output, not a running
//! peer's resource quotation. No row or declaration grants source authority.
use prisena_format_plugin_contract::{
    BUILD_ID, OperationClassV1, WorkerDescriptionV1, retained_current::NativeRetainedOperationKind,
};
use serde_json::json;
use std::io::{self, Read};

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--verify-source-selection") {
        let selected = prisena_core::verify_native_reader_startup_source_selection();
        assert!(
            selected.is_ok(),
            "actual production Core source selector refused: {selected:?}"
        );
        println!(
            "{}",
            json!({
                "schemaVersion":"prisena-production-core-source-selection-v1",
                "marker":"ACTUAL_PRODUCTION_CORE_NATIVE_SOURCE_SELECTED",
                "buildId":BUILD_ID,
                "sourceDataSha256":prisena_format_plugin_contract::native_source_layouts::SOURCE_DATA_SHA256,
                "sourceTestBarriers":cfg!(feature="hdfs-reader-test-barriers"),
            "queryTestControls":prisena_format_plugin_contract::native_source_layouts::SOURCE_QUERY_TEST_CONTROLS,
                "authority":"source inspection only; no original/account/credential/IO or native acceptance"
            })
        );
        return;
    }
    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .expect("compiled Worker description input");
    let description: WorkerDescriptionV1 =
        serde_json::from_str(&input).expect("compiled Worker description");
    assert_eq!(description.build_id, BUILD_ID, "same selected source/build");
    let mut rows = Vec::new();
    let mut declarations = Vec::new();
    prisena_core::visit_native_retained_core_source_layouts(|source| {
        let (size, align) = source.requested.expect("actual Core current source quantity");
        rows.push(json!({"family":source.family,"role":source.role,"size":size,"align":align,"ipcBytes":source.ipc_bytes,"maxSimultaneous":source.max_simultaneous}));
    }).expect("actual Core current source constructors");
    for plugin in description
        .plugins
        .iter()
        .filter(|plugin| plugin.id == "parquet")
    {
        for declaration in &plugin.operation_catalog.operations {
            let projection = declaration.class == OperationClassV1::RetainedProjection;
            let fetch = matches!(
                declaration.class,
                OperationClassV1::Open
                    | OperationClassV1::RetainedProjection
                    | OperationClassV1::LiveRead
            );
            for (enabled, kind, family) in [
                (
                    projection,
                    NativeRetainedOperationKind::Projection,
                    "retained.host.projection",
                ),
                (
                    fetch,
                    NativeRetainedOperationKind::FetchResult,
                    "retained.host.fetch_result",
                ),
            ] {
                if !enabled {
                    continue;
                }
                let family = format!("{family}/{}", declaration.operation_key);
                prisena_core::visit_native_retained_host_source_layouts(kind, declaration, |row| {
                    rows.push(json!({
                        "family": family,
                        "role": row.role,
                        "size": row.requested.size(),
                        "align": row.requested.align(),
                        "ipcBytes": row.ipc_bytes,
                        "maxSimultaneous": row.max_simultaneous,
                    }));
                })
                .expect("actual closed Core caller source layouts");
                declarations.push(json!({
                    "operation": declaration.operation_key,
                    "kind": kind as u8,
                    "maxRequestBytes": declaration.max_request_bytes,
                    "maxResponseBytes": declaration.max_response_bytes,
                    "hostFamily": family,
                }));
            }
        }
    }
    prisena_core::visit_native_reader_startup_source_parts(|part| {
        use prisena_format_plugin_host::hdfs_reader_startup::ReaderStartupFundingDomain;
        let family = match part.funding_domain() {
            ReaderStartupFundingDomain::Runner => "reader.startup.host",
            ReaderStartupFundingDomain::Process => "reader.startup.child",
        };
        rows.push(json!({"family":family,"role":part.role(),"size":part.requested().size(),"align":part.requested().align(),"ipcBytes":part.ipc_bytes(),"maxSimultaneous":part.max_simultaneous()}));
    }).expect("actual private Core Reader authority source phases");
    for (index, layout) in prisena_core::native_worker_process_source_factory_layouts()
        .expect("actual Core process factory")
        .into_iter()
        .enumerate()
    {
        rows.push(json!({"family":"process.host-root","role":format!("part-{index}"),"size":layout.size(),"align":layout.align()}));
    }
    prisena_core::visit_native_reader_startup_core_source_rows(|source| {
        if let Some((size,align)) = source.requested {
            rows.push(json!({"family":source.family,"role":source.role,"size":size,"align":align,"ipcBytes":source.ipc_bytes,"maxSimultaneous":source.max_simultaneous}));
        } else {
            rows.push(json!({"family":source.family,"role":source.role,"absent":true,"ipcBytes":source.ipc_bytes,"maxSimultaneous":source.max_simultaneous}));
        }
    }).expect("actual Core startup source controls");
    prisena_core::hdfs_reader_export::visit_native_initial_retirement_source_rows(|source| {
        if let Some((size,align))=source.requested { rows.push(json!({"family":source.family,"role":source.role,"size":size,"align":align,"ipcBytes":source.ipc_bytes,"maxSimultaneous":source.max_simultaneous})); }
    }).expect("actual independent SourceRoot/Import original retirement controls");
    assert!(!rows.is_empty(), "selected Parquet source declarations");
    let report = json!({
        "schemaVersion": "prisena-native-host-source-layout-input-v1",
        "target": {"os":std::env::consts::OS, "arch":std::env::consts::ARCH, "pointerBytes":std::mem::size_of::<usize>()},
        "authority": "quantities only; no source, payer or qualification",
        "rows": rows,
        "declarations": declarations,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).expect("source quantities JSON")
    );
}
