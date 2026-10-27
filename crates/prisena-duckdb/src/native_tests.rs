use super::*;
use std::ffi::CString;
use std::fs;
use std::io;
use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixDatagram;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};

#[path = "native_scan_tests.rs"]
mod scans;

// Independent fixtures share the production process-wide database cap. Keep
// their admission separate while preserving each test's own scan concurrency.
static NATIVE_FIXTURES: Mutex<()> = Mutex::new(());

fn native_fixture_guard() -> std::sync::MutexGuard<'static, ()> {
    NATIVE_FIXTURES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

const CHILD_LANE: RawFd = 198;
const HELPER: &str = "native::tests::confined_catalog_helper";

struct FixtureWriter {
    database: ffi::duckdb_database,
    connection: ffi::duckdb_connection,
}
impl FixtureWriter {
    fn try_open(path: &Path) -> Result<Self> {
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let config = Config::new()?;
        if unsafe {
            ffi::duckdb_set_config(config.0, c"access_mode".as_ptr(), c"READ_WRITE".as_ptr())
        } != SUCCESS
        {
            return Err(Error::new(
                ErrorCode::NativeConfiguration,
                "fixture-writer-config",
            ));
        }
        let mut writer = Self {
            database: ptr::null_mut(),
            connection: ptr::null_mut(),
        };
        let mut error = ptr::null_mut();
        let status = unsafe {
            ffi::duckdb_open_ext(path.as_ptr(), &mut writer.database, config.0, &mut error)
        };
        let failure = native_failure(ErrorCode::NativeOpen, "fixture-writer", error);
        unsafe {
            ffi::duckdb_free(error.cast());
        }
        if status != SUCCESS {
            return Err(failure);
        }
        if unsafe { ffi::duckdb_connect(writer.database, &mut writer.connection) } != SUCCESS {
            return Err(Error::new(ErrorCode::NativeOpen, "fixture-connect"));
        }
        Ok(writer)
    }
    fn open(path: &Path) -> Self {
        Self::try_open(path).unwrap()
    }
    fn execute(&mut self, sql: &str) {
        // Arbitrary SQL is confined to this private disposable fixture writer.
        let sql = CString::new(sql).unwrap();
        let mut result = unsafe { std::mem::zeroed() };
        let status = unsafe { ffi::duckdb_query(self.connection, sql.as_ptr(), &mut result) };
        let failure = native_failure(ErrorCode::NativeQuery, "test-fixture", unsafe {
            ffi::duckdb_result_error(&mut result)
        });
        unsafe {
            ffi::duckdb_destroy_result(&mut result);
        }
        assert_eq!(status, SUCCESS, "{failure}");
    }
}
impl Drop for FixtureWriter {
    fn drop(&mut self) {
        unsafe {
            ffi::duckdb_disconnect(&mut self.connection);
            ffi::duckdb_close(&mut self.database);
        }
    }
}
fn fixture(path: &Path) {
    let mut writer = FixtureWriter::open(path);
    writer.execute("CREATE SCHEMA \"a\"\"b\"; CREATE SCHEMA public; CREATE TABLE \"a\"\"b\".\"data.\"\"table\"(id BIGINT,text VARCHAR,bytes BLOB,ordinary_default INTEGER DEFAULT 7,doubled BIGINT GENERATED ALWAYS AS(id*2)); INSERT INTO \"a\"\"b\".\"data.\"\"table\"(id,text,bytes) VALUES(1,'one','x'),(2,NULL,NULL),(3,'three','z'); CREATE TABLE public.data(flag BOOLEAN,value DOUBLE); CREATE TABLE doomed(i INTEGER); CREATE VIEW invalid_view AS SELECT * FROM doomed; DROP TABLE doomed; CREATE MACRO duckdb_tables() AS TABLE SELECT 'spoofed'::VARCHAR AS table_name; CREATE MACRO duckdb_columns() AS TABLE SELECT 'spoofed'::VARCHAR AS column_name; CHECKPOINT");
    writer.execute("CREATE TABLE parent(a BIGINT,b BIGINT,PRIMARY KEY(a,b)); CREATE TABLE child(x BIGINT,y BIGINT,s VARCHAR NOT NULL,UNIQUE(x,y),FOREIGN KEY(x,y) REFERENCES parent(a,b),CHECK(x>=0)); CHECKPOINT");
    writer.execute("INSERT INTO public.data VALUES(true,1.25),(false,2.5),(NULL,NULL);CHECKPOINT");
}
fn control(cancelled: &AtomicBool) -> OperationControl<'_> {
    OperationControl {
        deadline: Instant::now() + Duration::from_secs(10),
        cancelled,
        checkpoint: None,
    }
}

