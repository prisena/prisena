use super::*;
use crate::document_complete::{EntryCollection, EntryValueKind, Section as CompleteSection};

fn decode(bytes: &[u8], function: &str) -> Result<Request, AdapterFailure> {
    route(bytes, function, "projection-fixture")
}

#[test]
fn legacy_windows_preserve_defaults_null_and_actual_section_function_selection() {
    for function in ["metadata", "schema", "snapshots", "history", "raw"] {
        let function = format!("iceberg.{function}");
        for bytes in [b"{}".as_slice(), b"{\"section\":null}"] {
            let Request::Legacy(legacy) = decode(bytes, &function).unwrap() else {
                panic!("legacy window")
            };
            assert_eq!(legacy.offset, 0);
            assert!(legacy.section.is_none());
        }
    }
    for section in [
        document::Section::Properties,
        document::Section::Schemas,
        document::Section::Snapshots,
        document::Section::SnapshotLog,
        document::Section::MetadataLog,
        document::Section::Refs,
        document::Section::PartitionSpecs,
        document::Section::SortOrders,
    ] {
        let bytes = serde_json::to_vec(&serde_json::json!({
            "section": section, "offset": u32::MAX,
        }))
        .unwrap();
        let function = format!("iceberg.{}", section.function());
        let Request::Legacy(legacy) = decode(&bytes, &function).unwrap() else {
            panic!("legacy section")
        };
        assert_eq!(legacy.offset, u32::MAX);
        assert_eq!(legacy.section.unwrap().function(), section.function());
        for wrong in ["metadata", "schema", "snapshots", "history", "raw"] {
            if wrong != section.function() {
                assert_eq!(
                    decode(&bytes, &format!("iceberg.{wrong}"))
                        .unwrap_err()
                        .code,
                    "invalidRequest"
                );
            }
        }
    }
}

#[test]
fn every_complete_section_and_inner_selector_round_trips_only_through_metadata() {
    let mut sections = vec![
        CompleteSection::Overview,
        CompleteSection::Snapshots,
        CompleteSection::SnapshotLog,
        CompleteSection::MetadataLog,
        CompleteSection::Refs,
        CompleteSection::ManifestList,
        CompleteSection::Members,
        CompleteSection::ManifestEntries {
            occurrence: u32::MAX,
        },
        CompleteSection::DeleteEntries { occurrence: 0 },
        CompleteSection::EntryDetails {
            occurrence: 1,
            entry: u32::MAX,
        },
    ];
    for collection in [
        EntryCollection::ColumnSizes,
        EntryCollection::ValueCounts,
        EntryCollection::NullCounts,
        EntryCollection::NanCounts,
        EntryCollection::LowerBounds,
        EntryCollection::UpperBounds,
        EntryCollection::SplitOffsets,
        EntryCollection::EqualityIds,
    ] {
        sections.push(CompleteSection::EntryCollection {
            occurrence: 2,
            entry: 3,
            collection,
        });
    }
    for kind in [
        EntryValueKind::Path,
        EntryValueKind::KeyMetadata,
        EntryValueKind::LowerBound,
        EntryValueKind::UpperBound,
    ] {
        for field_id in [i32::MIN, i32::MAX] {
            sections.push(CompleteSection::EntryValue {
                occurrence: 4,
                entry: 5,
                kind,
                field_id,
            });
        }
    }
    for complete_section in sections {
        let expected = document_complete::Request {
            complete_section,
            offset: u32::MAX,
        };
        let bytes = serde_json::to_vec(&expected).unwrap();
        let Request::Complete(actual) = decode(&bytes, "iceberg.metadata").unwrap() else {
            panic!("Complete request remains typed")
        };
        assert_eq!(actual, expected);
        for wrong in [
            "iceberg.schema",
            "iceberg.snapshots",
            "iceberg.history",
            "iceberg.raw",
        ] {
            assert_eq!(decode(&bytes, wrong).unwrap_err().code, "invalidRequest");
        }
    }
}

#[test]
fn duplicate_key_presence_including_null_and_mixed_selectors_is_rejected() {
    for bytes in [
        r#"{"offset":0,"offset":1}"#,
        r#"{"offset":null,"offset":0}"#,
        r#"{"offset":0,"offset":null}"#,
        r#"{"section":null,"section":null}"#,
        r#"{"section":null,"section":"properties"}"#,
        r#"{"section":"properties","section":null}"#,
        r#"{"section":null,"\u0073ection":null}"#,
        r#"{"completeSection":"overview","completeSection":"members","offset":0}"#,
        r#"{"completeSection":null,"completeSection":"members","offset":0}"#,
        r#"{"completeSection":"overview","completeSection":null,"offset":0}"#,
        r#"{"section":"properties","completeSection":"overview","offset":0}"#,
        r#"{"section":null,"completeSection":"overview","offset":0}"#,
        r#"{"completeSection":"overview","section":null,"offset":0}"#,
        r#"{"completeSection":"overview","section":"properties","offset":0}"#,
    ] {
        assert_eq!(
            decode(bytes.as_bytes(), "iceberg.metadata")
                .unwrap_err()
                .code,
            "privateSchemaMismatch",
            "{bytes}"
        );
    }
}

