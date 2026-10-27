//! The native engine sees only fixed catalog statements and a held descriptor.
//! Each ordinary call is serialized; no mutex is retained by a returned view.

use std::ffi::{CStr, c_char};
use std::fs::{File, Metadata};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use libduckdb_sys as ffi;

use crate::admission::{ManagedOwner, ManagedVec};
use crate::{
    Error, ErrorCode, Identifier, ManagedBudget, ManagedBytes, ManagedSnapshot, OpenLimits, Result,
    TypeSupport,
};

#[path = "constraints.rs"]
mod constraints;
pub use constraints::{ConstraintKind, ConstraintView};

#[path = "scan.rs"]
mod scan;
#[path = "scan_schema.rs"]
mod scan_schema;
pub use scan::{ScanAccount, ScanCursor, ScanStopHandle, ScanValueRetirement};

const SUCCESS: ffi::duckdb_state = ffi::duckdb_state_DuckDBSuccess;
static OWNERS: AtomicUsize = AtomicUsize::new(0);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Cooperative checkpoints. Native Open and individual calls can exceed a
/// checkpoint; this is not a kernel or whole-native-allocation deadline.
pub struct OperationControl<'a> {
    pub deadline: Instant,
    pub cancelled: &'a AtomicBool,
    /// Borrow the owning Job/source admission checkpoint. Native calls remain
    /// cooperative; this creates no polling task or interrupt-timeout promise.
    pub checkpoint: Option<&'a dyn Fn() -> Result<()>>,
}
impl OperationControl<'_> {
    pub fn check_live(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(Error::new(ErrorCode::Cancelled, "native-operation"));
        }
        if Instant::now() >= self.deadline {
            return Err(Error::new(ErrorCode::DeadlineExceeded, "native-operation"));
        }
        if let Some(checkpoint) = self.checkpoint {
            checkpoint()?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SourceStamp {
    device: u64,
    inode: u64,
    bytes: u64,
    modified: i64,
    modified_ns: i64,
}
impl SourceStamp {
    fn of(m: &Metadata) -> Self {
        Self {
            device: m.dev(),
            inode: m.ino(),
            bytes: m.len(),
            modified: m.mtime(),
            modified_ns: m.mtime_nsec(),
        }
    }
}

struct OwnerPermit;
impl OwnerPermit {
    fn acquire() -> Result<Self> {
        OWNERS
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < 4).then_some(n + 1)
            })
            .map_err(|_| Error::new(ErrorCode::NativeOwnerLimit, "native-databases"))?;
        Ok(Self)
    }
}
impl Drop for OwnerPermit {
    fn drop(&mut self) {
        OWNERS.fetch_sub(1, Ordering::AcqRel);
    }
}

struct NativeDatabase {
    raw: ffi::duckdb_database,
    // Drop explicitly closes raw before these original source/permit owners.
    source: Arc<File>,
    stamp: SourceStamp,
    _permit: OwnerPermit,
}
// SAFETY: raw is never exposed, and every native operation is protected by
// Owner.native's mutex. Last-owner Drop has exclusive access and closes first.
unsafe impl Send for NativeDatabase {}
impl Drop for NativeDatabase {
    fn drop(&mut self) {
        unsafe {
            ffi::duckdb_close(&mut self.raw);
        }
    }
}
impl NativeDatabase {
    fn check_source(&self) -> Result<()> {
        let m = self
            .source
            .metadata()
            .map_err(|_| Error::new(ErrorCode::SourceChanged, "source-stat"))?;
        if SourceStamp::of(&m) != self.stamp {
            return Err(Error::new(ErrorCode::SourceChanged, "source-revision"));
        }
        Ok(())
    }
}

struct Config(ffi::duckdb_config);
impl Drop for Config {
    fn drop(&mut self) {
        unsafe {
            ffi::duckdb_destroy_config(&mut self.0);
        }
    }
}
impl Config {
    fn new() -> Result<Self> {
        let mut config = Self(ptr::null_mut());
        if unsafe { ffi::duckdb_create_config(&mut config.0) } != SUCCESS {
            return Err(Error::new(ErrorCode::NativeConfiguration, "create-config"));
        }
        for (name, value) in [
            (c"access_mode", c"READ_ONLY"),
            (c"temp_directory", c""),
            (c"enable_external_access", c"false"),
            (c"autoinstall_known_extensions", c"false"),
            (c"autoload_known_extensions", c"false"),
            (c"allow_community_extensions", c"false"),
            (c"allow_unsigned_extensions", c"false"),
            (c"allow_persistent_secrets", c"false"),
            (c"allow_unredacted_secrets", c"false"),
            (c"threads", c"1"),
            (c"memory_limit", c"64MiB"),
            (c"max_temp_directory_size", c"0B"),
            (c"max_execution_time", c"5000"),
        ] {
            if unsafe { ffi::duckdb_set_config(config.0, name.as_ptr(), value.as_ptr()) } != SUCCESS
            {
                return Err(Error::new(
                    ErrorCode::NativeConfiguration,
                    "required-config",
                ));
            }
        }
        Ok(config)
    }
}

