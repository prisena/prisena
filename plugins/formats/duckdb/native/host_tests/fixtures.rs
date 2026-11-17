//! Shared DuckDB fixture, native capacity lock and Host Session helpers.
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::DirBuilderExt;
#[cfg(feature = "query")]
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use prisena_core::{
    FormatJobTarget, LocalSourceSelection, PrivateFormatPayload, SessionReferenceKind,
};
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_format_plugin_host::FrozenHostJobPolicy;
use prisena_model::document::{Block, DocumentPageResultV1, OpenDocumentResultV1, Page, Value};
use prisena_plugin_harness::state;

use crate::host_query_tests::plugin_test_support::HostedPlugin;

#[cfg(feature = "query")]
pub(crate) const QUERY: &str = "duckdb.query";
pub(crate) const INPUT: &[u8] =
    include_bytes!("../../../../../test-data/duckdb-metadata-small.duckdb");
pub(super) const OPEN: &str = "duckdb.open.v1";
const CATALOG: &str = "duckdb.catalog.v1";
static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);
pub(crate) static NATIVE: Mutex<()> = Mutex::new(());

pub(crate) struct Source {
    root: PathBuf,
    pub(crate) path: PathBuf,
}
impl Source {
    pub(crate) fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "prisena-duckdb-host-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_SOURCE.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let root = root.canonicalize().unwrap();
        let path = root.join("metadata.duckdb");
        std::fs::write(&path, INPUT).unwrap();
        Self { root, path }
    }
    pub(super) fn sibling(&self, suffix: &str) -> PathBuf {
        self.root.join(format!("metadata.duckdb{suffix}"))
    }
    pub(crate) fn writer(&self) -> File {
        OpenOptions::new().write(true).open(&self.path).unwrap()
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
pub(super) fn ofd(file: &File, kind: libc::c_short) -> io::Result<()> {
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = kind;
    lock.l_whence = libc::SEEK_SET as libc::c_short;
    // Darwin F_OFD_SETLK, the same admitted nonblocking whole-file primitive.
    if unsafe { libc::fcntl(file.as_raw_fd(), 90, &mut lock) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
pub(super) fn excluded(writer: &File) {
    let error = ofd(writer, libc::F_WRLCK).expect_err("the delivered original OFD is still leased");
    assert!(matches!(
        error.raw_os_error(),
        Some(libc::EAGAIN | libc::EACCES)
    ));
}
pub(super) fn writer_available(writer: &File) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match ofd(writer, libc::F_WRLCK) {
            Ok(()) => return,
            Err(error) if matches!(error.raw_os_error(), Some(libc::EAGAIN | libc::EACCES)) => {
                assert!(
                    Instant::now() < deadline,
                    "a source owner still excludes the writer"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("writer probe failed: {error}"),
        }
    }
}
pub(super) fn submit(
    hosted: &HostedPlugin,
    source: &Source,
    id: &str,
    policy: FrozenHostJobPolicy,
) -> Result<String, prisena_core::SelectedHostError> {
    hosted.workbench.accept_local_source(
        OPEN,
        id,
        LocalSourceSelection::StandaloneFile(&source.path),
    )?;
    hosted.workbench.submit_job(
        OPEN,
        &FormatJobTarget::Opening {
            open_request_id: id.into(),
        },
        PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
        policy,
    )
}
pub(super) fn claim(hosted: &HostedPlugin, job: &str) -> (String, OpenDocumentResultV1) {
    let terminal = hosted.wait_terminal(job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(job).unwrap().unwrap();
    assert!(result.query_run.is_none());
    assert!(result.generation_result.is_none());
    let document: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    document.validate().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    (session, document)
}
pub(super) fn project(hosted: &HostedPlugin, session: &str, request: serde_json::Value) -> Page {
    let value = hosted.project(CATALOG, session, &serde_json::to_vec(&request).unwrap());
    let result: DocumentPageResultV1 = serde_json::from_value(value).unwrap();
    result.validate().unwrap();
    result.page
}
pub(super) fn rows(page: &Page) -> &[Vec<Value>] {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(rows.as_slice()),
            _ => None,
        })
        .unwrap()
}
pub(crate) fn release(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, SessionReferenceKind::File)
            .unwrap()
    );
    assert!(hosted.workbench.session_presentation(session).is_err());
}

#[cfg(feature = "query")]
pub(crate) fn opened(
    hosted: &HostedPlugin,
    source: &Source,
    id: &str,
) -> (String, OpenDocumentResultV1) {
    let job = submit(hosted, source, id, HostedPlugin::policy()).unwrap();
    let (session, open) = claim(hosted, &job);
    let catalog = open
        .overview
        .query_catalog
        .as_ref()
        .expect("activated real Open hints");
    catalog.validate().unwrap();
    assert_eq!(catalog.tables.len(), 3, "three stored tables, not the view");
    assert!(hosted.describes_function(QUERY) && hosted.describes_function("duckdb.preview"));
    (session, open)
}

#[cfg(feature = "query")]
pub(crate) fn source_fds(source: &Source) -> usize {
    let witness = std::fs::metadata(&source.path).unwrap();
    let mut entries = [libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    }; 4096];
    let capacity = std::mem::size_of_val(&entries);
    let bytes = unsafe {
        libc::proc_pidinfo(
            std::process::id() as i32,
            libc::PROC_PIDLISTFDS,
            0,
            entries.as_mut_ptr().cast(),
            capacity as i32,
        )
    };
    assert!(
        bytes > 0 && (bytes as usize) < capacity,
        "complete bounded actual FD inventory"
    );
    assert_eq!(
        bytes as usize % std::mem::size_of::<libc::proc_fdinfo>(),
        0,
        "complete FD records"
    );
    entries
        .iter()
        .take(bytes as usize / std::mem::size_of::<libc::proc_fdinfo>())
        .filter(|entry| {
            if entry.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
                return false;
            }
            let mut stat: libc::stat = unsafe { std::mem::zeroed() };
            (unsafe { libc::fstat(entry.proc_fd, &mut stat) }) == 0
                && stat.st_dev as u64 == witness.dev()
                && stat.st_ino == witness.ino()
        })
        .count()
}
#[cfg(feature = "query")]
pub(crate) fn source_retired(source: &Source) {
    let end = Instant::now() + Duration::from_secs(10);
    while source_fds(source) != 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        source_fds(source),
        0,
        "native/source/receipt FD aliases retired"
    );
    let writer = source.writer();
    writer_available(&writer);
}
