use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{bail, ensure, Context, Result};
use bytes::Bytes;
use datafusion::prelude::SessionContext;
use opendal::raw::{
    self, oio, Layer, OpCopier, OpCopy, OpCreateDir, OpList, OpPresign, OpRead, OpRename, OpStat,
    OpWrite, RpCreateDir, RpPresign, RpRename, RpStat, Service, ServiceInfo, Servicer,
};
use opendal::{
    Buffer, BytesRange, Capability, Error, ErrorKind, OperationContext, Operator,
    Result as OpendalResult,
};
use paimon::catalog::Identifier;
use paimon::io::FileIOBuilder;
use paimon::table::{SchemaManager, SnapshotManager, Table};
use paimon_datafusion::PaimonTableProvider;

const TABLE_LOCATION: &str = "file:/";

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/paimon/append_only")
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum AuditEvent {
    Stat {
        path: String,
    },
    List {
        path: String,
    },
    Read {
        path: String,
        range: BytesRange,
        method: &'static str,
    },
    Denied {
        operation: &'static str,
    },
}

#[derive(Clone, Debug, Default)]
struct ReadOnlyAuditLayer {
    events: Arc<Mutex<Vec<AuditEvent>>>,
}

impl ReadOnlyAuditLayer {
    fn snapshot(&self) -> Vec<AuditEvent> {
        self.events.lock().expect("audit event lock").clone()
    }

    fn push(&self, event: AuditEvent) {
        self.events.lock().expect("audit event lock").push(event);
    }
}

impl Layer for ReadOnlyAuditLayer {
    fn apply_service(&self, inner: Servicer) -> Servicer {
        Arc::new(ReadOnlyAuditService {
            inner,
            audit: self.clone(),
        })
    }
}

struct ReadOnlyAuditService {
    inner: Servicer,
    audit: ReadOnlyAuditLayer,
}

impl fmt::Debug for ReadOnlyAuditService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ReadOnlyAuditService")
            .finish_non_exhaustive()
    }
}

impl ReadOnlyAuditService {
    fn authorize_path(path: &str) -> OpendalResult<()> {
        let is_root = path.is_empty() || path == "/";
        let unsafe_component = path
            .split('/')
            .any(|component| component == "." || component == "..");
        if is_root
            || (!path.starts_with('/')
                && !path.contains("://")
                && !path.contains('\\')
                && !unsafe_component)
        {
            return Ok(());
        }

        Err(Error::new(
            ErrorKind::PermissionDenied,
            "path is outside the prototype table capability",
        )
        .with_operation("authorize")
        .with_context("path", path)
        .set_permanent())
    }

    fn deny(&self, operation: &'static str) -> Error {
        self.audit.push(AuditEvent::Denied { operation });
        Error::new(
            ErrorKind::Unsupported,
            "the prototype table capability is read-only",
        )
        .with_operation(operation)
        .set_permanent()
    }
}

impl Service for ReadOnlyAuditService {
    type Reader = AuditReader;
    type Writer = oio::Writer;
    type Lister = oio::Lister;
    type Deleter = oio::Deleter;
    type Copier = oio::Copier;

    fn info(&self) -> ServiceInfo {
        self.inner.info()
    }

    fn capability(&self) -> Capability {
        let mut capability = self.inner.capability();
        capability.write = false;
        capability.create_dir = false;
        capability.delete = false;
        capability.copy = false;
        capability.rename = false;
        capability.presign = false;
        capability
    }

    async fn create_dir(
        &self,
        _: &OperationContext,
        _: &str,
        _: OpCreateDir,
    ) -> OpendalResult<RpCreateDir> {
        Err(self.deny("create_dir"))
    }

    async fn stat(
        &self,
        context: &OperationContext,
        path: &str,
        args: OpStat,
    ) -> OpendalResult<RpStat> {
        Self::authorize_path(path)?;
        self.audit.push(AuditEvent::Stat {
            path: path.to_string(),
        });
        self.inner.stat(context, path, args).await
    }

    fn read(
        &self,
        context: &OperationContext,
        path: &str,
        args: OpRead,
    ) -> OpendalResult<Self::Reader> {
        Self::authorize_path(path)?;
        Ok(AuditReader {
            inner: self.inner.read(context, path, args)?,
            path: path.to_string(),
            audit: self.audit.clone(),
        })
    }