/// Ephemeral connection. It cannot escape the call-mutex scope or outlive the
/// borrowed native database. Independent future scans use independent handles.
struct Connection<'a> {
    raw: ffi::duckdb_connection,
    _database: &'a NativeDatabase,
    control: &'a OperationControl<'a>,
}
impl<'a> Connection<'a> {
    fn new(database: &'a NativeDatabase, control: &'a OperationControl<'a>) -> Result<Self> {
        control.check_live()?;
        let mut result = Self {
            raw: ptr::null_mut(),
            _database: database,
            control,
        };
        if unsafe { ffi::duckdb_connect(database.raw, &mut result.raw) } != SUCCESS {
            return Err(Error::new(ErrorCode::NativeOpen, "connect"));
        }
        Ok(result)
    }
    fn query(&self, sql: &CStr) -> Result<NativeResult<'_>> {
        self.control.check_live()?;
        // All-zero is the documented empty result state; destroy also runs on
        // errors. A result borrows this connection and cannot outlive its FD.
        let mut result = NativeResult {
            raw: unsafe { std::mem::zeroed() },
            _connection: self,
        };
        if unsafe { ffi::duckdb_query(self.raw, sql.as_ptr(), &mut result.raw) } != SUCCESS {
            return Err(native_failure(
                ErrorCode::NativeQuery,
                "fixed-catalog",
                unsafe { ffi::duckdb_result_error(&mut result.raw) },
            ));
        }
        self.control.check_live()?;
        Ok(result)
    }
}
impl Drop for Connection<'_> {
    fn drop(&mut self) {
        unsafe {
            ffi::duckdb_disconnect(&mut self.raw);
        }
    }
}
struct NativeResult<'a> {
    raw: ffi::duckdb_result,
    _connection: &'a Connection<'a>,
}
impl Drop for NativeResult<'_> {
    fn drop(&mut self) {
        unsafe {
            ffi::duckdb_destroy_result(&mut self.raw);
        }
    }
}
impl NativeResult<'_> {
    fn shape(&mut self, columns: u64, maximum_rows: usize) -> Result<usize> {
        let rows = unsafe { ffi::duckdb_row_count(&mut self.raw) };
        if unsafe { ffi::duckdb_column_count(&mut self.raw) } != columns
            || rows > maximum_rows as u64
        {
            return Err(Error::new(ErrorCode::CatalogLimit, "catalog-result-shape"));
        }
        Ok(rows as usize)
    }
    fn kind(&mut self, col: u64, row: u64, expected: u32) -> Result<()> {
        if unsafe { ffi::duckdb_column_type(&mut self.raw, col) } != expected
            || unsafe { ffi::duckdb_value_is_null(&mut self.raw, col, row) }
        {
            return Err(Error::new(ErrorCode::NativeProtocol, "catalog-value-type"));
        }
        Ok(())
    }
    fn number(&mut self, col: u64, row: u64) -> Result<u64> {
        self.kind(col, row, ffi::DUCKDB_TYPE_DUCKDB_TYPE_BIGINT)?;
        let value = unsafe { ffi::duckdb_value_int64(&mut self.raw, col, row) };
        u64::try_from(value)
            .map_err(|_| Error::new(ErrorCode::NativeProtocol, "negative-catalog-number"))
    }
    fn boolean(&mut self, col: u64, row: u64) -> Result<bool> {
        self.kind(col, row, ffi::DUCKDB_TYPE_DUCKDB_TYPE_BOOLEAN)?;
        Ok(unsafe { ffi::duckdb_value_boolean(&mut self.raw, col, row) })
    }
    fn text(&mut self, col: u64, row: u64, maximum: usize) -> Result<&str> {
        self.kind(col, row, ffi::DUCKDB_TYPE_DUCKDB_TYPE_VARCHAR)?;
        // Borrowed native storage avoids another native copied string. The
        // result stays live and the actual length is checked before Rust copy.
        let value = unsafe { ffi::duckdb_value_string_internal(&mut self.raw, col, row) };
        if value.size > maximum as u64 || (value.size != 0 && value.data.is_null()) {
            return Err(Error::new(ErrorCode::CatalogLimit, "catalog-field"));
        }
        let bytes = if value.size == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(value.data.cast::<u8>(), value.size as usize) }
        };
        std::str::from_utf8(bytes)
            .map_err(|_| Error::new(ErrorCode::NativeProtocol, "catalog-utf8"))
    }
    fn identifier(&mut self, col: u64, row: u64, length_col: u64, maximum: usize) -> Result<&str> {
        // The pinned legacy VARCHAR API uses strlen. Compare an independently
        // projected original string_t byte count BEFORE accepting a name, so
        // malformed embedded-NUL metadata cannot become another identifier.
        let original_bytes = self.number(length_col, row)?;
        let value = self.text(col, row, maximum)?;
        if original_bytes != value.len() as u64 {
            return Err(Error::new(
                ErrorCode::InvalidIdentifier,
                "lossy-native-identifier",
            ));
        }
        Identifier::new(value, maximum)?;
        Ok(value)
    }
}