#[test]
fn root_object_unknown_fields_variants_offsets_and_non_objects_fail_closed() {
    for bytes in [
        r#"null"#,
        r#"[]"#,
        r#"[{}]"#,
        r#"0"#,
        r#""overview""#,
        r#"{} {}"#,
        r#"{"unknown":null}"#,
        r#"{"path":"/ambient/file"}"#,
        r#"{"section":"files"}"#,
        r#"{"section":"overview"}"#,
        r#"{"completeSection":"properties","offset":0}"#,
        r#"{"completeSection":"unknown","offset":0}"#,
        r#"{"completeSection":"overview"}"#,
        r#"{"completeSection":null,"offset":0}"#,
        r#"{"completeSection":"overview","offset":0,"sectionTypo":null}"#,
        r#"{"offset":null}"#,
        r#"{"offset":-1}"#,
        r#"{"offset":4294967296}"#,
        r#"{"offset":1.0}"#,
        r#"{"offset":1e0}"#,
        r#"{"offset":"1"}"#,
        r#"{"offset":true}"#,
        r#"{"offset":[]}"#,
        r#"{"offset":{}}"#,
    ] {
        assert_eq!(
            decode(bytes.as_bytes(), "iceberg.metadata")
                .unwrap_err()
                .code,
            "privateSchemaMismatch",
            "{bytes}"
        );
    }
}

#[test]
fn complete_record_variants_are_closed_at_their_own_field_boundary() {
    for section in [
        r#"{"manifestEntries":{"occurrence":0,"extra":null}}"#,
        r#"{"deleteEntries":{"occurrence":0,"extra":null}}"#,
        r#"{"entryDetails":{"occurrence":0,"entry":0,"extra":null}}"#,
        r#"{"entryCollection":{"occurrence":0,"entry":0,"collection":"equalityIds","extra":null}}"#,
        r#"{"entryValue":{"occurrence":0,"entry":0,"kind":"path","fieldId":0,"extra":null}}"#,
        r#"{"manifestEntries":{"occurrence":0,"occurrence":1}}"#,
        r#"{"manifestEntries":{"occurrence":null,"occurrence":0}}"#,
        r#"{"manifestEntries":{"occurrence":-1}}"#,
        r#"{"manifestEntries":{"occurrence":4294967296}}"#,
        r#"{"manifestEntries":{"occurrence":1.0}}"#,
        r#"{"deleteEntries":{}}"#,
        r#"{"entryDetails":{"occurrence":0,"entry":null}}"#,
        r#"{"entryDetails":{"occurrence":0,"entry":0,"entry":1}}"#,
        r#"{"entryCollection":{"occurrence":0,"entry":0,"collection":"unknown"}}"#,
        r#"{"entryValue":{"occurrence":0,"entry":0,"kind":"unknown","fieldId":0}}"#,
        r#"{"entryValue":{"occurrence":0,"entry":0,"kind":"path","fieldId":null}}"#,
        r#"{"entryValue":{"occurrence":0,"entry":0,"kind":"path","fieldId":2147483648}}"#,
        r#"{"entryValue":{"occurrence":0,"entry":0,"kind":"path","fieldId":-2147483649}}"#,
        r#"{"manifestEntries":{"occurrence":0},"members":null}"#,
    ] {
        let bytes = format!(r#"{{"completeSection":{section},"offset":0}}"#);
        assert_eq!(
            decode(bytes.as_bytes(), "iceberg.metadata")
                .unwrap_err()
                .code,
            "privateSchemaMismatch",
            "{bytes}"
        );
        // The existing public typed Complete request must enforce the same
        // nested record boundary, not only this private router.
        assert!(serde_json::from_slice::<document_complete::Request>(bytes.as_bytes()).is_err());
    }
}

#[test]
fn function_identity_is_closed_without_legacy_or_version_aliases() {
    for function in [
        "metadata",
        "foreign.metadata",
        "delta.metadata",
        "Iceberg.metadata",
        "iceberg.metadata.v1",
        "iceberg.open",
        "iceberg.preview",
        "iceberg.unknown",
        "",
    ] {
        for bytes in [
            b"{}".as_slice(),
            b"{\"completeSection\":\"overview\",\"offset\":0}",
        ] {
            assert_eq!(
                decode(bytes, function).unwrap_err().code,
                "invalidRequest",
                "{function}"
            );
        }
    }
}