    fn write(&self, _: &OperationContext, _: &str, _: OpWrite) -> OpendalResult<Self::Writer> {
        Err(self.deny("write"))
    }

    fn delete(&self, _: &OperationContext) -> OpendalResult<Self::Deleter> {
        Err(self.deny("delete"))
    }

    fn list(
        &self,
        context: &OperationContext,
        path: &str,
        args: OpList,
    ) -> OpendalResult<Self::Lister> {
        Self::authorize_path(path)?;
        self.audit.push(AuditEvent::List {
            path: path.to_string(),
        });
        self.inner.list(context, path, args)
    }

    fn copy(
        &self,
        _: &OperationContext,
        _: &str,
        _: &str,
        _: OpCopy,
        _: OpCopier,
    ) -> OpendalResult<Self::Copier> {
        Err(self.deny("copy"))
    }

    async fn rename(
        &self,
        _: &OperationContext,
        _: &str,
        _: &str,
        _: OpRename,
    ) -> OpendalResult<RpRename> {
        Err(self.deny("rename"))
    }

    async fn presign(
        &self,
        _: &OperationContext,
        _: &str,
        _: OpPresign,
    ) -> OpendalResult<RpPresign> {
        Err(self.deny("presign"))
    }
}

struct AuditReader {
    inner: oio::Reader,
    path: String,
    audit: ReadOnlyAuditLayer,
}

impl oio::Read for AuditReader {
    async fn open(
        &self,
        range: BytesRange,
    ) -> OpendalResult<(raw::RpRead, Box<dyn oio::ReadStreamDyn>)> {
        self.audit.push(AuditEvent::Read {
            path: self.path.clone(),
            range,
            method: "open",
        });
        self.inner.open(range).await
    }

    async fn read(&self, range: BytesRange) -> OpendalResult<(raw::RpRead, Buffer)> {
        self.audit.push(AuditEvent::Read {
            path: self.path.clone(),
            range,
            method: "read",
        });
        self.inner.read(range).await
    }
}

fn fixture_files(root: &Path) -> Result<Vec<(String, PathBuf)>> {
    fn visit(root: &Path, directory: &Path, files: &mut Vec<(String, PathBuf)>) -> Result<()> {
        for entry in std::fs::read_dir(directory)
            .with_context(|| format!("read fixture directory {}", directory.display()))?
        {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                visit(root, &path, files)?;
            } else if path.is_file() {
                let relative = path
                    .strip_prefix(root)?
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push((relative, path));
            }
        }
        Ok(())
    }

    let mut files = Vec::new();
    visit(root, root, &mut files)?;
    files.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(files)
}

