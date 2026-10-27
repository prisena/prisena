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
        query_catalog: None,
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
fn retained_entry_detail_pages_link_actual_collections_without_cloning_bound_or_equality_payloads()
{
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
    assert!(texts(last.get()).contains("Retained collection"));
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
    let mut catalog = overview();
    catalog.query_catalog = Some(prisena_model::document::DocumentQueryCatalogV1 {
        tables: Vec::new(),
        default_table: None,
    });
    assert_eq!(quote_open(&f, &catalog), Err(Refusal::Overview));
    let mut b = Budget::default();
    b.text(MAX_ENCODED_BYTES).unwrap();
    assert_eq!(b.finish(), Err(Refusal::EncodedLimit));
}

fn entry_value_fixture(equality: Option<Vec<i32>>) -> Fixture {
    entry_value_fixture_with_splits(equality, Some((0..20).map(|n| WIDE + n).collect()))
}
fn entry_value_fixture_with_splits(
    equality: Option<Vec<i32>>,
    splits: Option<Vec<i64>>,
) -> Fixture {
    use iceberg::spec::{DataFileBuilder, DataFileFormat, Datum, ManifestEntry};
    let mut f = fixture();
    let schema = f.manifests[0].metadata().schema().as_struct();
    schema.field_by_id(0);
    schema.field_by_name("");
    let data = DataFileBuilder::default()
        .content(DataContentType::Data)
        .file_path(format!(
            "data/{}\u{0000}\u{0085}终.parquet",
            "x".repeat(20_000)
        ))
        .file_format(DataFileFormat::Parquet)
        .record_count(10)
        .file_size_in_bytes(100)
        .column_sizes((1..=20).map(|n| (n, u64::MAX - n as u64)).collect())
        .value_counts([(1, WIDE as u64), (2, u64::MAX)].into())
        .null_value_counts([(1, 0), (2, 10)].into())
        .nan_value_counts([(1, 1)].into())
        .lower_bounds(
            [
                (1, Datum::long(WIDE)),
                (
                    2,
                    Datum::string(format!("{}\u{0000}\u{0085}终", "边界".repeat(4000))),
                ),
            ]
            .into(),
        )
        .upper_bounds(
            [
                (1, Datum::long(i64::MAX)),
                (2, Datum::binary(vec![0, 1, 255, 128])),
            ]
            .into(),
        )
        .split_offsets(splits)
        .equality_ids(equality)
        .key_metadata(Some(vec![0, 255, 1, 128]))
        .build()
        .unwrap();
    let entry = ManifestEntry {
        status: ManifestStatus::Added,
        snapshot_id: Some(WIDE),
        sequence_number: Some(7),
        file_sequence_number: Some(7),
        data_file: data,
    };
    f.manifests[0] = Manifest::new(f.manifests[0].metadata().clone(), vec![entry]);
    f
}
fn collection(collection: EntryCollection) -> Section {
    Section::EntryCollection {
        occurrence: 0,
        entry: 0,
        collection,
    }
}
fn entry_value(kind: EntryValueKind, field_id: i32) -> Section {
    Section::EntryValue {
        occurrence: 0,
        entry: 0,
        kind,
        field_id,
    }
}
fn value_hex(f: &Fixture, section: Section) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut offset = 0;
    loop {
        let p = projected(f, section, offset);
        p.get().validate().unwrap();
        let Block::Code {
            text, provenance, ..
        } = p
            .get()
            .page
            .blocks
            .iter()
            .find(|v| matches!(v, Block::Code { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(*provenance, Some(BlockProvenance::DecoderNative));
        assert!(text.len() <= 16 * 1024);
        for at in (0..text.len()).step_by(2) {
            bytes.push(u8::from_str_radix(&text[at..at + 2], 16).unwrap());
        }
        let next = p
            .get()
            .page
            .actions
            .iter()
            .filter_map(|v| match v {
                Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                } => serde_json::from_value::<Request>(page.load.request.clone()).ok(),
                _ => None,
            })
            .find(|v| v.offset > offset);
        match next {
            Some(next) => {
                assert_eq!(next.complete_section, section);
                assert_eq!(next.offset as usize, bytes.len());
                offset = next.offset;
            }
            None => break,
        }
    }
    bytes
}
#[test]
fn entry_metric_maps_page_actual_keys_and_exact_unsigned_values_without_row_claims() {
    let f = entry_value_fixture(Some(vec![1, 2]));
    let mut seen = std::collections::BTreeMap::new();
    for offset in [0, 8, 16] {
        let p = projected(&f, collection(EntryCollection::ColumnSizes), offset);
        p.get().validate().unwrap();
        let Block::Table { rows, total, .. } = table(&p.get().page) else {
            unreachable!()
        };
        assert_eq!(*total, Some(20));
        assert!(rows.len() <= WINDOW);
        for row in rows {
            let (Value::Text { value: id, .. }, Value::Text { value: n, .. }) = (&row[0], &row[1])
            else {
                panic!("exact decimal declarations");
            };
            assert!(
                seen.insert(id.parse::<i32>().unwrap(), n.parse::<u64>().unwrap())
                    .is_none()
            );
        }
        assert!(texts(p.get()).contains("No physical data/delete decoding"));
    }
    assert_eq!(seen, (1..=20).map(|n| (n, u64::MAX - n as u64)).collect());
    for c in [
        EntryCollection::ValueCounts,
        EntryCollection::NullCounts,
        EntryCollection::NanCounts,
        EntryCollection::LowerBounds,
        EntryCollection::UpperBounds,
        EntryCollection::SplitOffsets,
        EntryCollection::EqualityIds,
    ] {
        projected(&f, collection(c), 0).get().validate().unwrap();
    }
    assert!(
        texts(projected(&f, collection(EntryCollection::ValueCounts), 0).get())
            .contains(&WIDE.to_string())
    );
    assert!(
        texts(projected(&f, collection(EntryCollection::SplitOffsets), 8).get())
            .contains(&(WIDE + 8).to_string())
    );
}
#[test]
fn optional_equality_and_split_collections_preserve_absence_and_declared_empty() {
    for equality in [None, Some(vec![]), Some(vec![1, 2])] {
        let f = entry_value_fixture(equality.clone());
        let p = projected(&f, collection(EntryCollection::EqualityIds), 0);
        p.get().validate().unwrap();
        let tables: Vec<_> = p
            .get()
            .page
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Table { .. }))
            .collect();
        match equality {
            None => assert!(tables.is_empty()),
            Some(v) => {
                let Block::Table { total, rows, .. } = tables[0] else {
                    unreachable!()
                };
                assert_eq!(*total, Some(v.len() as u64));
                assert_eq!(rows.len(), v.len());
            }
        }
    }
    for splits in [None, Some(vec![]), Some(vec![WIDE])] {
        let f = entry_value_fixture_with_splits(None, splits.clone());
        let p = projected(&f, collection(EntryCollection::SplitOffsets), 0);
        p.get().validate().unwrap();
        let tables: Vec<_> = p
            .get()
            .page
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Table { .. }))
            .collect();
        match splits {
            None => {
                assert!(tables.is_empty());
                assert!(texts(p.get()).contains("Not declared in this retained file"));
            }
            Some(v) => {
                let Block::Table { total, rows, .. } = tables[0] else {
                    unreachable!()
                };
                assert_eq!(*total, Some(v.len() as u64));
                assert_eq!(rows.len(), v.len());
            }
        }
    }
}

