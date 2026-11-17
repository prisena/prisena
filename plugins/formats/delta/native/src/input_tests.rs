use super::*;
use prisena_delta::{DeltaError, DeltaPhysicalFailure};
use prisena_parquet_admission::{FooterError, FooterLimit, FooterSyntax};

fn member(
    path: &str,
    role: DeltaCheckpointMemberRole,
    part: Option<u32>,
    encoding: DeltaCheckpointEncoding,
) -> DeltaCheckpointMemberRequest {
    DeltaCheckpointMemberRequest {
        relative_path: path.into(),
        declared_size: 123,
        role,
        part,
        encoding,
        max_bytes: 1024 * 1024,
    }
}

#[test]
fn checkpoint_source_roles_admit_only_their_fixed_scope_and_encoding() {
    use DeltaCheckpointEncoding::{Json, Parquet};
    use DeltaCheckpointMemberRole::{Part, Root, Sidecar};
    for request in [
        member(
            "_delta_log/00000000000000000010.checkpoint.parquet",
            Root,
            None,
            Parquet,
        ),
        member(
            "_delta_log/00000000000000000010.checkpoint.0000000001.0000000002.parquet",
            Part,
            Some(1),
            Parquet,
        ),
        member(
            "_delta_log/00000000000000000010.checkpoint.12345678-1234-1234-1234-123456789abc.json",
            Root,
            None,
            Json,
        ),
        member("_delta_log/_sidecars/a.parquet", Sidecar, None, Parquet),
        member("_delta_log/_sidecars/year/成员", Sidecar, None, Parquet),
    ] {
        assert!(checkpoint_request_valid(&request, 4096), "{request:?}");
    }
    for request in [
        member(
            "_delta_log/00000000000000000010.checkpoint.parquet",
            Root,
            Some(1),
            Parquet,
        ),
        member(
            "_delta_log/00000000000000000010.checkpoint.parquet",
            Root,
            None,
            Json,
        ),
        member(
            "_delta_log/00000000000000000010.checkpoint.0000000001.0000000002.parquet",
            Part,
            Some(2),
            Parquet,
        ),
        member(
            "_delta_log/00000000000000000010.checkpoint.0000000001.0000000002.parquet",
            Root,
            None,
            Parquet,
        ),
        member("_delta_log/00000000000000000010.json", Root, None, Json),
        member("_delta_log/_sidecars/a", Sidecar, None, Json),
        member("_delta_log/_sidecars/a", Sidecar, Some(1), Parquet),
        member("_delta_log/a", Sidecar, None, Parquet),
        member("_delta_log/_sidecars/", Sidecar, None, Parquet),
        member("_delta_log/_sidecars/a/../b", Sidecar, None, Parquet),
        member("_delta_log/_sidecars//b", Sidecar, None, Parquet),
        member("_delta_log/_sidecars/./b", Sidecar, None, Parquet),
        member("_delta_log/_sidecars/%2e%2e/b", Sidecar, None, Parquet),
        member("_delta_log/_sidecars/a%20b", Sidecar, None, Parquet),
        member("_delta_log/_sidecars/a?b", Sidecar, None, Parquet),
        member("_delta_log/_sidecars/a\\b", Sidecar, None, Parquet),
        member("/_delta_log/_sidecars/a", Sidecar, None, Parquet),
        member("s3://bucket/_delta_log/_sidecars/a", Sidecar, None, Parquet),
    ] {
        assert!(!checkpoint_request_valid(&request, 4096), "{request:?}");
    }
    let request = member("_delta_log/_sidecars/a", Sidecar, None, Parquet);
    assert!(checkpoint_request_valid(
        &request,
        request.relative_path.len()
    ));
    assert!(!checkpoint_request_valid(
        &request,
        request.relative_path.len() - 1
    ));
}

#[test]
fn json_route_never_admits_checkpoint_or_sidecar_members() {
    assert!(json_name("00000000000000000000.json"));
    assert!(json_name("09223372036854775807.json"));
    for name in [
        "_last_checkpoint",
        "00000000000000000000.checkpoint.parquet",
        "0000000000000000000.json",
        "09223372036854775808.json",
        "0000000000000000000x.json",
    ] {
        assert!(!json_name(name));
    }
}

#[test]
fn native_input_shape_fits_existing_transient_allowance_and_checks_overflow() {
    let budget = DeltaOpenBudget::default();
    let allowance = NativeInput::working_allowance(&budget).unwrap();
    assert!(allowance < super::super::TRANSIENT_WORKING);
    assert!(
        allowance
            >= (budget.max_metadata_members * (size_of::<Captured>() + budget.max_path_bytes))
                as u64
    );
    let mut overflow = budget;
    overflow.max_name_bytes = usize::MAX;
    assert_eq!(
        NativeInput::working_allowance(&overflow).unwrap_err().code,
        "deltaBudgetExceeded"
    );
}

#[test]
fn physical_and_footer_failures_keep_typed_public_categories() {
    for (kind, code) in [
        (DeltaPhysicalFailure::Invalid, "deltaInvalidMetadata"),
        (DeltaPhysicalFailure::Unsupported, "deltaUnsupported"),
        (DeltaPhysicalFailure::Limit, "deltaBudgetExceeded"),
    ] {
        let failure = super::super::leaf_failure(DeltaError::CheckpointPhysical {
            kind,
            reason: "bounded physical fixture",
        });
        assert_eq!(failure.code, code);
        assert_eq!(failure.subject, "checkpoint-physical");
        assert!(failure.diagnostic().is_some());
    }
    for (error, code) in [
        (
            FooterError::InvalidPolicy {
                axis: FooterLimit::InputBytes,
            },
            "deltaBudgetExceeded",
        ),
        (
            FooterError::Limit {
                axis: FooterLimit::Rows,
                offset: 7,
            },
            "deltaBudgetExceeded",
        ),
        (
            FooterError::Syntax {
                kind: FooterSyntax::UnexpectedEnd,
                offset: 2,
            },
            "deltaInvalidMetadata",
        ),
    ] {
        let failure = super::super::leaf_failure(DeltaError::CheckpointFooter(error));
        assert_eq!(failure.code, code);
        assert_eq!(failure.subject, "checkpoint-footer");
        assert!(failure.diagnostic().is_some());
    }
}
