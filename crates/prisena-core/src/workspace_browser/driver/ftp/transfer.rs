//! One protected listing transfer: the passive data connection, its TLS
//! session, bounded batch windows and the abort settlement.
//!
//! The data TLS handshake runs concurrently with the wait for the
//! preliminary reply (some servers accept TLS before sending 150, others
//! after) without spawning a task, so nothing outlives the operation. A
//! stream is read only through one fixed line buffer; a window stops at the
//! batch's entry or retained-byte capacity, the window byte quote, the
//! Slice's entry or source-byte limit, or the stream's end.

use super::network::{MeteredTcp, Network};

use std::io;

use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use super::PassivePolicy;
use super::control::{CleanupBudget, ControlSession, PassiveFacts};
use super::evidence::DataEnd;
use super::failure::{DataEndKind, FtpDetail, FtpError, FtpStep, tls_failure};
use super::limits::FtpProtocolLimits;
use super::mlsd::{Item, LineSplitter, ParseCounters, Parsed, parse_line, retained_bytes};
use super::stop::Guard;
use super::tls::TlsFacts;
use crate::workspace_browser::contract::{HandleIncarnation, NativeEntry};
use crate::workspace_browser::wire::BrowserLimitReason;

/// The control connection's reply-stream state, which decides its cleanup.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ControlPhase {
    /// Every reply consumed: QUIT ends the session.
    Idle,
    /// A transfer started and was not settled: ABOR, then the NOOP sentinel.
    TransferOpen,
    /// The data side ended or failed; a final reply may still be pending.
    AwaitingReply,
    /// Reply-stream state unknown: retire without further protocol.
    Unknown,
}

/// The same reply-stream policy for browsing and capture: a stop may leave
/// a reply pending, a consumed failure reply is idle, and an unreadable
/// stream is retired without further protocol.
pub(super) fn after_control_error(error: &FtpError, on_stop: ControlPhase) -> ControlPhase {
    if error.is_stop() {
        on_stop
    } else if matches!(error.detail, FtpDetail::Reply { .. }) {
        ControlPhase::Idle
    } else {
        ControlPhase::Unknown
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TransferFacts {
    pub passive: PassiveFacts,
    pub preliminary: Option<u16>,
    pub data_tls: Option<TlsFacts>,
    /// The data handshake completed before the preliminary reply arrived.
    pub tls_before_preliminary: bool,
    pub data_end: Option<DataEnd>,
    pub completion: Option<u16>,
    pub data_bytes: u64,
}

/// Capacities of one batch window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WindowCaps {
    pub entries: usize,
    pub retained_bytes: usize,
    pub window_bytes: u64,
    /// The Slice's total entry and data-byte limits.
    pub total_entries: u64,
    pub total_data_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WindowEnd {
    BatchFull,
    WindowBytes,
    Ended(DataEnd),
    Limit(BrowserLimitReason),
}

pub(crate) struct Window {
    pub entries: Vec<NativeEntry>,
    pub retained: usize,
    pub data_bytes: u64,
    pub end: WindowEnd,
}

pub(crate) struct ListingTransfer {
    data: Option<TlsStream<MeteredTcp>>,
    network: Network,
    splitter: LineSplitter,
    incarnation: HandleIncarnation,
    carry: Option<NativeEntry>,
    read_ahead_reported: bool,
    pub counters: ParseCounters,
    pub facts: TransferFacts,
}

/// One listing command. Production only ever sends `MLSD`; the container
/// harness may send another verb to observe a server's data channel.
pub(crate) struct ListingCommand<'a> {
    pub verb: &'a [u8],
    pub path: &'a [u8],
    pub passive: PassivePolicy,
    pub incarnation: HandleIncarnation,
}

/// The command carried by a protected data connection, with no namespace
/// identity or listing parser attached (MLSD for browsing, RETR for capture).
pub(super) struct DataCommand<'a> {
    pub verb: &'a [u8],
    pub path: &'a [u8],
    pub passive: PassivePolicy,
}