#[test]
fn complete_retained_value_windows_keep_every_utf8_control_and_binary_byte() {
    let f = entry_value_fixture(Some(vec![1]));
    let data = f.manifests[0].entries()[0].data_file();
    assert_eq!(
        value_hex(&f, entry_value(EntryValueKind::Path, 0)),
        data.file_path().as_bytes()
    );
    let iceberg::spec::PrimitiveLiteral::String(original) = data.lower_bounds()[&2].literal()
    else {
        unreachable!()
    };
    assert_eq!(
        value_hex(&f, entry_value(EntryValueKind::LowerBound, 2)),
        original.as_bytes()
    );
    assert_eq!(
        value_hex(&f, entry_value(EntryValueKind::UpperBound, 2)),
        [0, 1, 255, 128]
    );
    assert_eq!(
        value_hex(&f, entry_value(EntryValueKind::KeyMetadata, 0)),
        [0, 255, 1, 128]
    );
}
#[test]
fn retained_numeric_bounds_preserve_wide_integer_and_ieee_bits() {
    use iceberg::spec::Datum;
    let f = entry_value_fixture(Some(vec![1]));
    assert_eq!(
        value_hex(&f, entry_value(EntryValueKind::LowerBound, 1)),
        WIDE.to_le_bytes()
    );
    assert_eq!(
        value_hex(&f, entry_value(EntryValueKind::UpperBound, 1)),
        i64::MAX.to_le_bytes()
    );
    for bits in [
        0x7ff8_0000_0000_0042u64,
        0x8000_0000_0000_0000,
        0x7ff0_0000_0000_0000,
    ] {
        let datum = Datum::double(f64::from_bits(bits));
        assert_eq!(
            entry_values::literal(&datum).unwrap().bytes(),
            bits.to_le_bytes()
        );
    }
}
#[test]
fn entry_value_selectors_and_windows_refuse_missing_or_invalid_coordinates() {
    let f = entry_value_fixture(None);
    for (section, offset) in [
        (
            Section::EntryCollection {
                occurrence: 999,
                entry: 0,
                collection: EntryCollection::ColumnSizes,
            },
            0,
        ),
        (
            Section::EntryCollection {
                occurrence: 0,
                entry: 999,
                collection: EntryCollection::ColumnSizes,
            },
            0,
        ),
        (entry_value(EntryValueKind::Path, 1), 0),
        (entry_value(EntryValueKind::LowerBound, 999), 0),
        (entry_value(EntryValueKind::Path, 0), 1),
        (entry_value(EntryValueKind::Path, 0), u32::MAX),
    ] {
        assert!(
            budget_page(
                &f,
                Request {
                    complete_section: section,
                    offset
                }
            )
            .is_err()
        );
    }
}
#[test]
fn retained_entry_projection_prior_refusal_and_encoded_alias_keep_original_payment() {
    let f = entry_value_fixture(Some(vec![1, 2]));
    for section in [
        collection(EntryCollection::EqualityIds),
        entry_value(EntryValueKind::Path, 0),
    ] {
        let r = request(section, 0);
        let q = budget_page(&f, r).unwrap().finish().unwrap();
        let live = Rc::new(Counter::new(0));
        let mut short = Control {
            capacity: q.total - 1,
            live: live.clone(),
            reserve_calls: 0,
        };
        assert!(matches!(
            project_page(&f, r, &mut short),
            Err(ProjectionFailure::Current("same original capacity"))
        ));
        assert_eq!(live.get(), 0);
        let mut exact = Control {
            capacity: q.total,
            live: live.clone(),
            reserve_calls: 0,
        };
        let encoded = project_page(&f, r, &mut exact).unwrap().encode().unwrap();
        assert_eq!(live.get(), q.total);
        assert!(encoded.bytes().len() <= q.encoded_limit);
        drop(encoded);
        assert_eq!(live.get(), 0);
    }
}

