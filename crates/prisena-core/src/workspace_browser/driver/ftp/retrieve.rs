//! One finite FTPS captured copy (WP12c, ADR-0242 items 3, 4, 7, 8).
//!
//! The capture constructor consumes a permit from the installed browsing
//! Driver's Binding pool. It stays held through cleanup and, when DNS has
//! not exited, moves to the resolver's quarantine. The caller holds the
//! capture memory and concurrency reservation through that settlement.
//! Every sink write is awaited directly to completion, with no select,
//! timeout or retry: only a completed Ok write has accepted its bytes.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::client::TlsStream;

use super::control::{CleanupBudget, ControlSession, EstablishRecord};
use super::failure::{FtpDetail, FtpError, FtpStep};
use super::limits::{FtpProtocolLimits, capture_ciphertext_limit};
use super::mlsd::{parse_modify, parse_u64};
use super::network::{MeteredTcp, Network, NetworkLimit};
use super::operation::{Resolver, ResolverQuarantine};
use super::reply::Reply;
use super::stop::Guard;
use super::transfer::{
    AbortFacts, ControlPhase, DataCommand, TransferFacts, after_control_error, open_data,
    send_abort, sentinel,
};
use super::{
    FtpCredentialSource, FtpCredentials, FtpDriver, FtpOperationPermit, FtpReservation, FtpStop,
    PassivePolicy, Shared, tls, validate_locator,
};
use crate::captured_copy::{
    CaptureAdmission, CaptureAuthority, CaptureCheck, CaptureChecks, CaptureCounters,
    CaptureDetail, CaptureEnd, CaptureFailure, CaptureFailureCode as Code, CaptureObservation,
    CaptureOperation, CaptureProtocol, CaptureRequest, CaptureSettlement, CaptureSink,
    CaptureTransferred, CaptureTransport, ObservedKind, ObservedSize, ObservedUnique,
    RequestRefusal, SizeBasis,
};
use crate::workspace_browser::contract::{CleanupAction, CleanupTicket, Tick, WorkCost};

struct CaptureStart {
    permit: FtpOperationPermit,
    /// A container-test timing gate after all writes and completion, before
    /// the final observations. Its worker runs outside the progress callback.
    #[cfg(test)]
    final_observation: Option<tokio::sync::oneshot::Receiver<()>>,
}

/// Test/harness-only cleanup evidence. It contains no endpoint, pin,
/// credential, source identity, reply text or copy location.
#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub(super) struct CaptureCleanupFacts {
    pub phase: Option<ControlPhase>,
    pub data_closed_before_control: bool,
    pub abort_attempted: bool,
    pub abort_answered: bool,
    pub abort: AbortFacts,
    pub sentinel_attempted: bool,
    pub quit_attempted: bool,
    pub quit_reply: Option<u16>,
    pub control_retired: bool,
    pub refused_actions: Vec<CleanupAction>,
    pub control_received_bytes: u64,
    pub control_sent_bytes: u64,
}

/// A one-shot capture adapter over the installed browsing Driver. Its
/// constructor cannot omit the Binding permit, and prepare consumes it
/// exactly once; no capture operation acquires a permit of its own.
pub(crate) struct FtpCaptureTransport<C> {
    driver: Arc<FtpDriver<C>>,
    start: Mutex<Option<CaptureStart>>,
    #[cfg(test)]
    cleanup: Arc<Mutex<CaptureCleanupFacts>>,
}

impl<C: FtpCredentialSource> FtpCaptureTransport<C> {
    pub(crate) fn new(
        driver: Arc<FtpDriver<C>>,
        permit: FtpOperationPermit,
    ) -> Result<Self, CaptureFailure> {
        if !Arc::ptr_eq(&driver.shared.permits, &permit.source) {
            return Err(CaptureFailure::request(
                Code::ConnectionChanged,
                RequestRefusal::Mismatch,
            ));
        }
        Ok(Self {
            driver,
            #[cfg(test)]
            cleanup: Arc::default(),
            start: Mutex::new(Some(CaptureStart {
                permit,
                #[cfg(test)]
                final_observation: None,
            })),
        })
    }

    #[cfg(test)]
    pub(super) fn cleanup_diagnostics(&self) -> Arc<Mutex<CaptureCleanupFacts>> {
        Arc::clone(&self.cleanup)
    }