fn native_failure(code: ErrorCode, subject: &'static str, pointer: *const c_char) -> Error {
    if pointer.is_null() {
        return Error::new(code, subject);
    }
    let mut bytes = [0_u8; 80];
    let mut len = 0;
    // Native API promises NUL-terminated diagnostics; copy at most 80 bytes.
    while len < bytes.len() {
        let b = unsafe { *pointer.add(len) } as u8;
        if b == 0 {
            break;
        }
        bytes[len] = b;
        len += 1;
    }
    let copied = len;
    while std::str::from_utf8(&bytes[..len]).is_err() && len > 0 {
        len -= 1;
    }
    Error::new(code, subject).with_native_prefix(
        std::str::from_utf8(&bytes[..len]).unwrap_or(""),
        copied == bytes.len() || len != copied,
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectKind {
    BaseTable,
    View,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowAvailability {
    Available,
    ReaderNotImplemented,
    GeneratedColumn,
    UnsupportedType,
    View,
}
struct Column {
    name: ManagedBytes,
    support: TypeSupport,
    generated: bool,
    has_default: bool,
}
struct Schema {
    name: ManagedBytes,
    oid: u64,
}
struct Table {
    name: ManagedBytes,
    schema: usize,
    oid: u64,
    kind: ObjectKind,
    columns: ManagedVec<Column>,
    constraints: ManagedVec<constraints::Constraint>,
}
struct Catalog {
    name: ManagedBytes,
    oid: u64,
    schemas: ManagedVec<Schema>,
    tables: ManagedVec<Table>,
}
struct Owner {
    native: Mutex<NativeDatabase>,
    catalog: Catalog,
    budget: ManagedBudget,
    id: u64,
    scans: AtomicUsize,
}

pub struct Database {
    owner: ManagedOwner<Owner>,
}
/// A table ID is bound to this live database. It grants no arbitrary SQL or
/// name-based lookup, and its ordinal is never accepted from a WebView DTO.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TableId {
    owner: u64,
    ordinal: usize,
}
pub struct CatalogView<'a> {
    database: &'a Database,
}
pub struct SchemaView<'a> {
    schema: &'a Schema,
}
pub struct TableView<'a> {
    database: &'a Database,
    ordinal: usize,
    table: &'a Table,
}
pub struct ColumnView<'a> {
    column: &'a Column,
}

