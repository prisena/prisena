//! Real bounded JSON leaf + pure document models. All new runtime tests UNRUN.
use super::*;
use prisena_capture::{CaptureLimits, CaptureRuntime};
use prisena_delta::{
    DeltaActionOccurrence, DeltaInput, DeltaListingLimits, DeltaLogEntry, DeltaLogEntryKind,
    DeltaOpenBudget,
};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};
struct Input(BTreeMap<String, Arc<[u8]>>);
impl DeltaInput for Input {
    type Error = &'static str;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Ok(self
            .0
            .iter()
            .map(|(name, b)| DeltaLogEntry {
                name: name.clone(),
                kind: DeltaLogEntryKind::File,
                bytes: b.len() as u64,
            })
            .collect())
    }
    fn capture(&mut self, relative: &str, _: usize) -> Result<Arc<[u8]>, Self::Error> {
        self.0
            .get(relative.strip_prefix("_delta_log/").ok_or("scope")?)
            .cloned()
            .ok_or("member")
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}
fn metadata(config: Json) -> Json {
    json!({"metaData":{"id":"p7-action-test","format":{"provider":"parquet","options":{}},"schemaString":"{\"type\":\"struct\",\"fields\":[{\"name\":\"id\",\"type\":\"long\",\"nullable\":true,\"metadata\":{}}]}","partitionColumns":[],"configuration":config}})
}
fn fixture(actions: usize) -> DeltaInspection {
    let mut bytes = b"\n \t\n".to_vec();
    let mut lines = vec![
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":4}}),
        metadata(json!({"delta.enableChangeDataFeed":"true"})),
    ];
    lines.extend((0..actions).map(|n|json!({"cdc":{"path":format!("changes/{n}.parquet"),"size":n+10,"partitionValues":{"region":null},"dataChange":false}})));
    for line in lines {
        bytes.extend_from_slice(b"  ");
        serde_json::to_writer(&mut bytes, &line).unwrap();
        bytes.extend_from_slice(b"\r\n");
    }
    let mut input = Input(BTreeMap::from([(
        "00000000000000000000.json".into(),
        Arc::from(bytes),
    )]));
    prisena_delta::inspect(&mut input, &DeltaOpenBudget::default()).unwrap()
}
fn runtime(bytes: u64) -> CaptureRuntime {
    CaptureRuntime::new(
        "delta-p7-model-tests",
        CaptureLimits {
            retained_bytes: 1,
            accounted_high_water_bytes: bytes,
            metadata_source_read_bytes: 1,
            witnessed_subjects: 1,
            provider_paths: 1,
            opaque_handles: 1,
            deadline_millis: 60_000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )
    .unwrap()
}
fn table_rows(page: &Page) -> &Vec<Vec<Value>> {
    page.blocks
        .iter()
        .find_map(|b| match b {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap()
}
fn fact_value<'a>(page: &'a Page, label: &str) -> &'a Value {
    page.blocks
        .iter()
        .find_map(|b| match b {
            Block::KeyValues { rows, .. } => {
                rows.iter().find(|r| r.label == label).map(|r| &r.value)
            }
            _ => None,
        })
        .unwrap()
}
fn code(page: &Page) -> &str {
    page.blocks
        .iter()
        .find_map(|b| match b {
            Block::Code { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .unwrap()
}
#[test]
fn actual_json_actions_use_original_ordinals_physical_lines_and_byte_spans() {
    let i = fixture(101);
    let rt = runtime(32 * 1024 * 1024);
    let mut m = Model::for_open(&rt).unwrap();
    let p = actions(&i, ActionsRequest::default(), &mut m).unwrap();
    p.validate().unwrap();
    assert_eq!(table_rows(&p).len(), 100);
    assert_eq!(table_rows(&p)[0][0], Value::text("0"));
    assert_eq!(table_rows(&p)[0][1], Value::count(0));
    assert_eq!(table_rows(&p)[0][3], Value::count(3));
    let p2 = actions(
        &i,
        ActionsRequest {
            offset: 100,
            ..Default::default()
        },
        &mut m,
    )
    .unwrap();
    p2.validate().unwrap();
    assert_eq!(table_rows(&p2).len(), 3);
    let d = actions(
        &i,
        ActionsRequest {
            version: Some(0.into()),
            ordinal: Some(2),
            offset: 0,
        },
        &mut m,
    )
    .unwrap();
    d.validate().unwrap();
    let a = &i.history[0].actions[2];
    assert_eq!(
        code(&d).as_bytes(),
        &i.captured_logs[0].bytes[a.offset..a.offset + a.len]
    );
    assert!(code(&d).starts_with("  {"));
    assert!(code(&d).ends_with('\r'));
    assert_eq!(fact_value(&d, "Original physical line"), &Value::count(5));
    assert!(
        matches!(fact_value(&d,"dataChange"),Value::Absent{reason}if reason.contains("Only materialized for Add/Remove"))
    );
    assert!(code(&d).contains("\"dataChange\":false"));
    drop(d);
    drop(p2);
    drop(p);
    assert!(rt.progress().working_bytes > 0);
    drop(m);
    assert_eq!(rt.progress().working_bytes, 0);
    assert_eq!(rt.progress().metadata_source_read_bytes, 0);
    // A new real callback receives a fresh bounded model, never a model/cache
    // reused across requests. Exercise both actual CDC member windows too.
    let mut m = Model::for_open(&rt).unwrap();
    let c = cdf(&i, CdfRequest::default(), &mut m).unwrap();
    c.validate().unwrap();
    assert_eq!(table_rows(&c).len(), 100);
    let last = cdf(&i, CdfRequest { offset: 100 }, &mut m).unwrap();
    last.validate().unwrap();
    assert_eq!(table_rows(&last).len(), 1);
    drop(last);
    drop(c);
    drop(m);
    assert_eq!(rt.progress().working_bytes, 0);
}
#[test]
fn source_derived_model_requests_exact_q_and_q_minus_one_and_cancel_drain() {
    let i = fixture(1);
    let rt = runtime(32 * 1024 * 1024);
    let mut m = Model::for_open(&rt).unwrap();
    let p = cdf(&i, CdfRequest::default(), &mut m).unwrap();
    let q = rt.progress().working_bytes;
    drop(p);
    drop(m);
    assert_eq!(rt.progress().working_bytes, 0);
    let exact = runtime(q);
    let mut m = Model::for_open(&exact).unwrap();
    let p = cdf(&i, CdfRequest::default(), &mut m).unwrap();
    p.validate().unwrap();
    assert_eq!(exact.progress().working_bytes, q);
    drop(p);
    drop(m);
    assert_eq!(exact.progress().working_bytes, 0);
    let tight = runtime(q - 1);
    let mut m = Model::for_open(&tight).unwrap();
    let e = cdf(&i, CdfRequest::default(), &mut m).unwrap_err();
    assert_eq!(e.code, "deltaProjectionBudgetExceeded");
    drop(m);
    assert_eq!(tight.progress().working_bytes, 0);
    let canceled = runtime(q);
    let mut m = Model::for_open(&canceled).unwrap();
    assert!(canceled.request_cancel());
    assert_eq!(
        cdf(&i, CdfRequest::default(), &mut m).unwrap_err().code,
        "canceled"
    );
    drop(m);
    assert_eq!(canceled.progress().working_bytes, 0);
}
#[test]
fn cdf_members_are_actual_declarations_not_readable_payloads_or_deduplicated_actions() {
    let i = fixture(2);
    let rt = runtime(32 * 1024 * 1024);
    let mut m = Model::for_open(&rt).unwrap();
    let p = cdf(&i, CdfRequest::default(), &mut m).unwrap();
    p.validate().unwrap();
    assert_eq!(
        fact_value(&p, "Current CDF configuration"),
        &Value::text("Enabled")
    );
    assert!(matches!(
        fact_value(&p, "Readable CDF version range"),
        Value::Absent { .. }
    ));
    assert_eq!(table_rows(&p).len(), 2);
    assert_eq!(table_rows(&p)[1][2], Value::text("changes/1.parquet"));
    assert_eq!(table_rows(&p)[1][4], Value::text("11"));
    assert_eq!(table_rows(&p)[1][5], Value::count(1));
    assert!(
        matches!(fact_value(&p,"Range refusal"),Value::Text{value,..}if value.contains("payload sources")&&value.contains("not admitted"))
    );
    drop(p);
    drop(m);
    assert_eq!(rt.progress().working_bytes, 0);
}
#[test]
fn unknown_versions_ordinals_foreign_fields_and_byte_offsets_never_fall_back() {
    let i = fixture(1);
    let rt = runtime(32 * 1024 * 1024);
    let mut m = Model::for_open(&rt).unwrap();
    for req in [
        ActionsRequest {
            version: Some(1.into()),
            ..Default::default()
        },
        ActionsRequest {
            ordinal: Some(0),
            ..Default::default()
        },
        ActionsRequest {
            version: Some(0.into()),
            ordinal: Some(999),
            offset: 0,
        },
        ActionsRequest {
            version: Some(0.into()),
            ordinal: Some(0),
            offset: 1,
        },
        ActionsRequest {
            offset: 3,
            ..Default::default()
        },
    ] {
        assert_eq!(actions(&i, req, &mut m).unwrap_err().code, "invalidWindow");
    }
    for req in [
        json!({"path":"x"}),
        json!({"version":9007199254740992_u64}),
        json!({"version":"01"}),
        json!({"ordinal":-1}),
    ] {
        assert!(serde_json::from_value::<ActionsRequest>(req).is_err());
    }
    assert!(serde_json::from_value::<CdfRequest>(json!({"version":0})).is_err());
    drop(m);
    assert_eq!(rt.progress().working_bytes, 0);
}
#[test]
fn wide_version_identity_is_decimal_text_and_original_source_is_not_reparsed() {
    let mut i = fixture(1);
    // Pure model identity boundary; this mutation is not source admission or
    // a claim that the original Version0 JSON described a wide log.
    let wide = 9_007_199_254_740_993;
    i.version = wide;
    i.history[0].version = wide;
    i.captured_logs[0].version = wide;
    let rt = runtime(32 * 1024 * 1024);
    let mut m = Model::for_open(&rt).unwrap();
    let p = actions(&i, ActionsRequest::default(), &mut m).unwrap();
    p.validate().unwrap();
    assert_eq!(table_rows(&p)[0][0], Value::text("9007199254740993"));
    let Value::Link {
        target: LinkTarget::DeferredPage { page },
        ..
    } = &table_rows(&p)[0][6]
    else {
        panic!("real action descriptor")
    };
    assert_eq!(page.load.request["version"], json!("9007199254740993"));
    drop(p);
    drop(m);
}
#[test]
fn historical_gap_disabled_mapping_and_original_dv_have_specific_range_diagnostics() {
    let mut i = fixture(0);
    assert!(historical_refusal(&i).contains("payload sources"));
    i.history[0].cdf_configuration_change = None;
    assert!(historical_refusal(&i).contains("enabling metadata action"));
    i.history[0].cdf_configuration_change = Some(DeltaCdfEnablement::Enabled);
    i.history[0].cdf_enabled = DeltaCdfEnablement::Disabled;
    assert!(historical_refusal(&i).contains("not continuously enabled"));
    i.history[0].cdf_enabled = DeltaCdfEnablement::Enabled;
    i.history[0].actions.push(DeltaActionOccurrence {
        kind: DeltaActionKind::Remove,
        line: 99,
        offset: 0,
        len: 0,
        data_change: Some(true),
        deletion_vector: Some(true),
    });
    assert!(historical_refusal(&i).contains("historical dataChange"));
    i.history[0].actions.pop();
    i.metadata
        .configuration
        .insert("delta.columnMapping.mode".into(), Some("id".into()));
    assert!(historical_refusal(&i).contains("column-mapped"));
    i.metadata
        .configuration
        .insert("delta.enableChangeDataFeed".into(), Some("false".into()));
    assert!(historical_refusal(&i).contains("does not enable"));
    i.metadata.configuration.insert(
        "delta.enableChangeDataFeed".into(),
        Some("unrecognized".into()),
    );
    assert!(historical_refusal(&i).contains("not a recognized Boolean"));
}
#[test]
fn bounded_raw_windows_preserve_a_multibyte_boundary_as_labelled_continuous_hex() {
    let mut i = fixture(0);
    // Pure raw-window boundary after a real bounded fixture: this synthetic
    // byte span is not claimed as an admitted JSON action or native evidence.
    let body = format!("{}é\r", "x".repeat(RAW - 1));
    let bytes: Arc<[u8]> = Arc::from(body.as_bytes());
    i.captured_logs[0].bytes = bytes;
    i.history[0].actions[0].offset = 0;
    i.history[0].actions[0].len = body.len();
    let rt = runtime(32 * 1024 * 1024);
    let mut m = Model::for_open(&rt).unwrap();
    let p = actions(
        &i,
        ActionsRequest {
            version: Some(0.into()),
            ordinal: Some(0),
            offset: 0,
        },
        &mut m,
    )
    .unwrap();
    p.validate().unwrap();
    assert_eq!(code(&p).len(), RAW * 2);
    assert!(code(&p).ends_with("c3"));
    assert_eq!(p.actions.len(), 1);
    let p2 = actions(
        &i,
        ActionsRequest {
            version: Some(0.into()),
            ordinal: Some(0),
            offset: RAW as u32,
        },
        &mut m,
    )
    .unwrap();
    p2.validate().unwrap();
    assert_eq!(code(&p2), "a90d");
    assert_eq!(p2.actions.len(), 1);
    assert_eq!(p.id, "action-0-0-byte-0");
    assert_eq!(p2.id, "action-0-0-byte-8192");
    assert_ne!(p.id, p2.id);
    let Value::Link {
        target: LinkTarget::DeferredPage { page: next },
        ..
    } = &p.actions[0]
    else {
        panic!("actual next descriptor")
    };
    assert_eq!(next.id, p2.id);
    assert_eq!(
        next.load.request,
        json!({"version":"0","ordinal":0,"offset":8192})
    );
    let Value::Link {
        target: LinkTarget::DeferredPage { page: previous },
        ..
    } = &p2.actions[0]
    else {
        panic!("actual previous descriptor")
    };
    assert_eq!(previous.id, p.id);
    assert_eq!(
        previous.load.request,
        json!({"version":"0","ordinal":0,"offset":0})
    );
    assert_eq!(
        fact_value(&p2, "Window relative byte offset"),
        &Value::count(8192)
    );
    assert_eq!(
        fact_value(&p2, "Window source byte start"),
        &Value::count(8192)
    );
    assert_eq!(
        fact_value(&p2, "Window source byte end (exclusive)"),
        &Value::count(8194)
    );
    drop(p2);
    drop(p);
    drop(m);
}
#[test]
fn action_and_cdf_pages_state_their_kind_and_own_crumb() {
    let i = fixture(2);
    let rt = runtime(32 * 1024 * 1024);
    let mut m = Model::for_open(&rt).unwrap();
    let listing = actions(&i, ActionsRequest::default(), &mut m).unwrap();
    listing.validate().unwrap();
    let detail = actions(
        &i,
        ActionsRequest {
            version: Some(0.into()),
            ordinal: Some(1),
            offset: 0,
        },
        &mut m,
    )
    .unwrap();
    detail.validate().unwrap();
    let feed = cdf(&i, CdfRequest::default(), &mut m).unwrap();
    feed.validate().unwrap();
    for (page, title, kind) in [
        (&listing, "Actions", "Actions"),
        (&detail, "Version 0 · action 1", "Captured action"),
        (&feed, "Change data feed", "Change data feed"),
    ] {
        assert_eq!(page.title, title);
        assert_eq!(page.kind.as_deref(), Some(kind));
        assert_eq!(
            page.breadcrumbs.last().map(|crumb| crumb.label.as_str()),
            Some(title)
        );
        assert_eq!(
            page.breadcrumbs.len(),
            1 + usize::from(kind == "Captured action")
        );
        // Each opens with its figures; its declarations are the Properties
        // Tool's, and no scope prose is drawn (D26, D3).
        assert!(
            matches!(
                page.blocks.first(),
                Some(Block::KeyValues {
                    layout: Some(KeyValuesLayout::Metrics),
                    rows,
                    ..
                }) if rows.iter().all(|row| row.detail.is_some())
            ),
            "{title}"
        );
        assert!(
            !page.blocks.iter().any(|block| matches!(
                block,
                Block::KeyValues {
                    layout: None,
                    tool: None,
                    ..
                }
            )),
            "{title}"
        );
    }
    // Figures state the page's own readings: its table's total, its line.
    let total = listing
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { total, .. } => *total,
            _ => None,
        })
        .unwrap();
    assert_eq!(
        fact_value(&listing, "Captured actions"),
        &count(total as usize)
    );
    assert_eq!(
        fact_value(&detail, "Physical line"),
        fact_value(&detail, "Original physical line")
    );
    // A listing's link names the page it opens with that page's title and kind.
    let link = table_rows(&listing)[1]
        .iter()
        .find_map(|value| match value {
            Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            } => Some(page),
            _ => None,
        })
        .unwrap();
    assert_eq!(link.title, detail.title);
    assert_eq!(link.kind, detail.kind);
    drop((listing, detail, feed));
    drop(m);
    assert_eq!(rt.progress().working_bytes, 0);
}
