//! A physical Page's bytes, read window by window through the real Host
//! protocol (ADR-0178): the Worker-minted request beside a window of the
//! fixed grid, never an offset.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use datafusion::arrow::array::StringArray;
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::basic::{Compression, Encoding};
use datafusion::parquet::file::properties::{WriterProperties, WriterVersion};
use prisena_core::{FormatJobTarget, PrivateFormatPayload};
use prisena_format_plugin_contract::grpc_wire::{JobSnapshot, JobState};
use prisena_model::RemoteReadBudgetPolicy;
use prisena_model::document::{
    BYTE_WINDOW_BYTES, Block, ByteView, DocumentBytesWindowV1, DocumentPageResultV1,
    byte_window_count,
};
use prisena_plugin_harness::state;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code};

static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

/// A written Parquet file removed when the test ends.
struct Written(PathBuf);

impl Drop for Written {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// One nullable text column of 12,000 rows in SNAPPY-compressed Data
/// Page V1 Pages of about 48 KiB, most several windows long.
fn paged_file() -> Written {
    let path = std::env::temp_dir().join(format!(
        "prisena-page-bytes-{}-{}.parquet",
        std::process::id(),
        NEXT_FILE.fetch_add(1, Ordering::Relaxed)
    ));
    let schema = Arc::new(Schema::new(vec![Field::new("note", DataType::Utf8, true)]));
    let values = StringArray::from_iter((0..12_000_u32).map(|row| {
        let hash = u64::from(row).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        (row % 17 != 0).then(|| format!("row {row:06} · {hash:016x}{:016x}", hash.rotate_left(29)))
    }));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(values)]).unwrap();
    let properties = WriterProperties::builder()
        .set_writer_version(WriterVersion::PARQUET_1_0)
        .set_compression(Compression::SNAPPY)
        .set_dictionary_enabled(false)
        .set_encoding(Encoding::PLAIN)
        .set_data_page_size_limit(48 * 1_024)
        .set_write_batch_size(64)
        .build();
    let mut writer = ArrowWriter::try_new(
        std::fs::File::create(&path).unwrap(),
        schema,
        Some(properties),
    )
    .unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    Written(path.canonicalize().unwrap())
}

/// Page `page` of the file's only Column Chunk, completed by its detail
/// read, and its byte views.
fn byte_views(hosted: &HostedPlugin, session: &str, page: usize) -> Vec<ByteView> {
    let retained: DocumentPageResultV1 = serde_json::from_value(
        hosted.project(
            "parquet.pages.v1",
            session,
            &serde_json::to_vec(&serde_json::json!({ "rowGroup": 0, "column": 0, "page": page }))
                .unwrap(),
        ),
    )
    .unwrap();
    let read = retained.page.detail.expect("a Page names its detail read");
    let completed: DocumentPageResultV1 =
        serde_json::from_value(hosted.document_operation(session, &read)).unwrap();
    completed.validate().unwrap();
    completed
        .page
        .blocks
        .into_iter()
        .find_map(|block| match block {
            Block::Bytes { views, .. } => Some(views),
            _ => None,
        })
        .expect("the completed Page states its bytes")
}

/// One window of a view, as the Workbench asks for it.
fn read_window(
    hosted: &HostedPlugin,
    session: &str,
    view: &ByteView,
    window: u64,
) -> Result<DocumentBytesWindowV1, Box<JobSnapshot>> {
    let read = view.read.as_ref().expect("a long view reads its windows");
    let bytes = hosted.live_read(
        &format!("{}.v1", read.function_id),
        session,
        serde_json::json!({ "request": read.request, "window": window }),
    )?;
    let window: DocumentBytesWindowV1 = serde_json::from_slice(&bytes).unwrap();
    window.validate().unwrap();
    Ok(window)
}

fn hex_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

/// Every window of a view, joined.
fn whole(hosted: &HostedPlugin, session: &str, view: &ByteView) -> Vec<u8> {
    (0..byte_window_count(view.length))
        .flat_map(|window| {
            let read = read_window(hosted, session, view, window).unwrap();
            assert_eq!(read.length, view.length);
            hex_bytes(&read.hex)
        })
        .collect()
}