struct ChildGuard(Option<Child>);
impl ChildGuard {
    fn finish(mut self, kill: bool) -> Output {
        let mut child = self.0.take().unwrap();
        if kill {
            let _ = child.kill();
        }
        child.wait_with_output().unwrap()
    }
}
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn send_fd(lane: &UnixDatagram, file: &File) {
    let mut byte = [1_u8];
    let mut vector = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut control = [0_usize; 8];
    let mut message = unsafe { std::mem::zeroed::<libc::msghdr>() };
    message.msg_iov = &mut vector;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = unsafe { libc::CMSG_SPACE(std::mem::size_of::<RawFd>() as u32) };
    unsafe {
        let header = libc::CMSG_FIRSTHDR(&message);
        assert!(!header.is_null());
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        (*header).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<RawFd>() as u32);
        libc::CMSG_DATA(header)
            .cast::<RawFd>()
            .write(file.as_raw_fd());
        assert_eq!(libc::sendmsg(lane.as_raw_fd(), &message, 0), 1);
    }
}
fn receive_fd(lane: &UnixDatagram) -> File {
    let mut byte = [0_u8];
    let mut vector = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut control = [0_usize; 8];
    let mut message = unsafe { std::mem::zeroed::<libc::msghdr>() };
    message.msg_iov = &mut vector;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = std::mem::size_of_val(&control) as u32;
    unsafe {
        assert_eq!(libc::recvmsg(lane.as_raw_fd(), &mut message, 0), 1);
        assert_eq!(byte, [1]);
        assert_eq!(message.msg_flags & libc::MSG_CTRUNC, 0);
        let header = libc::CMSG_FIRSTHDR(&message);
        assert!(!header.is_null());
        assert_eq!((*header).cmsg_level, libc::SOL_SOCKET);
        assert_eq!((*header).cmsg_type, libc::SCM_RIGHTS);
        assert_eq!(
            (*header).cmsg_len,
            libc::CMSG_LEN(std::mem::size_of::<RawFd>() as u32)
        );
        let fd = libc::CMSG_DATA(header).cast::<RawFd>().read();
        let file = File::from_raw_fd(fd);
        assert!(libc::CMSG_NXTHDR(&message, header).is_null());
        assert_eq!(libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC), 0);
        file
    }
}
fn byte(lane: &UnixDatagram) -> io::Result<u8> {
    let mut bytes = [0];
    let n = lane.recv(&mut bytes)?;
    if n != 1 {
        return Err(io::Error::other("missing test handshake"));
    }
    Ok(bytes[0])
}

