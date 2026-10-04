use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    InspectionTargetKindV1, InspectionTargetShapeV1, WorkerJobPolicyV1, grpc::valid_wire_id,
    validate_worker_job_policy_v1,
};

pub const GENERATION_RESULT_ENVELOPE_SCHEMA_V1: &str = "prisena-generation-result-envelope-v1";
pub const MAX_GENERATED_OUTPUTS: usize = 64;
pub const MAX_GENERATION_CHILD_NAME_BYTES: usize = 80;
pub const MAX_GENERATION_RELATIVE_PATH_BYTES: usize = 512;
pub const MAX_GENERATION_PATH_COMPONENTS: usize = 24;
pub const MAX_GENERATION_COMPONENT_BYTES: usize = 128;
/// A result envelope rides in its result's Job snapshots. Within
/// [`MAX_GENERATED_OUTPUTS`] and the path bounds a plan can still state more,
/// so this aggregate bound is the one that binds first; the Worker checks it
/// before the publication claim.
pub const MAX_GENERATION_RESULT_ENVELOPE_BYTES: usize = crate::grpc::MAX_RESULT_ENVELOPE_BYTES;

fn generation_result_envelope_schema(
    _: &mut schemars::r#gen::SchemaGenerator,
) -> schemars::schema::Schema {
    crate::constant_string_schema(GENERATION_RESULT_ENVELOPE_SCHEMA_V1)
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum GenerationOutputDispositionV1 {
    NotPublished,
    Published,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenerationWorkerBindingV1 {
    pub worker_group_id: String,
    pub process_epoch: String,
    pub operation_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedOutputV1 {
    pub output_key: String,
    pub table: String,
    pub format: String,
    pub target_kind: InspectionTargetKindV1,
    /// Whether `relative_output_path` is one file or one directory tree.
    pub target_shape: InspectionTargetShapeV1,
    pub row_count: u64,
    pub byte_count: u64,
    pub relative_output_path: String,
    pub relative_open_path: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenerationResultEnvelopeV1 {
    /// [`GENERATION_RESULT_ENVELOPE_SCHEMA_V1`].
    #[schemars(schema_with = "generation_result_envelope_schema")]
    pub schema_version: String,
    pub generation_id: String,
    pub function_id: String,
    pub worker: GenerationWorkerBindingV1,
    pub output_authority_id: String,
    pub directory_name: String,
    pub output_disposition: GenerationOutputDispositionV1,
    pub job_policy_revision: String,
    pub job_policy: WorkerJobPolicyV1,
    pub admission_policy_revision: String,
    pub total_rows: u64,
    pub total_bytes: u64,
    #[schemars(length(max = "MAX_GENERATED_OUTPUTS"))]
    pub outputs: Vec<GeneratedOutputV1>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GenerationContractErrorCodeV1 {
    BoundsExceeded,
    InvalidIdentity,
    InvalidEnvelope,
    RouteMismatch,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationContractErrorV1 {
    pub code: GenerationContractErrorCodeV1,
    pub subject: &'static str,
}

#[allow(clippy::too_many_arguments)]
pub fn validate_generation_result_envelope_v1(
    envelope: &GenerationResultEnvelopeV1,
    operation_key: &str,
    function_id: &str,
    worker_group_id: &str,
    process_epoch: &str,
    generation_id: &str,
    output_authority_id: &str,
    directory_name: &str,
) -> Result<(), GenerationContractErrorV1> {
    let encoded = serde_json::to_vec(envelope).map_err(|_| {
        error(
            GenerationContractErrorCodeV1::InvalidEnvelope,
            "generation-result-json",
        )
    })?;
    if encoded.len() > MAX_GENERATION_RESULT_ENVELOPE_BYTES
        || envelope.outputs.is_empty()
        || envelope.outputs.len() > MAX_GENERATED_OUTPUTS
    {
        return Err(error(
            GenerationContractErrorCodeV1::BoundsExceeded,
            "generation-result-envelope",
        ));
    }
    if envelope.schema_version != GENERATION_RESULT_ENVELOPE_SCHEMA_V1
        || !valid_id(&envelope.generation_id)
        || !crate::valid_function_id(&envelope.function_id)
        || !valid_id(&envelope.worker.worker_group_id)
        || !valid_id(&envelope.worker.process_epoch)
        || !valid_id(&envelope.worker.operation_key)
        || !valid_id(&envelope.output_authority_id)
        || !valid_id(&envelope.job_policy_revision)
        || !valid_id(&envelope.admission_policy_revision)
        || !valid_generation_child_name_v1(&envelope.directory_name)
        || envelope.output_disposition != GenerationOutputDispositionV1::Published
        || validate_worker_job_policy_v1(envelope.job_policy).is_err()
    {
        return Err(error(
            GenerationContractErrorCodeV1::InvalidEnvelope,
            "generation-result-envelope",
        ));
    }
    if envelope.function_id != function_id
        || envelope.worker.operation_key != operation_key
        || envelope.worker.worker_group_id != worker_group_id
        || envelope.worker.process_epoch != process_epoch
        || envelope.generation_id != generation_id
        || envelope.output_authority_id != output_authority_id
        || envelope.directory_name != directory_name
    {
        return Err(error(
            GenerationContractErrorCodeV1::RouteMismatch,
            "generation-result-route",
        ));
    }

    let mut keys = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    let mut output_paths = Vec::<&str>::new();
    let mut total_rows = 0_u64;
    let mut total_bytes = 0_u64;
    for output in &envelope.outputs {
        if !valid_id(&output.output_key)
            || !valid_id(&output.table)
            || !crate::valid_format_identifier(&output.format)
            || !keys.insert(output.output_key.as_str())
            || !pairs.insert((output.table.as_str(), output.format.as_str()))
            || !valid_generation_relative_path_v1(&output.relative_output_path)
            || !valid_generation_relative_path_v1(&output.relative_open_path)
            || !relative_path_contains(&output.relative_output_path, &output.relative_open_path)
            || output_paths.iter().any(|existing| {
                relative_path_contains(existing, &output.relative_output_path)
                    || relative_path_contains(&output.relative_output_path, existing)
            })
        {
            return Err(error(
                GenerationContractErrorCodeV1::InvalidEnvelope,
                "generated-output",
            ));
        }
        output_paths.push(&output.relative_output_path);
        total_rows = total_rows.checked_add(output.row_count).ok_or_else(|| {
            error(
                GenerationContractErrorCodeV1::BoundsExceeded,
                "generation-total-rows",
            )
        })?;
        total_bytes = total_bytes.checked_add(output.byte_count).ok_or_else(|| {
            error(
                GenerationContractErrorCodeV1::BoundsExceeded,
                "generation-total-bytes",
            )
        })?;
    }
    if envelope.total_rows != total_rows || envelope.total_bytes != total_bytes {
        return Err(error(
            GenerationContractErrorCodeV1::InvalidEnvelope,
            "generation-result-totals",
        ));
    }
    Ok(())
}

pub fn valid_generation_child_name_v1(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_GENERATION_CHILD_NAME_BYTES
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

pub fn valid_generation_relative_path_v1(value: &str) -> bool {
    if value.is_empty()
        || value.len() > MAX_GENERATION_RELATIVE_PATH_BYTES
        || value.starts_with('/')
        || value.ends_with('/')
        || value.contains('\0')
        || value.contains('\\')
    {
        return false;
    }
    let components = value.split('/').collect::<Vec<_>>();
    !components.is_empty()
        && components.len() <= MAX_GENERATION_PATH_COMPONENTS
        && components.iter().all(|component| {
            !component.is_empty()
                && *component != "."
                && *component != ".."
                && component.len() <= MAX_GENERATION_COMPONENT_BYTES
        })
}

fn relative_path_contains(root: &str, target: &str) -> bool {
    target == root
        || target
            .strip_prefix(root)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn valid_id(value: &str) -> bool {
    valid_wire_id(value, 128)
}

fn error(code: GenerationContractErrorCodeV1, subject: &'static str) -> GenerationContractErrorV1 {
    GenerationContractErrorV1 { code, subject }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WorkerJobPolicyV1, WorkerOpenReadPolicyV1};

    fn envelope() -> GenerationResultEnvelopeV1 {
        GenerationResultEnvelopeV1 {
            schema_version: GENERATION_RESULT_ENVELOPE_SCHEMA_V1.into(),
            generation_id: "generation-1".into(),
            function_id: "parquet.generate".into(),
            worker: GenerationWorkerBindingV1 {
                worker_group_id: "worker-1".into(),
                process_epoch: "epoch-1".into(),
                operation_key: "lifecycle.generate".into(),
            },
            output_authority_id: "output-authority-1".into(),
            directory_name: "tpch-output".into(),
            output_disposition: GenerationOutputDispositionV1::Published,
            job_policy_revision: "worker-policy-1".into(),
            job_policy: WorkerJobPolicyV1 {
                open_read: WorkerOpenReadPolicyV1::default(),
                ..WorkerJobPolicyV1::default()
            },
            admission_policy_revision: "worker-policy-1".into(),
            total_rows: 5,
            total_bytes: 12,
            outputs: vec![GeneratedOutputV1 {
                output_key: "region-parquet".into(),
                table: "region".into(),
                format: "parquet".into(),
                target_kind: InspectionTargetKindV1::from_static("parquetFile"),
                target_shape: InspectionTargetShapeV1::File,
                row_count: 5,
                byte_count: 12,
                relative_output_path: "parquet/region.parquet".into(),
                relative_open_path: "parquet/region.parquet".into(),
            }],
        }
    }

    #[test]
    fn generation_result_requires_safe_complete_unique_outputs() {
        let valid = envelope();
        validate_generation_result_envelope_v1(
            &valid,
            "lifecycle.generate",
            "parquet.generate",
            "worker-1",
            "epoch-1",
            "generation-1",
            "output-authority-1",
            "tpch-output",
        )
        .unwrap();

        for invalid_path in ["", "/absolute", "../escape", "a//b", "a/./b", "a\\b"] {
            let mut invalid = valid.clone();
            invalid.outputs[0].relative_open_path = invalid_path.into();
            assert!(
                validate_generation_result_envelope_v1(
                    &invalid,
                    "lifecycle.generate",
                    "parquet.generate",
                    "worker-1",
                    "epoch-1",
                    "generation-1",
                    "output-authority-1",
                    "tpch-output",
                )
                .is_err()
            );
        }
    }

    fn validate(envelope: &GenerationResultEnvelopeV1) -> Result<(), GenerationContractErrorV1> {
        validate_generation_result_envelope_v1(
            envelope,
            "lifecycle.generate",
            "parquet.generate",
            "worker-1",
            "epoch-1",
            "generation-1",
            "output-authority-1",
            "tpch-output",
        )
    }

    fn encoded_len(envelope: &GenerationResultEnvelopeV1) -> usize {
        serde_json::to_vec(envelope).unwrap().len()
    }

    /// One output of the most a plan may state: under its own root, two
    /// path components long, `fill` characters in its file name and `pad`
    /// in its key. Every character of the name is in both of its paths.
    fn output(ordinal: usize, fill: usize, pad: usize) -> GeneratedOutputV1 {
        let path = format!(
            "d{ordinal:02}/{}/{}/f{}.parquet",
            "a".repeat(120),
            "b".repeat(120),
            "c".repeat(fill)
        );
        GeneratedOutputV1 {
            output_key: format!("o{ordinal:02}{}", "k".repeat(pad)),
            table: format!("t{ordinal:02}"),
            format: "parquet".into(),
            target_kind: InspectionTargetKindV1::from_static("parquetFile"),
            target_shape: InspectionTargetShapeV1::File,
            row_count: 1,
            byte_count: 1,
            relative_output_path: path.clone(),
            relative_open_path: path,
        }
    }

    /// An envelope of [`MAX_GENERATED_OUTPUTS`] outputs whose JSON is exactly
    /// `bytes` long.
    fn envelope_of(bytes: usize) -> GenerationResultEnvelopeV1 {
        const FILL: usize = MAX_GENERATION_COMPONENT_BYTES - "f.parquet".len();
        const PAD: usize = 128 - "o00".len();
        let mut fills = [0; MAX_GENERATED_OUTPUTS];
        let mut pads = [0; MAX_GENERATED_OUTPUTS];
        let build = |fills: &[usize], pads: &[usize]| {
            let mut envelope = envelope();
            envelope.outputs = (0..MAX_GENERATED_OUTPUTS)
                .map(|ordinal| output(ordinal, fills[ordinal], pads[ordinal]))
                .collect();
            envelope.total_rows = MAX_GENERATED_OUTPUTS as u64;
            envelope.total_bytes = MAX_GENERATED_OUTPUTS as u64;
            envelope
        };
        let mut missing = bytes - encoded_len(&build(&fills, &pads));
        for fill in &mut fills {
            *fill = (missing / 2).min(FILL);
            missing -= 2 * *fill;
        }
        for pad in &mut pads {
            *pad = missing.min(PAD);
            missing -= *pad;
        }
        assert_eq!(missing, 0, "{bytes} bytes are out of this shape's reach");
        let envelope = build(&fills, &pads);
        assert_eq!(encoded_len(&envelope), bytes);
        envelope
    }

    /// The aggregate bound is exact: an envelope of the whole result budget
    /// is valid, and one byte more is too large however valid its outputs.
    #[test]
    fn the_result_budget_bounds_the_whole_envelope() {
        validate(&envelope_of(MAX_GENERATION_RESULT_ENVELOPE_BYTES)).unwrap();
        assert_eq!(
            validate(&envelope_of(MAX_GENERATION_RESULT_ENVELOPE_BYTES + 1))
                .unwrap_err()
                .code,
            GenerationContractErrorCodeV1::BoundsExceeded
        );
    }

    /// The output count and path bounds alone admit an envelope past the
    /// result budget, so the budget is what binds.
    #[test]
    fn output_and_path_bounds_admit_more_than_the_budget() {
        let mut widest = envelope();
        widest.outputs = (0..MAX_GENERATED_OUTPUTS)
            .map(|ordinal| {
                let path = (0..4)
                    .map(|component| format!("{ordinal:02}{component}{}", "p".repeat(124)))
                    .collect::<Vec<_>>()
                    .join("/");
                assert_eq!(path.len(), MAX_GENERATION_RELATIVE_PATH_BYTES - 1);
                GeneratedOutputV1 {
                    output_key: format!("o{ordinal:02}{}", "k".repeat(125)),
                    table: format!("t{ordinal:02}{}", "t".repeat(125)),
                    relative_output_path: path.clone(),
                    relative_open_path: path,
                    ..output(ordinal, 0, 0)
                }
            })
            .collect();
        widest.total_rows = MAX_GENERATED_OUTPUTS as u64;
        widest.total_bytes = MAX_GENERATED_OUTPUTS as u64;
        assert!(encoded_len(&widest) > MAX_GENERATION_RESULT_ENVELOPE_BYTES);
        assert_eq!(
            validate(&widest).unwrap_err().code,
            GenerationContractErrorCodeV1::BoundsExceeded
        );
    }

    #[test]
    fn generation_names_are_closed_and_portable() {
        for value in ["tpch", "tpch-0.01", "A_B"] {
            assert!(valid_generation_child_name_v1(value));
        }
        for value in ["", ".hidden", "with space", "slash/name", "é"] {
            assert!(!valid_generation_child_name_v1(value));
        }
    }

    #[test]
    fn generation_result_rejects_overlapping_output_roots() {
        let mut invalid = envelope();
        invalid.total_rows = 10;
        invalid.total_bytes = 24;
        invalid.outputs.push(GeneratedOutputV1 {
            output_key: "region-parquet-child".into(),
            table: "nation".into(),
            format: "parquet".into(),
            target_kind: InspectionTargetKindV1::from_static("parquetFile"),
            target_shape: InspectionTargetShapeV1::File,
            row_count: 5,
            byte_count: 12,
            relative_output_path: "parquet/region.parquet/nested".into(),
            relative_open_path: "parquet/region.parquet/nested".into(),
        });

        assert!(
            validate_generation_result_envelope_v1(
                &invalid,
                "lifecycle.generate",
                "parquet.generate",
                "worker-1",
                "epoch-1",
                "generation-1",
                "output-authority-1",
                "tpch-output",
            )
            .is_err()
        );
    }
}
