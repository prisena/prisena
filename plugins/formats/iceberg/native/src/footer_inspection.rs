//! The current local metadata callback over an already held Parquet occurrence.
//! No provider/rows, second capture, path reopen or sealed Open control.
#[path = "footer_document.rs"]
mod document;
#[cfg(feature = "test-support")]
#[path = "footer_observation.rs"]
pub(crate) mod observation;
#[path = "footer_source.rs"]
mod source;
use crate::row_runtime::MemberRole;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, PayloadMemoryError,
};
use prisena_parquet_footer_document::{FooterPage, Model, Payer, Section};
use prisena_plugin_sdk::{adapter::LocalLiveReadContext, query_funding::QueryPlanningOwner};
use serde::{Deserialize, Serialize};
use std::mem::size_of;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Role {
    Data,
    PositionDelete,
    EqualityDelete,
}
impl Role {
    fn actual(self) -> MemberRole {
        match self {
            Self::Data => MemberRole::Data,
            Self::PositionDelete => MemberRole::PositionDelete,
            Self::EqualityDelete => MemberRole::EqualityDelete,
        }
    }
    pub(crate) fn from_actual(role: MemberRole) -> Self {
        match role {
            MemberRole::Data => Self::Data,
            MemberRole::PositionDelete => Self::PositionDelete,
            MemberRole::EqualityDelete => Self::EqualityDelete,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::PositionDelete => "positionDelete",
            Self::EqualityDelete => "equalityDelete",
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    occurrence: u32,
    entry: u32,
    role: Role,
    #[serde(default)]
    section: Section,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    row_group: Option<u32>,
    #[serde(default)]
    column: Option<u32>,
    revision: String,
}
#[track_caller]
fn refused(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new(
        "icebergPhysicalFooterRefused",
        if subject.len() <= 96 {
            subject
        } else {
            "checked-footer"
        },
    )
}
#[track_caller]
fn request_failure(error: serde_json::Error) -> AdapterFailure {
    let detail = if error.is_eof() {
        "The Iceberg footer request ended before the JSON was complete"
    } else if error.is_data() {
        "The Iceberg footer request fields do not match its private schema"
    } else {
        "The Iceberg footer request could not be decoded"
    };
    refused("private-request").with_static_developer_detail(detail)
}
fn failure(error: &(dyn std::error::Error + 'static)) -> AdapterFailure {
    use crate::row_runtime::ranges::RangeError;
    use prisena_plugin_sdk::local_table::query_reads::{TableReadError, TableReadRefusal};
    let mut cause = Some(error);
    for _ in 0..32 {
        let Some(e) = cause else { break };
        if e.is::<prisena_plugin_sdk::query_funding::FundingError>()
            || matches!(
                e.downcast_ref::<datafusion::error::DataFusionError>(),
                Some(datafusion::error::DataFusionError::ResourcesExhausted(_))
            )
        {
            return AdapterFailure::new("queryMemoryExhausted", "iceberg-footer");
        }
        match e.downcast_ref::<RangeError>() {
            Some(RangeError::Cancelled) => return AdapterFailure::canceled(),
            Some(RangeError::Binding(original)) => return original.original().clone(),
            Some(RangeError::Refused(reason)) => {
                return refused("checked-footer").with_static_developer_detail(reason);
            }
            _ => {}
        }
        if let Some(read) = e.downcast_ref::<TableReadError>() {
            if let Some(original) = read.adapter_failure() {
                return original.clone();
            }
            if matches!(read.refusal(), Some(TableReadRefusal::Funding(_))) {
                return AdapterFailure::new("queryMemoryExhausted", "iceberg-footer");
            }
            if read.refusal() == Some(TableReadRefusal::SourceChanged) {
                return AdapterFailure::new("sourceChanged", "iceberg-footer")
                    .with_static_developer_detail(
                        "A held Iceberg member ended before its captured extent",
                    );
            }
            if read.io_error().is_some() {
                return AdapterFailure::new("sourceReadFailed", "iceberg-footer");
            }
        }
        if let Some(p) =
            e.downcast_ref::<prisena_parquet_admission::physical::PhysicalError<RangeError>>()
        {
            match p {
                prisena_parquet_admission::physical::PhysicalError::Interrupted(inner)
                | prisena_parquet_admission::physical::PhysicalError::Footer(
                    prisena_parquet_admission::FooterError::Interrupted(inner),
                ) => {
                    cause = Some(inner);
                    continue;
                }
                prisena_parquet_admission::physical::PhysicalError::Invalid(reason)
                | prisena_parquet_admission::physical::PhysicalError::Unsupported(reason)
                | prisena_parquet_admission::physical::PhysicalError::Limit(reason) => {
                    return refused(reason);
                }
                prisena_parquet_admission::physical::PhysicalError::Allocation => {
                    return AdapterFailure::new("allocationFailed", "iceberg-footer");
                }
                _ => {}
            }
        }
        cause = e.source();
    }
    refused("checked-footer")
}
fn memory(e: PayloadMemoryError) -> AdapterFailure {
    match e {
        PayloadMemoryError::Canceled => AdapterFailure::canceled(),
        PayloadMemoryError::OperationMemoryLimit => AdapterFailure::operation_memory_limit(),
        PayloadMemoryError::Capacity => AdapterFailure::new("resultTooLarge", "iceberg-footer"),
        PayloadMemoryError::Closed | PayloadMemoryError::Shutdown => {
            AdapterFailure::new("operationUnavailable", "iceberg-footer")
        }
        _ => AdapterFailure::new("adapterState", "iceberg-footer"),
    }
}
fn add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or_else(|| refused("arithmetic"))
}
fn decode_quote(n: usize) -> Result<usize, AdapterFailure> {
    // Escaped-string scratch <=4n, retained revision <=n. A first serde error
    // can debug-escape Unexpected::Str to<=6n; its geometric request history
    // plus Box<str> shrink is<=5*(6n+fixed). Separate families total<=36n.
    let keys = [
        "occurrence",
        "entry",
        "role",
        "section",
        "offset",
        "rowGroup",
        "column",
        "revision",
    ];
    let fixed = "unknown field ``, expected one of ".len()
        + keys.iter().map(|k| k.len() + 4).sum::<usize>();
    add(
        add(
            size_of::<Box<str>>() + size_of::<std::io::Error>() + 3 * size_of::<usize>() + 4 * 15,
            5 * fixed + 2 * 96,
        )?,
        n.checked_mul(36)
            .ok_or_else(|| refused("decode-arithmetic"))?,
    )
}
fn revision_matches(text: &str, original: [u8; 32]) -> bool {
    if text.len() != 64 {
        return false;
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .zip(original)
        .all(|(v, b)| v[0] == HEX[(b >> 4) as usize] && v[1] == HEX[(b & 15) as usize])
}
pub(crate) fn execute(
    adapter: &crate::IcebergAdapter,
    job: AdapterJob,
    context: JobExecutionContext,
    actual: LocalLiveReadContext<'_>,
) -> Result<AdapterResult, AdapterFailure> {
    if job.operation_key != "iceberg.physical.v1"
        || job.private_request.len() > prisena_model::document::MAX_REQUEST_BYTES
    {
        return Err(refused("operation-or-request-size"));
    }
    let id = job
        .session_id
        .as_deref()
        .ok_or_else(|| refused("session"))?;
    let window = job
        .owner
        .window_id
        .as_deref()
        .ok_or_else(|| refused("window"))?;
    let session = crate::ordinary_rows::row_session(adapter, id, Some(window), "iceberg-footer")?;
    let delegated = job.source.as_ref().ok_or_else(|| refused("source"))?;
    if delegated.local_form()
        != Some(prisena_format_worker_runtime::AdapterLocalSourceForm::TableRootWithMetadata)
    {
        return Err(refused("local-explicit-table"));
    }
    session.source().bind_current_source(delegated)?;
    context.authorize_read_attempt()?;
    let receiver = context
        .live_read_result_receiver()
        .ok_or_else(|| refused("result-receiver"))?;
    if receiver.frozen_bounds().payload_bytes != job.result_policy.payload_bytes {
        return Err(refused("frozen-result-bounds"));
    }
    let total = add(
        add(
            add(
                source::Funding::control_bytes(&session).map_err(|e| failure(&e))?,
                QueryPlanningOwner::control_bytes().map_err(|e| failure(&e))?,
            )?,
            prisena_parquet_admission::physical::PhysicalLimits::default().max_working_bytes
                as usize,
        )?,
        add(
            document::upper_bytes()?,
            decode_quote(job.private_request.len())?,
        )?,
    )?;
    let funding = source::Funding::bind(session.clone(), &actual, &job, &context, total)
        .map_err(|e| failure(&e))?;
    let decode_payment = funding
        .reserve(decode_quote(job.private_request.len())?)
        .map_err(|e| failure(&e))?;
    let request: Request =
        serde_json::from_slice(&job.private_request).map_err(|error| request_failure(error))?;
    if !revision_matches(&request.revision, session.revision()) {
        return Err(
            AdapterFailure::new("sourceChanged", "iceberg-footer-revision")
                .with_static_developer_detail(
                    "The requested footer revision differs from the Iceberg Session revision",
                ),
        );
    }
    let selected = FooterPage::from_parts(
        request.section,
        request.offset,
        request.row_group,
        request.column,
    )
    .ok_or_else(|| refused("selector"))?;
    let member = session
        .row_members()
        .and_then(|all| {
            all.iter().find(|v| {
                v.occurrence == request.occurrence as usize
                    && v.entry == request.entry as usize
                    && v.role == request.role.actual()
            })
        })
        .copied()
        .ok_or_else(|| refused("unknown-held-occurrence-role"))?;
    // All request identity/role/revision/extent checks precede Required/member I/O.
    if session.source().member_size(member.member)? != member.length {
        return Err(AdapterFailure::new(
            "sourceChanged",
            "iceberg-footer-extent",
        ));
    }
    let scope = funding.open(&actual, member).map_err(|e| failure(&e))?;
    #[cfg(feature = "test-support")]
    observation::point(scope.job(), scope.probe(), observation::Stage::Bound);
    let outcome = (|| {
        let prepared = scope.prepare().map_err(|e| failure(&e))?;
        let reads = scope.snapshot();
        #[cfg(feature = "test-support")]
        observation::point(
            scope.job(),
            scope.probe(),
            observation::Stage::AfterPrepared,
        );
        if reads.data_delivered != 0 {
            return Err(refused("data-read"));
        }
        let funding = document::Funding(&scope);
        let mut model = Model::new(
            &funding,
            document::REQUESTS,
            document::largest()?,
            document::error_bytes(),
        )?;
        let value = document::page(
            &mut model,
            prepared.footer_evidence(),
            &request,
            selected,
            [reads.metadata_delivered, reads.data_delivered],
        )?;
        drop(prepared);
        funding.checkpoint()?;
        model.validate(&value)?;
        let size = document::encoded_size(&value)?;
        #[cfg(feature = "test-support")]
        observation::point(
            scope.job(),
            scope.probe(),
            observation::Stage::BeforeEncoding,
        );
        if size as u64 > receiver.frozen_bounds().payload_bytes {
            return Err(AdapterFailure::new("resultTooLarge", "iceberg-footer"));
        }
        let price = receiver.encoded_bytes_quote(size).map_err(memory)?;
        let permit = receiver.reserve(price).map_err(memory)?;
        let mut writer = receiver
            .writer(&context, permit, size)
            .map_err(|e| memory(e.error()))?;
        serde_json::to_writer(&mut writer, &value).map_err(|_| {
            writer.failure().map_or_else(
                || {
                    refused("encode").with_static_developer_detail(
                        "Could not serialize the Iceberg footer page as JSON",
                    )
                },
                memory,
            )
        })?;
        if let Some(e) = writer.failure() {
            return Err(memory(e));
        }
        funding.checkpoint()?;
        drop(value);
        drop(model);
        Ok::<_, AdapterFailure>(writer)
    })();
    #[cfg(feature = "test-support")]
    observation::point(scope.job(), scope.probe(), observation::Stage::BeforeFinal);
    scope.request_close();
    let final_check = actual.runtime.block_on(scope.finish());
    #[cfg(feature = "test-support")]
    observation::point(
        scope.job(),
        scope.probe(),
        observation::Stage::AfterFinal {
            accepted: final_check.is_ok(),
        },
    );
    let writer = outcome?;
    let fence = final_check.map_err(|e| failure(&e))?;
    if fence.metadata_in_flight != 0 || fence.data_in_flight != 0 || fence.data_delivered != 0 {
        return Err(refused("source-account"));
    }
    drop(scope);
    drop(request);
    drop(decode_payment);
    drop(session);
    context.admit_read_completion()?;
    let payload = writer.mint(&context).map_err(|e| memory(e.error()))?;
    Ok(AdapterResult {
        private_result: payload,
        published_session_id: None,
        query_run: None,
        generation_result: None,
    })
}
/// Called only inside the existing original-paid Complete Document operation.
/// It supplies navigation, never source/reader permission.
pub(crate) fn navigation(
    occurrence: u32,
    entry: u32,
    role: MemberRole,
    revision: [u8; 32],
) -> prisena_model::document::Value {
    document::navigation(occurrence, entry, Role::from_actual(role), revision)
}
#[cfg(test)]
#[path = "footer_inspection_tests.rs"]
mod tests;
