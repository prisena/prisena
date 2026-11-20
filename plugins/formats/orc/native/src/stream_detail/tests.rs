use super::*;
use std::fs::{File, OpenOptions};
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use prisena_model::document::{DocumentBytesWindowV1, DocumentPageResultV1};
use prisena_orc::index_fixtures as fixtures;
use prisena_orc::{OrcOpenBudget, OrcReadCapture};
use prost::Message;

static NEXT: AtomicU64 = AtomicU64::new(0);

fn session(bytes: &[u8]) -> (OrcSession, PathBuf) {
    let OrcReadCapture {
        inspection,
        binding,
    } = prisena_orc::inspect_for_rows(
        &mut Cursor::new(bytes),
        bytes.len() as u64,
        &OrcOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    let path = std::env::temp_dir().join(format!(
        "prisena-orc-detail-{}-{}.orc",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, bytes).unwrap();
    (
        OrcSession {
            source_reference: "detail-source".into(),
            source: LocalSource::for_tests(File::open(&path).unwrap(), &path),
            inspection,
            binding,
        },
        path,
    )
}

fn request(stream: u32, view: View, entry: Option<u32>, offset: u32) -> Request {
    Request {
        stripe: 0,
        stream,
        view,
        entry,
        offset,
    }
}

fn read(
    session: &OrcSession,
    request: &Request,
    budget: &IndexReadBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<Page, AdapterFailure> {
    super::read(
        session,
        request,
        budget,
        &LocalSource::read_range,
        checkpoint,
    )
}

fn checked_access<'a>(
    attempt: impl Fn() -> Result<(), AdapterFailure> + 'a,
    complete: impl Fn() -> Result<(), AdapterFailure> + 'a,
) -> impl Fn(&LocalSource, Range<u64>) -> Result<Bytes, AdapterFailure> + 'a {
    move |source, range| {
        attempt()?;
        let bytes = source.read_range(range)?;
        complete()?;
        Ok(bytes)
    }
}

fn detail(session: &OrcSession, request: Request) -> Page {
    let page = read(session, &request, &IndexReadBudget::default(), &mut || {
        Ok(())
    })
    .unwrap();
    let wire = encode_document_page(page.clone()).unwrap();
    let decoded: DocumentPageResultV1 = serde_json::from_slice(&wire).unwrap();
    decoded.validate().unwrap();
    assert!(wire.len() < 2 * 1024 * 1024);
    let mut glyphs = prisena_plugin_sdk::document_support::drawn::Glyphs::default();
    glyphs.page(&page);
    glyphs.assert_resolved(crate::MANIFEST.levels);
    page
}

fn values<'a>(page: &'a Page, title: &str) -> Vec<(&'a str, &'a Value)> {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues {
                title: Some(name),
                rows,
                ..
            } if name == title => Some(
                rows.iter()
                    .map(|row| (row.label.as_str(), &row.value))
                    .collect(),
            ),
            _ => None,
        })
        .unwrap()
}

fn rows(
    page: &Page,
) -> (
    &[Vec<Value>],
    u64,
    u64,
    &Option<OperationRef>,
    &Option<OperationRef>,
) {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::Table {
                rows,
                offset: Some(offset),
                total: Some(total),
                more,
                previous,
                ..
            } => Some((rows.as_slice(), *offset, *total, more, previous)),
            _ => None,
        })
        .unwrap()
}

