//! Independent compiled data for the fixed native Open caller. Descriptors do
//! not mint an account or qualify the source/runtime/native workflow.
use crate::HdfsExecutionError;
use prisena_format_plugin_contract::native_source_layouts as table;

pub use table::NativeHdfsOpenSourceRequirements;

pub fn native_hdfs_open_source_requirements()
-> Result<NativeHdfsOpenSourceRequirements, HdfsExecutionError> {
    let requirements = table::compiled_native_hdfs_open_source_requirements("parquet")
        .map_err(|_| HdfsExecutionError::Authority)?;
    // Independent complete actual source quantities, including bootstrap and
    // original-paid output conservation. A table entry alone is insufficient.
    let raw = crate::native_hdfs_open_source_raw_inputs()?;
    let compiled = raw.requirements_with_format_values_limit(requirements.output_ipc_bytes)?;
    if compiled != requirements {
        return Err(HdfsExecutionError::Authority);
    }
    let actual = crate::native_open_execution_source_layouts()?;
    let check = |family, role, layout| {
        if table::requested_layout(family, role).ok() == Some(Some(layout)) {
            Ok(())
        } else {
            Err(HdfsExecutionError::Authority)
        }
    };
    macro_rules! closed {
        ($($field:ident),+ $(,)?) => {$(check("open-execution", stringify!($field), actual.$field)?;)+};
    }
    closed!(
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
    for (role, layout) in ["raw", "validation", "decode"]
        .into_iter()
        .zip(actual.ended_body)
    {
        check("open-ended-body", role, layout)?;
    }
    for (family, task) in [
        ("unit-current", actual.unit_current),
        ("unit-multi", actual.unit_multi),
    ] {
        check(family, "cell", task.cell.layout)?;
        check(family, "invoice", task.invoice.layout)?;
        if table::requested_layout(family, "future-box").ok()
            != Some(task.future_box.map(|part| part.layout))
        {
            return Err(HdfsExecutionError::Authority);
        }
    }
    check("open-blocking", "cell", actual.blocking.cell.layout)?;
    check("open-blocking", "invoice", actual.blocking.invoice.layout)?;
    if table::requested_layout("open-blocking", "closure-box").ok()
        != Some(actual.blocking.closure_box.map(|part| part.layout))
    {
        return Err(HdfsExecutionError::Authority);
    }
    Ok(requirements)
}

/// Independently compiled existing three-part process quantities, not payment.
pub fn native_hdfs_process_source_requirements()
-> Result<prisena_format_plugin_contract::NativeWorkerProcessSourceRequirements, HdfsExecutionError>
{
    table::compiled_native_worker_process_source_requirements("parquet")
        .map_err(|_| HdfsExecutionError::Authority)
}

/// Actual private import roles for the independently compiled source table.
/// No Source, account, FD, owner or operation is constructed by this census.
pub fn native_hdfs_import_source_layouts() -> Result<[std::alloc::Layout; 7], HdfsExecutionError> {
    let source = crate::reader_description::import_layouts()?;
    let decode =
        |layout: &Option<prisena_format_plugin_contract::grpc_wire::ReaderRequestedLayout>| {
            prisena_format_plugin_contract::reader_open_requirements::decode_layout(layout.as_ref())
                .map_err(|_| HdfsExecutionError::Authority)
        };
    Ok([
        decode(&source.account_fixed)?,
        decode(&source.source_fixed)?,
        decode(&source.import_gate)?,
        decode(&source.readiness_fixed)?,
        decode(&source.source_retirement)?,
        decode(&source.import_retirement)?,
        decode(&source.format_retirement)?,
    ])
}
/// Actual fixed raw channel controls. Queue/task/source obligations remain
/// independently inventoried and this function supplies no payment or grant.
pub fn native_raw_job_channel_source_layouts() -> [std::alloc::Layout; 3] {
    crate::grpc::raw_job_channel_control_requested_layouts()
}
