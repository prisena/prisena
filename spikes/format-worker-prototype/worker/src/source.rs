use std::fs::File;
use std::io::Read;
use std::ops::Range;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use format_worker_protocol::{
    ExperimentLimits, HostMessage, MAX_RANGE, Reads, Result, Revision, WorkerMessage, read_bound,
    receive, revision, send,
};
use prisena_parquet::{ParquetCaptureControl, ParquetRandomAccess, ParquetRangeFuture};
use serde_json::{Value, json};

use crate::broker::{BrokerChannel, rejected};
use crate::cancellation::{Cancellation, Guard};
use crate::open_runner::OpenContext;

#[derive(Clone)]
pub enum InputSource {
    File(Source),
    Table(crate::table_operator::TableSource),
}
impl From<Source> for InputSource {
    fn from(source: Source) -> Self {
        Self::File(source)
    }
}
impl InputSource {
    pub fn reads(&self) -> Result<Reads> {
        match self {
            Self::File(s) => s.reads(),
            Self::Table(s) => s.reads(),
        }
    }
    pub fn for_query(&self, cancellation: Cancellation, hold: Option<u64>) -> Result<Self> {
        Ok(match self {
            Self::File(s) => Self::File(s.for_query(cancellation, hold)),
            Self::Table(s) => Self::Table(s.for_query(cancellation, hold)?),
        })
    }
}

