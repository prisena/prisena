//! Finite projection fixtures over real official objects. They do NOT forge a
//! retained Session/source grant or qualify the native capture/constructor.
use super::*;
use crate::ocf_import::fixtures;
use apache_avro::{Codec, types::Value as Avro};
use iceberg::spec::{FormatVersion, checked_records};
use std::cell::Cell as Counter;
use std::rc::Rc;

const WIDE: i64 = 9_007_199_254_740_993;
struct Fixture {
    inspection: IcebergInspection,
    metadata: TableMetadata,
    list: ManifestList,
    manifests: Vec<Manifest>,
    selected: CapturedSelection,
    members: Option<Vec<Member>>,
}
impl Evidence for Fixture {
    fn inspection(&self) -> &IcebergInspection {
        &self.inspection
    }
    fn metadata(&self) -> &TableMetadata {
        &self.metadata
    }
    fn selection(&self) -> CapturedSelection {
        self.selected
    }
    fn list(&self) -> Option<&ManifestList> {
        Some(&self.list)
    }
    fn occurrence_count(&self) -> usize {
        self.manifests.len()
    }
    fn occurrence(&self, n: usize) -> Option<Occurrence<'_>> {
        Some(Occurrence {
            parent_index: n,
            parent: self.list.entries().get(n)?,
            manifest: self.manifests.get(n)?,
        })
    }
    fn member_count(&self) -> Option<usize> {
        self.members.as_ref().map(Vec::len)
    }
    fn member(&self, n: usize) -> Option<Member> {
        self.members.as_ref()?.get(n).copied()
    }
}
fn fixture() -> Fixture {
    let mut json: Json = serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../test-data/iceberg-json-v2/metadata/00001.metadata.json"
    )))
    .unwrap();
    let schema = json["current-schema-id"].as_i64().unwrap();
    json["snapshots"] = (0..70).map(|n| json!({"snapshot-id": WIDE+n, "sequence-number":n, "timestamp-ms":1000+n, "schema-id":schema, "manifest-list":format!("metadata/history-{n}.avro"), "summary":{"operation":"append"}})).collect::<Vec<_>>().into();
    json["current-snapshot-id"] = (WIDE + 69).into();
    json["last-sequence-number"] = 70.into();
    json["refs"] = json!({"main":{"snapshot-id":WIDE+69,"type":"branch"}});
    json["snapshot-log"] = json!([]);
    json["metadata-log"] = json!([]);
    let source = serde_json::to_vec(&json).unwrap();
    let inspection = prisena_iceberg::inspect(&source, || Ok::<(), ()>(())).unwrap();
    let metadata: TableMetadata = serde_json::from_slice(&source).unwrap();
    let mut list = fixtures::list_fixture(FormatVersion::V2, true, Codec::Null);
    let second = list.values[0].clone();
    list.values.push(second);
    for (n, v) in list.values.iter_mut().enumerate() {
        let Avro::Record(fields) = v else {
            unreachable!()
        };
        for (key, v) in fields {
            match key.as_str() {
                "added_snapshot_id" => *v = Avro::Long(WIDE + n as i64),
                "sequence_number" => *v = Avro::Long(7 - n as i64),
                "manifest_path" => *v = Avro::String("metadata/same-physical-manifest.avro".into()),
                _ => (),
            }
        }
    }
    let list =
        checked_records::manifest_list(&list.writer, list.values, FormatVersion::V2).unwrap();
    let (mut raw, _) = fixtures::empty_partition_fixture(FormatVersion::V2, true, Codec::Null);
    let original = Manifest::parse_avro(&raw.bytes).unwrap();
    for entry in &mut raw.values {
        let Avro::Record(fields) = entry else {
            unreachable!()
        };
        for (key, value) in fields {
            if key == "snapshot_id" {
                *value = Avro::Union(0, Box::new(Avro::Null));
            }
        }
    }
    let manifests = list
        .entries()
        .iter()
        .map(|p| {
            checked_records::manifest(
                &raw.writer,
                original.metadata().clone(),
                raw.values.clone(),
                p,
            )
            .unwrap()
        })
        .collect();
    Fixture {
        inspection,
        metadata,
        list,
        manifests,
        selected: CapturedSelection::Snapshot(WIDE + 69),
        members: None,
    }
}
fn overview() -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "fixture-session".into(),
        source_name: "fixture".into(),
        source_path: "/declared/table".into(),
        source_revision: "fixture-original-revision".into(),
        file_size: None,
        modified_at: None,
        warnings: vec![],
        query_columns: vec![],
        query_tables: vec![],
    }
}
fn table(page: &Page) -> &Block {
    page.blocks
        .iter()
        .find(|b| matches!(b, Block::Table { .. }))
        .unwrap()
}
fn texts(v: &impl Serialize) -> String {
    serde_json::to_string(v).unwrap()
}
fn projected(
    f: &Fixture,
    section: Section,
    offset: u32,
) -> Projection<DocumentPageResultV1, Permit> {
    let r = Request {
        complete_section: section,
        offset,
    };
    let q = budget_page(f, r).unwrap().finish().unwrap();
    let mut control = Control {
        capacity: q.total,
        live: Rc::new(Counter::new(0)),
        reserve_calls: 0,
    };
    project_page(f, r, &mut control).unwrap()
}
#[test]
fn real_normalized_parents_and_wide_ids_remain_distinct_decimal_source_evidence() {
    let f = fixture();
    for n in [0, 1] {
        let p = projected(&f, Section::ManifestEntries { occurrence: n }, 0);
        p.get().validate().unwrap();
        let text = texts(p.get());
        assert!(text.contains(&(WIDE + n as i64).to_string()));
        assert!(text.contains("Declared records"));
        assert!(text.contains("Normalized snapshot ID"));
        assert!(text.contains("not executed rows"));
        assert!(!text.contains("\"kind\":\"rows\""));
    }
    let p = projected(&f, Section::ManifestList, 0);
    p.get().validate().unwrap();
    let Block::Table { rows, .. } = table(&p.get().page) else {
        unreachable!()
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][1], rows[1][1]);
    assert_ne!(rows[0][2], rows[1][2]);
}
#[test]
fn historical_declarations_page_without_following_history_or_serializing_whole_trees() {
    let f = fixture();
    let p = projected(&f, Section::Snapshots, 16);
    p.get().validate().unwrap();
    let Block::Table {
        rows,
        offset,
        total,
        more,
        previous,
        ..
    } = table(&p.get().page)
    else {
        unreachable!()
    };
    assert_eq!(rows.len(), WINDOW);
    assert_eq!(*offset, Some(16));
    assert_eq!(*total, Some(70));
    assert_eq!(rows[0][0], Value::text((WIDE + 16).to_string()));
    assert!(more.is_some() && previous.is_some());
    assert!(texts(p.get()).contains("history-16.avro"));
    assert!(!texts(p.get()).contains("history-0.avro"));
    assert!(matches!(
        page_view(&f, request(Section::Snapshots, 70)),
        Err(Refusal::InvalidWindow)
    ));
    assert!(matches!(
        page_view(&f, request(Section::ManifestEntries { occurrence: 2 }, 0)),
        Err(Refusal::UnknownOccurrence)
    ));
}
#[test]
fn selection_and_descriptor_coverage_keep_unknown_null_minus_one_and_present_empty_distinct() {
    let mut f = fixture();
    let mut values = Vec::new();
    for selected in [
        CapturedSelection::NotDeclared,
        CapturedSelection::DeclaredNone(CurrentSnapshotDeclaration::ExplicitNull),
        CapturedSelection::DeclaredNone(CurrentSnapshotDeclaration::ExplicitNone),
        CapturedSelection::Snapshot(WIDE),
    ] {
        f.selected = selected;
        values.push(texts(projected(&f, Section::Overview, 0).get()));
    }
    for i in 0..values.len() {
        for j in 0..i {
            assert_ne!(values[i], values[j]);
        }
    }
    let none = texts(projected(&f, Section::Members, 0).get());
    assert!(none.contains("not captured or not declared"));
    assert!(!none.contains("\"total\":0"));
    f.members = Some(vec![]);
    let empty = texts(projected(&f, Section::Members, 0).get());
    assert_ne!(none, empty);
    assert!(empty.contains("\"total\":0"));
    assert!(empty.contains("not an executed row count"));
}
#[test]
fn deleted_entry_status_remains_a_declaration_and_never_a_checked_row_claim() {
    let f = fixture();
    let p = projected(&f, Section::ManifestEntries { occurrence: 0 }, 0);
    let text = texts(p.get());
    assert!(text.contains("Deleted declaration; not a held live file"));
    assert!(
        text.contains("bodies not proved")
            || text.contains("no delete body")
            || text.contains("not executed rows")
    );
    let deletes = projected(&f, Section::DeleteEntries { occurrence: 0 }, 0);
    deletes.get().validate().unwrap();
    let Block::Table { total, .. } = table(&deletes.get().page) else {
        unreachable!()
    };
    assert_eq!(*total, Some(0));
    assert!(texts(deletes.get()).contains("no delete body or row application"));
}
#[test]
fn cell_bound_omits_whole_values_and_wide_numeric_scalars_are_never_f64() {
    assert!(matches!(
        value(Cell::Text(&"x".repeat(CELL_BYTES + 1))),
        Value::Absent { .. }
    ));
    assert_eq!(
        value(Cell::Signed(i64::MAX)),
        Value::text(i64::MAX.to_string())
    );
    assert_eq!(
        value(Cell::Signed(i64::MIN)),
        Value::text(i64::MIN.to_string())
    );
    assert_eq!(
        value(Cell::Unsigned(u64::MAX)),
        Value::text(u64::MAX.to_string())
    );
    assert!(matches!(scalar(Some(&json!(1.5))), Cell::Missing(_)));
}
#[derive(Debug)]
struct Permit {
    live: Rc<Counter<usize>>,
    bytes: usize,
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.live.set(self.live.get() - self.bytes);
    }
}
struct Control {
    capacity: usize,
    live: Rc<Counter<usize>>,
    reserve_calls: usize,
}
impl CompleteControl for Control {
    type Error = &'static str;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn reserve_working(&mut self, n: u64) -> Result<Permit, Self::Error> {
        self.reserve_calls += 1;
        let n = n as usize;
        if n > self.capacity - self.live.get() {
            return Err("same original capacity");
        }
        self.live.set(self.live.get() + n);
        Ok(Permit {
            live: self.live.clone(),
            bytes: n,
        })
    }
}
#[test]
fn original_page_payment_survives_model_validation_encoding_and_encoded_last_use() {
    let f = fixture();
    let p = projected(&f, Section::Snapshots, 0);
    let q = p.quote();
    let live = p.payment.live.clone();
    assert_eq!(live.get(), q.total);
    let encoded = p
        .encode()
        .unwrap_or_else(|_| panic!("bounded model must encode"));
    assert_eq!(live.get(), q.total);
    assert!(encoded.bytes().len() <= q.encoded_limit);
    let value: Json = serde_json::from_slice(encoded.bytes()).unwrap();
    assert_eq!(value["schemaVersion"], "prisena-document-page-v1");
    drop(encoded);
    assert_eq!(live.get(), 0);
    let r = request(Section::Snapshots, 0);
    let q = budget_page(&f, r).unwrap().finish().unwrap();
    let mut c = Control {
        capacity: q.total - 1,
        live: Rc::new(Counter::new(0)),
        reserve_calls: 0,
    };
    assert!(matches!(
        project_page(&f, r, &mut c),
        Err(ProjectionFailure::Current("same original capacity"))
    ));
    assert_eq!(c.reserve_calls, 1);
    assert_eq!(c.live.get(), 0);
}
#[test]
fn bounded_encoding_refusal_retains_original_credit_until_owning_failure_drop() {
    let f = fixture();
    let mut p = projected(&f, Section::Snapshots, 0);
    let live = p.payment.live.clone();
    let q = p.quote();
    p.quote.encoded_limit = 1;
    let failure = match p.encode() {
        Err(v) => v,
        Ok(_) => panic!("forced byte bound must refuse"),
    };
    assert!(matches!(&failure.cause, EncodingCause::Json(_)));
    assert_eq!(live.get(), q.total);
    drop(failure);
    assert_eq!(live.get(), 0);
}
#[test]
fn open_uses_generic_deferred_pages_and_encoded_envelope_stays_with_original_payment() {
    let f = fixture();
    let o = overview();
    let q = quote_open(&f, &o).unwrap();
    let mut c = Control {
        capacity: q.total,
        live: Rc::new(Counter::new(0)),
        reserve_calls: 0,
    };
    let p = project_open(&f, &o, &mut c).unwrap();
    p.get().validate().unwrap();
    assert_eq!(
        p.get().document.pages.len(),
        ROOT_SECTIONS.len() + LEGACY.len()
    );
    assert!(
        p.get()
            .document
            .pages
            .iter()
            .skip(1)
            .take(ROOT_SECTIONS.len() - 1)
            .all(|p| p.load.as_ref().unwrap().function_id == "iceberg.metadata")
    );
    let live = c.live.clone();
    let payload = p
        .encode()
        .unwrap_or_else(|_| panic!("bounded open must encode"));
    assert!(payload.bytes().len() <= q.encoded_limit);
    assert_eq!(live.get(), q.total);
    drop(payload);
    assert_eq!(live.get(), 0);
}

