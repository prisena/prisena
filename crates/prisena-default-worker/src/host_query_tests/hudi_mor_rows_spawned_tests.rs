//! Ordinary generated-factory/post-Seatbelt MOR rows gate; needs a matched Worker.
//! Child of hudi_cow_rows_spawned_tests, reusing actual Host/Query/Preview/FD/
//! shutdown helpers. Stock reads below are private verified fixture oracles only.
use super::*;
use datafusion::arrow::array::{BooleanArray, Float64Array, Int32Array};

#[derive(Clone, Copy)]
struct Entry {
    path: &'static str,
    directory: bool,
    bytes: usize,
    sha256: &'static str,
}
#[derive(Clone, Copy, Debug)]
enum Case {
    Update,
    Delete,
}
impl Case {
    fn table(self) -> &'static str {
        match self {
            Self::Update => "v6_simplekeygen_nonhivestyle",
            Self::Delete => "v6_trips_8i3d",
        }
    }
    fn archive(self) -> &'static str {
        match self {
            Self::Update => {
                "crates/test/data/sample_table/mor/parquet/v6_simplekeygen_nonhivestyle.zip"
            }
            Self::Delete => "crates/test/data/quickstart_trips_table/mor/avro/v6_trips_8i3d.zip",
        }
    }
    fn digest(self) -> &'static str {
        match self {
            Self::Update => "e9a9ae0e486f7086e269a0727e8ad00bf76d80df09d72cac7fbf7cbd1e6991c0",
            Self::Delete => "f0db33e7368f9a1ab07ae0cdd73dfd54ff7810fb9883418e5991969979148708",
        }
    }
    fn bytes(self) -> usize {
        match self {
            Self::Update => 37180,
            Self::Delete => 42817,
        }
    }
    fn entries(self) -> &'static [Entry] {
        match self {
            Self::Update => UPDATE_ENTRIES,
            Self::Delete => DELETE_ENTRIES,
        }
    }
    fn target(self) -> &'static str {
        match self {
            Self::Update => {
                "10/26e33b7b-aa9f-4f2e-b683-a90ef0d5861d-0_1-13-25_20250121000547796.parquet"
            }
            Self::Delete => {
                "city=san_francisco/6d3d1d6e-2298-4080-a0c1-494877d6f40a-0_0-13-60_20250618054711154.parquet"
            }
        }
    }
    fn log(self) -> &'static str {
        match self {
            Self::Update => {
                "10/.26e33b7b-aa9f-4f2e-b683-a90ef0d5861d-0_20250121000547796.log.1_0-33-47"
            }
            Self::Delete => {
                "city=san_francisco/.6d3d1d6e-2298-4080-a0c1-494877d6f40a-0_20250618054711154.log.1_0-26-85"
            }
        }
    }
    fn expected(self) -> usize {
        match self {
            Self::Update => 4,
            Self::Delete => 5,
        }
    }
}
struct MorFixture {
    source: Source,
    _outer: Source,
    case: Case,
}
impl MorFixture {
    fn original(case: Case) -> Self {
        let upstream = PathBuf::from(
            std::env::var_os("PRISENA_HUDI_UPSTREAM_ROOT")
                .expect("exact pinned original hudi-rs fixture root"),
        );
        let archive = bounded_snapshot(&upstream.join(case.archive()), case.bytes());
        assert_eq!(archive.len(), case.bytes());
        assert_eq!(format!("{:x}", Sha256::digest(&archive)), case.digest());
        let outer = Source::new();
        std::fs::remove_dir_all(outer.root.join(".hoodie")).unwrap();
        std::fs::set_permissions(&outer.root, std::fs::Permissions::from_mode(0o700)).unwrap();
        let private = outer.root.join("verified-original.zip");
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&private)
            .unwrap();
        out.write_all(&archive).unwrap();
        out.sync_all().unwrap();
        drop(out);
        assert!(
            std::process::Command::new("/usr/bin/ditto")
                .arg("-xk")
                .arg(private)
                .arg(&outer.root)
                .status()
                .unwrap()
                .success()
        );
        let source = Source {
            root: outer.root.join(case.table()).canonicalize().unwrap(),
        };
        let expected = case
            .entries()
            .iter()
            .map(|e| e.path.to_owned())
            .collect::<BTreeSet<_>>();
        assert_eq!(expected.len(), case.entries().len());
        for e in case.entries() {
            let p = source.root.join(e.path);
            let m = std::fs::symlink_metadata(&p).unwrap();
            assert!(!m.file_type().is_symlink());
            if e.directory {
                assert!(m.is_dir());
            } else {
                assert!(m.is_file());
                assert_eq!(m.len(), e.bytes as u64);
                assert!(e.bytes <= 1024 * 1024);
                assert_eq!(
                    format!("{:x}", Sha256::digest(bounded_snapshot(&p, e.bytes))),
                    e.sha256
                );
            }
        }
        let mut observed = BTreeSet::new();
        let mut queue = vec![source.root.clone()];
        while let Some(dir) = queue.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let e = entry.unwrap();
                let p = e.path();
                let m = std::fs::symlink_metadata(&p).unwrap();
                assert!(!m.file_type().is_symlink());
                assert!(observed.len() < expected.len());
                observed.insert(
                    p.strip_prefix(&source.root)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_owned(),
                );
                if m.is_dir() {
                    queue.push(p)
                } else {
                    assert!(m.is_file());
                }
            }
        }
        assert_eq!(
            observed, expected,
            "entire original table namespace, no omitted/extra member"
        );
        Self {
            source,
            _outer: outer,
            case,
        }
    }
    fn bytes_at(&self, name: &str) -> Vec<u8> {
        let e = self
            .case
            .entries()
            .iter()
            .find(|e| e.path == name && !e.directory)
            .unwrap();
        let b = bounded_snapshot(&self.source.root.join(name), e.bytes);
        assert_eq!(b.len(), e.bytes);
        assert_eq!(format!("{:x}", Sha256::digest(&b)), e.sha256);
        b
    }
    fn replace(&self, name: &str, original: &[u8], changed: &[u8]) -> RestoreSelected {
        let path = self.source.root.join(name);
        assert_eq!(bounded_snapshot(&path, original.len()), original);
        let backup = self._outer.root.join("mor-original-member-backup");
        assert!(!backup.exists());
        std::fs::rename(&path, &backup).unwrap();
        let restore = RestoreSelected {
            path,
            backup,
            recovered: false,
        };
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&restore.path)
            .unwrap();
        out.write_all(changed).unwrap();
        out.sync_all().unwrap();
        restore
    }
}
// Fully checksum-verified bytes copied outside the source namespace. No stock
// file path/provider/parser is injected into the actual generated Worker.
fn private_oracle(
    fixture: &MorFixture,
    label: &str,
    raw: &[u8],
) -> (SchemaRef, Vec<RecordBatch>, BTreeSet<usize>, usize) {
    assert!(raw.len() <= 1024 * 1024);
    let path = fixture._outer.root.join(format!("oracle-{label}.parquet"));
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    f.write_all(raw).unwrap();
    f.sync_all().unwrap();
    let builder = ParquetRecordBatchReaderBuilder::try_new_with_options(
        f,
        ArrowReaderOptions::new().with_skip_arrow_metadata(true),
    )
    .unwrap();
    let schema = builder.schema().clone();
    let n = u32::from_le_bytes(raw[raw.len() - 8..raw.len() - 4].try_into().unwrap()) as usize;
    let footer = raw.len().checked_sub(n + 8).unwrap();
    let mut headers = BTreeSet::new();
    for g in builder.metadata().row_groups() {
        for c in g.columns() {
            let at = usize::try_from(c.data_page_offset()).unwrap();
            assert!((4..footer).contains(&at));
            headers.insert(at);
        }
    }
    let batches = builder
        .with_batch_size(2)
        .build()
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    (schema, batches, headers, footer)
}
fn mor_oracle(fixture: &MorFixture) -> Oracle {
    let mut schema: Option<SchemaRef> = None;
    let mut expected = BTreeMap::new();
    let mut physical = 0usize;
    let mut original = None;
    let mut headers = None;
    let mut footer = None;
    for entry in fixture
        .case
        .entries()
        .iter()
        .filter(|e| !e.directory && e.path.ends_with(".parquet"))
    {
        let bytes = fixture.bytes_at(entry.path);
        let (s, batches, h, f) = private_oracle(fixture, &format!("base-{physical}"), &bytes);
        if let Some(before) = &schema {
            assert_eq!(s.fields(), before.fields());
        } else {
            schema = Some(s.clone());
        }
        let (_, rows) = keyed_rows(&s, &batches);
        physical += rows.len();
        for (key, row) in rows {
            assert!(expected.insert(key, row).is_none());
        }
        if entry.path == fixture.case.target() {
            original = Some(bytes);
            headers = Some(h);
            footer = Some(f);
        }
    }
    let schema = schema.unwrap();
    match fixture.case {
        Case::Update => {
            assert_eq!(physical, 4);
            let log = fixture.bytes_at(fixture.case.log());
            assert_eq!(log.len(), 11868);
            assert_eq!(
                format!("{:x}", Sha256::digest(&log[2973..11856])),
                "7c3715da3baa7c9822f5fca2225f1c9a8ab69de118d8490cf7fe38373fbee0ca"
            );
            let (log_schema, batches, _, _) =
                private_oracle(fixture, "updated-log-member", &log[2973..11856]);
            assert_eq!(log_schema.fields(), schema.fields());
            let (_, mut changed) = keyed_rows(&schema, &batches);
            assert_eq!(changed.len(), 1);
            let row = changed.remove("1").unwrap();
            assert!(expected.insert("1".into(), row).is_some());
            let active = schema.index_of("isActive").unwrap();
            assert!(
                !expected["1"][active]
                    .as_any()
                    .downcast_ref::<BooleanArray>()
                    .unwrap()
                    .value(0),
                "independent original SQL Alice becomes false"
            );
        }
        Case::Delete => {
            assert_eq!(physical, 8);
            let rider = schema.index_of("rider").unwrap();
            // Original Spark SQL deletes A/C/D. No candidate Delete decoder or
            // selector produces this independent expected set.
            let remove = expected
                .iter()
                .filter(|(_, v)| {
                    matches!(
                        v[rider]
                            .as_any()
                            .downcast_ref::<StringArray>()
                            .unwrap()
                            .value(0),
                        "rider-A" | "rider-C" | "rider-D"
                    )
                })
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>();
            assert_eq!(remove.len(), 3);
            for key in remove {
                expected.remove(&key).unwrap();
            }
            assert_eq!(expected.len(), 5);
            let mut riders = expected
                .values()
                .map(|r| {
                    r[rider]
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .unwrap()
                        .value(0)
                })
                .collect::<Vec<_>>();
            riders.sort();
            assert_eq!(
                riders,
                ["rider-E", "rider-F", "rider-G", "rider-I", "rider-J"]
            );
        }
    }
    let physical_order = expected.keys().cloned().collect();
    Oracle {
        schema,
        physical_order,
        rows: expected,
        original: original.unwrap(),
        data_headers: headers.unwrap(),
        footer_start: footer.unwrap(),
    }
}
fn mor_open(
    fixture: &MorFixture,
    hosted: &HostedPlugin,
    id: &str,
) -> (String, OpenDocumentResultV1) {
    let (session, open) = open(hosted, &fixture.source, id);
    assert!(
        open.overview
            .source_revision
            .starts_with("hudi-mor-candidate-sha256:")
    );
    assert!(
        open.document
            .pages
            .iter()
            .flat_map(|p| &p.blocks)
            .any(|b| matches!(b, Block::Rows { .. })),
        "frozen candidate offers actual row operation, not metadata refusal"
    );
    assert!(
        matches!(
            fact(page(&open, "overview"), "Snapshot"),
            Value::Absent { .. }
        ),
        "Open is still candidate capture, not a fabricated row/snapshot population"
    );
    assert!(open.overview.query_columns.is_empty() && open.overview.query_tables.is_empty());
    (session, open)
}
/// Each held base file's footer, from its association row's link: a base row
/// opens the file's footer pages, a log row says why it has none. Reads only
/// footer metadata through the confined Worker.
fn base_footers(hosted: &HostedPlugin, session: &str, open: &OpenDocumentResultV1) {
    let mut bases = 0;
    for page in open
        .document
        .pages
        .iter()
        .filter(|page| page.id.starts_with("mor-associated-"))
    {
        for block in &page.blocks {
            let Block::Table { rows, .. } = block else {
                continue;
            };
            for row in rows {
                match (&row[1], row.last().unwrap()) {
                    (
                        Value::Text { value, .. },
                        Value::Link {
                            target: prisena_model::document::LinkTarget::DeferredPage { page },
                            ..
                        },
                    ) if value == "Base" => {
                        assert_eq!(page.load.function_id, "hudi.physical");
                        let bytes = hosted
                            .live_read("hudi.physical.v1", session, page.load.request.clone())
                            .unwrap();
                        let footer: prisena_model::document::DocumentPageResultV1 =
                            serde_json::from_slice(&bytes).unwrap();
                        footer.validate().unwrap();
                        assert_eq!(footer.page.id, page.id);
                        assert_eq!(footer.page.kind.as_deref(), Some("Data file"));
                        let read = |label: &str| {
                            footer
                                .page
                                .blocks
                                .iter()
                                .find_map(|block| match block {
                                    Block::KeyValues { rows, .. } => {
                                        rows.iter().find(|row| row.label == label)
                                    }
                                    _ => None,
                                })
                                .map(|row| row.value.clone())
                                .unwrap()
                        };
                        assert!(
                            matches!(read("Metadata bytes read"), Value::Bytes { value, .. } if value > 0)
                        );
                        assert_eq!(read("Data bytes read"), Value::bytes(0));
                        bases += 1;
                    }
                    (Value::Text { value, .. }, Value::Absent { .. }) if value == "Log" => {}
                    other => panic!("unexpected association footer cell {other:?}"),
                }
            }
        }
    }
    assert!(bases > 0, "a MOR candidate holds its base files");
}
fn full_and_preview(hosted: &HostedPlugin, session: &str, oracle: &mut Oracle) {
    let all = query(hosted, session, ALL, 100);
    let (_, schema, batches) = decode_frame(&all.frame);
    let sorted = oracle.rows.keys().cloned().collect::<Vec<_>>();
    assert_window(oracle, &schema, &batches, &sorted);
    count(
        &query(hosted, session, "SELECT COUNT(*) AS n FROM data", 100),
        oracle.rows.len(),
    );
    let empty = query(hosted, session, "SELECT * FROM data LIMIT 0", 100);
    let (_, schema, batches) = decode_frame(&empty.frame);
    assert_schema(oracle, &schema);
    assert_eq!(rows(&batches), 0);
    // SQL promises no order without ORDER BY. Values/set are independently
    // checked first; only Preview paging consistency uses this frozen natural
    // source order observed through the actual ordinary Query.
    let natural = query(hosted, session, "SELECT * FROM data", 100);
    let (_, schema, batches) = decode_frame(&natural.frame);
    let (order, natural_rows) = keyed_rows(&schema, &batches);
    assert_eq!(
        order.len(),
        oracle.rows.len(),
        "natural scan must retain every oracle row"
    );
    assert!(
        natural_rows.keys().eq(oracle.rows.keys()),
        "natural scan keys must equal the complete independent oracle"
    );
    assert_window(oracle, &schema, &batches, &order);
    oracle.physical_order = order;
    preview_window(oracle, &preview(hosted, session, 0, 2), 0, 2);
    preview_window(
        oracle,
        &preview(hosted, session, (oracle.rows.len() - 1) as u64, 2),
        oracle.rows.len() - 1,
        2,
    );
    preview_window(oracle, &preview(hosted, session, 10000, 2), 10000, 2);
}
fn explicit_trip_six_fields(hosted: &HostedPlugin, session: &str) {
    let run = query(
        hosted,
        session,
        "SELECT ts,uuid,rider,driver,fare,city FROM data ORDER BY rider",
        100,
    );
    let (_, schema, batches) = decode_frame(&run.frame);
    assert_eq!(schema.fields().len(), 6);
    assert_eq!(rows(&batches), 5);
    let mut actual = Vec::new();
    for batch in &batches {
        let ts = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        let uuid = batch
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        let rider = batch
            .column(2)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        let driver = batch
            .column(3)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        let fare = batch
            .column(4)
            .as_any()
            .downcast_ref::<Float64Array>()
            .unwrap();
        let city = batch
            .column(5)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        assert_eq!(
            ts.null_count()
                + uuid.null_count()
                + rider.null_count()
                + driver.null_count()
                + fare.null_count()
                + city.null_count(),
            0
        );
        for row in 0..batch.num_rows() {
            actual.push((
                ts.value(row),
                uuid.value(row).to_owned(),
                rider.value(row).to_owned(),
                driver.value(row).to_owned(),
                fare.value(row).to_bits(),
                city.value(row).to_owned(),
            ));
        }
    }
    assert_eq!(
        actual,
        vec![
            (
                1695332066204,
                "1dced545-862b-4ceb-8b43-d2a568f6616b".into(),
                "rider-E".into(),
                "driver-O".into(),
                93.50f64.to_bits(),
                "san_francisco".into()
            ),
            (
                1695516137016,
                "e3cf430c-889d-4015-bc98-59bdce1e530c".into(),
                "rider-F".into(),
                "driver-P".into(),
                34.15f64.to_bits(),
                "sao_paulo".into()
            ),
            (
                1695376420876,
                "7a84095f-737f-40bc-b62f-6b69664712d2".into(),
                "rider-G".into(),
                "driver-Q".into(),
                43.40f64.to_bits(),
                "sao_paulo".into()
            ),
            (
                1695173887231,
                "3eeb61f7-c2b0-4636-99bd-5d7a5a1d2c04".into(),
                "rider-I".into(),
                "driver-S".into(),
                41.06f64.to_bits(),
                "chennai".into()
            ),
            (
                1695115999911,
                "c8abbe79-8d89-47ea-b4ce-4d224bae5bfa".into(),
                "rider-J".into(),
                "driver-T".into(),
                17.85f64.to_bits(),
                "chennai".into()
            ),
        ]
    );
    let run = query(
        hosted,
        session,
        "SELECT rider FROM data WHERE city='san_francisco' ORDER BY rider",
        100,
    );
    let (_, _, batches) = decode_frame(&run.frame);
    assert_eq!(rows(&batches), 1);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap()
            .value(0),
        "rider-E"
    );
}
fn alice_after_merge(hosted: &HostedPlugin, session: &str) {
    let run = query(
        hosted,
        session,
        "SELECT id,name,\"isActive\" FROM data WHERE \"isActive\"=true ORDER BY id",
        100,
    );
    let (_, _, batches) = decode_frame(&run.frame);
    let mut actual = Vec::new();
    for b in &batches {
        let id = b.column(0).as_any().downcast_ref::<Int32Array>().unwrap();
        let name = b.column(1).as_any().downcast_ref::<StringArray>().unwrap();
        let active = b.column(2).as_any().downcast_ref::<BooleanArray>().unwrap();
        for i in 0..b.num_rows() {
            actual.push((id.value(i), name.value(i).to_owned(), active.value(i)));
        }
    }
    assert_eq!(
        actual,
        [(3, "Carol".into(), true), (4, "Diana".into(), true)],
        "Alice=true from BASE must not survive filtering before her log replacement"
    );
}
fn opaque_bad_log(fixture: &MorFixture) -> (Vec<u8>, Vec<u8>) {
    let original = fixture.bytes_at(fixture.case.log());
    let mut bad = original.clone();
    match fixture.case {
        Case::Delete => {
            assert_eq!(original.len(), 1098);
            assert_eq!(&original[896..904], &[0, 0, 0, 3, 0, 0, 0, 182]);
            bad[904] = 0;
            assert_eq!(&bad[..896], &original[..896]);
            assert_eq!(&bad[1086..], &original[1086..]);
        }
        Case::Update => {
            let (_, _, headers, footer) =
                private_oracle(fixture, "log-malformation-control", &original[2973..11856]);
            assert!(!headers.is_empty());
            for at in headers {
                bad[2973 + at] = 0;
            }
            assert_eq!(&bad[..2973], &original[..2973]);
            assert_eq!(&bad[2973 + footer..], &original[2973 + footer..]);
        }
    }
    assert_ne!(bad, original);
    (original, bad)
}
const UPDATE_ENTRIES: &[Entry] = &[
    Entry {
        path: ".hoodie",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.aux",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.aux/.bootstrap",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.aux/.bootstrap/.fileids",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.aux/.bootstrap/.partitions",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.schema",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.temp",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/20250121000547796.deltacommit",
        directory: false,
        bytes: 4857,
        sha256: "9fb11bc2dd73a4f44fc9ea26a9959e64495734434bbbec08910d55b3a9a02c0f",
    },
    Entry {
        path: ".hoodie/20250121000547796.deltacommit.inflight",
        directory: false,
        bytes: 1486,
        sha256: "b6267ff71dbecc4d4c7c9611fc9974728aae0c3309a0732b461a0248b9d3edf8",
    },
    Entry {
        path: ".hoodie/20250121000547796.deltacommit.requested",
        directory: false,
        bytes: 0,
        sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    },
    Entry {
        path: ".hoodie/20250121000557095.deltacommit",
        directory: false,
        bytes: 5162,
        sha256: "6c9c353601794a176d2b5d9a01ceff51838aea180334cbfc877484b70a5981f6",
    },
    Entry {
        path: ".hoodie/20250121000557095.deltacommit.inflight",
        directory: false,
        bytes: 2208,
        sha256: "027fcd973eba4bf113194931eb5cb11422ad4bba6c07522d84b6f5b34218edd8",
    },
    Entry {
        path: ".hoodie/20250121000557095.deltacommit.requested",
        directory: false,
        bytes: 0,
        sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    },
    Entry {
        path: ".hoodie/archived",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/hoodie.properties",
        directory: false,
        bytes: 3070,
        sha256: "d5218d7a9829117d8adcf3824c206ceae09888d1bde85222d9a3fe874ea5be6d",
    },
    Entry {
        path: "10",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: "10/.26e33b7b-aa9f-4f2e-b683-a90ef0d5861d-0_20250121000547796.log.1_0-33-47",
        directory: false,
        bytes: 11868,
        sha256: "5f0085a57fff822ab340b3a4c8237ea7e36415666c9a673aeb5df351a9766bb1",
    },
    Entry {
        path: "10/.hoodie_partition_metadata",
        directory: false,
        bytes: 96,
        sha256: "c44cedd56ac20f4d7e96ce435400e5a5555d3719fec31084319af9ce199834fb",
    },
    Entry {
        path: "10/26e33b7b-aa9f-4f2e-b683-a90ef0d5861d-0_1-13-25_20250121000547796.parquet",
        directory: false,
        bytes: 440879,
        sha256: "57be91e684c114ea64ae5ebe31462537079ca7620749f0ed150668d6d7950f6d",
    },
    Entry {
        path: "20",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: "20/.hoodie_partition_metadata",
        directory: false,
        bytes: 96,
        sha256: "c44cedd56ac20f4d7e96ce435400e5a5555d3719fec31084319af9ce199834fb",
    },
    Entry {
        path: "20/b2506c0e-8ddb-48c0-a683-a1d7d13cae0f-0_0-13-24_20250121000547796.parquet",
        directory: false,
        bytes: 440616,
        sha256: "76f856ca4155c1f809ca8d69baad8d8ff3fabfd79d015925a63738caf7eb3c14",
    },
    Entry {
        path: "30",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: "30/.hoodie_partition_metadata",
        directory: false,
        bytes: 96,
        sha256: "e1cf6028fc3a30648eb1d568fac1fe7f41228ca0bcabfe498edb18fa7172908c",
    },
    Entry {
        path: "30/a3ecc652-e61d-4fec-b219-7acbc16ec864-0_1-33-48_20250121000557095.parquet",
        directory: false,
        bytes: 440635,
        sha256: "0a220f7ff75dcdf117bd90d1007a4cdf38d27ece3e028ffff6440a438d4d3843",
    },
];
const DELETE_ENTRIES: &[Entry] = &[
    Entry {
        path: ".DS_Store",
        directory: false,
        bytes: 6148,
        sha256: "ae7c392a35f9f529fff8e5767a3bb0de2bde889947ad76b0dfea65022bea5436",
    },
    Entry {
        path: ".hoodie",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.aux",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.aux/.bootstrap",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.aux/.bootstrap/.fileids",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.aux/.bootstrap/.partitions",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.schema",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/.temp",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/20250618054711154.deltacommit",
        directory: false,
        bytes: 3474,
        sha256: "c5a444f4c002069575a61663f0a3e2ad56340acfa174e6c523ed3ca743d078fe",
    },
    Entry {
        path: ".hoodie/20250618054711154.deltacommit.inflight",
        directory: false,
        bytes: 2210,
        sha256: "b6376b97fbe6aa33d38f7c0ac64118ca39abdc4507bcd153474a08c4d670e60a",
    },
    Entry {
        path: ".hoodie/20250618054711154.deltacommit.requested",
        directory: false,
        bytes: 0,
        sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    },
    Entry {
        path: ".hoodie/20250618054714114.deltacommit",
        directory: false,
        bytes: 1960,
        sha256: "399a336d8622eedeba5bf9ca2f78992c3e3a7a113dac308ebdeb1db05a44ca59",
    },
    Entry {
        path: ".hoodie/20250618054714114.deltacommit.inflight",
        directory: false,
        bytes: 1546,
        sha256: "1804c962de46b31ec954ff43b1585f5c17a258c2c624f6a8348fb66fc61adbb0",
    },
    Entry {
        path: ".hoodie/20250618054714114.deltacommit.requested",
        directory: false,
        bytes: 0,
        sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    },
    Entry {
        path: ".hoodie/archived",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: ".hoodie/hoodie.properties",
        directory: false,
        bytes: 1184,
        sha256: "207f41bf407634b92e501d2b429cd2e33615650c30e0d49d262069f5fff41d3d",
    },
    Entry {
        path: "city=chennai",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: "city=chennai/.hoodie_partition_metadata",
        directory: false,
        bytes: 96,
        sha256: "56dde6f7365728dcbc982b7d8721bfaaffa36dd144ec8618f11e0c1b9183cf63",
    },
    Entry {
        path: "city=chennai/be2ddd3b-449a-4eda-b31d-7801310fc9d2-0_2-13-62_20250618054711154.parquet",
        directory: false,
        bytes: 436185,
        sha256: "cd30035a24df4cfffe4917e5264e3b4b2acf66ef0697187864472883b12cba11",
    },
    Entry {
        path: "city=san_francisco",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: "city=san_francisco/.6d3d1d6e-2298-4080-a0c1-494877d6f40a-0_20250618054711154.log.1_0-26-85",
        directory: false,
        bytes: 1098,
        sha256: "4eef3f9d850db4f6626334826874c4d5ea15c7c4ac4bd95a50b6b343e4403ecf",
    },
    Entry {
        path: "city=san_francisco/.hoodie_partition_metadata",
        directory: false,
        bytes: 96,
        sha256: "56dde6f7365728dcbc982b7d8721bfaaffa36dd144ec8618f11e0c1b9183cf63",
    },
    Entry {
        path: "city=san_francisco/6d3d1d6e-2298-4080-a0c1-494877d6f40a-0_0-13-60_20250618054711154.parquet",
        directory: false,
        bytes: 436403,
        sha256: "84c40bdf6498434fa8d8c6af6460628528ac3b4226469ffd4c15017fa09c1f19",
    },
    Entry {
        path: "city=sao_paulo",
        directory: true,
        bytes: 0,
        sha256: "",
    },
    Entry {
        path: "city=sao_paulo/.hoodie_partition_metadata",
        directory: false,
        bytes: 96,
        sha256: "56dde6f7365728dcbc982b7d8721bfaaffa36dd144ec8618f11e0c1b9183cf63",
    },
    Entry {
        path: "city=sao_paulo/08e82c54-6aa9-4787-acac-c3e8c912be36-0_1-13-61_20250618054711154.parquet",
        directory: false,
        bytes: 436204,
        sha256: "0d5fd30a8e9c1011a0fcf46217e8f71dfb31a8274d83208c8737e1a3ce7ddd78",
    },
];

