use super::*;
use prisena_model::document::{LinkTarget, Value};
#[test]
fn invalid_footer_requests_keep_the_primary_failure_and_fixed_detail() {
    let cases: [(&[u8], &str); 4] = [
        (
            b"{",
            "The Iceberg footer request ended before the JSON was complete",
        ),
        (
            b"{}",
            "The Iceberg footer request fields do not match its private schema",
        ),
        (
            br#"{"role":false}"#,
            "The Iceberg footer request could not be decoded",
        ),
        (b"{?}", "The Iceberg footer request could not be decoded"),
    ];
    for (request, detail) in cases {
        let failure = serde_json::from_slice::<Request>(request)
            .map_err(request_failure)
            .err()
            .expect("invalid footer request must be refused");
        let expected = refused("private-request").with_static_developer_detail(detail);
        assert_eq!(failure, expected);
        assert_eq!(
            failure.developer_detail().map(|value| value.message()),
            expected.developer_detail().map(|value| value.message()),
        );
        assert!(!failure.owns_developer_detail());
    }
}
#[test]
fn actual_navigation_request_preserves_all_identity_and_fits_validator_bound() {
    for role in [Role::Data, Role::PositionDelete, Role::EqualityDelete] {
        let value = document::navigation(u32::MAX, u32::MAX, role, [0xff; 32]);
        let Value::Link {
            target: LinkTarget::DeferredPage { page },
            ..
        } = value
        else {
            panic!("actual deferred navigation")
        };
        assert_eq!(page.load.function_id, "iceberg.physical");
        // The data file page names no Row Group or column.
        assert_eq!(page.load.request.as_object().unwrap().len(), 6);
        assert_eq!(page.load.request["section"], "file");
        // The widest request a footer page links: every selector at its
        // largest, with the longest section name.
        let mut request = page.load.request.clone();
        request["offset"] = serde_json::json!(u32::MAX);
        request["rowGroup"] = serde_json::json!(u32::MAX);
        request["column"] = serde_json::json!(u32::MAX);
        request["section"] = serde_json::json!("columnChunk");
        assert!(serde_json::to_vec(&request).unwrap().len() <= 256);
        let parsed: Request = serde_json::from_value(request).unwrap();
        assert_eq!(parsed.role, role);
        assert_eq!(parsed.occurrence, u32::MAX);
        assert_eq!(parsed.entry, u32::MAX);
        assert!(revision_matches(&parsed.revision, [0xff; 32]));
        assert!(page.id.contains(role.name()));
        page.load.validate().unwrap();
    }
}
#[test]
fn revision_is_exact_canonical_and_not_a_path_or_prefix_selector() {
    let original = [0xab; 32];
    let canonical = prisena_model::document::hex_of(&original);
    assert!(revision_matches(&canonical, original));
    assert!(!revision_matches(&canonical[..62], original));
    assert!(!revision_matches(&(canonical.clone() + "00"), original));
    assert!(!revision_matches(&canonical.to_uppercase(), original));
    assert!(!revision_matches(&canonical, [0xac; 32]));
}
#[test]
fn request_rejects_unknown_fields_roles_and_noninteger_selectors_without_a_decoder_fallback() {
    let valid =
        serde_json::json!({"occurrence":0,"entry":0,"role":"data","revision":"00".repeat(32)});
    for (key, value) in [
        ("path", serde_json::json!("data/part-0.parquet")),
        ("role", serde_json::json!("unknown")),
        ("entry", serde_json::json!(-1)),
        ("offset", serde_json::json!(1.5)),
        ("column", serde_json::json!(-1)),
        // The earlier section names are not this request's.
        ("section", serde_json::json!("overview")),
        ("section", serde_json::json!("columns")),
    ] {
        let mut input = valid.clone();
        input[key] = value;
        assert!(serde_json::from_value::<Request>(input).is_err());
    }
    let _: Request = serde_json::from_value(valid).unwrap();
}