impl Database {
    pub fn open(
        source: Arc<File>,
        limits: OpenLimits,
        control: &OperationControl<'_>,
    ) -> Result<Self> {
        let limits = limits.validate()?;
        control.check_live()?;
        let control = OperationControl {
            deadline: control
                .deadline
                .min(Instant::now() + Duration::from_secs(10)),
            cancelled: control.cancelled,
            checkpoint: control.checkpoint,
        };
        if !cfg!(target_os = "macos") {
            return Err(Error::new(
                ErrorCode::UnsupportedPlatform,
                "descriptor-open",
            ));
        }
        let metadata = source
            .metadata()
            .map_err(|_| Error::new(ErrorCode::WrongSourceKind, "source-stat"))?;
        let flags = unsafe { libc::fcntl(source.as_raw_fd(), libc::F_GETFL) };
        if !metadata.is_file() || flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY {
            return Err(Error::new(
                ErrorCode::WrongSourceKind,
                "original-read-only-file",
            ));
        }
        if metadata.len() > limits.source_bytes {
            return Err(Error::new(ErrorCode::SourceTooLarge, "original-file"));
        }
        let budget = ManagedBudget::new(limits.managed_bytes)?;
        let mut database = NativeDatabase {
            raw: ptr::null_mut(),
            source,
            stamp: SourceStamp::of(&metadata),
            _permit: OwnerPermit::acquire()?,
        };
        // Check the public version before borrowing an opaque v1 config as the
        // pinned C++ DBConfig. Full source/build identity remains a build gate;
        // the native source ID is independently checked before publication.
        let version = unsafe { ffi::duckdb_library_version() };
        if version.is_null()
            || crate::EXPECTED_NATIVE_VERSION
                .as_bytes()
                .iter()
                .copied()
                .chain(std::iter::once(0))
                .enumerate()
                .any(|(index, byte)| unsafe { *version.add(index) as u8 } != byte)
        {
            return Err(Error::new(
                ErrorCode::NativeVersionMismatch,
                "library-version",
            ));
        }
        let config = Config::new()?;
        // Host-admitted source policy is a caller precondition; this locator
        // grants no source-parent authority and cannot manufacture WAL proof.
        // The original strong File already lives in database through config,
        // every native handle and native teardown before its final FD Drop.
        let binding = unsafe {
            prisena_duckdb_bind_descriptor_config(
                config.0,
                database.source.as_raw_fd(),
                database.stamp.device,
                database.stamp.inode,
                database.stamp.bytes,
            )
        };
        if binding != 0 {
            return Err(Error::new(
                if binding == 1 {
                    ErrorCode::SourceChanged
                } else {
                    ErrorCode::NativeConfiguration
                },
                "descriptor-locator",
            ));
        }
        // Format the FD into fixed stack storage; no display/original path is
        // accepted and the original owner remains held across open_ext.
        let mut path = StackText::<48>::new();
        use std::fmt::Write;
        write!(&mut path, "/dev/fd/{}", database.source.as_raw_fd())
            .map_err(|_| Error::new(ErrorCode::NativeProtocol, "descriptor-number"))?;
        let mut native_error = ptr::null_mut();
        let status = unsafe {
            ffi::duckdb_open_ext(
                path.c_str()?.as_ptr(),
                &mut database.raw,
                config.0,
                &mut native_error,
            )
        };
        let failure = native_failure(ErrorCode::NativeOpen, "read-only-descriptor", native_error);
        unsafe {
            ffi::duckdb_free(native_error.cast());
        }
        if status != SUCCESS {
            return Err(failure);
        }
        control.check_live()?;
        database.check_source()?;
        let catalog = {
            let connection = Connection::new(&database, &control)?;
            verify_descriptor_path(&connection, path.c_str()?)?;
            verify_runtime(&connection)?;
            connection.query(c"SET lock_configuration = true")?;
            verify_configuration(&connection)?;
            load_catalog(&connection, &budget, limits, &control)?
        };
        control.check_live()?;
        database.check_source()?;
        let id = NEXT_ID
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| Error::new(ErrorCode::CounterOverflow, "database-identity"))?;
        budget.retain_control(crate::admission::NATIVE_MUTEX_BYTES)?;
        let native = Mutex::new(database);
        drop(
            native
                .lock()
                .map_err(|_| Error::new(ErrorCode::NativeUnavailable, "native-call-lock"))?,
        );
        Ok(Self {
            owner: ManagedOwner::new(
                &budget,
                Owner {
                    native,
                    catalog,
                    budget: budget.share()?,
                    id,
                    scans: AtomicUsize::new(0),
                },
            )?,
        })
    }
    pub fn share(&self) -> Result<Self> {
        Ok(Self {
            owner: self.owner.share()?,
        })
    }
    pub fn catalog(&self) -> CatalogView<'_> {
        CatalogView { database: self }
    }
    pub fn managed_snapshot(&self) -> Result<ManagedSnapshot> {
        self.owner.get().budget.snapshot()
    }
    pub fn check_source(&self, control: &OperationControl<'_>) -> Result<()> {
        control.check_live()?;
        let native = self
            .owner
            .get()
            .native
            .lock()
            .map_err(|_| Error::new(ErrorCode::NativeUnavailable, "native-call-lock"))?;
        native.check_source()?;
        control.check_live()
    }
    pub fn table(&self, id: TableId) -> Result<TableView<'_>> {
        if id.owner != self.owner.get().id {
            return Err(Error::new(ErrorCode::InvalidProjection, "foreign-table"));
        }
        let table = self
            .owner
            .get()
            .catalog
            .tables
            .as_slice()
            .get(id.ordinal)
            .ok_or_else(|| Error::new(ErrorCode::InvalidProjection, "table-ordinal"))?;
        Ok(TableView {
            database: self,
            ordinal: id.ordinal,
            table,
        })
    }
}
impl CatalogView<'_> {
    pub fn schemas(&self) -> impl ExactSizeIterator<Item = SchemaView<'_>> {
        self.database
            .owner
            .get()
            .catalog
            .schemas
            .as_slice()
            .iter()
            .map(|schema| SchemaView { schema })
    }
    pub fn tables(&self) -> impl ExactSizeIterator<Item = TableView<'_>> {
        self.database
            .owner
            .get()
            .catalog
            .tables
            .as_slice()
            .iter()
            .enumerate()
            .map(|(ordinal, table)| TableView {
                database: self.database,
                ordinal,
                table,
            })
    }
}
impl SchemaView<'_> {
    pub fn name(&self) -> &str {
        metadata_text(&self.schema.name)
    }
}
impl TableView<'_> {
    pub fn constraints_collected(&self) -> bool {
        self.table.kind == ObjectKind::BaseTable
    }
    pub fn constraints(&self) -> impl ExactSizeIterator<Item = ConstraintView<'_>> {
        self.table
            .constraints
            .as_slice()
            .iter()
            .map(|constraint| ConstraintView {
                table: self.table,
                constraint,
            })
    }
    pub fn id(&self) -> TableId {
        TableId {
            owner: self.database.owner.get().id,
            ordinal: self.ordinal,
        }
    }
    pub fn name(&self) -> &str {
        metadata_text(&self.table.name)
    }
    pub fn schema(&self) -> &str {
        metadata_text(&self.database.owner.get().catalog.schemas.as_slice()[self.table.schema].name)
    }
    pub fn kind(&self) -> ObjectKind {
        self.table.kind
    }
    pub fn row_availability(&self) -> RowAvailability {
        if self.table.kind == ObjectKind::View {
            RowAvailability::View
        } else if self.table.columns.as_slice().iter().any(|c| c.generated) {
            RowAvailability::GeneratedColumn
        } else if self
            .table
            .columns
            .as_slice()
            .iter()
            .any(|c| matches!(c.support, TypeSupport::Unsupported { .. }))
        {
            RowAvailability::UnsupportedType
        } else {
            RowAvailability::Available
        }
    }
    pub fn columns(&self) -> impl ExactSizeIterator<Item = ColumnView<'_>> {
        self.table
            .columns
            .as_slice()
            .iter()
            .map(|column| ColumnView { column })
    }
}
impl ColumnView<'_> {
    pub fn name(&self) -> &str {
        metadata_text(&self.column.name)
    }
    pub fn support(&self) -> TypeSupport {
        self.column.support
    }
    pub fn generated(&self) -> bool {
        self.column.generated
    }
    pub fn has_default(&self) -> bool {
        self.column.has_default
    }
}
fn metadata_text(bytes: &ManagedBytes) -> &str {
    // SAFETY: every catalog name is constructed exclusively by
    // MetadataCopy::name from validated UTF-8; ManagedBytes is immutable.
    unsafe { std::str::from_utf8_unchecked(bytes.as_slice()) }
}