#[test]
#[ignore = "needs matched MOR hudi-development Worker/query-test-controls, two exact original ZIPs and macOS lsof"]
fn hudi_mor_spawned_factory_reads_updates_deletes_full_rows_and_recovers() {
    let _serialized = spawned_worker::one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("hudi");
    assert!(hosted.describes_function("hudi.query"));
    assert!(hosted.live_reads.iter().any(|f| f == "hudi.preview"));
    let binary = spawned_worker::worker_binary();
    let children = spawned_worker::worker_children(&binary);
    assert_eq!(children.len(), 1);
    let pid = children[0];
    let endpoint = hosted.connection.diagnostic_endpoint().unwrap();
    assert!(endpoint.set_generation(1));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if endpoint.drain().iter().any(|p| p.kind == Kind::Ready) {
            break;
        }
        assert!(Instant::now() < deadline, "post-Seatbelt Ready");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(endpoint.set_generation(0));
    let mut retained = Vec::new();
    for case in [Case::Update, Case::Delete] {
        let fixture = MorFixture::original(case);
        let mut oracle = mor_oracle(&fixture);
        assert_eq!(oracle.rows.len(), case.expected());
        let (initial, opened) = mor_open(&fixture, &hosted, "h4-original-mor");
        let initial_base = std::fs::metadata(fixture.source.root.join(case.target())).unwrap();
        let initial_log = std::fs::metadata(fixture.source.root.join(case.log())).unwrap();
        assert!(held(&worker_fds(pid), &initial_base, "REG", None) > 0);
        assert!(held(&worker_fds(pid), &initial_log, "REG", None) > 0);
        full_and_preview(&hosted, &initial, &mut oracle);
        base_footers(&hosted, &initial, &opened);
        match case {
            Case::Update => alice_after_merge(&hosted, &initial),
            Case::Delete => explicit_trip_six_fields(&hosted, &initial),
        }
        let initial_run = query(&hosted, &initial, ALL, 100);
        let frame_sha = Sha256::digest(&initial_run.frame);
        let join = query(
            &hosted,
            &initial,
            "SELECT COUNT(*) AS n FROM data l CROSS JOIN data r",
            100,
        );
        let (_, _, batches) = decode_frame(&join.frame);
        assert_eq!(rows(&batches), 1);
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            (case.expected() * case.expected()) as i64
        );
        assert_eq!(stream_nodes(&join), 2);
        let write = hosted.submit_function_query("hudi.query", &initial, "DELETE FROM data");
        failed_query(&hosted, &write, "queryPlanningFailed");
        // Real base Page corruption leaves the complete footer/trailer intact.
        // Fresh Open/P can still see the same schema; COUNT must touch data.
        let bad = oracle.corrupt_all_data_headers();
        let mut restore = fixture.replace(case.target(), &oracle.original, &bad);
        let bad_identity = std::fs::metadata(fixture.source.root.join(case.target())).unwrap();
        let changed =
            hosted.submit_function_query("hudi.query", &initial, "SELECT COUNT(*) AS n FROM data");
        failed_query(&hosted, &changed, "sourceChanged");
        let changed_preview = preview_job(&hosted, &initial, 0, 2);
        failed_live_read(&hosted, &changed_preview, "sourceChanged", None);
        let (bad_session, bad_open) = mor_open(&fixture, &hosted, "h4-fresh-bad-base-page");
        assert_ne!(
            opened.overview.source_revision,
            bad_open.overview.source_revision
        );
        let bad_count = hosted.submit_function_query(
            "hudi.query",
            &bad_session,
            "SELECT COUNT(*) AS n FROM data",
        );
        failed_query(&hosted, &bad_count, "hudiMalformedPhysical");
        if matches!(case, Case::Delete) {
            let filtered = hosted.submit_function_query(
                "hudi.query",
                &bad_session,
                "SELECT COUNT(*) AS n FROM data WHERE city='chennai'",
            );
            failed_query(&hosted, &filtered, "hudiMalformedPhysical");
        }
        release(&hosted, &bad_session);
        retired_member(pid, &bad_identity);
        restore.recover(&oracle.original);
        drop(restore);
        let (recovered, recovered_open) = mor_open(&fixture, &hosted, "h4-base-recovered");
        assert_ne!(
            opened.overview.source_revision,
            recovered_open.overview.source_revision
        );
        full_and_preview(&hosted, &recovered, &mut oracle);
        // Opaque LOG body control: all P metadata/header/footer bytes remain
        // exact, so this exercises actual W Parquet Page or Delete V3 content.
        let (original_log, bad_log) = opaque_bad_log(&fixture);
        let mut restore = fixture.replace(case.log(), &original_log, &bad_log);
        let bad_log_identity = std::fs::metadata(fixture.source.root.join(case.log())).unwrap();
        let changed = hosted.submit_function_query(
            "hudi.query",
            &recovered,
            "SELECT COUNT(*) AS n FROM data",
        );
        failed_query(&hosted, &changed, "sourceChanged");
        let (bad_session, bad_open) = mor_open(&fixture, &hosted, "h4-fresh-bad-opaque-log-body");
        assert_ne!(
            recovered_open.overview.source_revision,
            bad_open.overview.source_revision
        );
        let bad_count = hosted.submit_function_query(
            "hudi.query",
            &bad_session,
            "SELECT COUNT(*) AS n FROM data",
        );
        failed_query(&hosted, &bad_count, "hudiMalformedPhysical");
        let bad_preview = preview_job(&hosted, &bad_session, 0, 2);
        failed_live_read(&hosted, &bad_preview, "hudiMalformedPhysical", None);
        release(&hosted, &bad_session);
        retired_member(pid, &bad_log_identity);
        restore.recover(&original_log);
        drop(restore);
        let (fresh, fresh_open) = mor_open(&fixture, &hosted, "h4-log-recovered");
        assert_ne!(
            recovered_open.overview.source_revision,
            fresh_open.overview.source_revision
        );
        full_and_preview(&hosted, &fresh, &mut oracle);
        match case {
            Case::Update => alice_after_merge(&hosted, &fresh),
            Case::Delete => explicit_trip_six_fields(&hosted, &fresh),
        }
        // Existing external development hold only. This does NOT claim a
        // deterministic cancellation inside either real decoder/codec.
        let held_job = hosted.submit_function_query(
            "hudi.query",
            &fresh,
            "/* prisena-test:hold */ SELECT * FROM data",
        );
        hosted.wait_for(&held_job, |s| {
            s.progress.as_ref().and_then(|p| p.phase.as_deref()) == Some("hold")
        });
        hosted.workbench.cancel_job(&held_job).unwrap();
        let canceled = hosted.wait_terminal(&held_job);
        assert_eq!(state(&canceled), JobState::Canceled, "{canceled:?}");
        assert!(canceled.result.is_none());
        forget(&hosted, &held_job);
        count(
            &query(&hosted, &fresh, "SELECT COUNT(*) AS n FROM data", 100),
            case.expected(),
        );
        preview_window(&oracle, &preview(&hosted, &fresh, 0, 2), 0, 2);
        assert_eq!(spawned_worker::worker_children(&binary), vec![pid]);
        release(&hosted, &initial);
        release(&hosted, &recovered);
        release(&hosted, &fresh);
        worker_source_released(pid, &fixture.source.root);
        retired_member(pid, &initial_base);
        retired_member(pid, &initial_log);
        assert_eq!(Sha256::digest(&initial_run.frame), frame_sha);
        let (_, schema, batches) = decode_frame(&initial_run.frame);
        let sorted = oracle.rows.keys().cloned().collect::<Vec<_>>();
        assert_window(&oracle, &schema, &batches, &sorted);
        let state = hosted.workbench.ownership_snapshot();
        assert_eq!(
            (
                state.sessions,
                state.jobs,
                state.fetched_result_count,
                state.fetched_result_bytes
            ),
            (0, 0, 0, 0)
        );
        retained.push((oracle, initial_run.frame));
    }
    // Workbench retirement is separate from the real gRPC clean shutdown ack.
    hosted.workbench.shutdown().unwrap();
    assert!(hosted.connection.is_live());
    hosted
        .connection
        .shutdown()
        .expect("actual correlated Worker Shutdown acknowledgement");
    assert!(!hosted.connection.is_live());
    drop(endpoint);
    drop(hosted);
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
    for (oracle, frame) in retained {
        let (_, schema, batches) = decode_frame(&frame);
        let sorted = oracle.rows.keys().cloned().collect::<Vec<_>>();
        assert_window(&oracle, &schema, &batches, &sorted);
    }
    // Actual terminal/fetch/ack, same PID, FD retirement, Shutdown ack and reap
    // are observed by this gate. The public supervisor exposes no startup-lane
    // exit disposition; no no-fallback claim is made. Native Some pool/Layout/
    // account-zero and original raw-alias probes remain distinct required gates.
}