/// Opens the passive connection, sends `<verb> <path>` and waits for both
/// the preliminary reply and the data TLS handshake. A failure reports the
/// control phase it leaves behind.
pub(crate) async fn open_listing(
    control: &mut ControlSession,
    command: ListingCommand<'_>,
    limits: &FtpProtocolLimits,
    guard: &Guard<'_>,
    facts: &mut TransferFacts,
    data_network: &mut Option<Network>,
) -> Result<ListingTransfer, (FtpError, ControlPhase)> {
    let data = open_data(
        control,
        DataCommand {
            verb: command.verb,
            path: command.path,
            passive: command.passive,
        },
        limits,
        guard,
        facts,
        data_network,
    )
    .await?;
    Ok(ListingTransfer {
        network: data.get_ref().0.network.clone(),
        data: Some(data),
        splitter: LineSplitter::new(limits),
        incarnation: command.incarnation,
        carry: None,
        read_ahead_reported: false,
        counters: ParseCounters::default(),
        facts: *facts,
    })
}

/// Shared protected data connection for MLSD and captured RETR. This does
/// not read application bytes or allocate a listing buffer. The caller
/// admits its data connection before entering and owns its network meter
/// even when the handshake fails.
pub(super) async fn open_data(
    control: &mut ControlSession,
    command: DataCommand<'_>,
    limits: &FtpProtocolLimits,
    guard: &Guard<'_>,
    facts: &mut TransferFacts,
    data_network: &mut Option<Network>,
) -> Result<TlsStream<MeteredTcp>, (FtpError, ControlPhase)> {
    let DataCommand {
        verb,
        path,
        passive: policy,
    } = command;
    let control_phase = |error: &FtpError, otherwise: ControlPhase| {
        if error.is_stop() {
            otherwise
        } else if matches!(error.detail, FtpDetail::Reply { .. }) {
            ControlPhase::Idle
        } else {
            ControlPhase::Unknown
        }
    };
    let (address, passive) = control.open_passive(policy, guard).await.map_err(|error| {
        let phase = match error.detail {
            FtpDetail::PassiveMalformed(_) | FtpDetail::PassiveUnavailableOnIpv6 => {
                ControlPhase::Idle
            }
            _ => control_phase(&error, ControlPhase::AwaitingReply),
        };
        (error, phase)
    })?;
    facts.passive = passive;
    let tcp = guard
        .run(
            FtpStep::DataConnect,
            limits.connect_timeout,
            TcpStream::connect(address),
        )
        .await
        .map_err(|error| (error, ControlPhase::Idle))?
        .map_err(|error| {
            (
                FtpError::io(FtpStep::DataConnect, &error),
                ControlPhase::Idle,
            )
        })?;
    let _ = tcp.set_nodelay(true);
    let mut command = Vec::with_capacity(verb.len() + 1 + path.len());
    command.extend_from_slice(verb);
    command.push(b' ');
    command.extend_from_slice(path);
    control
        .send(&command, guard, FtpStep::Preliminary)
        .await
        .map_err(|error| {
            let phase = if error.is_stop() {
                ControlPhase::TransferOpen
            } else {
                ControlPhase::Unknown
            };
            (error, phase)
        })?;
    let (handshake, network) = control.data_handshake(tcp);
    *data_network = Some(network);
    tokio::pin!(handshake);
    let mut early: Option<io::Result<TlsStream<MeteredTcp>>> = None;
    let preliminary = {
        let reply = control.read_reply(guard, FtpStep::Preliminary);
        tokio::pin!(reply);
        loop {
            tokio::select! {
                biased;
                reply = &mut reply => break reply,
                result = &mut handshake, if early.is_none() => early = Some(result),
            }
        }
    };
    let preliminary = preliminary.map_err(|error| {
        let phase = if error.is_stop() {
            ControlPhase::TransferOpen
        } else {
            ControlPhase::Unknown
        };
        (error, phase)
    })?;
    facts.preliminary = Some(preliminary.code);
    if !preliminary.is_preliminary() {
        // Dropping the handshake closes the data socket; the reply is consumed.
        return Err((
            FtpError::reply(FtpStep::Preliminary, preliminary.code),
            ControlPhase::Idle,
        ));
    }
    facts.tls_before_preliminary = early.is_some();
    let data = match early {
        Some(result) => result,
        None => guard
            .run(FtpStep::DataTls, limits.tls_timeout, &mut handshake)
            .await
            .map_err(|error| (error, ControlPhase::TransferOpen))?,
    };
    let data = data.map_err(|error| {
        (
            tls_failure(FtpStep::DataTls, &error),
            ControlPhase::AwaitingReply,
        )
    })?;
    facts.data_tls = Some(TlsFacts::of(data.get_ref().1));
    Ok(data)
}

impl ListingTransfer {
    pub(crate) fn data_bytes(&self) -> u64 {
        self.network.received()
    }

