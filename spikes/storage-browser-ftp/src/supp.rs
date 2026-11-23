//! The suppaftp 12.2.1 route (tokio + rustls/ring), driven with the same TLS
//! configuration and the same bounded MLSD parser as the hand-written route,
//! so differences come from the library's transport and state machine.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use suppaftp::tokio::{
    AsyncDataStream, AsyncRustlsConnector, AsyncRustlsFtpStream, TokioTlsStream,
};
use suppaftp::{FtpError, Mode, Status};
use tokio::time::timeout;

use crate::client::{CancelToken, TlsMode};
use crate::evidence::{Completeness, DataEnd, StopReason, classify};
use crate::limits::{Limits, PassBudget};
use crate::mlsd::{Entry, Item, LineSplitter, ParseCounters, Parsed, parse_line};
use crate::tls::TlsFacts;

pub fn describe(error: &FtpError) -> String {
    match error {
        FtpError::UnexpectedResponse(response) => format!(
            "unexpected response {} {:?}",
            response.status.code(),
            String::from_utf8_lossy(&response.body)
        ),
        other => other.to_string(),
    }
}

/// Connect, secure and log in. Explicit mode uses `into_secure` (which sends
/// `PBSZ 0`/`PROT P` itself). Implicit mode needs the `deprecated` feature and
/// does not send PBSZ/PROT, so they are sent as custom commands.
pub async fn connect(
    addr: SocketAddr,
    mode: TlsMode,
    tls: Arc<rustls::ClientConfig>,
    server_name: &str,
    user: &str,
    password: &str,
    limits: &Limits,
) -> Result<AsyncRustlsFtpStream, String> {
    let overall = limits.connect_timeout + limits.tls_timeout + limits.reply_timeout * 4;
    timeout(overall, async {
        let connector = AsyncRustlsConnector::from(tokio_rustls::TlsConnector::from(tls));
        let mut ftp = match mode {
            TlsMode::Explicit => {
                let plain = AsyncRustlsFtpStream::connect_timeout(addr, limits.connect_timeout)
                    .await
                    .map_err(|error| format!("connect: {}", describe(&error)))?;
                plain
                    .into_secure(connector, server_name)
                    .await
                    .map_err(|error| format!("into_secure: {}", describe(&error)))?
            }
            TlsMode::Implicit => {
                let mut ftp =
                    AsyncRustlsFtpStream::connect_secure_implicit(addr, connector, server_name)
                        .await
                        .map_err(|error| format!("implicit connect: {}", describe(&error)))?;
                ftp.custom_command("PBSZ 0", &[Status::CommandOk])
                    .await
                    .map_err(|error| format!("PBSZ: {}", describe(&error)))?;
                ftp.custom_command("PROT P", &[Status::CommandOk])
                    .await
                    .map_err(|error| format!("PROT: {}", describe(&error)))?;
                ftp
            }
        };
        ftp.login(user, password)
            .await
            .map_err(|error| format!("login: {}", describe(&error)))?;
        ftp.set_mode(Mode::ExtendedPassive);
        Ok(ftp)
    })
    .await
    .map_err(|_| "connect/login timeout".to_string())?
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub struct SuppPassReport {
    pub command: String,
    pub preliminary: Option<(u32, String)>,
    /// `finish()` returns `()` on 226/250: only failures carry a reply.
    pub completion_ok: Option<bool>,
    pub completion_failure: Option<String>,
    pub data_tls: Option<TlsFacts>,
    pub data_end: DataEnd,
    pub entries: u64,
    pub lines: u64,
    pub client_skipped: u64,
    pub data_bytes: u64,
    pub completeness: Completeness,
    pub elapsed_ms: f64,
    pub abort: Option<SuppAbort>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub struct SuppAbort {
    pub result: String,
    pub elapsed_ms: f64,
}

/// Streaming MLSD through `custom_data_command`, read by the bounded parser.
pub async fn mlsd_stream(
    ftp: &mut AsyncRustlsFtpStream,
    path: &str,
    limits: &Limits,
    budget: &PassBudget,
    cancel: &CancelToken,
    sink: &mut (dyn FnMut(&[Entry]) + Send),
) -> SuppPassReport {
    let started = Instant::now();
    let command = if path.is_empty() {
        "MLSD".to_string()
    } else {
        format!("MLSD {path}")
    };
    let mut report = SuppPassReport {
        command: command.clone(),
        preliminary: None,
        completion_ok: None,
        completion_failure: None,
        data_tls: None,
        data_end: DataEnd::Error("not started".into()),
        entries: 0,
        lines: 0,
        client_skipped: 0,
        data_bytes: 0,
        completeness: Completeness::Unknown("not started".into()),
        elapsed_ms: 0.0,
        abort: None,
        error: None,
    };
    let opened = timeout(
        limits.connect_timeout + limits.tls_timeout + limits.reply_timeout,
        ftp.custom_data_command(command, &[Status::AboutToSend, Status::AlreadyOpen]),
    )
    .await;
    let (preliminary, mut transfer) = match opened {
        Ok(Ok(opened)) => opened,
        Ok(Err(error)) => {
            report.error = Some(describe(&error));
            if let FtpError::UnexpectedResponse(response) = &error {
                report.completeness = Completeness::Failed {
                    code: response.status.code() as u16,
                };
            }
            report.elapsed_ms = started.elapsed().as_secs_f64() * 1e3;
            return report;
        }
        Err(_) => {
            report.error = Some("open transfer timeout".into());
            report.completeness = Completeness::Unknown("open transfer timeout".into());
            report.elapsed_ms = started.elapsed().as_secs_f64() * 1e3;
            return report;
        }
    };
    report.preliminary = Some((
        preliminary.status.code(),
        String::from_utf8_lossy(&preliminary.body).into_owned(),
    ));
    report.data_tls = match transfer.get_mut() {
        AsyncDataStream::Ssl(stream) => Some(TlsFacts::of(stream.mut_ref().get_ref().1)),
        AsyncDataStream::Tcp(_) => None,
    };
    let mut splitter = LineSplitter::new(limits);
    let mut counters = ParseCounters::default();
    let mut batch: Vec<Entry> = Vec::with_capacity(limits.batch_entries);
    let deadline = started + budget.deadline;
    let data_end = 'stream: loop {
        while let Some(item) = splitter.next_item() {
            match item {
                Item::Oversized => {
                    counters.lines += 1;
                    counters.oversized_lines += 1;
                }
                Item::Line(line) => {
                    if let Parsed::Entry(entry) = parse_line(line, limits, &mut counters) {
                        batch.push(entry);
                        if batch.len() == limits.batch_entries {
                            sink(&batch);
                            batch.clear();
                        }
                    }
                }
            }
            if counters.entries >= budget.max_entries {
                break 'stream DataEnd::StoppedByClient(StopReason::EntryBudget);
            }
        }
        if cancel.is_cancelled() {
            break DataEnd::StoppedByClient(StopReason::Cancelled);
        }
        let now = Instant::now();
        if now >= deadline {
            break DataEnd::StoppedByClient(StopReason::Deadline);
        }
        match timeout(
            limits.data_idle_timeout.min(deadline - now),
            splitter.fill(&mut transfer),
        )
        .await
        {
            Err(_) => break DataEnd::IdleTimeout,
            Ok(Ok(0)) => break DataEnd::TlsCloseNotify,
            Ok(Ok(_)) => {}
            Ok(Err(error)) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                break DataEnd::TlsUnauthenticatedEof;
            }
            Ok(Err(error)) => break DataEnd::Error(error.kind().to_string()),
        }
    };
    if !batch.is_empty() {
        sink(&batch);
    }
    if matches!(
        data_end,
        DataEnd::TlsCloseNotify | DataEnd::TlsUnauthenticatedEof
    ) && splitter.residual()
    {
        counters.lines += 1;
        counters.unterminated_tail += 1;
    }
    report.data_bytes = splitter.bytes_read;
    report.data_end = data_end.clone();
    report.entries = counters.entries;
    report.lines = counters.lines;
    report.client_skipped = counters.client_skipped();
    if let DataEnd::StoppedByClient(reason) = data_end {
        let abort_started = Instant::now();
        let result = timeout(limits.abort_drain_timeout, ftp.abort(transfer)).await;
        report.abort = Some(SuppAbort {
            result: match result {
                Ok(Ok(())) => "ok".into(),
                Ok(Err(error)) => describe(&error),
                Err(_) => "timeout (library: reconnect after a cancelled abort)".into(),
            },
            elapsed_ms: abort_started.elapsed().as_secs_f64() * 1e3,
        });
        report.completeness = Completeness::Partial(reason);
    } else {
        let finished = timeout(limits.reply_timeout, transfer.finish()).await;
        let completion = match finished {
            Ok(Ok(())) => {
                report.completion_ok = Some(true);
                // 226 or 250: the text (and any truncation notice) is dropped.
                Some((226, None))
            }
            Ok(Err(FtpError::UnexpectedResponse(response))) => {
                report.completion_ok = Some(false);
                report.completion_failure = Some(format!(
                    "{} {}",
                    response.status.code(),
                    String::from_utf8_lossy(&response.body)
                ));
                Some((response.status.code() as u16, None))
            }
            Ok(Err(error)) => {
                report.error = Some(describe(&error));
                None
            }
            Err(_) => {
                report.error = Some("completion timeout".into());
                None
            }
        };
        report.completeness = classify(&data_end, completion, &counters);
    }
    report.elapsed_ms = started.elapsed().as_secs_f64() * 1e3;
    report
}