fn assert_failed<T>(result: paimon::Result<T>, operation: &str) -> Result<()> {
    if result.is_ok() {
        bail!("{operation} unexpectedly succeeded through the read-only capability");
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let fixture_root = fixture_root();
    let files = fixture_files(&fixture_root)?;
    let seeded_paths: BTreeSet<String> = files.iter().map(|(path, _)| path.clone()).collect();

    let seed_operator = Operator::new(opendal::services::Memory::default())?;
    for (relative, source) in &files {
        seed_operator
            .write(relative, std::fs::read(source)?)
            .await
            .with_context(|| format!("seed in-memory object {relative}"))?;
    }

    let audit = ReadOnlyAuditLayer::default();
    let operator = seed_operator.clone().layer(audit.clone());
    let capability = operator.info().capability();
    ensure!(capability.read && capability.stat && capability.list);
    ensure!(
        !capability.write
            && !capability.create_dir
            && !capability.delete
            && !capability.copy
            && !capability.rename
            && !capability.presign
    );

    let file_io = FileIOBuilder::new("file")
        .with_fs_operator(operator.clone())
        .build()?;

    let latest = SnapshotManager::new(file_io.clone(), TABLE_LOCATION.to_string())
        .get_latest_snapshot()
        .await?
        .context("fixture has no latest snapshot")?;
    ensure!(latest.id() == 2, "expected snapshot 2, got {}", latest.id());

    let schema = SchemaManager::new(file_io.clone(), TABLE_LOCATION.to_string())
        .schema(latest.schema_id())
        .await?;
    ensure!(schema.id() == 0, "expected schema 0, got {}", schema.id());

    let table = Table::from_resolved_schema(
        file_io.clone(),
        Identifier::new("prisena", "data"),
        TABLE_LOCATION.to_string(),
        schema.as_ref().clone(),
        "main",
    )?
    .copy_with_time_travel(HashMap::from([(
        "scan.snapshot-id".to_string(),
        latest.id().to_string(),
    )]))
    .await?;
    ensure!(table.has_resolved_travel_snapshot());

    let context = SessionContext::new();
    context.register_table("data", Arc::new(PaimonTableProvider::try_new(table)?))?;
    let batches = context
        .sql("SELECT id, name FROM data ORDER BY id")
        .await?
        .collect()
        .await?;
    let row_count: usize = batches.iter().map(|batch| batch.num_rows()).sum();
    ensure!(row_count == 5, "expected 5 fixture rows, got {row_count}");

    assert_failed(
        file_io
            .new_output("file:/forbidden")?
            .write(Bytes::from_static(b"must not be written"))
            .await,
        "write",
    )?;
    assert_failed(file_io.delete_file("file:/schema/schema-0").await, "delete")?;
    assert_failed(file_io.mkdirs("file:/forbidden-directory").await, "mkdirs")?;
    assert_failed(
        file_io
            .rename("file:/schema/schema-0", "file:/schema/schema-renamed")
            .await,
        "rename",
    )?;
    ensure!(file_io.exists("file:/schema/schema-0").await?);

    ensure!(
        file_io
            .new_input("s3://other-bucket/outside/schema/schema-0")
            .is_err(),
        "a scheme-qualified cross-bucket path was accepted"
    );
    ensure!(
        file_io.new_input("file:/../outside").is_ok(),
        "FileIO construction should defer normalized-path rejection to OpenDAL"
    );
    ensure!(
        file_io.new_input("file:/../outside")?.read().await.is_err(),
        "a parent traversal escaped the table operator"
    );

    let events = audit.snapshot();
    let expected_missing_probes = BTreeSet::from(["snapshot/snapshot-3"]);
    let read_events: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            AuditEvent::Read {
                path,
                range,
                method,
            } => Some((path, range, method)),
            _ => None,
        })
        .collect();
    ensure!(
        !read_events.is_empty(),
        "Paimon query produced no audited reads"
    );
    ensure!(
        read_events.iter().any(|(path, range, _)| {
            path.ends_with(".parquet") && !range.is_full() && range.size().is_some()
        }),
        "Paimon did not issue a bounded Parquet range read"
    );

    for event in &events {
        let path = match event {
            AuditEvent::Stat { path }
            | AuditEvent::List { path }
            | AuditEvent::Read { path, .. } => path,
            AuditEvent::Denied { .. } => continue,
        };
        let exact_file = seeded_paths.contains(path);
        let expected_missing_probe = expected_missing_probes.contains(path.as_str());
        let fixture_directory = path == "/"
            || path.is_empty()
            || seeded_paths.iter().any(|candidate| {
                candidate.starts_with(&format!("{}/", path.trim_end_matches('/')))
            });
        ensure!(
            exact_file || expected_missing_probe || fixture_directory,
            "Paimon touched an object outside the seeded table closure: {path}"
        );
    }

    let denied: BTreeSet<_> = events
        .iter()
        .filter_map(|event| match event {
            AuditEvent::Denied { operation } => Some(*operation),
            _ => None,
        })
        .collect();
    ensure!(
        ["write", "delete", "create_dir", "rename"]
            .into_iter()
            .all(|operation| denied.contains(operation)),
        "not every mutation surface reached the deny boundary: {denied:?}"
    );

    let read_paths: BTreeSet<_> = read_events
        .iter()
        .map(|(path, _, _)| (*path).clone())
        .collect();
    let bounded_ranges = read_events
        .iter()
        .filter(|(_, range, _)| !range.is_full() && range.size().is_some())
        .count();

    println!("PAIMON_SPIKE_OK");
    println!("paimon_rust_head=403a2b2e9bfc4ea66cd7e633619f1460efd18bc8");
    println!("snapshot_id={}", latest.id());
    println!("schema_id={}", schema.id());
    println!("row_count={row_count}");
    println!("seeded_objects={}", seeded_paths.len());
    println!("audited_events={}", events.len());
    println!("audited_read_paths={}", read_paths.len());
    println!("bounded_ranges={bounded_ranges}");
    println!("denied_mutations={denied:?}");
    for path in read_paths {
        println!("read_path={path}");
    }

    Ok(())
}