    #[cfg(test)]
    pub(super) fn with_final_observation_gate(
        mut self,
        gate: tokio::sync::oneshot::Receiver<()>,
    ) -> Self {
        if let Some(start) = self
            .start
            .get_mut()
            .unwrap_or_else(|p| p.into_inner())
            .as_mut()
        {
            start.final_observation = Some(gate);
        }
        self
    }
}

impl<C: FtpCredentialSource> FtpDriver<C> {
    /// A capture retains the original Binding, TLS policy and permit pool,
    /// while its registry source is independent of Browser view lifetime.
    pub(crate) fn capture_driver(&self, source: impl FnOnce(&C) -> C) -> Self {
        Self {
            shared: self.shared.clone(),
            credentials: source(&self.credentials),
        }
    }

    /// Caller-owned reservation from the same pool NamespaceDriver uses.
    /// The stop and reservation deadline also bound queueing; no credential
    /// acquisition or connection attempt is made while waiting.
    pub(crate) async fn acquire_operation_permit(
        &self,
        stop: &FtpStop,
        deadline: Tick,
    ) -> Result<FtpOperationPermit, CaptureFailure> {
        let source = Arc::clone(&self.shared.permits);
        let permit = Guard::operation(stop, &*self.shared.clock, deadline)
            .run(
                FtpStep::Reservation,
                Duration::MAX,
                Arc::clone(&source).acquire_owned(),
            )
            .await
            .map_err(|error| mapped(error, "ftps.permit"))?
            .map_err(|_| CaptureFailure::transport(Code::Busy, "ftps.permit", None))?;
        Ok(FtpOperationPermit {
            source,
            reservation: FtpReservation { _permit: permit },
        })
    }
}

fn protocol(step: &'static str) -> CaptureFailure {
    CaptureFailure::transport(Code::Protocol, step, None)
}

fn mapped(error: FtpError, step: &'static str) -> CaptureFailure {
    match error.detail {
        FtpDetail::Stopped(reason) => CaptureFailure::stopped(reason),
        // These replies reject the protocol/profile, not the local path's
        // representation. Preserve 550's ambiguous missing/denied meaning
        // and 530's authenticated access denial from the a0 code set.
        FtpDetail::Reply {
            step: FtpStep::Epsv,
            code: code @ 500..=599,
        }
        | FtpDetail::Reply {
            step: FtpStep::Preliminary,
            code: code @ (500..=529 | 531..=549 | 551..=599),
        } => CaptureFailure::transport(Code::Protocol, step, Some(u32::from(code))),
        FtpDetail::Reply { code, .. } => CaptureFailure::transport(
            CaptureFailure::from_browser(&error.browser_failure(), step).code(),
            step,
            Some(u32::from(code)),
        ),
        FtpDetail::Io { kind, .. } => CaptureFailure::io(Code::EndpointUnavailable, step, kind),
        _ => CaptureFailure::from_browser(&error.browser_failure(), step),
    }
}

