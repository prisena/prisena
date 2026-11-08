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
fn main() {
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
    let report = json!({
        "schemaVersion":"prisena-native-source-layout-input-v1",
        "target":{"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"pointerBytes":std::mem::size_of::<usize>()},
        "authority":"quantities-only; no Source/profile/payment/qualification",
        "binding":"BUILD_ID intentionally excluded from value table to avoid self-hashing; source/target/feature/artifact binding is an independent generator input",
        "rows":rows,
        "actualIdentifierBounds":{"job":open.max_actual_job_id_bytes,"result":open.max_actual_result_id_bytes,"session":open.max_actual_session_id_bytes,"sha256":open.actual_result_sha256_bytes},
        "missingSourceFamilies":["cold-pool-and-threads","complete-parquet-capture-and-sdk","complete-h2-http-and-process-base","reader-startup-and-platform","retained-complete-current-and-source-validators"]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).expect("fixed source report JSON")
    );
}
