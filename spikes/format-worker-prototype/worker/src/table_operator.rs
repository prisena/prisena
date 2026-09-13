//! One table, one broker owner. No paths leave the relative-key binding phase.
//! The mutex owns each complete frame/body/SCM_RIGHTS transaction; control and
//! cancellation have a different socket and never consume these replies.
use std::collections::BTreeMap;
use std::fmt;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

use format_worker_protocol::{
    BindingRole, ClosureReport, ExperimentLimits, HostMessage, ObjectBinding, Reads, Result,
    WorkerMessage, receive, receive_fd, revision, send,
};
use opendal::raw::{
    OpCopier, OpCopy, OpCreateDir, OpList, OpPresign, OpRead, OpRename, OpStat, OpWrite,
    RpCreateDir, RpPresign, RpRead, RpRename, RpStat, Service, ServiceInfo, Servicer, oio,
};
use opendal::{
    Buffer, BytesRange, Capability, EntryMode, Error, ErrorKind, Metadata, OperationContext,
    Operator,
};
use prisena_parquet::ParquetRandomAccess;
use serde_json::Value;

use crate::broker::{BrokerChannel, rejected};
use crate::cancellation::Cancellation;
use crate::open_runner::OpenContext;
use crate::source::{ReadLedger, Source, arc_allocation_bytes};

#[derive(Default)]
struct Registry {
    bindings: BTreeMap<String, ObjectBinding>,
    closure: Option<ClosureReport>,
}