    /// Reads one bounded batch window. Stop and the Slice wall are errors,
    /// checked before lines that already arrived are parsed; how the stream
    /// ended (authenticated or not) is a window end. Every read is capped by
    /// what is left of both the window quote and the Slice's data bytes.
    pub(crate) async fn read_window(
        &mut self,
        caps: WindowCaps,
        limits: &FtpProtocolLimits,
        guard: &Guard<'_>,
    ) -> Result<Window, FtpError> {
        guard.check(FtpStep::Data)?;
        self.network.input_limit(caps.total_data_bytes);
        let started = self.splitter.bytes_read;
        let mut entries = Vec::with_capacity(caps.entries.min(limits.batch_entries));
        let mut retained = 0usize;
        if let Some(entry) = self.carry.take() {
            let size = retained_bytes(&entry);
            if size > caps.retained_bytes {
                return Err(FtpError::limit(BrowserLimitReason::ResidentCapacity));
            }
            retained += size;
            entries.push(entry);
        }
        let end = loop {
            if let Some(end) = self.parse_buffered(&mut entries, &mut retained, caps, limits)? {
                break end;
            }
            let slice_left = caps
                .total_data_bytes
                .saturating_sub(self.splitter.bytes_read);
            if slice_left == 0 {
                break WindowEnd::Limit(BrowserLimitReason::Bytes);
            }
            let window_left = caps
                .window_bytes
                .saturating_sub(self.splitter.bytes_read - started);
            if window_left == 0 {
                break WindowEnd::WindowBytes;
            }
            let quote = usize::try_from(slice_left.min(window_left)).unwrap_or(usize::MAX);
            let Some(data) = self.data.as_mut() else {
                break WindowEnd::Ended(DataEnd::Incomplete(DataEndKind::Io(
                    io::ErrorKind::NotConnected,
                )));
            };
            let read = match guard
                .run(
                    FtpStep::Data,
                    limits.data_idle_timeout,
                    self.splitter.fill(data, quote),
                )
                .await
            {
                Ok(read) => read,
                Err(error) if error.detail == FtpDetail::Timeout(FtpStep::Data) => {
                    break self.ended(DataEnd::Incomplete(DataEndKind::IdleTimeout));
                }
                Err(error) => return Err(error),
            };
            match read {
                // rustls returns Ok(0) only after close_notify.
                Ok(0) => break self.ended(DataEnd::TlsCloseNotify),
                Ok(_) => {}
                Err(error)
                    if error
                        .get_ref()
                        .is_some_and(|e| e.is::<super::network::NetworkLimit>()) =>
                {
                    break WindowEnd::Limit(BrowserLimitReason::Bytes);
                }
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                    break self.ended(DataEnd::Incomplete(DataEndKind::UnauthenticatedEof));
                }
                Err(error) => {
                    let kind = match tls_failure(FtpStep::Data, &error).detail {
                        FtpDetail::Tls(_) | FtpDetail::Certificate(_) => DataEndKind::Tls,
                        _ => DataEndKind::Io(error.kind()),
                    };
                    break self.ended(DataEnd::Incomplete(kind));
                }
            }
        };
        self.facts.data_bytes = self.splitter.bytes_read;
        Ok(Window {
            entries,
            retained,
            data_bytes: self.splitter.bytes_read - started,
            end,
        })
    }

    /// Parses complete buffered lines into `entries` until a capacity is met.
    fn parse_buffered(
        &mut self,
        entries: &mut Vec<NativeEntry>,
        retained: &mut usize,
        caps: WindowCaps,
        limits: &FtpProtocolLimits,
    ) -> Result<Option<WindowEnd>, FtpError> {
        while entries.len() < caps.entries {
            let Some(item) = self.splitter.next_item() else {
                return Ok(None);
            };
            let line = match item {
                Item::Oversized => {
                    self.counters.lines += 1;
                    self.counters.oversized_lines += 1;
                    continue;
                }
                Item::Line(line) => line,
            };
            let Parsed::Entry(entry) =
                parse_line(line, limits, self.incarnation, &mut self.counters)
            else {
                continue;
            };
            if self.counters.entries > caps.total_entries {
                return Ok(Some(WindowEnd::Limit(BrowserLimitReason::Entries)));
            }
            let size = retained_bytes(&entry);
            if *retained + size > caps.retained_bytes {
                if entries.is_empty() {
                    return Err(FtpError::limit(BrowserLimitReason::ResidentCapacity));
                }
                self.carry = Some(entry);
                return Ok(Some(WindowEnd::BatchFull));
            }
            *retained += size;
            entries.push(entry);
        }
        Ok(Some(WindowEnd::BatchFull))
    }

    fn ended(&mut self, end: DataEnd) -> WindowEnd {
        if self.splitter.residual() {
            self.counters.lines += 1;
            self.counters.unterminated_tail += 1;
        }
        self.facts.data_end = Some(end);
        WindowEnd::Ended(end)
    }

    /// After an authenticated end, answers with our own `close_notify`
    /// (vsftpd and Pure-FTPd wait for it before replying) and closes.
    pub(crate) async fn close_after_end(&mut self, limits: &FtpProtocolLimits, guard: &Guard<'_>) {
        if let Some(mut data) = self.data.take()
            && self.facts.data_end == Some(DataEnd::TlsCloseNotify)
        {
            let _ = guard
                .run(FtpStep::Data, limits.data_close_timeout, data.shutdown())
                .await;
        }
    }

    /// Cancellation: drop the data connection first, without `close_notify`,
    /// so a server blocked writing it fails before ABOR is sent. Returns the
    /// bytes read but never parsed (discarded read-ahead), reported once.
    pub(crate) fn close_data(&mut self) -> u64 {
        self.data = None;
        if std::mem::replace(&mut self.read_ahead_reported, true) {
            0
        } else {
            self.splitter.buffered() as u64
        }
    }
}