fn verify_runtime(connection: &Connection<'_>) -> Result<()> {
    let mut result =
        connection.query(c"SELECT library_version, source_id FROM system.main.pragma_version()")?;
    if result.shape(2, 1)? != 1
        || result.text(0, 0, 80)? != crate::EXPECTED_NATIVE_VERSION
        || result.text(1, 0, 80)? != crate::EXPECTED_NATIVE_SOURCE_ID
    {
        return Err(Error::new(
            ErrorCode::NativeVersionMismatch,
            "runtime-witness",
        ));
    }
    Ok(())
}

fn verify_descriptor_path(connection: &Connection<'_>, expected: &CStr) -> Result<()> {
    // The native normalized path must still name the exact held FD. A path
    // rewritten by Darwin realpath (including a numeric basename naming some
    // other descriptor) cannot publish even catalog metadata for this source.
    let mut result =
        connection.query(c"SELECT path FROM system.main.duckdb_databases() WHERE NOT internal")?;
    if result.shape(1, 1)? != 1 {
        return Err(Error::new(
            ErrorCode::SourceChanged,
            "native-descriptor-path",
        ));
    }
    let path = result
        .text(0, 0, 48)
        .map_err(|_| Error::new(ErrorCode::SourceChanged, "native-descriptor-path"))?;
    if path.as_bytes() != expected.to_bytes() {
        return Err(Error::new(
            ErrorCode::SourceChanged,
            "native-descriptor-path",
        ));
    }
    Ok(())
}