enum Transport {
    Descriptor(File),
    Proxy(BrokerChannel),
    ObjectProxy {
        channel: Arc<Mutex<BrokerChannel>>,
        object_id: String,
    },
}
/// One table owns this ledger; constructing another object cannot reset its budget.
#[derive(Clone, Default)]
pub struct ReadLedger {
    accounting: Arc<Mutex<Accounting>>,
    range_owner: Arc<Mutex<()>>,
}
impl ReadLedger {
    pub fn retained_allocation_bytes(&self) -> Result<u64> {
        let a = self
            .accounting
            .lock()
            .map_err(|_| "source accounting poisoned")?;
        let guards = a
            .open_guards
            .capacity()
            .checked_mul(std::mem::size_of::<Guard>())
            .ok_or("read guard capacity overflow")? as u64;
        arc_allocation_bytes::<Mutex<Accounting>>()
            .checked_add(arc_allocation_bytes::<Mutex<()>>())
            .and_then(|n| n.checked_add(guards))
            .ok_or_else(|| "source ledger retained overflow".into())
    }
    pub fn reads(&self) -> Result<Reads> {
        Ok(self
            .accounting
            .lock()
            .map_err(|_| "source accounting poisoned")?
            .reads)
    }
    pub fn local_io(&self) -> Result<Value> {
        let a = self
            .accounting
            .lock()
            .map_err(|_| "source accounting poisoned")?;
        Ok(
            json!({"readCalls":a.local_read_calls,"requestedBytes":a.local_requested_bytes,"deliveredBytes":a.local_delivered_bytes,"shortOrZeroCalls":a.local_short_calls,"rangeBytesDiscardedAfterCancellation":a.canceled_range_bytes,"admittedSourceAttempts":a.attempted_calls,"failedRangeAttempts":a.range_failed_calls}),
        )
    }
}
/// Strong/weak counters, payload and conservative maximum alignment padding.
/// Each shared allocation is charged once by its one published source owner.
pub fn arc_allocation_bytes<T>() -> u64 {
    (2 * std::mem::size_of::<usize>() + std::mem::size_of::<T>() + std::mem::align_of::<T>() - 1)
        as u64
}
#[derive(Default)]
struct Accounting {
    reads: Reads,
    attempted_calls: u64,
    range_failed_calls: u64,
    local_requested_bytes: u64,
    local_read_calls: u64,
    local_delivered_bytes: u64,
    local_short_calls: u64,
    local_reserved: u64,
    pending_calls: u64,
    open_guards: Vec<Guard>,
    canceled_range_bytes: u64,
}
struct RangeReservation {
    accounting: Arc<Mutex<Accounting>>,
    length: u64,
    completed: bool,
}
impl RangeReservation {
    fn admit(source: &Source, length: u64) -> Result<Self> {
        let mut a = source
            .accounting
            .lock()
            .map_err(|_| "source accounting poisoned")?;
        if a.attempted_calls >= source.limits.max_read_calls
            || a.reads
                .bytes
                .saturating_add(a.local_reserved)
                .saturating_add(length)
                > source.limits.max_read_bytes
        {
            return Err("shared source read budget exceeded".into());
        }
        a.local_reserved += length;
        a.pending_calls += 1;
        a.attempted_calls += 1;
        Ok(Self {
            accounting: source.accounting.clone(),
            length,
            completed: false,
        })
    }
    fn delivered(&mut self) -> Result<()> {
        let mut a = self
            .accounting
            .lock()
            .map_err(|_| "source accounting poisoned")?;
        a.reads.calls += 1;
        a.reads.bytes += self.length;
        self.completed = true;
        Ok(())
    }
}
impl Drop for RangeReservation {
    fn drop(&mut self) {
        let mut a = self.accounting.lock().unwrap_or_else(|e| e.into_inner());
        a.local_reserved -= self.length;
        a.pending_calls -= 1;
        if !self.completed {
            a.range_failed_calls += 1;
        }
    }
}
#[derive(Clone)]
struct QueryReads {
    cancellation: Cancellation,
    start_bytes: u64,
    hold_after_bytes: Option<u64>,
}
#[derive(Clone)]
pub struct Source {
    bound: Revision,
    transport: Arc<Mutex<Transport>>,
    accounting: Arc<Mutex<Accounting>>,
    range_owner: Arc<Mutex<()>>,
    limits: ExperimentLimits,
    query: Option<QueryReads>,
    open: Option<OpenContext>,
    #[cfg(test)]
    read_delay: Duration,
}
impl Source {
    pub fn descriptor(bound: Revision, file: File, limits: ExperimentLimits) -> Self {
        Self::new(bound, Transport::Descriptor(file), limits)
    }
    pub fn proxy(bound: Revision, stream: UnixStream, limits: ExperimentLimits) -> Self {
        Self::new(bound, Transport::Proxy(BrokerChannel::new(stream)), limits)
    }
    fn new(bound: Revision, transport: Transport, limits: ExperimentLimits) -> Self {
        Self {
            bound,
            transport: Arc::new(Mutex::new(transport)),
            accounting: Arc::new(Mutex::new(Accounting::default())),
            range_owner: Arc::new(Mutex::new(())),
            limits,
            query: None,
            open: None,
            #[cfg(test)]
            read_delay: Duration::ZERO,
        }
    }
    pub fn object_proxy(
        bound: Revision,
        channel: Arc<Mutex<BrokerChannel>>,
        object_id: String,
        limits: ExperimentLimits,
        ledger: &ReadLedger,
    ) -> Self {
        Self::new(bound, Transport::ObjectProxy { channel, object_id }, limits).with_ledger(ledger)
    }
    pub fn with_ledger(mut self, ledger: &ReadLedger) -> Self {
        self.accounting = ledger.accounting.clone();
        self.range_owner = ledger.range_owner.clone();
        self
    }
    pub fn for_query(&self, cancellation: Cancellation, hold_after_bytes: Option<u64>) -> Self {
        let mut source = self.clone();
        source.open = None;
        let start_bytes = self
            .accounting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reads
            .bytes;
        source.query = Some(QueryReads {
            cancellation,
            start_bytes,
            hold_after_bytes,
        });
        source
    }
    pub fn for_query_at(
        &self,
        cancellation: Cancellation,
        hold_after_bytes: Option<u64>,
        start_bytes: u64,
    ) -> Self {
        let mut source = self.for_query(cancellation, hold_after_bytes);
        source
            .query
            .as_mut()
            .expect("query scope was installed")
            .start_bytes = start_bytes;
        source
    }
    pub fn for_open(&self, context: OpenContext) -> Self {
        let mut source = self.clone();
        source.open = Some(context);
        source.query = None;
        source
    }
    pub fn after_open(&self) -> Self {
        let mut source = self.clone();
        source.open = None;
        source
    }
    fn check_open(&self) -> Result<()> {
        if let Some(context) = &self.open {
            context.check_live()?;
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn with_read_delay(mut self, delay: Duration) -> Self {
        self.read_delay = delay;
        self
    }
    fn delay_completed_io(&self) {
        #[cfg(test)]
        if !self.read_delay.is_zero() {
            std::thread::sleep(self.read_delay);
        }
    }
    pub fn reads(&self) -> Result<Reads> {
        Ok(self
            .accounting
            .lock()
            .map_err(|_| "source accounting lock poisoned")?
            .reads)
    }
    pub fn local_io(&self) -> Result<Value> {
        let a = self
            .accounting
            .lock()
            .map_err(|_| "source accounting lock poisoned")?;
        Ok(
            json!({"readCalls":a.local_read_calls,"requestedBytes":a.local_requested_bytes,"deliveredBytes":a.local_delivered_bytes,"shortOrZeroCalls":a.local_short_calls,"rangeBytesDiscardedAfterCancellation":a.canceled_range_bytes,"admittedSourceAttempts":a.attempted_calls,"failedRangeAttempts":a.range_failed_calls}),
        )
    }
    pub fn file_for_capture(&self) -> Result<File> {
        self.check_open()?;
        let transport = self
            .transport
            .lock()
            .map_err(|_| "source transport lock poisoned")?;
        match &*transport {
            Transport::Descriptor(file) => {
                if revision(file)? != self.bound {
                    return Err("source revision changed before local capture".into());
                }
                Ok(file.try_clone()?)
            }
            _ => Err("proxy source has no worker File".into()),
        }
    }
    pub fn validate_file(&self) -> Result<()> {
        let transport = self
            .transport
            .lock()
            .map_err(|_| "source transport lock poisoned")?;
        if let Transport::Descriptor(file) = &*transport
            && revision(file)? != self.bound
        {
            return Err("source revision changed".into());
        }
        Ok(())
    }
    pub fn local_control(&self) -> Arc<LocalControl> {
        Arc::new(LocalControl {
            source: self.clone(),
        })
    }
    pub fn blocking_reader(&self, offset: u64) -> SourceReader {
        SourceReader {
            source: self.clone(),
            offset,
        }
    }
    fn read(&self, range: Range<u64>) -> Result<Bytes> {
        {
            let transport = self
                .transport
                .lock()
                .map_err(|_| "source transport poisoned")?;
            match &*transport {
                Transport::Proxy(broker) => broker.check_live()?,
                Transport::ObjectProxy { channel, .. } => channel
                    .lock()
                    .map_err(|_| "table broker poisoned")?
                    .check_live()?,
                Transport::Descriptor(_) => {}
            }
        }
        if range.start > range.end
            || range.end > self.bound.bytes
            || range.end - range.start > 16 * 1024 * 1024
        {
            return Err("source range outside bound file or 16 MiB assembly cap".into());
        }
        let mut output = Vec::with_capacity((range.end - range.start) as usize);
        let mut offset = range.start;
        while offset < range.end {
            let open_guard = self
                .open
                .as_ref()
                .map(OpenContext::admit_read)
                .transpose()?;
            // The guard is inside the blocking closure and therefore survives
            // an abort of its asynchronous caller until this operation retires.
            let guard = self
                .query
                .as_ref()
                .map(|q| q.cancellation.admit_read())
                .transpose()?;
            let length = (range.end - offset).min(MAX_RANGE);
            let bytes = {
                // All table-object range sources share this owner. The broker
                // also owns one framed request/reply transaction at a time.
                let _range_owner = self
                    .range_owner
                    .lock()
                    .map_err(|_| "range owner poisoned")?;
                let mut transport = self
                    .transport
                    .lock()
                    .map_err(|_| "source transport lock poisoned")?;
                self.check_open()?;
                if self
                    .query
                    .as_ref()
                    .is_some_and(|q| q.cancellation.snapshot().cancellation_requested)
                {
                    return Err("query canceled before source I/O".into());
                }
                let mut reservation = RangeReservation::admit(self, length)?;
                let bytes = match &mut *transport {
                    Transport::Descriptor(file) => read_bound(file, &self.bound, offset, length)?,
                    Transport::Proxy(broker) => broker.transaction(|stream| {
                        send(stream, &WorkerMessage::Read { offset, length })?;
                        match receive::<HostMessage>(stream)? {
                            HostMessage::Range { length: returned } if returned == length => {
                                let mut bytes = vec![0; length as usize];
                                stream.read_exact(&mut bytes)?;
                                Ok(bytes)
                            }
                            _ => Err("unexpected range reply".into()),
                        }
                    })?,
                    Transport::ObjectProxy { channel, object_id } => {
                        let mut broker = channel.lock().map_err(|_| "table broker poisoned")?;
                        broker.transaction(|stream| {
                            send(
                                stream,
                                &WorkerMessage::ReadObject {
                                    object_id: object_id.clone(),
                                    offset,
                                    length,
                                },
                            )?;
                            match receive::<HostMessage>(stream)? {
                                HostMessage::ObjectRange {
                                    object_id: returned_id,
                                    offset: returned_offset,
                                    length: returned,
                                } if returned == length
                                    && returned_offset == offset
                                    && returned_id == *object_id =>
                                {
                                    let mut bytes = vec![0; length as usize];
                                    stream.read_exact(&mut bytes)?;
                                    Ok(bytes)
                                }
                                HostMessage::ObjectError { code, .. } => Err(rejected(code)),
                                _ => Err("unexpected or stale object range reply".into()),
                            }
                        })?
                    }
                };
                reservation.delivered()?;
                bytes
            };
            self.delay_completed_io();
            self.check_open()?;
            if let Some(guard) = open_guard {
                guard.finish();
            }
            if let (Some(query), Some(guard)) = (&self.query, guard) {
                let delivered = self.reads()?.bytes.saturating_sub(query.start_bytes);
                if query
                    .hold_after_bytes
                    .is_some_and(|threshold| delivered >= threshold)
                {
                    // The I/O is real and has completed; this optional probe
                    // holds its still-owned completion before format admission.
                    // It does not pretend to block a physical disk syscall.
                    if let Err(error) =
                        guard.hold_if_armed(Duration::from_secs(self.limits.operation_timeout_secs))
                        && !query.cancellation.snapshot().cancellation_requested
                    {
                        return Err(error.into());
                    }
                }
                if query.cancellation.snapshot().cancellation_requested {
                    self.accounting
                        .lock()
                        .map_err(|_| "source accounting lock poisoned")?
                        .canceled_range_bytes += length;
                    return Err("query canceled before range completion admission".into());
                }
                guard.finish();
            }
            output.extend_from_slice(&bytes);
            offset += length;
        }
        Ok(Bytes::from(output))
    }
}
impl ParquetRandomAccess for Source {
    fn len(&self) -> u64 {
        self.bound.bytes
    }
    fn read_range(&self, range: Range<u64>) -> ParquetRangeFuture<'_> {
        let source = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || source.read(range))
                .await
                .map_err(|e| format!("source task failed: {e}"))?
                .map_err(|e| e.to_string())
        })
    }
}