/// The library's own listing API: the whole directory in one `Vec<String>`,
/// lines decoded lossily, unbounded line length.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub struct CollectReport {
    pub lines: Option<usize>,
    pub error: Option<String>,
    pub decoded_bytes: usize,
    /// Lines containing U+FFFD: raw name bytes were replaced, not preserved.
    pub lines_with_replacement_char: usize,
    pub elapsed_ms: f64,
}

pub async fn mlsd_collect(
    ftp: &mut AsyncRustlsFtpStream,
    path: &str,
    deadline: Duration,
) -> CollectReport {
    let started = Instant::now();
    let mut report = CollectReport {
        lines: None,
        error: None,
        decoded_bytes: 0,
        lines_with_replacement_char: 0,
        elapsed_ms: 0.0,
    };
    match timeout(deadline, ftp.mlsd(Some(path))).await {
        Ok(Ok(lines)) => {
            report.decoded_bytes = lines.iter().map(String::len).sum();
            report.lines_with_replacement_char = lines
                .iter()
                .filter(|line| line.contains('\u{fffd}'))
                .count();
            report.lines = Some(lines.len());
        }
        Ok(Err(error)) => report.error = Some(describe(&error)),
        Err(_) => report.error = Some("timeout".into()),
    }
    report.elapsed_ms = started.elapsed().as_secs_f64() * 1e3;
    report
}

pub async fn quit(mut ftp: AsyncRustlsFtpStream, limits: &Limits) -> Result<(), String> {
    timeout(limits.quit_timeout, ftp.quit())
        .await
        .map_err(|_| "quit timeout".to_string())?
        .map_err(|error| describe(&error))
}