fn verify_configuration(connection: &Connection<'_>) -> Result<()> {
    const EXPECTED: [(&str, &str); 14] = [
        ("access_mode", "read_only"),
        ("allow_community_extensions", "false"),
        ("allow_persistent_secrets", "false"),
        ("allow_unredacted_secrets", "false"),
        ("allow_unsigned_extensions", "false"),
        ("autoinstall_known_extensions", "false"),
        ("autoload_known_extensions", "false"),
        ("enable_external_access", "false"),
        ("lock_configuration", "true"),
        ("max_execution_time", "5000"),
        ("max_temp_directory_size", "0 bytes"),
        ("memory_limit", "64.0 MiB"),
        ("temp_directory", ""),
        ("threads", "1"),
    ];
    let mut result=connection.query(c"SELECT name,value FROM system.main.duckdb_settings() WHERE name IN ('access_mode','allow_community_extensions','allow_persistent_secrets','allow_unredacted_secrets','allow_unsigned_extensions','autoload_known_extensions','autoinstall_known_extensions','enable_external_access','lock_configuration','max_execution_time','max_temp_directory_size','memory_limit','temp_directory','threads') ORDER BY name")?;
    if result.shape(2, EXPECTED.len())? != EXPECTED.len() {
        return Err(Error::new(ErrorCode::NativeConfiguration, "settings-count"));
    }
    for (row, (name, value)) in EXPECTED.iter().enumerate() {
        if result.text(0, row as u64, 80)? != *name
            || !result.text(1, row as u64, 80)?.eq_ignore_ascii_case(value)
        {
            return Err(
                Error::new(ErrorCode::NativeConfiguration, "settings-witness")
                    .with_diagnostic(name),
            );
        }
    }
    Ok(())
}

struct MetadataCopy<'a> {
    budget: &'a ManagedBudget,
    limits: OpenLimits,
    copied: usize,
}
impl MetadataCopy<'_> {
    fn name(&mut self, value: &str) -> Result<ManagedBytes> {
        Identifier::new(value, self.limits.identifier_bytes)?;
        self.copy(value)
    }
    fn field(&mut self, value: &str) -> Result<ManagedBytes> {
        if value.is_empty() || value.len() > self.limits.field_bytes || value.contains('\0') {
            return Err(Error::new(
                ErrorCode::CatalogLimit,
                "declared-metadata-field",
            ));
        }
        self.copy(value)
    }
    fn copy(&mut self, value: &str) -> Result<ManagedBytes> {
        self.copied = self
            .copied
            .checked_add(value.len())
            .filter(|n| *n <= self.limits.copied_metadata_bytes)
            .ok_or_else(|| Error::new(ErrorCode::CatalogLimit, "copied-metadata"))?;
        self.budget.copy(value.as_bytes())
    }
}
fn load_catalog(
    connection: &Connection<'_>,
    budget: &ManagedBudget,
    limits: OpenLimits,
    control: &OperationControl<'_>,
) -> Result<Catalog> {
    let mut copy = MetadataCopy {
        budget,
        limits,
        copied: 0,
    };
    let (name, oid) = {
        let mut result=connection.query(c"SELECT database_name,database_oid,readonly,type,system.main.octet_length(system.main.encode(database_name)) FROM system.main.duckdb_databases() WHERE NOT internal")?;
        if result.shape(5, 1)? != 1
            || !result.boolean(2, 0)?
            || result.text(3, 0, limits.field_bytes)? != "duckdb"
        {
            return Err(Error::new(
                ErrorCode::NativeProtocol,
                "single-read-only-native-catalog",
            ));
        }
        (
            copy.name(result.identifier(0, 0, 4, limits.identifier_bytes)?)?,
            result.number(1, 0)?,
        )
    };
    let mut schemas = ManagedVec::new(budget, limits.schemas)?;
    {
        let mut result=connection.query(c"SELECT database_oid,schema_name,oid,system.main.octet_length(system.main.encode(schema_name)),parent_schema_oid IS NULL FROM system.main.duckdb_schemas() ORDER BY database_oid,oid")?;
        // System schemas have a small finite independent allowance. Only the
        // selected source's schemas are retained and charged to its own cap.
        let rows = result.shape(5, limits.schemas + 32)?;
        for row in 0..rows as u64 {
            control.check_live()?;
            if result.number(0, row)? != oid {
                continue;
            }
            // QueryBinding's schema is one literal component. Hierarchical
            // schemas need a separately reviewed representation; accepting
            // only their short name would silently alias another namespace.
            if !result.boolean(4, row)? {
                return Err(Error::new(ErrorCode::UnsupportedCatalog, "nested-schema"));
            }
            let schema = Schema {
                name: copy.name(result.identifier(1, row, 3, limits.identifier_bytes)?)?,
                oid: result.number(2, row)?,
            };
            schemas.push(schema)?;
        }
    }
    let mut catalog = Catalog {
        name,
        oid,
        schemas,
        tables: ManagedVec::new(budget, limits.tables)?,
    };
    let mut total_columns = 0_usize;
    let mut total_constraints = 0_usize;
    for kind in [ObjectKind::BaseTable, ObjectKind::View] {
        let sql=match kind {
            ObjectKind::BaseTable=>c"SELECT database_oid,schema_oid,table_name,table_oid,column_count,system.main.octet_length(system.main.encode(table_name)) FROM system.main.duckdb_tables() WHERE NOT internal AND NOT temporary ORDER BY database_oid,schema_oid,table_oid",
            ObjectKind::View=>c"SELECT database_oid,schema_oid,view_name,view_oid,system.main.octet_length(system.main.encode(view_name)) FROM system.main.duckdb_views() WHERE NOT internal AND NOT temporary ORDER BY database_oid,schema_oid,view_oid",
        };
        let mut result = connection.query(sql)?;
        let rows = result.shape(
            if kind == ObjectKind::BaseTable { 6 } else { 5 },
            limits.tables,
        )?;
        for row in 0..rows as u64 {
            control.check_live()?;
            if result.number(0, row)? != oid {
                continue;
            }
            let schema_oid = result.number(1, row)?;
            let schema = catalog
                .schemas
                .as_slice()
                .iter()
                .position(|s| s.oid == schema_oid)
                .ok_or_else(|| Error::new(ErrorCode::NativeProtocol, "table-schema-reference"))?;
            let name = copy.name(result.identifier(
                2,
                row,
                if kind == ObjectKind::BaseTable { 5 } else { 4 },
                limits.identifier_bytes,
            )?)?;
            let table_oid = result.number(3, row)?;
            let count = if kind == ObjectKind::BaseTable {
                usize::try_from(result.number(4, row)?)
                    .map_err(|_| Error::new(ErrorCode::CatalogLimit, "column-count"))?
            } else {
                0
            };
            if count > limits.columns_per_table {
                return Err(Error::new(ErrorCode::CatalogLimit, "columns-per-table"));
            }
            total_columns = total_columns
                .checked_add(count)
                .filter(|n| *n <= limits.columns)
                .ok_or_else(|| Error::new(ErrorCode::CatalogLimit, "total-columns"))?;
            let mut table = Table {
                name,
                schema,
                oid: table_oid,
                kind,
                columns: ManagedVec::new(budget, count)?,
                constraints: ManagedVec::new(budget, 0)?,
            };
            if kind == ObjectKind::BaseTable {
                load_columns(connection, &catalog, &mut table, count, &mut copy, control)?;
                table.constraints = constraints::load(
                    connection,
                    &catalog,
                    &table,
                    &mut copy,
                    limits.constraints - total_constraints,
                    control,
                )?;
                total_constraints += table.constraints.as_slice().len();
            }
            catalog.tables.push(table)?;
        }
    }
    Ok(catalog)
}

