//! Candidate E: the openssh-sftp-client 0.15.10 SFTP engine driven over a
//! russh channel stream (its `openssh` process feature stays disabled, so no
//! system `ssh` is spawned). This isolates the SFTP engine from the
//! process-based transport, which is evaluated separately.

use std::os::unix::ffi::OsStrExt;

use futures::StreamExt;
use openssh_sftp_client::{Sftp, SftpOptions};
use russh::client::Handle;
use serde_json::json;

use crate::measure::Stopwatch;
use crate::tally::Tally;
use crate::transport::{self, PinningHandler};

pub async fn start(handle: &Handle<PinningHandler>) -> Result<Sftp, String> {
    let ch = transport::open_sftp_channel(handle)
        .await
        .map_err(|e| e.to_string())?;
    let (r, w) = tokio::io::split(ch.into_stream());
    Sftp::new(w, r, SftpOptions::default())
        .await
        .map_err(|e| e.to_string())
}

/// One pass through the crate's directory stream (one READDIR in flight).
pub async fn list(sftp: &Sftp, path: &str, tally: &mut Tally) -> serde_json::Value {
    let sw = Stopwatch::start();
    let mut fs = sftp.fs();
    let dir = match fs.open_dir(path).await {
        Ok(d) => d,
        Err(e) => return json!({ "opendirError": e.to_string() }),
    };
    let rd = dir.read_dir();
    tokio::pin!(rd);
    let mut first_entry_ms = None;
    let mut error = None;
    while let Some(item) = rd.next().await {
        match item {
            Ok(entry) => {
                let name = entry.filename().as_os_str().as_bytes();
                if name == b"." || name == b".." {
                    continue;
                }
                first_entry_ms.get_or_insert_with(|| sw.ms());
                tally.add(name, entry.metadata().len().is_some());
            }
            Err(e) => {
                error = Some(e.to_string());
                break;
            }
        }
    }
    json!({
        "error": error,
        "firstEntryMs": first_entry_ms,
        "totalMs": sw.ms(),
    })
}