impl<C: FtpCredentialSource + 'static> CaptureTransport for FtpCaptureTransport<C> {
    type Stop = FtpStop;
    type Capture = FtpCapture;

    fn protocol(&self) -> CaptureProtocol {
        CaptureProtocol::Ftps
    }

    fn new_stop_handle(&self, capture: crate::workspace_browser::contract::OperationId) -> FtpStop {
        FtpStop::new(capture)
    }

    async fn prepare(
        &self,
        request: CaptureRequest,
        stop: FtpStop,
        authority: Arc<CaptureAuthority>,
    ) -> Result<FtpCapture, CaptureFailure> {
        let start = self
            .start
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
            .ok_or_else(|| protocol("ftps.captureConsumed"))?;
        let driver = &self.driver;
        let limits = driver.shared.limits.clone().for_mlst_probe();
        if request.protocol() != CaptureProtocol::Ftps
            || request.binding() != &driver.shared.binding
            || stop.operation() != request.id()
            || authority.capture() != request.id()
            || authority.protocol() != request.protocol()
            || authority.limits() != request.limits()
        {
            return Err(CaptureFailure::request(
                Code::ConnectionChanged,
                RequestRefusal::Mismatch,
            ));
        }
        // A capture never makes first contact or reads a secret without a
        // confirmed leaf pin. The credential source rechecks the original
        // Binding and registry pin exactly as on the browsing path.
        if driver.shared.unpinned || driver.shared.leaf.is_none() {
            return Err(CaptureFailure::request(
                Code::TrustChanged,
                RequestRefusal::Unpinned,
            ));
        }
        validate_locator(request.target().locator(), &limits)
            .map_err(|failure| CaptureFailure::from_browser(&failure, "ftps.path"))?;
        let capture_limits = request.limits();
        // Narrow the Driver buffer to the kernel's single-write allowance.
        // A whole read fits one awaited sink write, even for small policies.
        // The bounded control reply and MLST parse remain paid beside it.
        let memory = limits
            .fixed_buffer_bytes()
            .saturating_sub(limits.data_buffer_bytes as u64)
            .saturating_add((limits.data_buffer_bytes as u64).min(capture_limits.max_write_bytes))
            .saturating_add(limits.reply_total_bytes as u64)
            .saturating_add(limits.mlsd_line_bytes as u64);
        if capture_limits.transport_memory_bytes() < memory {
            return Err(CaptureFailure::request(
                Code::Protocol,
                RequestRefusal::Limits,
            ));
        }
        let guard = Guard::operation(&stop, authority.clock(), authority.deadline());
        guard
            .check(FtpStep::Credential)
            .map_err(|error| mapped(error, "ftps.acquire"))?;
        // Acquisition may own blocking work. Never drop it on stop/wall:
        // prepare returns only once its work has really exited.
        let credentials = driver
            .credentials
            .acquire(request.binding())
            .await
            .map_err(|failure| CaptureFailure::from_browser(&failure, "ftps.acquire"))?;
        guard
            .check(FtpStep::Credential)
            .map_err(|error| mapped(error, "ftps.acquire"))?;
        if !credentials.representable() {
            return Err(CaptureFailure::transport(
                Code::Unauthorized,
                "ftps.acquire",
                None,
            ));
        }
        Ok(FtpCapture {
            shared: Arc::clone(&driver.shared),
            request,
            authority,
            stop,
            limits,
            credentials: Some(credentials),
            permit: Some(start.permit),
            #[cfg(test)]
            cleanup: Arc::clone(&self.cleanup),
            #[cfg(test)]
            final_observation: start.final_observation,
            resolver: None,
            control: None,
            data: None,
            data_network: None,
            phase: ControlPhase::Idle,
            cost: WorkCost::default(),
        })
    }
}

/// Per-capture resources. No Debug: the credential owner, peer and remote
/// object identity cannot enter diagnostics.
pub(crate) struct FtpCapture {
    shared: Arc<Shared>,
    request: CaptureRequest,
    authority: Arc<CaptureAuthority>,
    stop: FtpStop,
    limits: FtpProtocolLimits,
    credentials: Option<FtpCredentials>,
    permit: Option<FtpOperationPermit>,
    #[cfg(test)]
    cleanup: Arc<Mutex<CaptureCleanupFacts>>,
    #[cfg(test)]
    final_observation: Option<tokio::sync::oneshot::Receiver<()>>,
    resolver: Option<Resolver>,
    control: Option<ControlSession>,
    data: Option<TlsStream<MeteredTcp>>,
    data_network: Option<Network>,
    phase: ControlPhase,
    cost: WorkCost,
}

impl FtpCapture {
    #[cfg(test)]
    fn record_cleanup(&self, update: impl FnOnce(&mut CaptureCleanupFacts)) {
        update(&mut self.cleanup.lock().unwrap_or_else(|p| p.into_inner()));
    }