pub struct LocalControl {
    source: Source,
}

pub struct SourceReader {
    source: Source,
    offset: u64,
}
impl Read for SourceReader {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        if output.is_empty() || self.offset >= self.source.bound.bytes {
            return Ok(0);
        }
        let end = self
            .offset
            .saturating_add(output.len() as u64)
            .min(self.source.bound.bytes);
        let bytes = self
            .source
            .read(self.offset..end)
            .map_err(std::io::Error::other)?;
        output[..bytes.len()].copy_from_slice(&bytes);
        self.offset = end;
        Ok(bytes.len())
    }
}
impl ParquetCaptureControl for LocalControl {
    fn check_live(&self) -> std::result::Result<(), String> {
        self.source.check_open().map_err(|error| error.to_string())
    }
    fn checkpoint(&self, _: u64, _: Option<u64>) -> std::result::Result<(), String> {
        self.check_live()
    }
    fn before_metadata_read(&self, bytes: u64) -> std::result::Result<(), String> {
        self.check_live()?;
        let guard = self
            .source
            .open
            .as_ref()
            .map(OpenContext::admit_read)
            .transpose()
            .map_err(|error| error.to_string())?;
        let mut a = self
            .source
            .accounting
            .lock()
            .map_err(|_| "local accounting lock poisoned")?;
        if a.attempted_calls >= self.source.limits.max_read_calls
            || a.reads
                .bytes
                .saturating_add(a.local_reserved)
                .saturating_add(bytes)
                > self.source.limits.max_read_bytes
        {
            return Err("local File capture read budget exceeded".into());
        }
        a.local_reserved += bytes;
        a.pending_calls += 1;
        a.attempted_calls += 1;
        a.local_requested_bytes += bytes;
        if let Some(guard) = guard {
            a.open_guards.push(guard);
        }
        Ok(())
    }
    fn after_metadata_read(
        &self,
        requested: u64,
        delivered: u64,
    ) -> std::result::Result<(), String> {
        let mut a = self
            .source
            .accounting
            .lock()
            .map_err(|_| "local accounting lock poisoned")?;
        a.local_reserved = a
            .local_reserved
            .checked_sub(requested)
            .ok_or("unpaired local read completion")?;
        a.pending_calls = a
            .pending_calls
            .checked_sub(1)
            .ok_or("unpaired local read call")?;
        a.reads.calls += 1;
        a.reads.bytes += delivered;
        a.local_read_calls += 1;
        a.local_delivered_bytes += delivered;
        a.local_short_calls += u64::from(delivered < requested);
        let guard = a.open_guards.pop();
        drop(a);
        self.source.delay_completed_io();
        if let Some(guard) = guard {
            guard.finish();
        }
        self.check_live()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn bound(bytes: u64) -> Revision {
        Revision {
            device: 1,
            inode: 1,
            bytes,
            modified_seconds: 0,
            modified_nanos: 0,
            changed_seconds: 0,
            changed_nanos: 0,
        }
    }

    fn expect_request(stream: &mut UnixStream, length: u64) {
        assert!(matches!(
            receive::<WorkerMessage>(stream).unwrap(),
            WorkerMessage::Read {
                offset: 0,
                length: returned
            } if returned == length
        ));
    }

    fn frame(message: &HostMessage) -> Vec<u8> {
        let body = serde_json::to_vec(message).unwrap();
        let mut frame = Vec::with_capacity(4 + body.len());
        frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
        frame.extend_from_slice(&body);
        frame
    }

    fn assert_permanently_poisoned(source: &Source) {
        let error = source.read(0..8).unwrap_err().to_string();
        assert!(error.contains("permanently"));
    }

    #[test]
    fn mismatched_header_poisons_before_a_queued_valid_frame_can_be_reused() {
        let (worker, mut broker) = UnixStream::pair().unwrap();
        broker
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let source = Source::proxy(bound(8), worker, ExperimentLimits::SMALL);
        let mut attack = frame(&HostMessage::Range { length: 7 });
        // These bytes are a complete, apparently valid response for a future
        // request. One precommitted write removes a sender/shutdown race.
        attack.extend(frame(&HostMessage::Range { length: 8 }));
        attack.extend_from_slice(&[9; 8]);
        broker.write_all(&attack).unwrap();
        assert!(source.read(0..8).is_err());
        assert_permanently_poisoned(&source);
        expect_request(&mut broker, 8);
        assert!(receive::<WorkerMessage>(&mut broker).is_err());
    }

    #[test]
    fn malformed_response_frame_permanently_poisons_the_proxy() {
        let (worker, mut broker) = UnixStream::pair().unwrap();
        let source = Source::proxy(bound(8), worker, ExperimentLimits::SMALL);
        broker.write_all(&0u32.to_be_bytes()).unwrap();
        assert!(source.read(0..8).is_err());
        assert_permanently_poisoned(&source);
        expect_request(&mut broker, 8);
    }

    #[test]
    fn partial_range_body_timeout_permanently_poisons_the_proxy() {
        let (worker, mut broker) = UnixStream::pair().unwrap();
        worker
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let source = Source::proxy(bound(8), worker, ExperimentLimits::SMALL);
        let mut partial = frame(&HostMessage::Range { length: 8 });
        partial.extend_from_slice(&[1, 2, 3, 4]);
        broker.write_all(&partial).unwrap();
        assert!(source.read(0..8).is_err());
        assert_permanently_poisoned(&source);
        expect_request(&mut broker, 8);
    }

    #[test]
    fn single_file_proxy_cannot_consume_a_fake_frame_from_failed_range_residue() {
        let (worker, mut host) = UnixStream::pair().unwrap();
        let mut bytes = Vec::new();
        for length in [99, 1] {
            bytes.extend(frame(&HostMessage::Range { length }));
        }
        bytes.push(b'x');
        host.write_all(&bytes).unwrap();
        let bound = bound(1);
        let source = Source::proxy(bound, worker, ExperimentLimits::SMALL);
        assert!(source.read(0..1).is_err());
        let before = source.local_io().unwrap();
        assert!(source.read(0..1).is_err());
        assert_eq!(source.local_io().unwrap(), before);
        assert_eq!(source.reads().unwrap(), Reads::default());
    }
    #[test]
    fn retained_ledger_accounts_allocated_guard_capacity_once() {
        let ledger = ReadLedger::default();
        let before = ledger.retained_allocation_bytes().unwrap();
        ledger
            .accounting
            .lock()
            .unwrap()
            .open_guards
            .reserve_exact(17);
        let capacity = ledger.accounting.lock().unwrap().open_guards.capacity();
        assert_eq!(
            ledger.retained_allocation_bytes().unwrap() - before,
            (capacity * std::mem::size_of::<Guard>()) as u64
        );
        assert_eq!(
            ledger.clone().retained_allocation_bytes().unwrap(),
            ledger.retained_allocation_bytes().unwrap()
        );
    }
    fn object(ledger: &ReadLedger, calls: u64) -> Source {
        let (channel, _) = UnixStream::pair().unwrap();
        let bound = Revision {
            device: 1,
            inode: 1,
            bytes: 10,
            modified_seconds: 0,
            modified_nanos: 0,
            changed_seconds: 0,
            changed_nanos: 0,
        };
        let mut limits = ExperimentLimits::SMALL;
        limits.max_read_calls = calls;
        Source::object_proxy(
            bound,
            Arc::new(Mutex::new(BrokerChannel::new(channel))),
            "object".into(),
            limits,
            ledger,
        )
    }
    #[test]
    fn object_creation_cannot_reset_table_pending_or_completed_budget() {
        let ledger = ReadLedger::default();
        let first = object(&ledger, 1);
        let second = object(&ledger, 1);
        let reservation = RangeReservation::admit(&first, 1).unwrap();
        assert!(RangeReservation::admit(&second, 1).is_err());
        drop(reservation); // Failed I/O releases bytes but permanently consumes its attempt.
        assert_eq!(ledger.reads().unwrap(), Reads::default());
        assert!(RangeReservation::admit(&second, 1).is_err());
        assert_eq!(ledger.local_io().unwrap()["failedRangeAttempts"], 1);
        let ledger = ReadLedger::default();
        let first = object(&ledger, 1);
        let mut reservation = RangeReservation::admit(&first, 1).unwrap();
        reservation.delivered().unwrap();
        drop(reservation);
        assert!(RangeReservation::admit(&first, 1).is_err());
        assert_eq!(ledger.reads().unwrap(), Reads { calls: 1, bytes: 1 });
    }
    #[test]
    fn native_file_and_range_admission_share_the_same_pending_budget() {
        let ledger = ReadLedger::default();
        let first = object(&ledger, 1);
        let control = first.local_control();
        control.before_metadata_read(4).unwrap();
        assert!(RangeReservation::admit(&object(&ledger, 1), 1).is_err());
        control.after_metadata_read(4, 3).unwrap();
        assert_eq!(ledger.reads().unwrap(), Reads { calls: 1, bytes: 3 });
        assert_eq!(ledger.local_io().unwrap()["shortOrZeroCalls"], 1);
        assert!(RangeReservation::admit(&object(&ledger, 1), 1).is_err());
    }
}
