//! Candidate A: russh transport + russh-sftp 3.0.1 (`RawSftpSession`).
//!
//! The high-level `SftpSession::read_dir` collects a whole directory into a
//! Vec (re-collecting it on every batch), so the spike uses the raw session
//! and drives read-ahead itself with an ordered set of request futures.

use std::time::Duration;

use futures::stream::{FuturesOrdered, StreamExt};
use russh::client::Handle;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::client::{Config, RawSftpSession};
use russh_sftp::protocol::StatusCode;
use serde_json::json;

use crate::measure::Stopwatch;
use crate::tally::{Tally, escape};
use crate::transport::{self, PinningHandler};

pub async fn start(handle: &Handle<PinningHandler>, timeout_secs: u64) -> RawSftpSession {
    let ch = transport::open_sftp_channel(handle)
        .await
        .expect("sftp channel");
    let cfg = Config {
        request_timeout_secs: timeout_secs,
        ..Config::default()
    };
    let s = RawSftpSession::new_with_config(ch.into_stream(), cfg);
    s.init().await.expect("sftp init");
    s
}

fn status_name(e: &SftpError) -> String {
    match e {
        SftpError::Status(st) => format!("{:?}", st.status_code),
        other => format!("{other}"),
    }
}

/// One pass with `readahead` READDIRs in flight, delivered in request order.
pub async fn list(
    s: &RawSftpSession,
    path: &str,
    readahead: usize,
    stop_after: Option<u64>,
    tally: &mut Tally,
) -> serde_json::Value {
    let sw = Stopwatch::start();
    let handle = match s.opendir(path).await {
        Ok(h) => h.handle,
        Err(e) => return json!({ "opendirError": status_name(&e) }),
    };
    let mut q = FuturesOrdered::new();
    for _ in 0..readahead.max(1) {
        q.push_back(s.readdir(handle.clone()));
    }
    let (mut batches, mut eof, mut cancelled, mut drained) = (0u64, false, false, 0u64);
    let mut first_batch_ms = None;
    let mut error = None;
    while let Some(res) = q.next().await {
        match res {
            Ok(name) => {
                batches += 1;
                first_batch_ms.get_or_insert_with(|| sw.ms());
                if eof || cancelled || error.is_some() {
                    drained += name.files.len() as u64;
                } else {
                    for f in &name.files {
                        if f.filename == "." || f.filename == ".." {
                            continue;
                        }
                        tally.add(f.filename.as_bytes(), f.attrs.size.is_some());
                    }
                    if stop_after.is_some_and(|n| tally.entries >= n) {
                        cancelled = true;
                    } else {
                        q.push_back(s.readdir(handle.clone()));
                    }
                }
            }
            Err(SftpError::Status(st)) if st.status_code == StatusCode::Eof => eof = true,
            Err(e) => {
                error.get_or_insert_with(|| status_name(&e));
            }
        }
    }
    let close = s
        .close(handle)
        .await
        .map(|_| "OK".to_string())
        .unwrap_or_else(|e| status_name(&e));
    json!({
        "batches": batches,
        "eof": eof,
        "cancelled": cancelled,
        "drainedAfterCancel": drained,
        "error": error,
        "close": close,
        "firstBatchMs": first_batch_ms,
        "totalMs": sw.ms(),
    })
}

/// Non-UTF-8 names: what the client reports and whether it can address them.
pub async fn non_utf8(s: &RawSftpSession, dir: &str) -> serde_json::Value {
    let h = s.opendir(dir).await.expect("opendir").handle;
    let mut names = Vec::new();
    loop {
        match s.readdir(h.clone()).await {
            Ok(n) => names.extend(n.files.into_iter().map(|f| f.filename)),
            Err(SftpError::Status(st)) if st.status_code == StatusCode::Eof => break,
            Err(e) => {
                names.push(format!("<error {e}>"));
                break;
            }
        }
    }
    let _ = s.close(h).await;
    names.retain(|n| n != "." && n != "..");
    names.sort();
    let mut lstat = Vec::new();
    for n in &names {
        let r = s.lstat(format!("{dir}/{n}")).await;
        lstat.push(json!({
            "reported": escape(n.as_bytes()),
            "lstat": r.map(|_| "OK".to_string()).unwrap_or_else(|e| status_name(&e)),
        }));
    }
    let mut dedup = names.clone();
    dedup.dedup();
    json!({
        "reportedNames": names.len(),
        "distinctReportedNames": dedup.len(),
        "names": lstat,
    })
}