    async fn connect(&mut self) -> Result<(), CaptureFailure> {
        let authority = Arc::clone(&self.authority);
        let stop = self.stop.clone();
        let guard = Guard::connection(
            &stop,
            authority.clock(),
            authority.deadline(),
            self.request.limits().connect,
        );
        guard
            .check(FtpStep::Connect)
            .map_err(|error| mapped(error, "ftps.connect"))?;
        authority.admit_connection_attempt()?;
        let endpoint = &self.shared.endpoint;
        let addresses = if let Ok(ip) = endpoint.host.parse::<IpAddr>() {
            vec![SocketAddr::new(ip, endpoint.port)]
        } else {
            let resolver =
                Resolver::spawn(self.shared.resolve, endpoint.host.clone(), endpoint.port);
            let task = &mut self.resolver.insert(resolver).task;
            let joined = guard
                .run(FtpStep::Resolve, self.limits.connect_timeout, task)
                .await
                .map_err(|error| mapped(error, "ftps.resolve"))?;
            self.resolver = None;
            joined
                .map_err(|_| {
                    CaptureFailure::io(
                        Code::EndpointUnavailable,
                        "ftps.resolve",
                        io::ErrorKind::Interrupted,
                    )
                })?
                .map_err(|error| {
                    CaptureFailure::io(Code::EndpointUnavailable, "ftps.resolve", error.kind())
                })?
        };
        if addresses.is_empty() {
            return Err(CaptureFailure::io(
                Code::EndpointUnavailable,
                "ftps.resolve",
                io::ErrorKind::NotFound,
            ));
        }
        let config = tls::operation_config(
            &self.shared.base_tls,
            self.shared.tls_profile,
            self.shared.leaf.as_ref(),
        );
        let mut record = EstablishRecord::default();
        let result = ControlSession::establish(
            endpoint,
            &addresses,
            config,
            self.credentials.take(),
            &self.limits,
            self.request.limits().handshake_input_bytes,
            &guard,
            &mut record,
        )
        .await;
        self.cost.authentications = u64::from(record.user_sent);
        self.cost.physical_attempts = u64::from(record.connected);
        self.cost.logical_requests += record.commands;
        self.cost.source_bytes += record.source_bytes;
        let mut control = result.map_err(|error| mapped(error, "ftps.connect"))?;
        // Each reply has its own structural total/line bound. The socket
        // allowance is reset before each command, not renewed across a
        // variable-length loop: this operation has a fixed command graph.
        control.set_read_budget(self.limits.reply_total_bytes as u64);
        self.control = Some(control);
        Ok(())
    }

    fn command_start(&mut self) -> Result<(), CaptureFailure> {
        let guard = Guard::operation(
            &self.stop,
            self.authority.clock(),
            self.authority.deadline(),
        );
        guard
            .check(FtpStep::Mlst)
            .map_err(|error| mapped(error, "ftps.command"))?;
        self.phase = ControlPhase::AwaitingReply;
        self.control
            .as_mut()
            .ok_or_else(|| protocol("ftps.control"))?
            .set_read_budget(self.limits.reply_total_bytes as u64);
        Ok(())
    }

    fn command_result<T>(
        &mut self,
        result: Result<T, FtpError>,
        step: &'static str,
    ) -> Result<T, CaptureFailure> {
        match result {
            Ok(value) => {
                self.phase = ControlPhase::Idle;
                Ok(value)
            }
            Err(error) => {
                self.phase = after_control_error(&error, ControlPhase::AwaitingReply);
                Err(mapped(error, step))
            }
        }
    }

    async fn observe(
        &mut self,
        size_offered: bool,
        after: bool,
    ) -> Result<(CaptureObservation, Option<ObservedSize>), CaptureFailure> {
        self.command_start()?;
        let guard = Guard::operation(
            &self.stop,
            self.authority.clock(),
            self.authority.deadline(),
        );
        let control = self
            .control
            .as_mut()
            .ok_or_else(|| protocol("ftps.control"))?;
        let result = control.mlst(self.request.target().locator(), &guard).await;
        let reply = self.command_result(result, "ftps.mlst")?;
        if reply.code != 250 {
            return Err(observation_reply(FtpStep::Mlst, reply.code, after));
        }
        let mut observed = observation(&reply.text, &self.limits)?;
        // MLST itself must offer all required facts, even when SIZE will
        // give the exact binary length. Refuse before EPSV/RETR.
        if !after {
            observed.admissible(self.request.limits().max_bytes)?;
        }
        let mlst_size = observed.size;
        if size_offered {
            self.command_start()?;
            let guard = Guard::operation(
                &self.stop,
                self.authority.clock(),
                self.authority.deadline(),
            );
            let result = self
                .control
                .as_mut()
                .ok_or_else(|| protocol("ftps.control"))?
                .size(self.request.target().locator(), &guard)
                .await;
            let reply = self.command_result(result, "ftps.size")?;
            if reply.code != 213 {
                return Err(observation_reply(FtpStep::Size, reply.code, after));
            }
            let size = size_reply(&reply)?;
            // Under TYPE I the MLST size fact can still be approximate;
            // retain/compare it separately below, alongside exact SIZE.
            observed.size = Some(ObservedSize {
                bytes: size,
                basis: SizeBasis::Exact,
            });
        }
        Ok((observed, mlst_size))
    }