#[derive(Clone)]
pub struct TableSource {
    broker: Arc<Mutex<BrokerChannel>>,
    registry: Arc<Mutex<Registry>>,
    ledger: ReadLedger,
    limits: ExperimentLimits,
    open: Option<OpenContext>,
    query: Option<(Cancellation, Option<u64>, u64)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceOwnerAudit {
    pub retained_bytes: u64,
    pub opaque_handles: u64,
    pub closure: ClosureReport,
}

impl TableSource {
    pub fn new(broker: UnixStream, limits: ExperimentLimits, open: OpenContext) -> Self {
        Self {
            broker: Arc::new(Mutex::new(BrokerChannel::new(broker))),
            registry: Arc::new(Mutex::new(Registry::default())),
            ledger: ReadLedger::default(),
            limits,
            open: Some(open),
            query: None,
        }
    }
    pub fn operator(&self) -> Operator {
        Operator::from_parts(
            OperationContext::default(),
            Arc::new(TableService(self.clone())) as Servicer,
        )
    }
    pub fn reads(&self) -> Result<Reads> {
        self.ledger.reads()
    }
    pub fn local_io(&self) -> Result<Value> {
        self.ledger.local_io()
    }
    pub fn retained_audit(&self) -> Result<SourceOwnerAudit> {
        let registry = self
            .registry
            .lock()
            .map_err(|_| "table registry poisoned")?;
        let report = registry.closure.as_ref().ok_or("closure is not frozen")?;
        let ledger_bytes = self.ledger.retained_allocation_bytes()?;
        let mut bytes = (std::mem::size_of::<Self>() as u64)
            .checked_add(arc_allocation_bytes::<Mutex<BrokerChannel>>())
            .and_then(|n| n.checked_add(arc_allocation_bytes::<Mutex<Registry>>()))
            .and_then(|n| n.checked_add(report.digest.capacity() as u64))
            .and_then(|n| n.checked_add(ledger_bytes))
            .ok_or("table source retained allocation overflow")?;
        for (key, binding) in &registry.bindings {
            // Conservative per-node BTree allocation allowance, independent of
            // serialized evidence and of construction-time admission caches.
            let owned = key.capacity()
                + 12 * std::mem::size_of::<(String, ObjectBinding)>()
                + 16 * std::mem::size_of::<usize>()
                + match binding {
                    ObjectBinding::Present { object_id, .. } => object_id.capacity(),
                    ObjectBinding::Missing { observation_id } => observation_id.capacity(),
                };
            bytes = bytes
                .checked_add(owned as u64)
                .ok_or("closure retained overflow")?;
        }
        Ok(SourceOwnerAudit {
            retained_bytes: bytes,
            opaque_handles: 1,
            closure: report.clone(),
        })
    }
    pub fn after_open(&self) -> Self {
        let mut source = self.clone();
        source.open = None;
        source
    }
    pub fn for_query(
        &self,
        cancellation: Cancellation,
        hold_after_bytes: Option<u64>,
    ) -> Result<Self> {
        let mut source = self.after_open();
        source.query = Some((cancellation, hold_after_bytes, self.ledger.reads()?.bytes));
        Ok(source)
    }
    fn check_live(&self) -> Result<()> {
        self.broker
            .lock()
            .map_err(|_| "table broker poisoned")?
            .check_live()?;
        if let Some(open) = &self.open {
            open.check_live()?;
        }
        if self
            .query
            .as_ref()
            .is_some_and(|(cancel, _, _)| cancel.snapshot().cancellation_requested)
        {
            return Err("Query canceled before table source admission".into());
        }
        Ok(())
    }
    fn scope(&self, source: Source) -> Source {
        if let Some(open) = &self.open {
            return source.for_open(open.clone());
        }
        if let Some((cancel, hold, baseline)) = &self.query {
            return source.for_query_at(cancel.clone(), *hold, *baseline);
        }
        source
    }
    fn resolve(&self, key: &str) -> Result<ObjectBinding> {
        validate_key(key)?;
        self.check_live()?;
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| "table registry poisoned")?;
        if registry.closure.is_some() && key == "snapshot/LATEST" {
            return Err("selection-only object cannot be read after freeze".into());
        }
        if let Some(binding) = registry.bindings.get(key) {
            return Ok(binding.clone());
        }
        if registry.closure.is_some() {
            return Err("object is outside the frozen table closure".into());
        }
        let open = self
            .open
            .as_ref()
            .ok_or("binding is only permitted during Open")?;
        let guard = open.admit_read()?;
        let role = if key == "snapshot/LATEST" {
            BindingRole::SelectionOnly
        } else {
            BindingRole::QueryRequired
        };
        let mut broker = self.broker.lock().map_err(|_| "table broker poisoned")?;
        let binding = broker.transaction(|channel| {
            channel.set_read_timeout(Some(open.remaining()?))?;
            send(
                channel,
                &WorkerMessage::BindObject {
                    relative_key: key.to_owned(),
                    role,
                },
            )?;
            match receive::<HostMessage>(channel)? {
                HostMessage::ObjectBound {
                    relative_key,
                    binding,
                } if relative_key == key => Ok(binding),
                HostMessage::ObjectError { code, .. } => Err(rejected(code)),
                _ => Err("unexpected or stale bind response".into()),
            }
        })?;
        if let ObjectBinding::Present { revision, .. } = &binding
            && revision.bytes > self.limits.max_file_bytes
        {
            return Err("table object exceeds experiment cap".into());
        }
        open.check_live()?;
        registry.bindings.insert(key.to_owned(), binding.clone());
        guard.finish();
        Ok(binding)
    }
    pub fn source(&self, key: &str) -> Result<Source> {
        match self.resolve(key)? {
            ObjectBinding::Present {
                object_id,
                revision,
            } => Ok(self.scope(Source::object_proxy(
                revision,
                self.broker.clone(),
                object_id,
                self.limits,
                &self.ledger,
            ))),
            ObjectBinding::Missing { .. } => Err("bound table object is absent".into()),
        }
    }
    pub fn parquet_file(&self, key: &str) -> Result<Source> {
        let ObjectBinding::Present {
            object_id,
            revision: bound,
        } = self.resolve(key)?
        else {
            return Err("active Parquet object is absent".into());
        };
        let open = self
            .open
            .as_ref()
            .ok_or("child descriptor acquisition belongs to Open")?;
        let guard = open.admit_read()?;
        let mut broker = self.broker.lock().map_err(|_| "table broker poisoned")?;
        let file = broker.transaction(|channel| {
            channel.set_read_timeout(Some(open.remaining()?))?;
            send(
                channel,
                &WorkerMessage::AcquireObject {
                    object_id: object_id.clone(),
                },
            )?;
            match receive::<HostMessage>(channel)? {
                HostMessage::ObjectDescriptor {
                    object_id: returned,
                    revision,
                } if returned == object_id && revision == bound => {}
                HostMessage::ObjectError { code, .. } => {
                    return Err(rejected(code));
                }
                _ => return Err("unexpected or stale descriptor response".into()),
            }
            // Ancillary marker is consumed before releasing the broker owner.
            let file = receive_fd(channel)?;
            if revision(&file)? != bound {
                return Err("received object descriptor revision mismatch".into());
            }
            Ok(file)
        })?;
        open.check_live()?;
        guard.finish();
        Ok(self.scope(Source::descriptor(bound, file, self.limits).with_ledger(&self.ledger)))
    }
    pub async fn require_latest(&self) -> Result<i64> {
        let source = self.source("snapshot/LATEST")?;
        if source.len() == 0 || source.len() > 32 {
            return Err("LATEST must contain one bounded positive snapshot ID".into());
        }
        let bytes = source.read_range(0..source.len()).await?;
        parse_latest(&bytes)
    }
    pub fn freeze(&self) -> Result<ClosureReport> {
        let open = self.open.as_ref().ok_or("freeze belongs to Open")?;
        let guard = open.admit_read()?;
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| "table registry poisoned")?;
        if registry.closure.is_some() {
            return Err("table closure already frozen".into());
        }
        let mut broker = self.broker.lock().map_err(|_| "table broker poisoned")?;
        let report = broker.transaction(|channel| {
            channel.set_read_timeout(Some(open.remaining()?))?;
            send(channel, &WorkerMessage::FreezeObjects {})?;
            let report = match receive::<HostMessage>(channel)? {
                HostMessage::ClosureFrozen { report } => report,
                HostMessage::ObjectError { code, .. } => {
                    return Err(rejected(code));
                }
                _ => return Err("unexpected closure response".into()),
            };
            let present = registry
                .bindings
                .values()
                .filter(|b| matches!(b, ObjectBinding::Present { .. }))
                .count() as u64;
            if report.present_objects != present
                || report.missing_observations != registry.bindings.len() as u64 - present
                || report.selection_objects != 1
            {
                return Err("host and worker closure inventories differ".into());
            }
            channel.set_read_timeout(Some(std::time::Duration::from_secs(
                self.limits.socket_timeout_secs,
            )))?;
            Ok(report)
        })?;
        open.check_live()?;
        registry.closure = Some(report.clone());
        guard.finish();
        Ok(report)
    }
}