/// OpenSSH handles are 4 raw bytes (big-endian slot index). russh-sftp keeps
/// handles as `String`, so slot bytes >= 0x80 are converted lossily.
pub async fn many_handles(s: &RawSftpSession, dir: &str, count: usize) -> serde_json::Value {
    let mut handles = Vec::new();
    for _ in 0..count {
        match s.opendir(dir).await {
            Ok(h) => handles.push(h.handle),
            Err(e) => return json!({ "opendirError": status_name(&e), "opened": handles.len() }),
        }
    }
    let mut failures = Vec::new();
    let mut non_ascii = 0;
    for (i, h) in handles.iter().enumerate() {
        if !h.is_ascii() {
            non_ascii += 1;
        }
        let rd = s.readdir(h.clone()).await;
        let ok = rd.is_ok()
            || matches!(&rd, Err(SftpError::Status(st)) if st.status_code == StatusCode::Eof);
        if !ok {
            failures.push(json!({
                "slot": i,
                "handleBytesSeen": escape(h.as_bytes()),
                "readdir": rd.err().map(|e| status_name(&e)),
            }));
        }
    }
    let mut close_failures = 0;
    for h in handles {
        if s.close(h).await.is_err() {
            close_failures += 1;
        }
    }
    json!({
        "opened": count,
        "handlesWithNonAsciiAfterDecode": non_ascii,
        "readdirFailures": failures.len(),
        "firstFailures": failures.into_iter().take(4).collect::<Vec<_>>(),
        "closeFailures": close_failures,
    })
}

/// Drop a READDIR future after it was sent; the late reply is ignored by id,
/// but the handle stays open on the server until closed explicitly.
pub async fn drop_future(
    s: &RawSftpSession,
    dir: &str,
    probe: impl Fn() -> serde_json::Value,
) -> serde_json::Value {
    // Reference: the first batch of an undisturbed pass.
    let reference = s.opendir(dir).await.expect("opendir").handle;
    let first_batch: Vec<String> = s
        .readdir(reference.clone())
        .await
        .map(|n| n.files.into_iter().map(|f| f.filename).collect())
        .unwrap_or_default();
    let _ = s.close(reference).await;

    let h = s.opendir(dir).await.expect("opendir").handle;
    let fut = s.readdir(h.clone());
    let dropped = tokio::time::timeout(Duration::from_micros(50), fut)
        .await
        .is_err();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let after_drop = probe();
    let usable = s.lstat("/data").await.is_ok();
    let next = s
        .readdir(h.clone())
        .await
        .map(|n| n.files.into_iter().map(|f| f.filename).collect::<Vec<_>>());
    let next_overlaps_first = next
        .as_ref()
        .map(|n| n.iter().any(|x| first_batch.contains(x)))
        .unwrap_or(false);
    let close = s.close(h).await.is_ok();
    tokio::time::sleep(Duration::from_millis(200)).await;
    json!({
        "futureDroppedBeforeReply": dropped,
        "serverAfterDrop": after_drop,
        "sessionUsableAfterDrop": usable,
        "firstBatchOfUndisturbedPass": first_batch.len(),
        "nextReaddirOnSameHandleEntries": next.as_ref().map(|n| n.len()).map_err(status_name),
        "nextBatchOverlapsUndisturbedFirstBatch": next_overlaps_first,
        "explicitCloseOk": close,
        "serverAfterClose": probe(),
    })
}
