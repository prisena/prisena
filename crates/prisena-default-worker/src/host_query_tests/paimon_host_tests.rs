//! Paimon probes that use private Worker assembly or process supervision.
use super::*;
#[cfg(feature = "query")]
use prisena_model::document::{Block, Value};
use serde_json::json;
#[cfg(feature = "query")]
use std::sync::atomic::Ordering;

#[cfg(feature = "query")]
pub(super) use crate::plugin_host_tests::plugin_paimon::fixtures::source_fds;
use crate::plugin_host_tests::plugin_paimon::fixtures::{
    Source, assert_paimon_preview_functions, claimed_child_preview_window, figure, footers, open,
    projected,
};
#[cfg(feature = "query")]
use crate::plugin_host_tests::plugin_paimon::fixtures::{row, value};

#[test]
#[ignore = "needs a built paimon-development Worker; exercises real confined process supervision"]
fn paimon_spawned_confined_metadata_navigation_retention_refusal_and_recovery() {
    let _serialized = super::spawned_worker::one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("paimon");
    assert_paimon_preview_functions(&hosted);
    for (profile, active) in [("append", 2), ("pk_mor", 4), ("pk_dv", 3)] {
        let source = Source::new(profile);
        let (session, _) = open(&hosted, &source, profile).unwrap();
        let overview = projected(&hosted, &session, json!({}));
        assert_eq!(figure(&overview, "Data files"), active.to_string());
        for section in ["schema", "snapshot", "manifests", "files", "index", "raw"] {
            projected(&hosted, &session, json!({"section":section}));
        }
        let (header, schema, batches) = claimed_child_preview_window(&hosted, &session, 1, 2);
        assert_eq!(header.total, Some(4));
        assert_eq!(header.retained_rows, 2);
        assert_eq!(
            schema
                .fields()
                .iter()
                .map(|field| field.name().as_str())
                .collect::<Vec<_>>(),
            ["id", "value"]
        );
        assert_eq!(
            schema.field(0).data_type(),
            &datafusion::arrow::datatypes::DataType::Int32
        );
        assert_eq!(
            schema.field(1).data_type(),
            &datafusion::arrow::datatypes::DataType::Utf8
        );
        let mut actual = Vec::new();
        for batch in &batches {
            use datafusion::arrow::array::{Array, Int32Array, StringArray};
            let ids = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int32Array>()
                .unwrap();
            let values = batch
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            for row in 0..batch.num_rows() {
                assert!(!ids.is_null(row) && !values.is_null(row));
                actual.push((ids.value(row), values.value(row).to_owned()));
            }
        }
        // Append emits the two original files in complete-identity filename
        // order: 22188... (2:b,3:c), then 2fc59... (1:a,2:b). Preview is not SQL
        // ORDER BY id. PK/DV logical cache output is ordered by its sole key.
        let expected = if profile == "append" {
            vec![(3, "c".to_owned()), (1, "a".to_owned())]
        } else {
            vec![(2, "b2".to_owned()), (3, "c2".to_owned())]
        };
        assert_eq!(actual, expected);
        // Every held data file's footer, read by the confined Worker.
        let held = footers(&hosted, &session);
        assert_eq!(held.len(), active);
        for (descriptor, records) in &held {
            let bytes = hosted
                .live_read(
                    "paimon.physical.v1",
                    &session,
                    descriptor.load.request.clone(),
                )
                .unwrap();
            super::spawned_worker::table_rows::assert_data_file_page(&bytes, *records);
        }
        let before = projected(&hosted, &session, json!({"section":"files"}));
        std::fs::remove_dir_all(source.0.join("manifest")).unwrap();
        assert_eq!(
            projected(&hosted, &session, json!({"section":"files"})),
            before
        );
        assert!(
            hosted
                .workbench
                .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
                .unwrap()
        );
        assert!(
            hosted
                .workbench
                .project_retained(
                    "paimon.page.v1",
                    &session,
                    PrivateFormatPayload::new(b"{}".to_vec()).unwrap()
                )
                .is_err()
        );
    }
    let damaged = Source::new("append");
    std::fs::write(damaged.0.join("snapshot/snapshot-999"), b"{").unwrap();
    let failed = open(&hosted, &damaged, "damaged").unwrap_err();
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some("paimonInvalidMetadata")
    );
    assert!(failed.result.is_none());
    let recovered = Source::new("append");
    let (session, _) = open(&hosted, &recovered, "recovered").unwrap();
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}

#[cfg(feature = "query")]
#[path = "paimon_query_tests.rs"]
mod query_tests;