#[test]
fn complete_indexed_files_decode_all_metadata_codecs_and_preserve_raw_bytes_routes() {
    for codec in [
        CompressionKind::None,
        CompressionKind::Zlib,
        CompressionKind::Snappy,
        CompressionKind::Lz4,
        CompressionKind::Zstd,
    ] {
        let (bytes, requests) = fixtures::indexed_orc(codec);
        let (session, path) = session(&bytes);
        let projected = document::stream(
            &session,
            &StreamRequest {
                stripe: 0,
                stream: 0,
            },
        )
        .unwrap();
        assert_eq!(projected.detail.unwrap().function_id, "orc.stream-detail");
        let page = detail(&session, request(0, View::Summary, None, 0));
        assert_eq!(page.id, "stream-0-0");
        assert!(page.detail.is_none());
        assert_eq!(page.actions.len(), 1);
        assert_eq!(
            values(&page, "Stream extent")
                .into_iter()
                .find(|(name, _)| *name == "Decoded entries")
                .unwrap()
                .1,
            &Value::count(2)
        );
        let Block::Bytes { views, .. } = page
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Bytes { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(views[0].file_offset, Some(requests[0].offset));
        assert_eq!(views[0].length, requests[0].stored_length);
        assert!(views[0].first_window.is_none());
        assert_eq!(
            views[0].read.as_ref().unwrap().function_id,
            "orc.stream-bytes"
        );
        let raw: DocumentBytesWindowV1 = serde_json::from_slice(
            &session
                .stream_window(
                    &StreamRequest {
                        stripe: 0,
                        stream: 0,
                    },
                    0,
                )
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            raw.hex,
            prisena_model::document::hex_of(
                &bytes[requests[0].offset as usize
                    ..(requests[0].offset + requests[0].stored_length) as usize]
            )
        );
        let entries = detail(&session, request(0, View::Entries, None, 0));
        let (table_rows, _, total, more, _) = rows(&entries);
        assert_eq!(table_rows.len(), 2);
        assert_eq!(total, 2);
        assert!(more.is_none());
        assert_eq!(
            table_rows[0][1],
            Value::count(if codec == CompressionKind::None { 2 } else { 3 })
        );
        assert_eq!(table_rows[0][2], Value::text("1"));
        assert_eq!(table_rows[0][3], Value::boolean(false));
        let entry = detail(&session, request(0, View::Entry, Some(0), 0));
        assert!(
            values(&entry, "Column statistics (known fields)")
                .contains(&("Integer minimum", &Value::number(1.0)))
        );
        let positions = detail(&session, request(0, View::Positions, Some(1), 0));
        assert_eq!(rows(&positions).0.last().unwrap()[1], Value::text("1"));
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn bloom_encodings_keep_independent_missing_zero_and_exact_bit_evidence() {
    let (bytes, _) = fixtures::indexed_orc(CompressionKind::None);
    let (session, path) = session(&bytes);
    let word = detail(&session, request(1, View::Entry, Some(0), 0));
    assert_eq!(word.actions.len(), 1);
    let encoded = values(&word, "Decoded bitmap bits");
    assert!(encoded.contains(&("Fixed64 set", &Value::count_of(2, 64))));
    assert!(encoded.contains(&("Fixed64 clear", &Value::count_of(62, 64))));
    let utf8 = detail(&session, request(2, View::Entry, Some(0), 0));
    let encoded = values(&utf8, "Decoded bitmap bits");
    assert!(encoded.contains(&("UTF-8 set", &Value::count_of(2, 8))));
    assert!(encoded.contains(&("UTF-8 clear", &Value::count_of(6, 8))));
    let inventory = detail(&session, request(2, View::Entries, None, 0));
    let picture = values(&inventory, "Stored bitmap bits in this window");
    assert_eq!(picture.len(), 2);
    assert_eq!(picture[0].1, &Value::count(8));
    assert_eq!(picture[1].1, &Value::count(8));
    let words = detail(&session, request(1, View::Words, Some(0), 0));
    assert_eq!(rows(&words).0[0][1], Value::code("0000000000000081"));
    let bytes = detail(&session, request(2, View::Utf8, Some(0), 0));
    assert_eq!(rows(&bytes).0[0][1], Value::code("81"));
    std::fs::remove_file(path).unwrap();
}

/// Focused stream fixtures isolate maximum vectors without claiming a row
/// decoder or a complete ORC directory for the synthetic payload.
fn standalone(message: impl Message, kind: &str) -> (OrcSession, PathBuf) {
    let (base, _) = fixtures::indexed_orc(CompressionKind::None);
    let (mut session, old) = session(&base);
    std::fs::remove_file(old).unwrap();
    let bytes = message.encode_to_vec();
    let path = std::env::temp_dir().join(format!(
        "prisena-orc-index-only-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, &bytes).unwrap();
    session.source = LocalSource::for_tests(File::open(&path).unwrap(), &path);
    let stream = &mut session.inspection.stripes[0].streams[0];
    stream.offset = 0;
    stream.length = bytes.len() as u64;
    stream.kind = kind.into();
    (session, path)
}

#[test]
fn inventories_and_raw_vectors_page_without_losing_large_exact_positions() {
    let index = proto::RowIndex {
        entry: (0..205)
            .map(|_| proto::RowIndexEntry {
                positions: (0..205)
                    .map(|n| if n == 204 { u64::MAX } else { n })
                    .collect(),
                statistics: None,
            })
            .collect(),
    };
    let (session, path) = standalone(index, "ROW_INDEX");
    for (offset, expected, more, previous) in [
        (0, 100, true, false),
        (100, 100, true, true),
        (200, 5, false, true),
    ] {
        let page = detail(&session, request(0, View::Entries, None, offset));
        let (rows, found, total, next, prev) = rows(&page);
        assert_eq!(
            (found, total, rows.len()),
            (u64::from(offset), 205, expected)
        );
        assert_eq!(next.is_some(), more);
        assert_eq!(prev.is_some(), previous);
        if let Some(next) = next {
            let next: Request = serde_json::from_value(next.request.clone()).unwrap();
            assert_eq!(next.offset, offset + expected as u32);
        }
    }
    let page = detail(&session, request(0, View::Positions, Some(204), 200));
    assert_eq!(rows(&page).0[4][1], Value::text(u64::MAX.to_string()));
    let error = read(
        &session,
        &request(0, View::Positions, Some(204), 205),
        &IndexReadBudget::default(),
        &mut || Ok(()),
    )
    .unwrap_err();
    assert_eq!(error.code, "invalidWindow");
    assert!(
        read(
            &session,
            &request(0, View::Entries, None, u32::MAX),
            &IndexReadBudget::default(),
            &mut || Ok(())
        )
        .is_err()
    );
    std::fs::remove_file(path).unwrap();
    let bloom = proto::BloomFilterIndex {
        bloom_filter: vec![proto::BloomFilter {
            num_hash_functions: Some(0),
            bitset: vec![u64::MAX; 205],
            utf8bitset: Some(vec![0; 205]),
        }],
    };
    let (session, path) = standalone(bloom, "BLOOM_FILTER_UTF8");
    let page = detail(&session, request(0, View::Words, Some(0), 200));
    assert_eq!(rows(&page).0.len(), 5);
    let page = detail(&session, request(0, View::Utf8, Some(0), 200));
    assert_eq!(rows(&page).0.len(), 5);
    let page = detail(&session, request(0, View::Entry, Some(0), 0));
    assert!(values(&page, "Stored Bloom fields").contains(&("Hash functions", &Value::count(0))));
    assert_eq!(page.actions.len(), 2);
    let inventory = detail(&session, request(0, View::Entries, None, 0));
    let picture = values(&inventory, "Stored bitmap bits in this window");
    assert_eq!(picture[0].1, &Value::count(205 * 64 + 205 * 8));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn data_streams_and_malformed_requests_fail_before_source_access() {
    let _operation: fn(
        &OrcAdapter,
        AdapterJob,
        JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> = execute;
    let (bytes, _) = fixtures::indexed_orc(CompressionKind::None);
    let (session, path) = session(&bytes);
    let projection = document::stream(
        &session,
        &StreamRequest {
            stripe: 0,
            stream: 3,
        },
    )
    .unwrap();
    assert!(projection.detail.is_none());
    let mut reads = 0;
    let failure = read(
        &session,
        &request(3, View::Summary, None, 0),
        &IndexReadBudget::default(),
        &mut || {
            reads += 1;
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(failure.code, "unsupportedStreamDetail");
    assert_eq!(reads, 0);
    let failure = read(
        &session,
        &request(0, View::Summary, None, 1),
        &IndexReadBudget::default(),
        &mut || {
            reads += 1;
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(failure.code, "invalidRequest");
    assert_eq!(reads, 0);
    assert!(serde_json::from_value::<Request>(json!({"stripe":0,"stream":0,"rows":123})).is_err());
    assert!(
        serde_json::from_value::<Request>(json!({"stripe":0,"stream":0,"view":"data"})).is_err()
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn source_mutation_and_cancellation_never_publish_a_partial_detail() {
    let (bytes, _) = fixtures::indexed_orc(CompressionKind::None);
    let (session, path) = session(&bytes);
    let mut checks = 0;
    let failure = read(
        &session,
        &request(0, View::Summary, None, 0),
        &IndexReadBudget::default(),
        &mut || {
            checks += 1;
            if checks == 3 {
                Err(AdapterFailure::canceled())
            } else {
                Ok(())
            }
        },
    )
    .unwrap_err();
    assert_eq!(failure, AdapterFailure::canceled());
    assert_eq!(checks, 3);
    let mut checks = 0;
    let failure = read(
        &session,
        &request(0, View::Summary, None, 0),
        &IndexReadBudget::default(),
        &mut || {
            checks += 1;
            if checks == 3 {
                OpenOptions::new()
                    .append(true)
                    .open(&path)
                    .unwrap()
                    .write_all(&[0])
                    .unwrap();
            }
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(failure.code, "sourceChanged");
    // Captured projection and raw extent remain available after mutation.
    encode_document_page(
        document::stream(
            &session,
            &StreamRequest {
                stripe: 0,
                stream: 0,
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        read(
            &session,
            &request(0, View::Entries, None, 0),
            &IndexReadBudget::default(),
            &mut || Ok(())
        )
        .unwrap_err()
        .code,
        "sourceChanged"
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn each_source_quantum_requires_live_read_authority_and_completion() {
    use std::cell::Cell;
    let index = proto::RowIndex {
        entry: vec![
            proto::RowIndexEntry {
                positions: vec![u64::MAX; 1024],
                statistics: None,
            };
            20
        ],
    };
    let (session, path) = standalone(index, "ROW_INDEX");
    let attempts = Cell::new(0);
    let completions = Cell::new(0);
    let access = checked_access(
        || {
            attempts.set(attempts.get() + 1);
            if attempts.get() == 2 {
                Err(AdapterFailure::new("sourceUnavailable", "lease"))
            } else {
                Ok(())
            }
        },
        || {
            completions.set(completions.get() + 1);
            Ok(())
        },
    );
    let error = super::read(
        &session,
        &request(0, View::Summary, None, 0),
        &IndexReadBudget::default(),
        &access,
        &mut || Ok(()),
    )
    .unwrap_err();
    assert_eq!(error, AdapterFailure::new("sourceUnavailable", "lease"));
    assert_eq!(attempts.get(), 2);
    assert_eq!(completions.get(), 1);
    let access = checked_access(
        || Ok(()),
        || Err(AdapterFailure::new("sourceChanged", "lease")),
    );
    let error = super::read(
        &session,
        &request(0, View::Summary, None, 0),
        &IndexReadBudget::default(),
        &access,
        &mut || Ok(()),
    )
    .unwrap_err();
    assert_eq!(error, AdapterFailure::new("sourceChanged", "lease"));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn working_component_admission_precedes_any_detail_source_access() {
    use std::cell::Cell;
    let (bytes, _) = fixtures::indexed_orc(CompressionKind::None);
    let (session, path) = session(&bytes);
    let attempts = Cell::new(0);
    let checks = Cell::new(0);
    let access = checked_access(
        || {
            attempts.set(attempts.get() + 1);
            Ok(())
        },
        || Ok(()),
    );
    let budget = IndexReadBudget {
        max_stored_bytes: IndexReadBudget::default().max_stored_bytes + 1,
        ..Default::default()
    };
    let error = super::read(
        &session,
        &request(0, View::Summary, None, 0),
        &budget,
        &access,
        &mut || {
            checks.set(checks.get() + 1);
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(error.code, "orcIndexWorkingLimit");
    assert_eq!(attempts.get(), 0);
    assert_eq!(checks.get(), 0);
    let _page = detail(&session, request(0, View::Summary, None, 0));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn path_replacement_preserves_the_opened_index_descriptor() {
    let (bytes, _) = fixtures::indexed_orc(CompressionKind::Zstd);
    let (session, path) = session(&bytes);
    let moved = path.with_extension("held");
    std::fs::rename(&path, &moved).unwrap();
    std::fs::write(&path, b"replacement").unwrap();
    let page = detail(&session, request(0, View::Entry, Some(1), 0));
    assert!(
        values(&page, "Column statistics (known fields)")
            .contains(&("Integer minimum", &Value::number(2.0)))
    );
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(moved).unwrap();
}

#[test]
fn missing_nonfinite_large_and_control_statistics_remain_honest_wire_values() {
    let statistics = proto::ColumnStatistics {
        number_of_values: Some(u64::MAX),
        bytes_on_disk: Some(u64::MAX),
        has_null: None,
        int_statistics: Some(proto::IntegerStatistics {
            minimum: Some(i64::MIN),
            maximum: Some(i64::MAX),
            sum: None,
        }),
        double_statistics: Some(proto::DoubleStatistics {
            minimum: Some(f64::NAN),
            maximum: Some(f64::INFINITY),
            sum: Some(f64::NEG_INFINITY),
        }),
        string_statistics: Some(proto::StringStatistics {
            minimum: Some(format!("\0\\{}", "猫".repeat(2000))),
            ..Default::default()
        }),
        ..Default::default()
    };
    let (session, path) = standalone(
        proto::RowIndex {
            entry: vec![proto::RowIndexEntry {
                positions: vec![],
                statistics: Some(statistics),
            }],
        },
        "ROW_INDEX",
    );
    let page = detail(&session, request(0, View::Entry, Some(0), 0));
    let stats = values(&page, "Column statistics (known fields)");
    assert!(stats.contains(&("Number of values", &Value::text(u64::MAX.to_string()))));
    assert!(stats.contains(&("Bytes on disk (stored)", &Value::text(u64::MAX.to_string()))));
    assert!(stats.contains(&("Integer minimum", &Value::text(i64::MIN.to_string()))));
    assert!(stats.contains(&("Floating minimum", &Value::text("NaN"))));
    assert!(stats.contains(&("Floating maximum", &Value::text("inf"))));
    assert!(matches!(
        stats
            .iter()
            .find(|(name, _)| *name == "Has null")
            .unwrap()
            .1,
        Value::Absent { .. }
    ));
    let Value::Text { value, .. } = stats
        .iter()
        .find(|(name, _)| *name == "String minimum")
        .unwrap()
        .1
    else {
        panic!("text")
    };
    assert!(value.starts_with("\\u{0}\\\\"));
    assert!(value.ends_with('…'));
    assert!(value.len() <= 4096);
    std::fs::remove_file(path).unwrap();
}