#[test]
fn every_window_of_a_page_reads_the_files_own_bytes() {
    let file = paged_file();
    let bytes = std::fs::read(&file.0).unwrap();
    let hosted = HostedPlugin::start("parquet");
    let (session, _) = hosted.open_file("parquet.open.v1", &file.0, b"{}").unwrap();
    let views = byte_views(&hosted, &session, 0);
    let [stored, decoded] = &views[..] else {
        panic!("a compressed Page has its bytes as stored and decoded");
    };
    assert!(
        stored.length > 2 * BYTE_WINDOW_BYTES,
        "the Page spans windows"
    );
    let start = stored.file_offset.unwrap() as usize;
    // Joined, the windows are the file's bytes from the header's first
    // byte through the stored payload's last; the first came with the
    // detail read.
    let joined = whole(&hosted, &session, stored);
    assert_eq!(joined, bytes[start..start + stored.length as usize]);
    assert_eq!(
        hex_bytes(stored.first_window.as_deref().unwrap()),
        joined[..BYTE_WINDOW_BYTES as usize]
    );
    let decoded_bytes = whole(&hosted, &session, decoded);
    assert_eq!(decoded_bytes.len() as u64, decoded.length);
    assert_eq!(
        hex_bytes(decoded.first_window.as_deref().unwrap()),
        decoded_bytes[..BYTE_WINDOW_BYTES as usize]
    );

    // A window past the view's grid is refused before anything is read.
    let past =
        read_window(&hosted, &session, stored, byte_window_count(stored.length)).unwrap_err();
    assert_eq!(failure_code(&past).as_deref(), Some("invalidByteWindow"));
    // The read names a window, never an offset: a request that adds one,
    // or a view the Page does not have, is refused.
    let read = stored.read.as_ref().unwrap();
    for forged in [
        serde_json::json!({ "request": read.request, "window": 0, "offset": 9 }),
        serde_json::json!({ "request": { "rowGroup": 0, "column": 0, "page": 0, "view": "file" }, "window": 0 }),
        serde_json::json!({ "request": { "rowGroup": 0, "column": 0, "page": 999, "view": "stored" }, "window": 0 }),
    ] {
        let refused = hosted
            .live_read("parquet.page-bytes.v1", &session, forged)
            .unwrap_err();
        assert_eq!(state(&refused), JobState::Failed);
    }
    // Refusals leave the Session's reads as they were.
    assert_eq!(read_window(&hosted, &session, stored, 1).unwrap().window, 1);
}

#[test]
fn a_failed_or_canceled_read_leaves_the_session_readable() {
    let file = paged_file();
    let hosted = HostedPlugin::start("parquet");
    let (full, _) = hosted.open_file("parquet.open.v1", &file.0, b"{}").unwrap();
    let decodable = byte_views(&hosted, &full, 1);
    // A live-read budget too small to decode the Page, which reads its
    // whole stored payload, but enough for one stored window.
    assert!(decodable[0].length > 2 * BYTE_WINDOW_BYTES);
    let mut budget = RemoteReadBudgetPolicy::default();
    budget.operations.live_read.source_bytes = BYTE_WINDOW_BYTES + 1_024;
    let (session, _) = hosted
        .open_file(
            "parquet.open.v1",
            &file.0,
            &serde_json::to_vec(&serde_json::json!({ "remoteReadBudget": budget })).unwrap(),
        )
        .unwrap();
    // The detail read still completes the Page, saying why its payload
    // was not decoded, rather than taking the spent budget for a change.
    let views = byte_views(&hosted, &session, 1);
    assert!(views[1].unavailable.is_some(), "{:?}", views[1]);
    let refused = read_window(&hosted, &session, &decodable[1], 0).unwrap_err();
    assert_eq!(failure_code(&refused).as_deref(), Some("readByteLimit"));
    // A spent budget says nothing about the source: the next read runs.
    assert_eq!(
        read_window(&hosted, &session, &views[0], 2).unwrap().window,
        2
    );

    // Canceled reads end canceled or done, never failed, and leave the
    // Session readable.
    let read = views[0].read.as_ref().unwrap();
    for window in 0..6 {
        let job = hosted
            .workbench
            .submit_job(
                "parquet.page-bytes.v1",
                &FormatJobTarget::Session {
                    session_handle: session.clone(),
                },
                PrivateFormatPayload::new(
                    serde_json::to_vec(
                        &serde_json::json!({ "request": read.request, "window": window % 3 }),
                    )
                    .unwrap(),
                )
                .unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        // The last cancel arrives after its read is done, as one can.
        if window == 5 {
            hosted.wait_terminal(&job);
        }
        let _ = hosted.workbench.cancel_job(&job);
        let snapshot = hosted.wait_terminal(&job);
        assert!(
            matches!(state(&snapshot), JobState::Canceled | JobState::Succeeded),
            "{snapshot:?}"
        );
        if window == 5 {
            assert_eq!(state(&snapshot), JobState::Succeeded);
        }
        // A read done before its cancel arrived delivers as any read does.
        if state(&snapshot) == JobState::Succeeded {
            hosted.workbench.fetch_result(&job).unwrap().unwrap();
            hosted
                .workbench
                .accept_decoded_result(&job, snapshot.result.unwrap())
                .unwrap();
        }
    }
    assert_eq!(
        read_window(&hosted, &session, &views[0], 0).unwrap().window,
        0
    );
}

#[test]
fn a_file_changed_after_open_is_not_read() {
    let file = paged_file();
    let hosted = HostedPlugin::start("parquet");
    let (session, _) = hosted.open_file("parquet.open.v1", &file.0, b"{}").unwrap();
    let views = byte_views(&hosted, &session, 0);
    assert_eq!(
        read_window(&hosted, &session, &views[0], 1).unwrap().window,
        1
    );
    // The opened file grows in place: its Revision is no longer the one
    // the Session opened.
    std::io::Write::write_all(
        &mut std::fs::OpenOptions::new()
            .append(true)
            .open(&file.0)
            .unwrap(),
        b"changed",
    )
    .unwrap();
    let refused = read_window(&hosted, &session, &views[0], 1).unwrap_err();
    assert_eq!(failure_code(&refused).as_deref(), Some("sourceChanged"));
}