    async fn transfer(
        &mut self,
        mut admission: CaptureAdmission,
    ) -> Result<CaptureTransferred, CaptureFailure> {
        self.connect().await?;
        self.command_start()?;
        let guard = Guard::operation(
            &self.stop,
            self.authority.clock(),
            self.authority.deadline(),
        );
        let result = self
            .control
            .as_mut()
            .ok_or_else(|| protocol("ftps.control"))?
            .feat(&guard)
            .await;
        let feat = self.command_result(result, "ftps.feat")?;
        if feat.implemented && !feat.mlst {
            return Err(CaptureFailure::transport(
                Code::Protocol,
                "ftps.mlstUnavailable",
                None,
            ));
        }
        self.command_start()?;
        let guard = Guard::operation(
            &self.stop,
            self.authority.clock(),
            self.authority.deadline(),
        );
        let result = self
            .control
            .as_mut()
            .ok_or_else(|| protocol("ftps.control"))?
            .binary_type(&guard)
            .await;
        let reply = self.command_result(result, "ftps.type")?;
        if reply.code != 200 {
            return Err(mapped(
                FtpError::reply(FtpStep::Type, reply.code),
                "ftps.type",
            ));
        }
        let (before, before_mlst_size) = self.observe(feat.size, false).await?;
        admission.check(&before)?;
        let mut sink = admission.admit(&before)?;
        let authority = Arc::clone(&self.authority);
        let stop = self.stop.clone();
        let guard = Guard::operation(&stop, authority.clock(), authority.deadline());
        guard
            .check(FtpStep::DataConnect)
            .map_err(|error| mapped(error, "ftps.data"))?;
        authority.admit_data_connection()?;
        let mut facts = TransferFacts::default();
        // EPSV and RETR are the only two transfer commands. No REST, PASV
        // fallback, restart or second data connection exists on this path.
        let control = self
            .control
            .as_mut()
            .ok_or_else(|| protocol("ftps.control"))?;
        control.set_read_budget(self.limits.reply_total_bytes as u64);
        let result = open_data(
            control,
            DataCommand {
                verb: b"RETR",
                path: self.request.target().locator(),
                passive: PassivePolicy::EpsvOnly,
            },
            &self.limits,
            &guard,
            &mut facts,
            &mut self.data_network,
        )
        .await;
        self.cost.physical_attempts += u64::from(self.data_network.is_some());
        let data = match result {
            Ok(data) => data,
            Err((error, phase)) => {
                self.phase = if facts
                    .preliminary
                    .is_some_and(|code| matches!(code, 125 | 150))
                {
                    ControlPhase::TransferOpen
                } else {
                    phase
                };
                return Err(mapped(error, "ftps.data"));
            }
        };
        self.phase = ControlPhase::TransferOpen;
        let resumed = control.resumed_data(&data);
        self.data = Some(data);
        if !resumed {
            return Err(CaptureFailure::transport(
                Code::TlsNotQualified,
                "ftps.dataResumption",
                None,
            ));
        }
        self.read(&mut sink).await?;
        let control = self
            .control
            .as_mut()
            .ok_or_else(|| protocol("ftps.control"))?;
        control.set_read_budget(self.limits.reply_total_bytes as u64);
        let completion = control
            .read_reply(&guard, FtpStep::Completion)
            .await
            .map_err(|error| mapped(error, "ftps.completion"))?;
        if !matches!(completion.code, 226 | 250) {
            return Err(CaptureFailure::transport(
                Code::Incomplete,
                "ftps.completion",
                Some(u32::from(completion.code)),
            ));
        }
        self.phase = ControlPhase::Idle;
        #[cfg(test)]
        if let Some(gate) = self.final_observation.take() {
            guard
                .run(FtpStep::Mlst, Duration::MAX, gate)
                .await
                .map_err(|error| mapped(error, "ftps.fixtureGate"))?
                .map_err(|_| protocol("ftps.fixtureGate"))?;
        }
        let (after, after_mlst_size) = self.observe(feat.size, true).await?;
        if before_mlst_size != after_mlst_size {
            return Err(CaptureFailure::new(
                Code::SourceChanged,
                CaptureDetail::Changed(crate::captured_copy::ObservedField::Size),
            ));
        }
        if let Some(field) = before.first_difference(&after) {
            return Err(CaptureFailure::new(
                Code::SourceChanged,
                CaptureDetail::Changed(field),
            ));
        }
        Ok(CaptureTransferred {
            sink,
            after,
            checks: CaptureChecks::default()
                .with(CaptureCheck::BinaryType)
                .with(CaptureCheck::NameBefore)
                .with(CaptureCheck::SizeWhenOffered)
                .with(CaptureCheck::PinnedDataChannel)
                .with(CaptureCheck::AuthenticatedStreamEnd)
                .with(CaptureCheck::NameAfter),
            counters: CaptureCounters {
                requests: self.cost.logical_requests
                    + self.control.as_ref().map_or(0, ControlSession::commands),
                short_reads: 0,
            },
        })
    }