#[test]
fn actual_complete_and_legacy_producer_requests_use_the_closed_private_router() {
    use crate::projection_request::{self, Request as Routed};
    let mut sections = ROOT_SECTIONS.to_vec();
    sections.extend([
        Section::ManifestEntries { occurrence: 1 },
        Section::DeleteEntries { occurrence: 2 },
        Section::EntryDetails {
            occurrence: 3,
            entry: 4,
        },
    ]);
    for collection in EntryCollection::ALL {
        sections.push(Section::EntryCollection {
            occurrence: 5,
            entry: 6,
            collection,
        });
    }
    for kind in [
        EntryValueKind::Path,
        EntryValueKind::KeyMetadata,
        EntryValueKind::LowerBound,
        EntryValueKind::UpperBound,
    ] {
        sections.push(Section::EntryValue {
            occurrence: 7,
            entry: 8,
            kind,
            field_id: 9,
        });
    }
    for section in sections {
        // Use both actual producer constructors: deferred page loads and the
        // same operation used for table paging. No mirrored request DTO.
        for load in [
            descriptor(section).load,
            operation(request(section, u32::MAX as usize)),
        ] {
            assert_eq!(load.function_id, "iceberg.metadata");
            let bytes = serde_json::to_vec(&load.request).unwrap();
            let Routed::Complete(actual) =
                projection_request::route(&bytes, &load.function_id, "actual-complete-producer")
                    .unwrap()
            else {
                panic!("producer Complete selector must stay Complete")
            };
            assert_eq!(actual.complete_section, section);
            assert!(actual.offset == 0 || actual.offset == u32::MAX);
        }
    }
    for (id, title, function, section) in LEGACY {
        let load = legacy_descriptor(id, title, function, section).load;
        let bytes = serde_json::to_vec(&load.request).unwrap();
        let Routed::Legacy(actual) =
            projection_request::route(&bytes, &load.function_id, "actual-legacy-producer").unwrap()
        else {
            panic!("legacy descriptor must stay legacy")
        };
        assert_eq!(actual.offset, 0);
        assert_eq!(
            actual
                .section
                .map(super::super::document::Section::function),
            section.map(super::super::document::Section::function)
        );
    }
}

#[test]
fn local_child_limits_are_explicit_in_the_real_model_and_derived_encoding_quote() {
    let f = fixture();
    for complete_section in [Section::Overview, Section::Members] {
        let r = Request {
            complete_section,
            offset: 0,
        };
        let quote = budget_page(&f, r).unwrap().finish().unwrap();
        let value = DocumentPageResultV1::new(page_view(&f, r).unwrap());
        value.validate().unwrap();
        let actual = serde_json::to_vec(&value).unwrap();
        assert!(actual.len() <= quote.encoded_limit);
        let text = std::str::from_utf8(&actual).unwrap();
        assert!(text.contains(
            "Table-member Page/Bytes/physical Preview and ORC/Avro child details are unavailable"
        ));
        assert!(text.contains("logical Preview and Query"));
    }
    assert!(CAVEAT.len() <= CELL_BYTES);
    let mut original = Budget::default();
    original.text(CAVEAT.len()).unwrap();
    let mut shorter = Budget::default();
    shorter.text(CAVEAT.len() - 1).unwrap();
    assert!(original.model > shorter.model);
    assert!(original.strings > shorter.strings);
}

