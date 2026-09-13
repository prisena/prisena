use std::fs::File;
use std::io::Read;
use std::net::Shutdown;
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

use crate::cancellation::{Cancellation, Guard};
use crate::open_runner::OpenContext;

enum Transport {
    Descriptor(File),
    Proxy(ProxyTransport),
}
struct ProxyTransport {
    stream: UnixStream,
    poisoned: bool,
}
impl ProxyTransport {
    fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            poisoned: false,
        }
    }
    fn read_range(&mut self, offset: u64, length: u64) -> Result<Vec<u8>> {
        if self.poisoned {
            return Err("proxy source is permanently unavailable after a protocol failure".into());
        }
        let result = (|| {
            send(&mut self.stream, &WorkerMessage::Read { offset, length })?;
            match receive::<HostMessage>(&mut self.stream)? {
                HostMessage::Range { length: returned } if returned == length => {
                    let mut bytes = vec![0; length as usize];
                    self.stream.read_exact(&mut bytes)?;
                    Ok(bytes)
                }
                _ => Err("unexpected range reply".into()),
            }
        })();
        if result.is_err() {
            self.poisoned = true;
            let _ = self.stream.shutdown(Shutdown::Both);
        }
        result
    }
}
#[derive(Default)]
struct Accounting {
    reads: Reads,
    local_requested_bytes: u64,
    local_read_calls: u64,
    local_delivered_bytes: u64,
    local_short_calls: u64,
    local_reserved: u64,
    open_guards: Vec<Guard>,
    canceled_range_bytes: u64,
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
        Self::new(bound, Transport::Proxy(ProxyTransport::new(stream)), limits)
    }
    fn new(bound: Revision, transport: Transport, limits: ExperimentLimits) -> Self {
        Self {
            bound,
            transport: Arc::new(Mutex::new(transport)),
            accounting: Arc::new(Mutex::new(Accounting::default())),
            limits,
            query: None,
            open: None,
            #[cfg(test)]
            read_delay: Duration::ZERO,
        }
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
            json!({"readCalls":a.local_read_calls,"requestedBytes":a.local_requested_bytes,"deliveredBytes":a.local_delivered_bytes,"shortOrZeroCalls":a.local_short_calls,"rangeBytesDiscardedAfterCancellation":a.canceled_range_bytes}),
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
                self.accounting
                    .lock()
                    .map_err(|_| "source accounting lock poisoned")?
                    .reads
                    .check_with_limits(length, self.limits)?;
                let bytes = match &mut *transport {
                    Transport::Descriptor(file) => read_bound(file, &self.bound, offset, length)?,
                    Transport::Proxy(proxy) => proxy.read_range(offset, length)?,
                };
                self.accounting
                    .lock()
                    .map_err(|_| "source accounting lock poisoned")?
                    .reads
                    .delivered_with_limits(length, self.limits)?;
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
        if a.reads.calls >= self.source.limits.max_read_calls
            || a.reads
                .bytes
                .saturating_add(a.local_reserved)
                .saturating_add(bytes)
                > self.source.limits.max_read_bytes
        {
            return Err("local File capture read budget exceeded".into());
        }
        a.local_reserved += bytes;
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
mod proxy_tests {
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
        assert!(error.contains("permanently unavailable"));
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
}