    async fn read(&mut self, sink: &mut CaptureSink) -> Result<(), CaptureFailure> {
        let authority = Arc::clone(&self.authority);
        let stop = self.stop.clone();
        let guard = Guard::operation(&stop, authority.clock(), authority.deadline());
        let read_bytes = self
            .limits
            .data_buffer_bytes
            .min(usize::try_from(sink.max_write_bytes()).unwrap_or(usize::MAX));
        let mut buffer = vec![0; read_bytes];
        let data = self.data.as_mut().ok_or_else(|| protocol("ftps.data"))?;
        let network = &data.get_ref().0.network;
        // Start at actual handshake input; its bytes never consume the
        // body's D8 allowance (limits::CIPHERTEXT_ALLOWANCE_FACTOR).
        network.input_limit(capture_ciphertext_limit(
            network.received(),
            sink.limit(),
            self.request.limits().handshake_input_bytes,
        ));
        loop {
            let room = sink.limit().saturating_sub(sink.contiguous());
            // One look-ahead byte detects growth at the end (also for a
            // zero-length file). Never deliver it to the sink.
            let take = buffer
                .len()
                .min(usize::try_from(room.saturating_add(1)).unwrap_or(usize::MAX));
            let count = guard
                .run(
                    FtpStep::Data,
                    self.limits.data_idle_timeout,
                    data.read(&mut buffer[..take]),
                )
                .await
                .map_err(|error| mapped(error, "ftps.read"))?
                .map_err(|error| {
                    if error
                        .get_ref()
                        .is_some_and(|inner| inner.is::<NetworkLimit>())
                    {
                        CaptureFailure::transport(Code::Protocol, "ftps.cipherBudget", None)
                    } else {
                        CaptureFailure::io(Code::Incomplete, "ftps.read", error.kind())
                    }
                })?;
            self.cost.decoded_bytes += count as u64;
            if count == 0 {
                // tokio-rustls returns Ok(0) only after close_notify;
                // a TCP FIN without it is UnexpectedEof, handled above.
                if matches!(sink.expectation(), crate::captured_copy::LengthExpectation::Exact(length) if sink.contiguous() != length)
                {
                    return Err(CaptureFailure::transport(
                        Code::SourceChanged,
                        "ftps.shortRead",
                        None,
                    ));
                }
                // Pure-FTPd waits for our close_notify before 226. This
                // precedes the final control reply, as on the MLSD path.
                let _ = guard
                    .run(
                        FtpStep::Data,
                        self.limits.data_close_timeout,
                        data.shutdown(),
                    )
                    .await;
                self.data = None;
                return Ok(());
            }
            if count as u64 > room {
                let code = if matches!(
                    sink.expectation(),
                    crate::captured_copy::LengthExpectation::Exact(_)
                ) {
                    Code::SourceChanged
                } else {
                    Code::TooLarge
                };
                return Err(CaptureFailure::transport(code, "ftps.length", None));
            }
            // No guard/select here. Dropping an unfinished write poisons
            // the copy store; a stop is checked by the sink and next read.
            sink.write_at(sink.contiguous(), &buffer[..count]).await?;
        }
    }

    fn completed_cleanup(&mut self, ticket: CleanupTicket, calls: u64, bytes: u64) {
        let cost = WorkCost {
            cleanup_calls: calls,
            cleanup_bytes: bytes,
            ..WorkCost::default()
        };
        self.cost.cleanup_calls += calls;
        self.cost.cleanup_bytes += bytes;
        let _ = self.authority.complete_cleanup(ticket, cost);
    }