#[test]
fn retained_entry_detail_pages_state_map_sizes_without_cloning_bound_or_equality_payloads() {
    let f = fixture();
    let p = projected(
        &f,
        Section::EntryDetails {
            occurrence: 1,
            entry: 0,
        },
        8,
    );
    p.get().validate().unwrap();
    let text = texts(p.get());
    assert!(text.contains("Actual parent snapshot ID"));
    assert!(text.contains(&(WIDE + 1).to_string()));
    assert!(text.contains("Column-size declarations"));
    let last = projected(
        &f,
        Section::EntryDetails {
            occurrence: 1,
            entry: 0,
        },
        16,
    );
    assert!(texts(last.get()).contains("not evaluated keys or decoded bound payloads"));
}
#[test]
fn missing_json_collection_remains_absent_instead_of_becoming_a_normalized_empty_collection() {
    let mut f = fixture();
    let mut source = Json::Object(f.inspection.metadata().clone());
    source.as_object_mut().unwrap().remove("refs");
    let bytes = serde_json::to_vec(&source).unwrap();
    f.inspection = prisena_iceberg::inspect(&bytes, || Ok::<(), ()>(())).unwrap();
    f.metadata = serde_json::from_slice(&bytes).unwrap();
    let p = projected(&f, Section::Refs, 0);
    p.get().validate().unwrap();
    assert!(
        !p.get()
            .page
            .blocks
            .iter()
            .any(|b| matches!(b, Block::Table { .. }))
    );
    assert!(texts(p.get()).contains("Evidence not captured or not declared"));
}
#[test]
fn model_validation_failure_also_keeps_original_credit_to_its_last_drop() {
    let f = fixture();
    let mut p = projected(&f, Section::Overview, 0);
    let live = p.payment.live.clone();
    let q = p.quote();
    p.value.page.id.clear();
    let failure = match p.encode() {
        Err(v) => v,
        Ok(_) => panic!("invalid model must fail"),
    };
    assert!(matches!(&failure.cause, EncodingCause::Model(_)));
    assert_eq!(live.get(), q.total);
    drop(failure);
    assert_eq!(live.get(), 0);
}
#[test]
fn invalid_overview_is_a_pure_prior_refusal_and_fixed_output_limit_is_explicit() {
    let f = fixture();
    let mut v = overview();
    v.source_name.clear();
    assert_eq!(quote_open(&f, &v), Err(Refusal::Overview));
    let mut b = Budget::default();
    b.text(MAX_ENCODED_BYTES).unwrap();
    assert_eq!(b.finish(), Err(Refusal::EncodedLimit));
}