fn validate_key(key: &str) -> Result<()> {
    if key.is_empty()
        || key.len() > 8192
        || key.contains('\\')
        || key.contains(':')
        || key.split('/').any(|p| {
            p.is_empty()
                || p == "."
                || p == ".."
                || p.len() > 255
                || p.bytes().any(|b| b == 0 || b.is_ascii_control())
        })
    {
        return Err("invalid relative object key".into());
    }
    Ok(())
}
fn parse_latest(bytes: &[u8]) -> Result<i64> {
    let text = std::str::from_utf8(bytes)?.trim();
    let value: i64 = text.parse()?;
    // The pinned SnapshotManager probes hint + 1. Reject its overflow edge
    // before entering upstream code, even though the decimal fits i64.
    if !(1..i64::MAX).contains(&value) || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err("LATEST must contain a positive snapshot ID below i64::MAX".into());
    }
    Ok(value)
}
fn io_error(error: impl fmt::Display) -> Error {
    Error::new(ErrorKind::Unexpected, error.to_string()).set_permanent()
}
fn metadata(binding: &ObjectBinding) -> opendal::Result<Metadata> {
    match binding {
        ObjectBinding::Present { revision, .. } => {
            Ok(Metadata::new(EntryMode::FILE).with_content_length(revision.bytes))
        }
        ObjectBinding::Missing { .. } => {
            Err(Error::new(ErrorKind::NotFound, "captured object absence").set_permanent())
        }
    }
}
#[derive(Clone)]
struct TableService(TableSource);
impl fmt::Debug for TableService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BoundTableBroker")
    }
}
struct TableReader {
    source: TableSource,
    key: String,
}
impl Service for TableService {
    type Reader = TableReader;
    type Writer = ();
    type Lister = ();
    type Deleter = ();
    type Copier = ();
    fn info(&self) -> ServiceInfo {
        ServiceInfo::new("prisena-worker", "/", "bound-table")
    }
    fn capability(&self) -> Capability {
        Capability {
            stat: true,
            read: true,
            read_with_suffix: true,
            ..Capability::default()
        }
    }
    async fn stat(&self, _: &OperationContext, path: &str, _: OpStat) -> opendal::Result<RpStat> {
        let source = self.0.clone();
        let key = path.to_owned();
        let binding = tokio::task::spawn_blocking(move || source.resolve(&key))
            .await
            .map_err(io_error)?
            .map_err(io_error)?;
        Ok(RpStat::new(metadata(&binding)?))
    }
    fn read(&self, _: &OperationContext, path: &str, _: OpRead) -> opendal::Result<Self::Reader> {
        validate_key(path).map_err(io_error)?;
        Ok(TableReader {
            source: self.0.clone(),
            key: path.to_owned(),
        })
    }
    async fn create_dir(
        &self,
        _: &OperationContext,
        _: &str,
        _: OpCreateDir,
    ) -> opendal::Result<RpCreateDir> {
        Err(unsupported())
    }
    fn write(&self, _: &OperationContext, _: &str, _: OpWrite) -> opendal::Result<Self::Writer> {
        Err(unsupported())
    }
    fn delete(&self, _: &OperationContext) -> opendal::Result<Self::Deleter> {
        Err(unsupported())
    }
    fn list(&self, _: &OperationContext, _: &str, _: OpList) -> opendal::Result<Self::Lister> {
        Err(unsupported())
    }
    fn copy(
        &self,
        _: &OperationContext,
        _: &str,
        _: &str,
        _: OpCopy,
        _: OpCopier,
    ) -> opendal::Result<Self::Copier> {
        Err(unsupported())
    }
    async fn rename(
        &self,
        _: &OperationContext,
        _: &str,
        _: &str,
        _: OpRename,
    ) -> opendal::Result<RpRename> {
        Err(unsupported())
    }
    async fn presign(
        &self,
        _: &OperationContext,
        _: &str,
        _: OpPresign,
    ) -> opendal::Result<RpPresign> {
        Err(unsupported())
    }
}
fn unsupported() -> Error {
    Error::new(
        ErrorKind::Unsupported,
        "bound table permits only read and stat",
    )
    .set_permanent()
}
impl oio::Read for TableReader {
    async fn open(
        &self,
        range: BytesRange,
    ) -> opendal::Result<(RpRead, Box<dyn oio::ReadStreamDyn>)> {
        let (reply, bytes) = self.read(range).await?;
        Ok((reply, Box::new(bytes)))
    }
    async fn read(&self, range: BytesRange) -> opendal::Result<(RpRead, Buffer)> {
        let table = self.source.clone();
        let key = self.key.clone();
        let source = tokio::task::spawn_blocking(move || table.source(&key))
            .await
            .map_err(io_error)?
            .map_err(io_error)?;
        let selected = range.to_content_range(usize::try_from(source.len()).map_err(io_error)?)?;
        if selected.len() > 64 * 1024 * 1024 {
            return Err(Error::new(
                ErrorKind::RangeNotSatisfied,
                "Paimon input assembly exceeds 64 MiB",
            ));
        }
        let mut bytes = Vec::with_capacity(selected.len());
        let mut offset = selected.start as u64;
        while offset < selected.end as u64 {
            let end = (offset + 1024 * 1024).min(selected.end as u64);
            bytes.extend_from_slice(&source.read_range(offset..end).await.map_err(io_error)?);
            offset = end;
        }
        Ok((
            RpRead::new(Metadata::new(EntryMode::FILE).with_content_length(source.len())),
            Buffer::from(bytes),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relative_grammar_rejects_path_authority() {
        for key in [
            "",
            "/table/file",
            "a/../b",
            "a//b",
            "a/./b",
            "file:/a",
            "a\\b",
            "a/",
            "a\0b",
        ] {
            assert!(validate_key(key).is_err(), "{key:?}");
        }
        assert!(validate_key("dt=2025-01-01/bucket-0/data.parquet").is_ok());
    }
    #[test]
    fn latest_prevalidation_rejects_upstream_increment_overflow() {
        for text in [
            "",
            "0",
            "-1",
            "+1",
            "invalid",
            "9223372036854775807",
            "9223372036854775808",
        ] {
            assert!(parse_latest(text.as_bytes()).is_err(), "{text}");
        }
        assert_eq!(parse_latest(b"9223372036854775806").unwrap(), i64::MAX - 1);
        assert_eq!(parse_latest(b"2\n").unwrap(), 2);
    }
    #[test]
    fn wrong_binding_reply_is_rejected_and_open_drains() {
        let (worker, mut host) = UnixStream::pair().unwrap();
        let broker = std::thread::spawn(move || {
            assert!(
                matches!(receive::<WorkerMessage>(&mut host).unwrap(), WorkerMessage::BindObject { relative_key, .. } if relative_key == "schema/schema-0")
            );
            send(
                &mut host,
                &HostMessage::ObjectBound {
                    relative_key: "schema/stale".into(),
                    binding: ObjectBinding::Missing {
                        observation_id: "obs-1".into(),
                    },
                },
            )
            .unwrap();
        });
        let result = crate::open_runner::run(
            std::time::Instant::now(),
            std::time::Duration::from_secs(2),
            move |context| {
                let source = TableSource::new(worker, ExperimentLimits::SMALL, context);
                source.resolve("schema/schema-0")
            },
        );
        broker.join().unwrap();
        let error = result.err().unwrap();
        assert!(error.message.contains("stale bind"));
        assert_eq!(error.evidence.ownership.reads.active, 0);
        assert_eq!(error.evidence.ownership.work.active, 0);
        assert!(error.evidence.joined && error.evidence.runtime_dropped);
    }
    #[test]
    fn frozen_operator_rejects_unknown_keys_selection_reads_and_mutation_without_rpc() {
        use std::io::Read;
        let (worker, mut host) = UnixStream::pair().unwrap();
        host.set_nonblocking(true).unwrap();
        crate::open_runner::run(
            std::time::Instant::now(),
            std::time::Duration::from_secs(2),
            move |context| {
                let source = TableSource::new(worker, ExperimentLimits::SMALL, context);
                source.registry.lock().unwrap().closure = Some(ClosureReport {
                    present_objects: 0,
                    missing_observations: 0,
                    query_objects: 0,
                    selection_objects: 0,
                    bound_bytes: 0,
                    digest: "test".into(),
                    max_objects: 2048,
                    max_range_bytes: 1024 * 1024,
                    max_read_calls: 100_000,
                    max_read_bytes: 1024 * 1024 * 1024,
                });
                let frozen = source.after_open();
                let before = frozen.retained_audit()?;
                assert_eq!(before.opaque_handles, 1);
                assert!(
                    before.retained_bytes
                        >= std::mem::size_of::<TableSource>() as u64
                            + arc_allocation_bytes::<Mutex<BrokerChannel>>()
                            + arc_allocation_bytes::<Mutex<Registry>>()
                            + source.ledger.retained_allocation_bytes()?
                );
                let (old_capacity, new_capacity) = {
                    let mut registry = source.registry.lock().unwrap();
                    let digest = &mut registry.closure.as_mut().unwrap().digest;
                    let old = digest.capacity();
                    digest.reserve_exact(1024);
                    (old, digest.capacity())
                };
                let after = frozen.retained_audit()?;
                assert_eq!(
                    after.retained_bytes - before.retained_bytes,
                    (new_capacity - old_capacity) as u64
                );
                assert_eq!(after, frozen.clone().retained_audit()?);
                assert!(frozen.resolve("unknown").is_err());
                assert!(frozen.resolve("snapshot/LATEST").is_err());
                let runtime = tokio::runtime::Runtime::new()?;
                runtime.block_on(async {
                    let operator = frozen.operator();
                    assert_eq!(
                        operator.list("").await.unwrap_err().kind(),
                        ErrorKind::Unsupported
                    );
                    assert_eq!(
                        operator.write("object", "x").await.unwrap_err().kind(),
                        ErrorKind::Unsupported
                    );
                    assert_eq!(
                        operator.delete("object").await.unwrap_err().kind(),
                        ErrorKind::Unsupported
                    );
                });
                drop(runtime);
                assert_eq!(source.reads()?, Reads::default());
                let mut byte = [0];
                assert_eq!(
                    host.read(&mut byte).unwrap_err().kind(),
                    std::io::ErrorKind::WouldBlock
                );
                Ok(())
            },
        )
        .unwrap();
    }
}