    async fn cleanup_control(&mut self, mut control: ControlSession) {
        self.cost.logical_requests += control.commands();
        self.cost.source_bytes += control.take_source_bytes();
        control.begin_cleanup();
        #[cfg(test)]
        let (meter, received_before, total_before) = {
            let meter = control.network_meter();
            let received = meter.received();
            let total = meter.total();
            (meter, received, total)
        };
        let authority = Arc::clone(&self.authority);
        let mut abort = AbortFacts::default();
        let mut synced = self.phase == ControlPhase::Idle;
        if self.phase == ControlPhase::TransferOpen
            && let Ok(ticket) = authority.admit_cleanup(CleanupAction::AbortOwnedTransfer)
        {
            #[cfg(test)]
            self.record_cleanup(|facts| facts.abort_attempted = true);
            let guard = Guard::cleanup(authority.clock(), ticket.allowance.deadline);
            let mut budget = CleanupBudget {
                calls: ticket.allowance.calls,
                bytes: ticket.allowance.bytes,
            };
            let calls = budget.calls;
            synced = send_abort(&mut control, &guard, &mut abort, &mut budget).await;
            #[cfg(test)]
            self.record_cleanup(|facts| facts.abort_answered = synced);
            self.completed_cleanup(ticket, calls - budget.calls, control.take_source_bytes());
        }
        #[cfg(test)]
        if self.phase == ControlPhase::TransferOpen {
            self.record_cleanup(|facts| {
                if !facts.abort_attempted {
                    facts
                        .refused_actions
                        .push(CleanupAction::AbortOwnedTransfer);
                }
            });
        }
        if (self.phase == ControlPhase::TransferOpen && synced)
            || self.phase == ControlPhase::AwaitingReply
        {
            synced = false;
            if let Ok(ticket) = authority.admit_cleanup(CleanupAction::ConsumeFinalControlReply) {
                #[cfg(test)]
                self.record_cleanup(|facts| facts.sentinel_attempted = true);
                let guard = Guard::cleanup(authority.clock(), ticket.allowance.deadline);
                let mut budget = CleanupBudget {
                    calls: ticket.allowance.calls,
                    bytes: ticket.allowance.bytes,
                };
                let calls = budget.calls;
                synced = sentinel(&mut control, &guard, &mut abort, &mut budget).await;
                self.completed_cleanup(ticket, calls - budget.calls, control.take_source_bytes());
            } else {
                #[cfg(test)]
                self.record_cleanup(|facts| {
                    facts
                        .refused_actions
                        .push(CleanupAction::ConsumeFinalControlReply)
                });
            }
        }
        #[cfg(test)]
        self.record_cleanup(|facts| facts.abort = abort);
        if synced {
            if let Ok(ticket) = authority.admit_cleanup(CleanupAction::CloseOwnedChannel) {
                #[cfg(test)]
                self.record_cleanup(|facts| facts.quit_attempted = true);
                let guard = Guard::cleanup(authority.clock(), ticket.allowance.deadline);
                let mut budget = CleanupBudget {
                    calls: ticket.allowance.calls,
                    bytes: ticket.allowance.bytes,
                };
                let calls = budget.calls;
                let (_code, bytes) = control.quit(&guard, &mut budget).await;
                #[cfg(test)]
                self.record_cleanup(|facts| facts.quit_reply = _code);
                self.completed_cleanup(ticket, calls - budget.calls, bytes);
            } else {
                #[cfg(test)]
                self.record_cleanup(|facts| {
                    facts.refused_actions.push(CleanupAction::CloseOwnedChannel)
                });
                drop(control);
            }
        } else {
            drop(control);
        }
        #[cfg(test)]
        self.record_cleanup(|facts| {
            facts.control_retired = true;
            facts.control_received_bytes = meter.received().saturating_sub(received_before);
            facts.control_sent_bytes = meter
                .total()
                .saturating_sub(total_before)
                .saturating_sub(facts.control_received_bytes);
        });
        // Unknown reply state, exhausted allowance/deadline: local retirement.
    }
}

impl CaptureOperation for FtpCapture {
    async fn run(
        &mut self,
        admission: CaptureAdmission,
    ) -> Result<CaptureTransferred, CaptureFailure> {
        let result = self.transfer(admission).await;
        if result.is_err() {
            drop(self.data.take());
        }
        result
    }

    async fn finish(mut self, _end: CaptureEnd) -> CaptureSettlement {
        // Local close precedes every cleanup command, with no TLS shutdown
        // on an aborted data stream. It needs no network cleanup allowance.
        drop(self.data.take());
        #[cfg(test)]
        self.record_cleanup(|facts| {
            facts.phase = Some(self.phase);
            facts.data_closed_before_control = self.data.is_none();
        });
        if let Some(network) = self.data_network.take() {
            self.cost.source_bytes += network.received();
        }
        drop(self.credentials.take());
        if let Some(control) = self.control.take() {
            self.cleanup_control(control).await;
        }
        if let Some(mut resolver) = self.resolver.take() {
            let mut joined = resolver.task.is_finished();
            if !joined
                && let Ok(ticket) = self.authority.admit_cleanup(CleanupAction::JoinOwnedTask)
            {
                let guard = Guard::cleanup(self.authority.clock(), ticket.allowance.deadline);
                joined = guard
                    .run(FtpStep::Resolve, Duration::MAX, &mut resolver.task)
                    .await
                    .is_ok();
                self.completed_cleanup(ticket, 0, 0);
            }
            if !joined {
                if let Some(permit) = self.permit.take() {
                    drop(resolver.hand_over(Box::new(permit)));
                }
                return CaptureSettlement::quarantined(
                    Box::new(ResolverQuarantine(resolver)),
                    self.cost,
                );
            }
        }
        CaptureSettlement::released(self.cost)
    }
}