fn run_confined(mode: &str) {
    let scratch_owner = tempfile::tempdir().unwrap();
    let scratch = scratch_owner.path().canonicalize().unwrap();
    let source_dir = tempfile::tempdir().unwrap();
    let path = if mode == "scratch" {
        scratch.join("catalog.duckdb")
    } else {
        source_dir.path().join("catalog.duckdb")
    };
    fixture(&path);
    let file = File::open(&path).unwrap();
    let mut actual_path = if mode == "ownership" {
        let renamed = source_dir.path().join("renamed.duckdb");
        fs::rename(&path, &renamed).unwrap();
        let mut replacement = FixtureWriter::open(&path);
        replacement.execute("CREATE TABLE replacement(i INTEGER); CHECKPOINT");
        renamed
    } else if mode == "renamed-scratch" {
        scratch.join("renamed-after-delivery.duckdb")
    } else {
        path.clone()
    };
    let original = fs::read(if mode == "renamed-scratch" {
        &path
    } else {
        &actual_path
    })
    .unwrap();
    let mut region = unsafe { std::mem::zeroed::<libc::flock>() };
    region.l_type = libc::F_RDLCK;
    region.l_whence = libc::SEEK_SET as i16;
    assert_eq!(
        unsafe { libc::fcntl(file.as_raw_fd(), libc::F_OFD_SETLK, &region) },
        0
    );
    let (lane, child_lane) = UnixDatagram::pair().unwrap();
    lane.set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    lane.set_write_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let inherited = child_lane.as_raw_fd();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            HELPER,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("PRISENA_DUCKDB_TEST_MODE", mode)
        .env("PRISENA_DUCKDB_TEST_SCRATCH", &scratch)
        .env("RUST_BACKTRACE", "0")
        .env_remove("PRISENA_DUCKDB_TEST_EXTENSION")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if mode == "ambient" {
        command.env(
            "PRISENA_DUCKDB_TEST_EXTENSION",
            read_extension(&source_dir.path().canonicalize().unwrap()),
        );
    }
    // SAFETY: after fork this closure performs only async-signal-safe syscalls.
    // Every source File remains CLOEXEC; only this private test lane survives.
    unsafe {
        command.pre_exec(move || {
            if libc::dup2(inherited, CHILD_LANE) < 0
                || libc::fcntl(CHILD_LANE, libc::F_SETFD, 0) < 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = ChildGuard(Some(command.spawn().unwrap()));
    drop(child_lane);
    assert_eq!(
        byte(&lane).unwrap(),
        1,
        "child must enter production confinement before source delivery"
    );
    send_fd(&lane, &file);
    drop(file);
    if mode == "renamed-scratch" {
        assert_eq!(byte(&lane).unwrap(), 5);
        fs::rename(&path, &actual_path).unwrap();
        lane.send(&[6]).unwrap();
    }
    let event = match byte(&lane) {
        Ok(event) => event,
        Err(error) => {
            let output = child.finish(true);
            panic!(
                "native helper failed: {error}; {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    };
    assert_eq!(
        event, 2,
        "native owner must be live before lock/source checks"
    );
    assert!(
        FixtureWriter::try_open(&actual_path).is_err(),
        "real writer must remain blocked after sender FD close"
    );
    let mut replacement_image = None;
    if mode == "after-open-rename" {
        let moved = source_dir.path().join("renamed-after-native-open.duckdb");
        fs::rename(&actual_path, &moved).unwrap();
        actual_path = moved;
    } else if mode == "after-open-replacement" {
        let replacement = source_dir
            .path()
            .join("replacement-after-native-open.duckdb");
        {
            let mut writer = FixtureWriter::open(&replacement);
            writer.execute("CREATE TABLE replacement(i INTEGER); CHECKPOINT");
        }
        replacement_image = Some(fs::read(&replacement).unwrap());
        fs::rename(&replacement, &actual_path).unwrap();
    }
    if mode == "changed" {
        File::open(&actual_path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(std::time::SystemTime::UNIX_EPOCH))
            .unwrap();
    }
    lane.send(&[3]).unwrap();
    let event = match byte(&lane) {
        Ok(event) => event,
        Err(error) => {
            let output = child.finish(true);
            panic!(
                "native helper failed: {error}; {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    };
    assert_eq!(event, 4);
    let output = child.finish(false);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    drop(FixtureWriter::open(&actual_path));
    assert_eq!(
        fs::read(&actual_path).unwrap(),
        replacement_image.unwrap_or(original)
    );
}

#[test]
fn qualified_catalog_ignores_shadow_macros_and_never_binds_invalid_views() {
    let _native_test_guard = native_fixture_guard();
    run_confined("catalog");
}
#[test]
fn original_source_is_retained_across_rename_and_last_native_owner_closes_it() {
    let _native_test_guard = native_fixture_guard();
    run_confined("ownership");
}
#[test]
fn rename_after_native_open_preserves_the_held_original_revision() {
    let _native_test_guard = native_fixture_guard();
    run_confined("after-open-rename");
}
#[test]
fn rename_over_after_native_open_preserves_the_unlinked_original_revision() {
    let _native_test_guard = native_fixture_guard();
    run_confined("after-open-replacement");
}
#[test]
fn bounds_and_database_bound_ids_do_not_publish_partial_catalogs() {
    let _native_test_guard = native_fixture_guard();
    run_confined("bounds");
}
#[test]
fn original_byte_witness_refuses_lossy_nul_names_before_admission() {
    let _native_test_guard = native_fixture_guard();
    run_confined("nul");
}
#[test]
fn fresh_source_fence_refuses_changed_original_file() {
    let _native_test_guard = native_fixture_guard();
    run_confined("changed");
}

#[test]
fn source_inside_allowed_worker_scratch_keeps_the_exact_fd_locator() {
    let _native_test_guard = native_fixture_guard();
    run_confined("scratch");
}
#[test]
fn post_delivery_rename_into_allowed_scratch_keeps_the_exact_fd_locator() {
    let _native_test_guard = native_fixture_guard();
    run_confined("renamed-scratch");
}
#[test]
fn unrelated_read_directory_grant_cannot_change_fd_normalization() {
    let _native_test_guard = native_fixture_guard();
    run_confined("ambient");
}

#[test]
fn projected_rows_after_scm_delivery_use_the_existing_worker_confinement() {
    let _native_test_guard = native_fixture_guard();
    run_confined("rows");
}

#[test]
#[ignore = "private subprocess role; launched by native tests after fixture setup"]
fn confined_catalog_helper() {
    let _native_test_guard = native_fixture_guard();
    let mode = std::env::var("PRISENA_DUCKDB_TEST_MODE").unwrap();
    assert!(
        [
            "catalog",
            "ownership",
            "bounds",
            "nul",
            "changed",
            "scratch",
            "renamed-scratch",
            "ambient",
            "after-open-rename",
            "after-open-replacement",
            "rows"
        ]
        .contains(&mode.as_str())
    );
    let scratch = std::env::var_os("PRISENA_DUCKDB_TEST_SCRATCH").unwrap();
    let lane = unsafe { UnixDatagram::from_raw_fd(CHILD_LANE) };
    lane.set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    crate::native_test_sandbox::confine_process(crate::native_test_sandbox::Confinement {
        network: false,
        scratch: Some(scratch.into()),
    })
    .unwrap();
    assert!(crate::native_test_sandbox::is_confined());
    assert!(crate::native_test_sandbox::scratch_directory().is_some());
    let extension = std::env::var("PRISENA_DUCKDB_TEST_EXTENSION")
        .ok()
        .map(|token| crate::native_test_sandbox::SandboxExtension::consume(&token).unwrap());
    lane.send(&[1]).unwrap();
    let file = receive_fd(&lane);
    let fd = file.as_raw_fd();
    let source = Arc::new(file);
    if mode == "renamed-scratch" {
        lane.send(&[5]).unwrap();
        assert_eq!(byte(&lane).unwrap(), 6);
    }
    let cancelled = AtomicBool::new(false);
    let control = control(&cancelled);
    if mode == "bounds" {
        let error = Database::open(
            source.clone(),
            OpenLimits {
                columns_per_table: 4,
                ..OpenLimits::default()
            },
            &control,
        )
        .err()
        .unwrap();
        assert_eq!(error.code, ErrorCode::CatalogLimit);
        let error = Database::open(
            source.clone(),
            OpenLimits {
                constraints_per_table: 1,
                ..OpenLimits::default()
            },
            &control,
        )
        .err()
        .unwrap();
        assert_eq!(error.code, ErrorCode::CatalogLimit);
        let error = Database::open(
            source.clone(),
            OpenLimits {
                constraints: 1,
                ..OpenLimits::default()
            },
            &control,
        )
        .err()
        .unwrap();
        assert_eq!(error.code, ErrorCode::CatalogLimit);
    }
    let database = Database::open(source, OpenLimits::default(), &control).unwrap();
    lane.send(&[2]).unwrap();
    assert_eq!(byte(&lane).unwrap(), 3);
    match mode.as_str() {
        "rows" => {
            let id = database
                .catalog()
                .tables()
                .find(|table| table.schema() == "public" && table.name() == "data")
                .unwrap()
                .id();
            let (account, retirement) = ScanAccount::new(crate::ScanLimits::default(), ()).unwrap();
            let mut cursor = database.scan(id, &[1, 0, 1], account, &control).unwrap();
            let stop = cursor.stop_handle().unwrap();
            let batch = cursor.next_batch(&control).unwrap().unwrap();
            assert_eq!(batch.num_rows(), 3);
            assert_eq!(batch.num_columns(), 3);
            assert_eq!(batch.column(0), batch.column(2));
            let numbers = batch
                .column(0)
                .as_any()
                .downcast_ref::<arrow_array::Float64Array>()
                .unwrap();
            assert_eq!(numbers.value(0), 1.25);
            assert_eq!(numbers.value(1), 2.5);
            assert!(arrow_array::Array::is_null(numbers, 2));
            assert!(cursor.next_batch(&control).unwrap().is_none());
            drop(batch);
            drop(stop);
            retirement.retire().unwrap();
            let (account, retirement) = ScanAccount::new(crate::ScanLimits::default(), ()).unwrap();
            let mut cursor = database.scan(id, &[], account, &control).unwrap();
            let batch = cursor.next_batch(&control).unwrap().unwrap();
            assert_eq!((batch.num_columns(), batch.num_rows()), (0, 3));
            drop(batch);
            cursor.close().unwrap();
            retirement.retire().unwrap();
            database.check_source(&control).unwrap();
            drop(database);
            assert_eq!(unsafe { libc::fcntl(fd, libc::F_GETFD) }, -1);
        }
        "catalog" => {
            let catalog = database.catalog();
            assert!(catalog.schemas().any(|s| s.name() == "a\"b"));
            let table = catalog
                .tables()
                .find(|t| t.schema() == "a\"b" && t.name() == "data.\"table")
                .unwrap();
            assert_eq!(table.kind(), ObjectKind::BaseTable);
            let columns = table.columns().collect::<Vec<_>>();
            assert_eq!(columns.len(), 5);
            assert_eq!(columns[0].name(), "id");
            assert_eq!(columns[0].support(), TypeSupport::from_capi_type(5));
            assert!(!columns[0].generated());
            assert!(!columns[0].has_default());
            assert!(columns[3].has_default());
            assert!(!columns[3].generated());
            assert!(columns[4].generated());
            assert!(!columns[4].has_default());
            assert_eq!(table.row_availability(), RowAvailability::GeneratedColumn);
            let view = catalog
                .tables()
                .find(|t| t.name() == "invalid_view")
                .unwrap();
            assert_eq!(view.row_availability(), RowAvailability::View);
            assert_eq!(view.columns().len(), 0);
            assert!(!view.constraints_collected());
            assert_eq!(view.constraints().len(), 0);
            let parent = catalog
                .tables()
                .find(|table| table.name() == "parent")
                .unwrap();
            assert!(parent.constraints_collected());
            let primary = parent
                .constraints()
                .find(|c| c.kind() == ConstraintKind::PrimaryKey)
                .unwrap();
            assert_eq!(primary.columns().collect::<Vec<_>>(), ["a", "b"]);
            assert!(
                !parent
                    .constraints()
                    .any(|c| c.kind() == ConstraintKind::ForeignKey),
                "derived backreference is not a declared FK"
            );
            let child = catalog
                .tables()
                .find(|table| table.name() == "child")
                .unwrap();
            let unique = child
                .constraints()
                .find(|c| c.kind() == ConstraintKind::Unique)
                .unwrap();
            assert_eq!(unique.columns().collect::<Vec<_>>(), ["x", "y"]);
            let foreign = child
                .constraints()
                .find(|c| c.kind() == ConstraintKind::ForeignKey)
                .unwrap();
            assert_eq!(foreign.columns().collect::<Vec<_>>(), ["x", "y"]);
            assert_eq!(foreign.foreign_table(), Some("parent"));
            assert!(foreign.foreign_columns_known());
            assert_eq!(foreign.foreign_columns().collect::<Vec<_>>(), ["a", "b"]);
            let check = child
                .constraints()
                .find(|c| c.kind() == ConstraintKind::Check)
                .unwrap();
            assert!(check.expression().is_some());
            assert!(!check.columns_complete());
            assert!(check.normalized_text().starts_with("CHECK("));
            let not_null = child
                .constraints()
                .find(|c| c.kind() == ConstraintKind::NotNull && c.columns().eq(["s"]))
                .unwrap();
            assert!(not_null.normalized_text().contains("NOT NULL"));
            assert!(!catalog.tables().any(|t| t.name() == "spoofed"));
            database.check_source(&control).unwrap();
            drop(database);
        }
        "ownership" => {
            assert!(
                database
                    .catalog()
                    .tables()
                    .any(|t| t.name() == "data.\"table")
            );
            assert!(
                !database
                    .catalog()
                    .tables()
                    .any(|t| t.name() == "replacement")
            );
            let alias = database.share().unwrap();
            drop(database);
            assert!(unsafe { libc::fcntl(fd, libc::F_GETFD) } >= 0);
            drop(alias);
            assert_eq!(unsafe { libc::fcntl(fd, libc::F_GETFD) }, -1);
        }
        "bounds" => {
            let id = database.catalog().tables().next().unwrap().id();
            let original = database.owner.get().native.lock().unwrap().source.clone();
            let other = Database::open(original, OpenLimits::default(), &control).unwrap();
            assert!(database.table(id).is_ok());
            assert_eq!(
                other.table(id).err().unwrap().code,
                ErrorCode::InvalidProjection
            );
            drop(other);
            cancelled.store(true, Ordering::Release);
            assert_eq!(
                database.check_source(&control).err().unwrap().code,
                ErrorCode::Cancelled
            );
            cancelled.store(false, Ordering::Release);
            let expired = OperationControl {
                deadline: Instant::now(),
                cancelled: &cancelled,
                checkpoint: None,
            };
            assert_eq!(
                database.check_source(&expired).err().unwrap().code,
                ErrorCode::DeadlineExceeded
            );
            drop(database);
        }
        "nul" => {
            let native = database.owner.get().native.lock().unwrap();
            let connection = Connection::new(&native, &control).unwrap();
            let mut result=connection.query(c"SELECT 'a' || system.main.chr(0) || 'b',system.main.octet_length(system.main.encode('a' || system.main.chr(0) || 'b'))").unwrap();
            assert_eq!(result.shape(2, 1).unwrap(), 1);
            assert_eq!(result.text(0, 0, 1024).unwrap(), "a");
            assert_eq!(
                result.identifier(0, 0, 1, 1024).err().unwrap().code,
                ErrorCode::InvalidIdentifier
            );
            drop(result);
            drop(connection);
            drop(native);
            drop(database);
        }
        "changed" => {
            assert_eq!(
                database.check_source(&control).err().unwrap().code,
                ErrorCode::SourceChanged
            );
            drop(database);
        }
        "after-open-rename" | "after-open-replacement" => {
            database.check_source(&control).unwrap();
            let original = {
                let native = database.owner.get().native.lock().unwrap();
                if mode == "after-open-replacement" {
                    assert_eq!(native.source.metadata().unwrap().nlink(), 0);
                }
                Arc::clone(&native.source)
            };
            // A fresh native instance must still read the original FD's actual
            // catalog, not return only an earlier cached metadata projection.
            let fresh = Database::open(original, OpenLimits::default(), &control).unwrap();
            assert!(
                fresh
                    .catalog()
                    .tables()
                    .any(|table| table.name() == "data.\"table")
            );
            assert!(
                !fresh
                    .catalog()
                    .tables()
                    .any(|table| table.name() == "replacement")
            );
            fresh.check_source(&control).unwrap();
            drop(fresh);
            drop(database);
        }
        "scratch" | "renamed-scratch" | "ambient" => {
            assert!(
                database
                    .catalog()
                    .tables()
                    .any(|t| t.name() == "data.\"table")
            );
            database.check_source(&control).unwrap();
            drop(database);
        }
        _ => unreachable!(),
    }
    lane.send(&[4]).unwrap();
    drop(extension);
}

fn read_extension(path: &Path) -> String {
    unsafe extern "C" {
        fn sandbox_extension_issue_file(
            class: *const c_char,
            path: *const c_char,
            flags: u32,
        ) -> *mut c_char;
    }
    let path = CString::new(path.as_os_str().as_bytes()).unwrap();
    let pointer = unsafe {
        sandbox_extension_issue_file(c"com.apple.app-sandbox.read".as_ptr(), path.as_ptr(), 0)
    };
    assert!(!pointer.is_null());
    let token = unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .unwrap()
        .to_owned();
    unsafe {
        libc::free(pointer.cast());
    }
    assert!(prisena_format_plugin_contract::grpc::valid_sandbox_extension(&token));
    token
}

#[test]
fn numeric_original_basename_cannot_redirect_to_another_live_descriptor() {
    let _native_test_guard = native_fixture_guard();
    let directory = tempfile::tempdir().unwrap();
    let decoy_path = directory.path().join("decoy.duckdb");
    {
        let mut writer = FixtureWriter::open(&decoy_path);
        writer.execute("CREATE TABLE replacement(i INTEGER); CHECKPOINT");
    }
    let decoy = File::open(&decoy_path).unwrap();
    let selected_path = directory.path().join(decoy.as_raw_fd().to_string());
    fixture(&selected_path);
    let selected = Arc::new(File::open(&selected_path).unwrap());
    assert_ne!(selected.as_raw_fd(), decoy.as_raw_fd());
    let cancelled = AtomicBool::new(false);
    let database = Database::open(selected, OpenLimits::default(), &control(&cancelled)).unwrap();
    assert!(
        database
            .catalog()
            .tables()
            .any(|t| t.name() == "data.\"table")
    );
    assert!(
        !database
            .catalog()
            .tables()
            .any(|t| t.name() == "replacement")
    );
}

#[test]
fn read_write_source_and_cancelled_jobs_refuse_before_any_native_open() {
    let _native_test_guard = native_fixture_guard();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("plain");
    fs::write(&path, b"not a database").unwrap();
    let cancelled = AtomicBool::new(false);
    let error = Database::open(
        Arc::new(File::options().read(true).write(true).open(&path).unwrap()),
        OpenLimits::default(),
        &control(&cancelled),
    )
    .err()
    .unwrap();
    assert_eq!(error.code, ErrorCode::WrongSourceKind);
    cancelled.store(true, Ordering::Release);
    assert_eq!(
        Database::open(
            Arc::new(File::open(&path).unwrap()),
            OpenLimits::default(),
            &control(&cancelled)
        )
        .err()
        .unwrap()
        .code,
        ErrorCode::Cancelled
    );
}

#[test]
fn public_type_ids_match_the_pinned_v1_constants() {
    let _native_test_guard = native_fixture_guard();
    for (id, expected) in [
        (ffi::DUCKDB_TYPE_DUCKDB_TYPE_BOOLEAN, 1),
        (ffi::DUCKDB_TYPE_DUCKDB_TYPE_BIGINT, 5),
        (ffi::DUCKDB_TYPE_DUCKDB_TYPE_VARCHAR, 17),
        (ffi::DUCKDB_TYPE_DUCKDB_TYPE_BLOB, 18),
        (ffi::DUCKDB_TYPE_DUCKDB_TYPE_TIMESTAMP_NS, 22),
        (ffi::DUCKDB_TYPE_DUCKDB_TYPE_SQLNULL, 36),
    ] {
        assert_eq!(id, expected);
    }
    assert!(matches!(
        TypeSupport::from_capi_type(ffi::DUCKDB_TYPE_DUCKDB_TYPE_STRUCT),
        TypeSupport::Unsupported { .. }
    ));
}

#[test]
fn borrowed_job_checkpoint_is_checked_without_a_polling_task() {
    let _native_test_guard = native_fixture_guard();
    let cancelled = AtomicBool::new(false);
    let calls = std::cell::Cell::new(0);
    let checkpoint = || {
        calls.set(calls.get() + 1);
        Err(Error::new(
            ErrorCode::SourceChanged,
            "real-job-source-checkpoint",
        ))
    };
    let control = OperationControl {
        deadline: Instant::now() + Duration::from_secs(10),
        cancelled: &cancelled,
        checkpoint: Some(&checkpoint),
    };
    assert_eq!(
        control.check_live().err().unwrap().code,
        ErrorCode::SourceChanged
    );
    assert_eq!(calls.get(), 1);
}