#[repr(C)]
struct TableIdentity {
    catalog: *const c_char,
    schema: *const c_char,
    table: *const c_char,
    catalog_oid: u64,
    schema_oid: u64,
    table_oid: u64,
    column_count: u64,
    capacity: u64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ColumnFlags {
    generated: u8,
    has_default: u8,
}
#[repr(C)]
struct TableFlags {
    count: u64,
    columns: [ColumnFlags; 64],
    status: u32,
    error: [c_char; 80],
}
const _: () = assert!(std::mem::size_of::<TableIdentity>() == 64);
const _: () = assert!(std::mem::size_of::<TableFlags>() == 224);
const _: () = assert!(std::mem::offset_of!(TableFlags, columns) == 8);
const _: () = assert!(std::mem::offset_of!(TableFlags, status) == 136);
const _: () = assert!(std::mem::offset_of!(TableFlags, error) == 140);
unsafe extern "C" {
    fn prisena_duckdb_bind_descriptor_config(
        config: ffi::duckdb_config,
        fd: i32,
        device: u64,
        inode: u64,
        bytes: u64,
    ) -> u32;
    fn prisena_duckdb_table_flags(
        connection: ffi::duckdb_connection,
        identity: *const TableIdentity,
        out: *mut TableFlags,
    );
}

struct Description(ffi::duckdb_table_description);
impl Drop for Description {
    fn drop(&mut self) {
        unsafe {
            ffi::duckdb_table_description_destroy(&mut self.0);
        }
    }
}
struct NativeName(*mut c_char);
impl NativeName {
    fn text(&self, maximum: usize) -> Result<&str> {
        if self.0.is_null() {
            return Err(Error::new(ErrorCode::NativeProtocol, "null-native-string"));
        }
        // The exact getter promises an owned NUL-terminated name. Bound the
        // scan and tie the returned borrow to this still-live native owner.
        for n in 0..=maximum {
            if unsafe { *self.0.add(n) } == 0 {
                let bytes = unsafe { std::slice::from_raw_parts(self.0.cast::<u8>(), n) };
                return std::str::from_utf8(bytes)
                    .map_err(|_| Error::new(ErrorCode::NativeProtocol, "native-string-utf8"));
            }
        }
        Err(Error::new(ErrorCode::CatalogLimit, "native-string-length"))
    }
}
impl Drop for NativeName {
    fn drop(&mut self) {
        unsafe {
            ffi::duckdb_free(self.0.cast());
        }
    }
}
struct NativeType(ffi::duckdb_logical_type);
impl Drop for NativeType {
    fn drop(&mut self) {
        unsafe {
            ffi::duckdb_destroy_logical_type(&mut self.0);
        }
    }
}
fn load_columns(
    connection: &Connection<'_>,
    catalog: &Catalog,
    table: &mut Table,
    count: usize,
    copy: &mut MetadataCopy<'_>,
    control: &OperationControl<'_>,
) -> Result<()> {
    let catalog_name = StackText::<1025>::from_str(metadata_text(&catalog.name))?;
    let schema_name = StackText::<1025>::from_str(metadata_text(
        &catalog.schemas.as_slice()[table.schema].name,
    ))?;
    let table_name = StackText::<1025>::from_str(metadata_text(&table.name))?;
    let identity = TableIdentity {
        catalog: catalog_name.c_str()?.as_ptr(),
        schema: schema_name.c_str()?.as_ptr(),
        table: table_name.c_str()?.as_ptr(),
        catalog_oid: catalog.oid,
        schema_oid: catalog.schemas.as_slice()[table.schema].oid,
        table_oid: table.oid,
        column_count: count as u64,
        capacity: 64,
    };
    let mut flags = TableFlags {
        count: 0,
        columns: [ColumnFlags::default(); 64],
        status: u32::MAX,
        error: [0; 80],
    };
    // The connection is borrowed from the same strongly owned original FD and
    // no native call can run concurrently during this initial catalog load.
    control.check_live()?;
    unsafe {
        prisena_duckdb_table_flags(connection.raw, &identity, &mut flags);
    }
    control.check_live()?;
    if flags.status != 0 {
        return Err(native_failure(
            ErrorCode::NativeProtocol,
            "targeted-column-flags",
            flags.error.as_ptr(),
        ));
    }
    if flags.count != count as u64
        || flags.columns[..count]
            .iter()
            .any(|f| f.generated > 1 || f.has_default > 1)
    {
        return Err(Error::new(ErrorCode::NativeProtocol, "column-flags-shape"));
    }
    let mut description = Description(ptr::null_mut());
    if unsafe {
        ffi::duckdb_table_description_create_ext(
            connection.raw,
            identity.catalog,
            identity.schema,
            identity.table,
            &mut description.0,
        )
    } != SUCCESS
    {
        return Err(native_failure(
            ErrorCode::NativeProtocol,
            "targeted-table-description",
            unsafe { ffi::duckdb_table_description_error(description.0) },
        ));
    }
    if unsafe { ffi::duckdb_table_description_get_column_count(description.0) } != count as u64 {
        return Err(Error::new(
            ErrorCode::SourceChanged,
            "description-column-count",
        ));
    }
    for (index, flag) in flags.columns[..count].iter().enumerate() {
        control.check_live()?;
        let name = NativeName(unsafe {
            ffi::duckdb_table_description_get_column_name(description.0, index as u64)
        });
        let name = name.text(copy.limits.identifier_bytes)?;
        let name = copy.name(name)?;
        let native_type = NativeType(unsafe {
            ffi::duckdb_table_description_get_column_type(description.0, index as u64)
        });
        if native_type.0.is_null() {
            return Err(Error::new(ErrorCode::NativeProtocol, "column-logical-type"));
        }
        let support =
            TypeSupport::from_capi_type(unsafe { ffi::duckdb_get_type_id(native_type.0) });
        table.columns.push(Column {
            name,
            support,
            generated: flag.generated != 0,
            has_default: flag.has_default != 0,
        })?;
    }
    Ok(())
}
struct StackText<const N: usize> {
    bytes: [u8; N],
    len: usize,
}
impl<const N: usize> StackText<N> {
    fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }
    fn from_str(value: &str) -> Result<Self> {
        let mut result = Self::new();
        std::fmt::Write::write_str(&mut result, value)
            .map_err(|_| Error::new(ErrorCode::InvalidIdentifier, "native-name"))?;
        Ok(result)
    }
    fn c_str(&self) -> Result<&CStr> {
        CStr::from_bytes_with_nul(&self.bytes[..self.len + 1])
            .map_err(|_| Error::new(ErrorCode::NativeProtocol, "native-c-string"))
    }
}
impl<const N: usize> std::fmt::Write for StackText<N> {
    fn write_str(&mut self, value: &str) -> std::fmt::Result {
        let end = self
            .len
            .checked_add(value.len())
            .filter(|n| *n < N)
            .ok_or(std::fmt::Error)?;
        self.bytes[self.len..end].copy_from_slice(value.as_bytes());
        self.len = end;
        Ok(())
    }
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