fn observation_reply(step: FtpStep, code: u16, after: bool) -> CaptureFailure {
    let failure = mapped(FtpError::reply(step, code), "ftps.observe");
    if after
        && matches!(
            failure.code(),
            Code::SourceUnavailable | Code::SourceAccessDenied
        )
    {
        CaptureFailure::transport(
            Code::SourceChanged,
            "ftps.observeAfter",
            Some(u32::from(code)),
        )
    } else {
        failure
    }
}

fn size_reply(reply: &Reply) -> Result<u64, CaptureFailure> {
    if reply.text.contains(&b'\n') {
        return Err(protocol("ftps.size"));
    }
    reply
        .text
        .get(4..)
        .and_then(parse_u64)
        .ok_or_else(|| protocol("ftps.size"))
}

/// MLST has one fact line, not a listing. Reject duplicate facts/lines and
/// malformed values; hash the entire bounded unique (even empty or longer
/// than the listing identity ceiling) instead of silently dropping it.
fn observation(
    text: &[u8],
    limits: &FtpProtocolLimits,
) -> Result<CaptureObservation, CaptureFailure> {
    let mut lines = text
        .split(|byte| *byte == b'\n')
        .skip(1)
        .filter_map(|line| line.strip_prefix(b" "));
    let line = lines.next().ok_or_else(|| protocol("ftps.mlst"))?;
    if lines.next().is_some() || line.len() > limits.mlsd_line_bytes {
        return Err(protocol("ftps.mlst"));
    }
    let separator = line
        .iter()
        .position(|byte| *byte == b' ')
        .filter(|index| *index + 1 < line.len())
        .ok_or_else(|| protocol("ftps.mlst"))?;
    let facts = &line[..separator];
    let facts = facts
        .strip_suffix(b";")
        .ok_or_else(|| protocol("ftps.mlst"))?;
    let mut out = CaptureObservation {
        kind: ObservedKind::Unknown,
        size: None,
        modified: None,
        unique: None,
    };
    let mut seen = Vec::<&[u8]>::new();
    for fact in facts.split(|byte| *byte == b';') {
        if seen.len() >= limits.mlsd_facts {
            return Err(protocol("ftps.mlst"));
        }
        let equals = fact
            .iter()
            .position(|byte| *byte == b'=')
            .ok_or_else(|| protocol("ftps.mlst"))?;
        let (key, value) = (&fact[..equals], &fact[equals + 1..]);
        if key.is_empty()
            || !key
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
            || seen.iter().any(|seen| seen.eq_ignore_ascii_case(key))
        {
            return Err(protocol("ftps.mlst"));
        }
        seen.push(key);
        if key.eq_ignore_ascii_case(b"type") {
            out.kind = if value.eq_ignore_ascii_case(b"file") {
                ObservedKind::RegularFile
            } else if value.eq_ignore_ascii_case(b"dir")
                || value.eq_ignore_ascii_case(b"cdir")
                || value.eq_ignore_ascii_case(b"pdir")
            {
                ObservedKind::Directory
            } else if value
                .get(..b"os.unix=slink".len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"os.unix=slink"))
                || value.eq_ignore_ascii_case(b"os.unix=symlink")
            {
                ObservedKind::Symlink
            } else {
                ObservedKind::Other
            };
        } else if key.eq_ignore_ascii_case(b"size") {
            out.size = Some(ObservedSize {
                bytes: parse_u64(value).ok_or_else(|| protocol("ftps.mlstSize"))?,
                basis: SizeBasis::Approximate,
            });
        } else if key.eq_ignore_ascii_case(b"modify") {
            out.modified = Some(parse_modify(value).ok_or_else(|| protocol("ftps.mlstModify"))?);
        } else if key.eq_ignore_ascii_case(b"unique") {
            out.unique = Some(ObservedUnique::new(value));
        }
    }
    Ok(out)
}