#[test]
fn every_entry_detail_window_has_typed_cells_prepaid_encoding_and_original_paging_links() {
    let f = fixture();
    let section = Section::EntryDetails {
        occurrence: 1,
        entry: 0,
    };
    let total = visit(&f, request(section, 0), |_| {}).unwrap();
    let mut linked = Vec::new();
    for offset in (0..total).step_by(WINDOW) {
        let r = request(section, offset);
        let (q, requested, allocations) = crate::ocf_import::observe_test_requests(|| {
            budget_page(&f, r).unwrap().finish().unwrap()
        });
        assert_eq!(
            (requested, allocations),
            (0, 0),
            "borrowed quote at {offset}"
        );
        let live = Rc::new(Counter::new(0));
        let mut exact = Control {
            capacity: q.total,
            live: live.clone(),
            reserve_calls: 0,
        };
        let (encoded, requested, _) = crate::ocf_import::observe_test_requests(|| {
            project_page(&f, r, &mut exact).unwrap().encode().unwrap()
        });
        assert!(
            requested <= q.total,
            "actual model/validation/encoding {requested} <= {q:?} at {offset}"
        );
        assert_eq!(live.get(), q.total);
        assert!(encoded.bytes().len() <= q.encoded_limit);
        let page: DocumentPageResultV1 = serde_json::from_slice(encoded.bytes()).unwrap();
        page.validate().unwrap();
        assert_eq!(page.page.id, id(section));
        let Block::Table {
            columns,
            rows,
            offset: actual,
            total: declared,
            more,
            previous,
            ..
        } = table(&page.page)
        else {
            unreachable!()
        };
        assert_eq!(
            columns.iter().map(|c| c.kind).collect::<Vec<_>>(),
            [ValueKind::Text, ValueKind::Text, ValueKind::Link]
        );
        assert_eq!(*actual, Some(offset as u64));
        assert_eq!(*declared, Some(total as u64));
        assert_eq!(rows.len(), WINDOW.min(total - offset));
        let next = offset + rows.len();
        assert_eq!(
            *more,
            (next < total).then(|| operation(request(section, next)))
        );
        assert_eq!(
            *previous,
            (offset > 0).then(|| operation(request(section, offset.saturating_sub(WINDOW))))
        );
        for row in rows {
            assert_eq!(row.len(), 3);
            assert!(row[1].kind().is_none_or(|kind| kind == ValueKind::Text));
            assert!(row[2].kind().is_none_or(|kind| kind == ValueKind::Link));
            if let Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            } = &row[2]
            {
                assert_eq!(page.load.function_id, "iceberg.metadata");
                linked.push(serde_json::from_value::<Request>(page.load.request.clone()).unwrap());
            }
        }
        drop(page);
        drop(encoded);
        assert_eq!(live.get(), 0);
        let mut short = Control {
            capacity: q.total - 1,
            live: live.clone(),
            reserve_calls: 0,
        };
        let (refused, requested, allocations) =
            crate::ocf_import::observe_test_requests(|| project_page(&f, r, &mut short));
        assert!(matches!(
            refused,
            Err(ProjectionFailure::Current("same original capacity"))
        ));
        assert_eq!(
            (requested, allocations),
            (0, 0),
            "q-1 precedes actual model at {offset}"
        );
        assert_eq!(short.reserve_calls, 1);
        assert_eq!(live.get(), 0);
    }
    let mut expected = EntryCollection::ALL
        .into_iter()
        .map(|collection| {
            request(
                Section::EntryCollection {
                    occurrence: 1,
                    entry: 0,
                    collection,
                },
                0,
            )
        })
        .collect::<Vec<_>>();
    expected.push(request(
        Section::EntryValue {
            occurrence: 1,
            entry: 0,
            kind: EntryValueKind::Path,
            field_id: 0,
        },
        0,
    ));
    if f.manifests[1].entries()[0]
        .data_file()
        .key_metadata()
        .is_some()
    {
        expected.push(request(
            Section::EntryValue {
                occurrence: 1,
                entry: 0,
                kind: EntryValueKind::KeyMetadata,
                field_id: 0,
            },
            0,
        ));
    }
    assert_eq!(
        linked, expected,
        "all original collection/path/key links retain request identity"
    );
}