/// Replies observed while settling a cancelled transfer.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct AbortFacts {
    pub abort_sent: bool,
    /// Codes read after ABOR, before the sentinel (at most four).
    pub abort_replies: Vec<u16>,
    pub noop_sent: bool,
    /// Codes read after NOOP; the last is 200 when in step (at most four).
    pub sentinel_replies: Vec<u16>,
    pub synced: bool,
    /// Sanitized transport failures, distinguishing a closed control
    /// connection from a reply-order difference. Never server reply text.
    pub abort_failure: Option<FtpError>,
    pub sentinel_failure: Option<FtpError>,
}

const SETTLEMENT_REPLIES: usize = 4;

/// Sends ABOR (the data connection is already closed) and reads replies
/// until a 2xx or 5xx, at most four. Server orders differ: ProFTPD answers
/// 226 before the transfer's 426, Pure-FTPd the transfer's 226 before the
/// ABOR's, vsftpd 426 then 225. Only the NOOP sentinel settles them all, so
/// this returns false only when the reply stream itself failed or the
/// cleanup allowance ran out.
pub(crate) async fn send_abort(
    control: &mut ControlSession,
    guard: &Guard<'_>,
    facts: &mut AbortFacts,
    budget: &mut CleanupBudget,
) -> bool {
    if !budget.spend_call() {
        return false;
    }
    control.set_read_budget(budget.bytes);
    let answered = async {
        if let Err(error) = control.send(b"ABOR", guard, FtpStep::Abort).await {
            facts.abort_failure = Some(error);
            return false;
        }
        facts.abort_sent = true;
        for _ in 0..SETTLEMENT_REPLIES {
            match control.read_reply(guard, FtpStep::Abort).await {
                Ok(reply) => {
                    facts.abort_replies.push(reply.code);
                    if matches!(reply.class(), 2 | 5) {
                        return true;
                    }
                }
                Err(error) => {
                    facts.abort_failure = Some(error);
                    return false;
                }
            }
        }
        true
    }
    .await;
    budget.bytes = control.read_budget();
    answered
}

/// NOOP, then replies until its 200 (at most four, consuming late replies
/// first). Returns whether the reply stream is known to be in step.
pub(crate) async fn sentinel(
    control: &mut ControlSession,
    guard: &Guard<'_>,
    facts: &mut AbortFacts,
    budget: &mut CleanupBudget,
) -> bool {
    if !budget.spend_call() {
        return false;
    }
    control.set_read_budget(budget.bytes);
    let synced = async {
        if let Err(error) = control.send(b"NOOP", guard, FtpStep::Noop).await {
            facts.sentinel_failure = Some(error);
            return false;
        }
        facts.noop_sent = true;
        for _ in 0..SETTLEMENT_REPLIES {
            match control.read_reply(guard, FtpStep::Noop).await {
                Ok(reply) => {
                    facts.sentinel_replies.push(reply.code);
                    if reply.code == 200 {
                        facts.synced = true;
                        return true;
                    }
                }
                Err(error) => {
                    facts.sentinel_failure = Some(error);
                    return false;
                }
            }
        }
        false
    }
    .await;
    budget.bytes = control.read_budget();
    synced
}
