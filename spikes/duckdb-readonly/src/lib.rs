//! Excluded dependency experiment: DuckDB's C API v1 with Arrow 59.3.0.
//!
//! This crate grants no application source or Query authority. Paths here are
//! experiment inputs. An application adapter must first establish descriptor,
//! WAL, snapshot, original-account and closed-Worker admission independently.
//!
//! Source cohort: DuckDB v2.0.0 tag and duckdb-rs v1.20000.0, as packaged by exact
//! `libduckdb-sys`; native source is built with `bundled` and `capi-v1`, without
//! default system/download discovery. C API ownership and streaming contracts:
//! <https://duckdb.org/docs/2.0/clients/c/api>. The deprecated v1 pending
//! streaming API is used deliberately by this excluded compatibility probe.
//!
//! The supported value subset is BOOLEAN, BIGINT, DOUBLE, VARCHAR and BLOB.
//! All values are copied into Arrow 59.3 arrays; no Arrow FFI import, Arrow 60
//! dependency, implicit type narrowing or stringification is involved. Limits
//! below bound copied results, not DuckDB's complete internal allocations.
//!
//! Published sys-crate packaging anomaly: its generated pragma_version.cpp
//! embeds `v2.0.0-dev88614` while `.duckdb-release` selects the exact v2.0.0 tag
//! commit d54cbbe3df17e8e5ce68312f483b4155836112aa. This excluded experiment
//! preserves those bytes and strictly checks both the actual artifact label
//! and runtime source_id. It does not qualify a stable application artifact.

use arrow_array::{
    Array, ArrayRef, BinaryArray, BooleanArray, Float64Array, Int64Array, RecordBatch, StringArray,
};
use arrow_schema::{DataType, Field, Schema, SchemaRef};
use libduckdb_sys::v1 as ffi;
use std::ffi::{CString, c_char, c_void};
use std::fmt;
use std::marker::PhantomData;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

pub const EXPECTED_DUCKDB_VERSION: &str = "v2.0.0-dev88614";
pub const EXPECTED_DUCKDB_SOURCE_ID: &str = "d54cbbe3df";
pub const EXPECTED_DUCKDB_COMMIT: &str = "d54cbbe3df17e8e5ce68312f483b4155836112aa";
const TEXT_LIMIT: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

fn failure(detail: impl Into<String>) -> Error {
    Error(detail.into())
}

#[derive(Clone, Default)]
struct Audit(Arc<AtomicUsize>);

impl Audit {
    fn acquire(&self) -> Self {
        self.0.fetch_add(1, Ordering::SeqCst);
        self.clone()
    }

    fn release(&self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

// Every pointer passed here is a DuckDB-owned NUL-terminated string, valid for
// the duration of this call. Reading stops at NUL or the explicit copy limit.
unsafe fn native_text(value: *const c_char, limit: usize) -> Result<String> {
    if value.is_null() {
        return Err(failure("DuckDB returned a null text pointer"));
    }
    let mut bytes = Vec::with_capacity(limit.min(256));
    for index in 0..=limit {
        let byte = unsafe { value.add(index).read() } as u8;
        if byte == 0 {
            return String::from_utf8(bytes).map_err(|_| failure("DuckDB returned non-UTF-8 text"));
        }
        if index == limit {
            return Err(failure("DuckDB text exceeds the probe's byte limit"));
        }
        bytes.push(byte);
    }
    Err(failure("DuckDB text exceeds the probe's byte limit"))
}

unsafe fn native_error(value: *const c_char) -> Error {
    failure(unsafe { native_text(value, TEXT_LIMIT) }.unwrap_or_else(|err| err.to_string()))
}

fn cstring(value: &str) -> Result<CString> {
    CString::new(value).map_err(|_| failure("NUL is not allowed in native text"))
}

fn path_cstring(path: &Path) -> Result<CString> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        CString::new(path.as_os_str().as_bytes())
            .map_err(|_| failure("NUL is not allowed in paths"))
    }
    #[cfg(not(unix))]
    {
        cstring(path.to_str().ok_or_else(|| failure("path is not UTF-8"))?)
    }
}

struct Config {
    raw: ffi::duckdb_config,
    audit: Audit,
}

impl Config {
    fn new(audit: &Audit) -> Result<Self> {
        let mut config = Self {
            raw: ptr::null_mut(),
            audit: audit.acquire(),
        };
        if unsafe { ffi::duckdb_create_config(&mut config.raw) } != ffi::DuckDBSuccess {
            return Err(failure("creating DuckDB configuration failed"));
        }
        for (key, value) in [
            ("access_mode", "READ_ONLY"),
            // Native TempDirectorySetting refuses changes once external access
            // is disabled, even before database creation. Configure it first;
            // no database/source is opened until the whole config succeeds.
            ("temp_directory", ""),
            ("enable_external_access", "false"),
            ("autoinstall_known_extensions", "false"),
            ("autoload_known_extensions", "false"),
            ("allow_community_extensions", "false"),
            ("allow_unsigned_extensions", "false"),
            ("allow_persistent_secrets", "false"),
            ("allow_unredacted_secrets", "false"),
            ("threads", "1"),
            ("memory_limit", "64MiB"),
            ("max_temp_directory_size", "0B"),
            ("max_execution_time", "5000"),
        ] {
            config.set(key, value)?;
        }
        Ok(config)
    }

    fn set(&mut self, key: &str, value: &str) -> Result<()> {
        let key_c = cstring(key)?;
        let value_c = cstring(value)?;
        if unsafe { ffi::duckdb_set_config(self.raw, key_c.as_ptr(), value_c.as_ptr()) }
            != ffi::DuckDBSuccess
        {
            return Err(failure(format!(
                "DuckDB rejected required configuration {key}"
            )));
        }
        Ok(())
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        unsafe { ffi::duckdb_destroy_config(&mut self.raw) };
        self.audit.release();
    }
}

struct Database {
    raw: ffi::duckdb_database,
    audit: Audit,
}

impl Drop for Database {
    fn drop(&mut self) {
        unsafe { ffi::duckdb_close(&mut self.raw) };
        self.audit.release();
    }
}

// One Connection owner performs prepare/execute/fetch on one thread. The only
// concurrent operation is DuckDB's connection interrupt API. Weak interrupt
// handles cannot outlive the native connection; upgrading one keeps it alive
// through that interrupt call. Connection is not Clone and queries borrow it.
struct ConnectionState {
    raw: ffi::duckdb_connection,
    cancelled: AtomicBool,
    audit: Audit,
    // The last interrupt upgrade retains this too. Native connection drop in
    // this state's Drop always precedes destruction of its database field.
    _database: Database,
    #[cfg(test)]
    pending_epochs: AtomicUsize,
}

unsafe impl Send for ConnectionState {}
unsafe impl Sync for ConnectionState {}

impl Drop for ConnectionState {
    fn drop(&mut self) {
        unsafe { ffi::duckdb_disconnect(&mut self.raw) };
        self.audit.release();
    }
}

#[derive(Clone)]
pub struct InterruptHandle(Weak<ConnectionState>);

impl InterruptHandle {
    pub fn interrupt(&self) {
        if let Some(state) = self.0.upgrade() {
            state.cancelled.store(true, Ordering::Release);
            unsafe { ffi::duckdb_interrupt(state.raw) };
        }
    }

    #[cfg(test)]
    fn pending_epochs(&self) -> usize {
        self.0
            .upgrade()
            .map_or(0, |state| state.pending_epochs.load(Ordering::Acquire))
    }
}

pub struct ReadOnlyDatabase {
    connection: Arc<ConnectionState>,
}

impl ReadOnlyDatabase {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_audit(path, &Audit::default())
    }

    fn open_with_audit(path: &Path, audit: &Audit) -> Result<Self> {
        Self::open_with_config(path, Config::new(audit)?, audit)
    }

    fn open_with_config(path: &Path, config: Config, audit: &Audit) -> Result<Self> {
        let version = unsafe { native_text(ffi::duckdb_library_version(), 96) }?;
        if version != EXPECTED_DUCKDB_VERSION {
            return Err(failure(format!("unexpected native engine {version}")));
        }
        let path = path_cstring(path)?;
        let mut database = Database {
            raw: ptr::null_mut(),
            audit: audit.acquire(),
        };
        let mut error_text = ptr::null_mut();
        let status = unsafe {
            ffi::duckdb_open_ext(
                path.as_ptr(),
                &mut database.raw,
                config.raw,
                &mut error_text,
            )
        };
        let error = if error_text.is_null() {
            None
        } else {
            Some(unsafe { native_error(error_text) })
        };
        unsafe { ffi::duckdb_free(error_text.cast::<c_void>()) };
        if status != ffi::DuckDBSuccess {
            return Err(failure(format!(
                "opening DuckDB database failed: {}",
                error.map_or_else(
                    || "no native detail".to_owned(),
                    |detail| detail.to_string()
                )
            )));
        }
        let mut connection_raw = ptr::null_mut();
        let connection_audit = audit.acquire();
        let status = unsafe { ffi::duckdb_connect(database.raw, &mut connection_raw) };
        let state = ConnectionState {
            raw: connection_raw,
            cancelled: AtomicBool::new(false),
            audit: connection_audit,
            _database: database,
            #[cfg(test)]
            pending_epochs: AtomicUsize::new(0),
        };
        if status != ffi::DuckDBSuccess {
            return Err(failure("opening DuckDB connection failed"));
        }
        let mut opened = Self {
            connection: Arc::new(state),
        };
        opened.verify_source_identity()?;
        // Initialization statements are fixed by the embedding code. Queries
        // cannot subsequently alter either security or resource configuration.
        opened.fixed_statement("SET lock_configuration = true")?;
        Ok(opened)
    }

    pub fn interrupt_handle(&self) -> InterruptHandle {
        InterruptHandle(Arc::downgrade(&self.connection))
    }

    fn verify_source_identity(&mut self) -> Result<()> {
        let mut scan = Scan::new(
            Query::start(
                self,
                "SELECT library_version::VARCHAR, source_id::VARCHAR FROM system.main.pragma_version()",
            )?,
            Limits {
                rows: 1,
                columns: 2,
                cell_bytes: 96,
                copied_bytes: 256,
            },
        )?;
        let batch = scan
            .next_batch()?
            .ok_or_else(|| failure("native source identity is absent"))?;
        if batch.num_rows() != 1 || scan.next_batch()?.is_some() {
            return Err(failure("native source identity is ambiguous"));
        }
        for (column, expected) in [EXPECTED_DUCKDB_VERSION, EXPECTED_DUCKDB_SOURCE_ID]
            .iter()
            .enumerate()
        {
            let text = batch
                .column(column)
                .as_any()
                .downcast_ref::<StringArray>()
                .ok_or_else(|| failure("native source identity type mismatch"))?;
            if text.is_null(0) || text.value(0) != *expected {
                return Err(failure(
                    "native source identity does not match the exact probe cohort",
                ));
            }
        }
        Ok(())
    }

    fn check_live(&self) -> Result<()> {
        if self.connection.cancelled.load(Ordering::Acquire) {
            return Err(failure("DuckDB probe cancelled"));
        }
        Ok(())
    }

    fn fixed_statement(&mut self, sql: &str) -> Result<()> {
        let mut query = Query::start(self, sql)?;
        while let Some(chunk) = query.next_chunk()? {
            drop(chunk);
        }
        Ok(())
    }

    /// The catalog components must already name a captured admitted base table.
    /// Quoting prevents SQL syntax injection; it grants no table authority.
    pub fn scan(&mut self, schema: &str, table: &str, limits: Limits) -> Result<Scan<'_>> {
        self.table_identity(schema, table)?;
        let sql = format!("SELECT * FROM {}.{}", quoted(schema)?, quoted(table)?);
        Scan::new(Query::start(self, &sql)?, limits)
    }

    /// Metadata only. The fixed system catalog function cannot be replaced by
    /// a same-named persisted macro in the database's main schema.
    pub fn table_identity(&mut self, schema: &str, table: &str) -> Result<TableIdentity> {
        quoted(schema)?;
        quoted(table)?;
        let sql = "SELECT database_oid::BIGINT, table_oid::BIGINT \
            FROM system.main.duckdb_tables() WHERE NOT internal AND NOT temporary \
            AND schema_name = ? AND table_name = ?";
        let mut scan = Scan::new(
            Query::start_bound(
                self,
                sql,
                &[Parameter::Text(schema), Parameter::Text(table)],
            )?,
            Limits {
                rows: 2,
                columns: 2,
                ..Limits::default()
            },
        )?;
        let batch = scan
            .next_batch()?
            .ok_or_else(|| failure("object is not a persisted base table"))?;
        if batch.num_rows() != 1 || scan.next_batch()?.is_some() {
            return Err(failure("base-table identity is ambiguous"));
        }
        let identity = |column: usize| -> Result<i64> {
            let values = batch
                .column(column)
                .as_any()
                .downcast_ref::<Int64Array>()
                .ok_or_else(|| failure("catalog identity type mismatch"))?;
            if values.is_null(0) {
                return Err(failure("catalog identity is null"));
            }
            Ok(values.value(0))
        };
        let database_oid = identity(0)?;
        let table_oid = identity(1)?;
        drop(scan);
        let sql = "SELECT column_name::VARCHAR, data_type::VARCHAR, is_generated::BOOLEAN \
            FROM system.main.duckdb_columns() WHERE database_oid = ? AND table_oid = ? \
            ORDER BY column_index";
        let mut scan = Scan::new(
            Query::start_bound(
                self,
                sql,
                &[
                    Parameter::Integer(database_oid),
                    Parameter::Integer(table_oid),
                ],
            )?,
            Limits {
                rows: 64,
                columns: 3,
                ..Limits::default()
            },
        )?;
        let mut columns = Vec::new();
        while let Some(batch) = scan.next_batch()? {
            let names = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .ok_or_else(|| failure("catalog column-name type mismatch"))?;
            let types = batch
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .ok_or_else(|| failure("catalog data-type mismatch"))?;
            let generated = batch
                .column(2)
                .as_any()
                .downcast_ref::<BooleanArray>()
                .ok_or_else(|| failure("catalog generated-column type mismatch"))?;
            for row in 0..batch.num_rows() {
                if names.is_null(row) || types.is_null(row) || generated.is_null(row) {
                    return Err(failure("catalog column metadata is incomplete"));
                }
                if generated.value(row) {
                    return Err(failure(
                        "generated-column execution is outside the probe scan policy",
                    ));
                }
                columns.push((names.value(row).to_owned(), types.value(row).to_owned()));
            }
        }
        Ok(TableIdentity {
            database_oid,
            table_oid,
            columns,
        })
    }

    pub fn setting(&mut self, name: &str) -> Result<String> {
        // Only the explicit probe inventory can be queried, never arbitrary SQL.
        if !SETTINGS.contains(&name) {
            return Err(failure("setting is outside the probe inventory"));
        }
        let sql = format!("SELECT current_setting('{name}')::VARCHAR AS value");
        let mut scan = Scan::new(Query::start(self, &sql)?, Limits::default())?;
        let batch = scan
            .next_batch()?
            .ok_or_else(|| failure("setting returned no value"))?;
        let strings = batch
            .column(0)
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or_else(|| failure("setting did not return text"))?;
        if strings.len() != 1 || scan.next_batch()?.is_some() {
            return Err(failure("setting returned an unexpected number of rows"));
        }
        Ok(strings.value(0).to_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableIdentity {
    pub database_oid: i64,
    pub table_oid: i64,
    pub columns: Vec<(String, String)>,
}

pub const SETTINGS: &[&str] = &[
    "access_mode",
    "enable_external_access",
    "autoinstall_known_extensions",
    "autoload_known_extensions",
    "allow_community_extensions",
    "allow_unsigned_extensions",
    "allow_persistent_secrets",
    "allow_unredacted_secrets",
    "threads",
    "memory_limit",
    "temp_directory",
    "max_temp_directory_size",
    "lock_configuration",
    "max_execution_time",
];

fn quoted(component: &str) -> Result<String> {
    if component.is_empty() || component.len() > 1024 || component.contains('\0') {
        return Err(failure("invalid or oversized identifier component"));
    }
    Ok(format!("\"{}\"", component.replace('"', "\"\"")))
}

struct Prepared {
    raw: ffi::duckdb_prepared_statement,
    audit: Audit,
}

impl Drop for Prepared {
    fn drop(&mut self) {
        unsafe { ffi::duckdb_destroy_prepare(&mut self.raw) };
        self.audit.release();
    }
}

struct Pending {
    raw: ffi::duckdb_pending_result,
    audit: Audit,
}

impl Drop for Pending {
    fn drop(&mut self) {
        unsafe { ffi::duckdb_destroy_pending(&mut self.raw) };
        self.audit.release();
    }
}

struct NativeResult {
    raw: ffi::duckdb_result,
    audit: Audit,
}

impl Drop for NativeResult {
    fn drop(&mut self) {
        unsafe { ffi::duckdb_destroy_result(&mut self.raw) };
        self.audit.release();
    }
}

struct Chunk {
    raw: ffi::duckdb_data_chunk,
    audit: Audit,
}

impl Drop for Chunk {
    fn drop(&mut self) {
        unsafe { ffi::duckdb_destroy_data_chunk(&mut self.raw) };
        self.audit.release();
    }
}

struct Query<'a> {
    result: NativeResult,
    _prepared: Prepared,
    connection: &'a mut ReadOnlyDatabase,
    done: bool,
}

enum Parameter<'a> {
    Text(&'a str),
    Integer(i64),
}

impl<'a> Query<'a> {
    fn start(connection: &'a mut ReadOnlyDatabase, sql: &str) -> Result<Self> {
        Self::start_bound(connection, sql, &[])
    }

    fn start_bound(
        connection: &'a mut ReadOnlyDatabase,
        sql: &str,
        parameters: &[Parameter<'_>],
    ) -> Result<Self> {
        connection.check_live()?;
        let sql = cstring(sql)?;
        let audit = &connection.connection.audit;
        let mut prepared = Prepared {
            raw: ptr::null_mut(),
            audit: audit.acquire(),
        };
        if unsafe {
            ffi::duckdb_prepare(connection.connection.raw, sql.as_ptr(), &mut prepared.raw)
        } != ffi::DuckDBSuccess
        {
            return Err(unsafe { native_error(ffi::duckdb_prepare_error(prepared.raw)) });
        }
        for (index, parameter) in parameters.iter().enumerate() {
            let status = match parameter {
                Parameter::Text(value) => {
                    let text = cstring(value)?;
                    unsafe {
                        ffi::duckdb_bind_varchar(prepared.raw, index as u64 + 1, text.as_ptr())
                    }
                }
                Parameter::Integer(value) => unsafe {
                    ffi::duckdb_bind_int64(prepared.raw, index as u64 + 1, *value)
                },
            };
            if status != ffi::DuckDBSuccess {
                return Err(failure("binding the fixed catalog query failed"));
            }
        }
        connection.check_live()?;
        let mut pending = Pending {
            raw: ptr::null_mut(),
            audit: audit.acquire(),
        };
        if unsafe { ffi::duckdb_pending_prepared_streaming(prepared.raw, &mut pending.raw) }
            != ffi::DuckDBSuccess
        {
            return Err(unsafe { native_error(ffi::duckdb_pending_error(pending.raw)) });
        }
        #[cfg(test)]
        connection
            .connection
            .pending_epochs
            .fetch_add(1, Ordering::Release);
        loop {
            connection.check_live()?;
            let status = unsafe { ffi::duckdb_pending_execute_task(pending.raw) };
            if status == ffi::duckdb_pending_state_DUCKDB_PENDING_RESULT_READY {
                break;
            }
            if status == ffi::duckdb_pending_state_DUCKDB_PENDING_ERROR {
                return Err(unsafe { native_error(ffi::duckdb_pending_error(pending.raw)) });
            }
        }
        connection.check_live()?;
        let mut result = NativeResult {
            raw: unsafe { std::mem::zeroed() },
            audit: audit.acquire(),
        };
        if unsafe { ffi::duckdb_execute_pending(pending.raw, &mut result.raw) }
            != ffi::DuckDBSuccess
        {
            return Err(unsafe { native_error(ffi::duckdb_result_error(&mut result.raw)) });
        }
        Ok(Self {
            result,
            _prepared: prepared,
            connection,
            done: false,
        })
    }

    fn next_chunk(&mut self) -> Result<Option<Chunk>> {
        if self.done {
            return Ok(None);
        }
        self.connection.check_live()?;
        let raw = unsafe { ffi::duckdb_fetch_chunk(self.result.raw) };
        if raw.is_null() {
            self.done = true;
            let error = unsafe { ffi::duckdb_result_error(&mut self.result.raw) };
            return if error.is_null() {
                Ok(None)
            } else {
                Err(unsafe { native_error(error) })
            };
        }
        Ok(Some(Chunk {
            raw,
            audit: self.connection.connection.audit.acquire(),
        }))
    }
}

impl Drop for Query<'_> {
    fn drop(&mut self) {
        if !self.done {
            // All work is synchronous on this owning thread. Result destruction
            // immediately follows this stop request; no producer task is detached.
            unsafe { ffi::duckdb_interrupt(self.connection.connection.raw) };
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub rows: usize,
    pub columns: usize,
    pub cell_bytes: usize,
    /// Logical payload allowance: copied scalar values, variable-value bytes,
    /// offsets and validity. This is not the allocator's physical capacity or
    /// an account for temporary Vec/Arc/schema/native engine allocations.
    pub copied_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            rows: 8192,
            columns: 64,
            cell_bytes: 4096,
            copied_bytes: 1024 * 1024,
        }
    }
}

pub struct Scan<'a> {
    query: Query<'a>,
    schema: SchemaRef,
    types: Vec<DataType>,
    limits: Limits,
    rows: usize,
    copied_bytes: usize,
    failed: bool,
    _not_send: PhantomData<*mut ()>,
}

impl<'a> Scan<'a> {
    fn new(mut query: Query<'a>, limits: Limits) -> Result<Self> {
        let columns = unsafe { ffi::duckdb_column_count(&mut query.result.raw) } as usize;
        if columns > limits.columns {
            return Err(failure("column count exceeds probe limit"));
        }
        let mut fields = Vec::with_capacity(columns);
        let mut types = Vec::with_capacity(columns);
        for index in 0..columns {
            let name = unsafe {
                native_text(
                    ffi::duckdb_column_name(&mut query.result.raw, index as u64),
                    1024,
                )
            }?;
            let native = unsafe { ffi::duckdb_column_type(&mut query.result.raw, index as u64) };
            let datatype = match native {
                ffi::DUCKDB_TYPE_DUCKDB_TYPE_BOOLEAN => DataType::Boolean,
                ffi::DUCKDB_TYPE_DUCKDB_TYPE_BIGINT => DataType::Int64,
                ffi::DUCKDB_TYPE_DUCKDB_TYPE_DOUBLE => DataType::Float64,
                ffi::DUCKDB_TYPE_DUCKDB_TYPE_VARCHAR => DataType::Utf8,
                ffi::DUCKDB_TYPE_DUCKDB_TYPE_BLOB => DataType::Binary,
                _ => {
                    return Err(failure(format!(
                        "unsupported native type id {native} in column {index}"
                    )));
                }
            };
            fields.push(Field::new(name, datatype.clone(), true));
            types.push(datatype);
        }
        Ok(Self {
            query,
            schema: Arc::new(Schema::new(fields)),
            types,
            limits,
            rows: 0,
            copied_bytes: 0,
            failed: false,
            _not_send: PhantomData,
        })
    }

    pub fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }

    pub fn next_batch(&mut self) -> Result<Option<RecordBatch>> {
        if self.failed {
            return Ok(None);
        }
        let result = self.decode_next();
        if result.is_err() {
            self.failed = true;
            unsafe { ffi::duckdb_interrupt(self.query.connection.connection.raw) };
        }
        result
    }

    fn charge(&mut self, bytes: usize) -> Result<()> {
        self.copied_bytes = self
            .copied_bytes
            .checked_add(bytes)
            .filter(|total| *total <= self.limits.copied_bytes)
            .ok_or_else(|| failure("copied result exceeds probe byte limit"))?;
        Ok(())
    }

    fn decode_next(&mut self) -> Result<Option<RecordBatch>> {
        let Some(chunk) = self.query.next_chunk()? else {
            return Ok(None);
        };
        let rows = unsafe { ffi::duckdb_data_chunk_get_size(chunk.raw) } as usize;
        if rows > unsafe { ffi::duckdb_vector_size() } as usize
            || unsafe { ffi::duckdb_data_chunk_get_column_count(chunk.raw) } as usize
                != self.types.len()
        {
            return Err(failure(
                "DuckDB chunk shape does not match its admitted schema",
            ));
        }
        self.rows = self
            .rows
            .checked_add(rows)
            .filter(|total| *total <= self.limits.rows)
            .ok_or_else(|| failure("result exceeds probe row limit"))?;
        let mut columns: Vec<ArrayRef> = Vec::with_capacity(self.types.len());
        for index in 0..self.types.len() {
            let datatype = self.types[index].clone();
            let vector = unsafe { ffi::duckdb_data_chunk_get_vector(chunk.raw, index as u64) };
            if vector.is_null() {
                return Err(failure("DuckDB returned a null vector"));
            }
            let data = unsafe { ffi::duckdb_vector_get_data(vector) };
            let validity = unsafe { ffi::duckdb_vector_get_validity(vector) };
            if rows > 0 && data.is_null() {
                return Err(failure("DuckDB returned null vector data"));
            }
            let valid = |row: usize| {
                validity.is_null()
                    || unsafe { validity.add(row / 64).read() } & (1_u64 << (row % 64)) != 0
            };
            self.charge(rows.div_ceil(8))?;
            let column: ArrayRef = match datatype {
                DataType::Boolean => {
                    self.charge(rows)?;
                    let values = (0..rows).map(|row| {
                        valid(row).then(|| unsafe { data.cast::<u8>().add(row).read() } != 0)
                    });
                    Arc::new(BooleanArray::from_iter(values))
                }
                DataType::Int64 => {
                    self.charge(
                        rows.checked_mul(8)
                            .ok_or_else(|| failure("size overflow"))?,
                    )?;
                    let values = (0..rows).map(|row| {
                        valid(row).then(|| unsafe { data.cast::<i64>().add(row).read() })
                    });
                    Arc::new(Int64Array::from_iter(values))
                }
                DataType::Float64 => {
                    self.charge(
                        rows.checked_mul(8)
                            .ok_or_else(|| failure("size overflow"))?,
                    )?;
                    let values = (0..rows).map(|row| {
                        valid(row).then(|| unsafe { data.cast::<f64>().add(row).read() })
                    });
                    Arc::new(Float64Array::from_iter(values))
                }
                DataType::Utf8 | DataType::Binary => {
                    self.charge(
                        rows.checked_add(1)
                            .and_then(|n| n.checked_mul(4))
                            .ok_or_else(|| failure("size overflow"))?,
                    )?;
                    let mut values = Vec::with_capacity(rows);
                    for row in 0..rows {
                        if !valid(row) {
                            values.push(None);
                            continue;
                        }
                        let native = unsafe { data.cast::<ffi::duckdb_string_t>().add(row) };
                        let len = unsafe { ffi::duckdb_string_t_length(native.read()) } as usize;
                        if len > self.limits.cell_bytes {
                            return Err(failure("cell exceeds probe byte limit"));
                        }
                        self.charge(len)?;
                        let pointer = unsafe { ffi::duckdb_string_t_data(native) };
                        if pointer.is_null() && len != 0 {
                            return Err(failure("DuckDB returned null string data"));
                        }
                        let bytes = if len == 0 {
                            &[][..]
                        } else {
                            unsafe { std::slice::from_raw_parts(pointer.cast::<u8>(), len) }
                        };
                        values.push(Some(bytes));
                    }
                    if datatype == DataType::Utf8 {
                        let texts = values
                            .iter()
                            .map(|value| value.map(std::str::from_utf8).transpose())
                            .collect::<std::result::Result<Vec<_>, _>>()
                            .map_err(|_| failure("VARCHAR is not valid UTF-8"))?;
                        Arc::new(StringArray::from_iter(texts))
                    } else {
                        Arc::new(BinaryArray::from_iter(values))
                    }
                }
                _ => return Err(failure("unsupported application type")),
            };
            columns.push(column);
        }
        RecordBatch::try_new(Arc::clone(&self.schema), columns)
            .map(Some)
            .map_err(|err| failure(format!("Arrow 59 conversion failed: {err}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow_array::Array;
    use std::fs;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    // This is the only constructor permitting writes. It is test-only and
    // creates disposable fixtures; production-facing open is READ_ONLY.
    fn writer(path: &Path) -> ReadOnlyDatabase {
        writer_result(path).unwrap()
    }

    fn writer_result(path: &Path) -> Result<ReadOnlyDatabase> {
        let audit = Audit::default();
        let mut config = Config::new(&audit).unwrap();
        config.set("access_mode", "READ_WRITE").unwrap();
        ReadOnlyDatabase::open_with_config(path, config, &audit)
    }

    fn fixture_statement(db: &mut ReadOnlyDatabase, sql: &str) {
        // Fixture DDL/INSERT batches have no large result. The ordinary read
        // probe uses pending streaming, never this materializing convenience.
        let sql = cstring(sql).unwrap();
        let mut result = NativeResult {
            raw: unsafe { std::mem::zeroed() },
            audit: db.connection.audit.acquire(),
        };
        let status = unsafe { ffi::duckdb_query(db.connection.raw, sql.as_ptr(), &mut result.raw) };
        assert_eq!(
            status,
            ffi::DuckDBSuccess,
            "{}",
            unsafe { native_text(ffi::duckdb_result_error(&mut result.raw), TEXT_LIMIT) }
                .unwrap_or_default()
        );
        assert!(unsafe { ffi::duckdb_row_count(&mut result.raw) } <= 1);
    }

    fn fixture(path: &Path) {
        let mut db = writer(path);
        fixture_statement(
            &mut db,
            "CREATE SCHEMA \"a\"\"b\"; CREATE TABLE \"a\"\"b\".\"data.\"\"table\" \
             (id BIGINT, name VARCHAR, enabled BOOLEAN, score DOUBLE, payload BLOB); \
             INSERT INTO \"a\"\"b\".\"data.\"\"table\" VALUES \
             (1, '你好', true, 1.5, '\\x00\\xFF'::BLOB), \
             (2, 'a''b', false, -2.0, ''::BLOB), (NULL, NULL, NULL, NULL, NULL); CHECKPOINT",
        );
    }

    fn assert_drained(audit: &Audit) {
        assert_eq!(
            audit.0.load(Ordering::SeqCst),
            0,
            "native RAII handles must drain"
        );
    }

    #[test]
    fn missing_and_corrupt_paths_fail_without_creation_or_leaks() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("missing.duckdb");
        let audit = Audit::default();
        let error = ReadOnlyDatabase::open_with_audit(&path, &audit)
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .starts_with("opening DuckDB database failed:"),
            "{error}"
        );
        assert!(!path.exists());
        assert_drained(&audit);
        fs::write(&path, b"not a DuckDB file").unwrap();
        let before = fs::read(&path).unwrap();
        let error = ReadOnlyDatabase::open_with_audit(&path, &audit)
            .err()
            .unwrap();
        assert!(
            error
                .to_string()
                .starts_with("opening DuckDB database failed:"),
            "{error}"
        );
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_drained(&audit);
    }

    #[test]
    fn qualified_scalar_scan_copies_to_arrow59_and_preserves_source() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("data.duckdb");
        fixture(&path);
        let before = fs::read(&path).unwrap();
        let audit = Audit::default();
        {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit).unwrap();
            let mut scan = db.scan("a\"b", "data.\"table", Limits::default()).unwrap();
            assert_eq!(scan.schema().fields().len(), 5);
            let batch = scan.next_batch().unwrap().unwrap();
            assert_eq!(batch.num_rows(), 3);
            let ids = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            assert_eq!(ids.value(0), 1);
            assert_eq!(ids.value(1), 2);
            assert!(ids.is_null(2));
            let names = batch
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            assert_eq!(names.value(0), "你好");
            assert_eq!(names.value(1), "a'b");
            assert!(names.is_null(2));
            let booleans = batch
                .column(2)
                .as_any()
                .downcast_ref::<BooleanArray>()
                .unwrap();
            assert!(booleans.value(0));
            assert!(!booleans.value(1));
            assert!(booleans.is_null(2));
            let doubles = batch
                .column(3)
                .as_any()
                .downcast_ref::<Float64Array>()
                .unwrap();
            assert_eq!(doubles.value(0), 1.5);
            assert_eq!(doubles.value(1), -2.0);
            assert!(doubles.is_null(2));
            let blobs = batch
                .column(4)
                .as_any()
                .downcast_ref::<BinaryArray>()
                .unwrap();
            assert_eq!(blobs.value(0), &[0, 255]);
            assert!(blobs.value(1).is_empty());
            assert!(blobs.is_null(2));
            assert!(scan.next_batch().unwrap().is_none());
            drop(scan);
            drop(db);
            // Copied Arrow values remain valid after the native engine closes.
            assert_eq!(names.value(0), "你好");
        }
        assert_drained(&audit);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn required_settings_are_effective_and_locked() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.duckdb");
        fixture(&path);
        let mut db = ReadOnlyDatabase::open(&path).unwrap();
        assert_eq!(db.setting("access_mode").unwrap(), "read_only");
        for setting in [
            "enable_external_access",
            "autoinstall_known_extensions",
            "autoload_known_extensions",
            "allow_community_extensions",
            "allow_unsigned_extensions",
            "allow_persistent_secrets",
            "allow_unredacted_secrets",
        ] {
            assert_eq!(db.setting(setting).unwrap(), "false", "{setting}");
        }
        assert_eq!(db.setting("lock_configuration").unwrap(), "true");
        assert_eq!(db.setting("threads").unwrap(), "1");
        assert_eq!(db.setting("temp_directory").unwrap(), "");
        assert!(
            db.fixed_statement("SET enable_external_access=true")
                .is_err()
        );
        assert!(db.fixed_statement("SET threads=8").is_err());
    }

    #[test]
    fn writes_external_reads_extensions_and_secrets_are_denied() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("denied.duckdb");
        fixture(&path);
        let original = fs::read(&path).unwrap();
        let copy_output = temp.path().join("forbidden.csv");
        let attach_output = temp.path().join("forbidden.duckdb");
        let literal = |path: &Path| format!("'{}'", path.to_str().unwrap().replace('\'', "''"));
        let audit = Audit::default();
        {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit).unwrap();
            let statements = [
                "CREATE TABLE forbidden(i BIGINT)",
                "INSERT INTO \"a\"\"b\".\"data.\"\"table\" (id) VALUES(9)",
                "SELECT * FROM read_text('/etc/passwd')",
                "INSTALL httpfs",
                "LOAD httpfs",
                "CREATE PERSISTENT SECRET blocked(TYPE S3, KEY_ID 'fixture', SECRET 'fixture')",
            ]
            .into_iter()
            .map(str::to_owned)
            .chain([
                format!("COPY (SELECT 1) TO {}", literal(&copy_output)),
                format!("ATTACH {}", literal(&attach_output)),
            ]);
            for sql in statements {
                assert!(db.fixed_statement(&sql).is_err(), "must deny {sql}");
                assert_eq!(fs::read(&path).unwrap(), original);
                assert!(!copy_output.exists());
                assert!(!attach_output.exists());
            }
        }
        assert_drained(&audit);
    }

    #[test]
    fn catalog_identity_is_qualified_and_views_and_generated_columns_are_refused() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("catalog.duckdb");
        fixture(&path);
        {
            let mut db = writer(&path);
            fixture_statement(
                &mut db,
                "CREATE VIEW unsafe_view AS SELECT 1::BIGINT AS value; \
                CREATE TABLE generated(id BIGINT, value BIGINT GENERATED ALWAYS AS (id + 1)); \
                CREATE MACRO duckdb_tables() AS TABLE SELECT 'spoofed'::VARCHAR AS table_name; CHECKPOINT",
            );
        }
        let original = fs::read(&path).unwrap();
        let audit = Audit::default();
        {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit).unwrap();
            let identity = db.table_identity("a\"b", "data.\"table").unwrap();
            assert_eq!(identity.columns[0], ("id".to_owned(), "BIGINT".to_owned()));
            assert_eq!(identity.columns.len(), 5);
            assert!(db.scan("main", "unsafe_view", Limits::default()).is_err());
            assert!(db.scan("main", "generated", Limits::default()).is_err());
            assert!(
                db.scan("main", "missing'; SELECT 1; --", Limits::default())
                    .is_err()
            );
        }
        assert_drained(&audit);
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn source_ofd_lease_and_real_duckdb_writer_conflict_in_both_directions() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().canonicalize().unwrap().join("locks.duckdb");
        fixture(&path);
        let original = fs::read(&path).unwrap();
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("source_probe.py");
        let mut peer = Command::new("python3")
            .arg(&script)
            .arg("--holding-reader")
            .arg(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut admission = String::new();
        BufReader::new(peer.stdout.take().unwrap())
            .read_line(&mut admission)
            .unwrap();
        assert!(admission.contains("\"admitted\": true"), "{admission}");
        assert!(
            writer_result(&path).is_err(),
            "real pinned DuckDB writer must conflict with the OFD lease"
        );
        peer.stdin.take().unwrap().write_all(b"x").unwrap();
        assert!(peer.wait().unwrap().success());
        {
            let _writer = writer(&path);
            let refusal = Command::new("python3")
                .arg(&script)
                .arg("--holding-reader")
                .arg(&path)
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert!(
                !refusal.status.success(),
                "OFD admission must conflict with the real pinned writer"
            );
            assert!(
                String::from_utf8_lossy(&refusal.stderr)
                    .contains("Resource temporarily unavailable")
            );
        }
        let admitted = Command::new("python3")
            .arg(script)
            .arg("--holding-reader")
            .arg(&path)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(admitted.status.success());
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn bounds_and_unsupported_types_fail_and_drain() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("limits.duckdb");
        {
            let mut db = writer(&path);
            fixture_statement(
                &mut db,
                "CREATE TABLE large AS SELECT repeat('x', 4097)::VARCHAR AS value; \
                CREATE TABLE unsupported AS SELECT 1::INTEGER AS value; \
                CREATE TABLE many AS SELECT i::BIGINT AS value FROM range(10000) t(i); CHECKPOINT",
            );
        }
        let audit = Audit::default();
        {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit).unwrap();
            let mut scan = db.scan("main", "large", Limits::default()).unwrap();
            assert!(scan.next_batch().unwrap_err().to_string().contains("cell"));
            assert!(scan.next_batch().unwrap().is_none());
            drop(scan);
        }
        assert_drained(&audit);
        {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit).unwrap();
            assert!(db.scan("main", "unsupported", Limits::default()).is_err());
        }
        assert_drained(&audit);
        {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit).unwrap();
            let mut scan = db
                .scan(
                    "main",
                    "many",
                    Limits {
                        rows: 1,
                        ..Limits::default()
                    },
                )
                .unwrap();
            assert!(scan.next_batch().is_err());
        }
        assert_drained(&audit);
        {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit).unwrap();
            let mut scan = db
                .scan(
                    "main",
                    "many",
                    Limits {
                        copied_bytes: 8,
                        ..Limits::default()
                    },
                )
                .unwrap();
            assert!(scan.next_batch().is_err());
        }
        assert_drained(&audit);
    }

    #[test]
    fn cancellation_before_start_and_during_pending_execution_drains() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("cancel.duckdb");
        fixture(&path);
        let audit = Audit::default();
        {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit).unwrap();
            db.interrupt_handle().interrupt();
            assert!(db.scan("a\"b", "data.\"table", Limits::default()).is_err());
        }
        assert_drained(&audit);
        let audit_child = audit.clone();
        let (tx, rx) = mpsc::channel();
        let started = Instant::now();
        let thread = std::thread::spawn(move || {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit_child).unwrap();
            let handle = db.interrupt_handle();
            let baseline = handle.pending_epochs();
            tx.send((handle, baseline)).unwrap();
            let result = db.fixed_statement("SELECT sum(i::HUGEINT) FROM range(10000000000) t(i)");
            let error = result
                .expect_err("pending query must be interrupted")
                .to_string()
                .to_lowercase();
            assert!(
                error.contains("interrupt") || error.contains("cancelled"),
                "{error}"
            );
        });
        let (interrupt, baseline) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let pending_deadline = Instant::now() + Duration::from_secs(2);
        while interrupt.pending_epochs() <= baseline && Instant::now() < pending_deadline {
            std::thread::yield_now();
        }
        assert!(
            interrupt.pending_epochs() > baseline,
            "observe successful pending-query creation before interrupting"
        );
        interrupt.interrupt();
        interrupt.interrupt();
        thread.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_drained(&audit);
        // A late weak handle safely observes that the connection has closed.
        interrupt.interrupt();
    }

    #[test]
    fn consumer_drop_and_sql_limit_release_native_handles() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("drop.duckdb");
        {
            let mut db = writer(&path);
            fixture_statement(
                &mut db,
                "CREATE TABLE many AS SELECT i::BIGINT AS value FROM range(10000) t(i); CHECKPOINT",
            );
        }
        let audit = Audit::default();
        {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit).unwrap();
            let mut scan = db
                .scan(
                    "main",
                    "many",
                    Limits {
                        rows: 20000,
                        ..Limits::default()
                    },
                )
                .unwrap();
            assert!(scan.next_batch().unwrap().is_some());
            drop(scan);
        }
        assert_drained(&audit);
        {
            let mut db = ReadOnlyDatabase::open_with_audit(&path, &audit).unwrap();
            let mut scan = Scan::new(
                Query::start(&mut db, "SELECT * FROM many LIMIT 1").unwrap(),
                Limits::default(),
            )
            .unwrap();
            assert_eq!(scan.next_batch().unwrap().unwrap().num_rows(), 1);
            assert!(scan.next_batch().unwrap().is_none());
        }
        assert_drained(&audit);
    }

    #[test]
    #[ignore = "subprocess helper, called by real_wal_requires_original_sidecar_admission"]
    fn wal_fixture_child() {
        let path =
            std::env::var_os("PRISENA_DUCKDB_WAL_FIXTURE_CHILD").expect("fixture child path");
        let mut db = writer(Path::new(&path));
        fixture_statement(
            &mut db,
            "CREATE TABLE persisted(id BIGINT); INSERT INTO persisted VALUES(1); CHECKPOINT; \
            INSERT INTO persisted VALUES(2)",
        );
        // Deliberately skip every Rust/native destructor to retain a committed
        // WAL. This is isolated to the child test process, never an app path.
        std::process::exit(17);
    }

    #[test]
    fn real_wal_requires_original_sidecar_admission() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("crashed.duckdb");
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::wal_fixture_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PRISENA_DUCKDB_WAL_FIXTURE_CHILD", &path)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(17));
        let wal_path = path.with_extension("duckdb.wal");
        assert!(wal_path.metadata().unwrap().len() > 0);
        let original = fs::read(&path).unwrap();
        let wal = fs::read(&wal_path).unwrap();
        #[cfg(target_os = "macos")]
        {
            let refusal = Command::new("python3")
                .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("source_probe.py"))
                .arg("--holding-reader")
                .arg(path.canonicalize().unwrap())
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert!(!refusal.status.success());
            assert!(
                String::from_utf8_lossy(&refusal.stderr)
                    .contains("required absent sibling exists: .wal")
            );
            assert_eq!(fs::read(&path).unwrap(), original);
            assert_eq!(fs::read(&wal_path).unwrap(), wal);
        }
        let copy = temp.path().join("blind-copy.duckdb");
        fs::copy(&path, &copy).unwrap();
        let count = |path: &Path| {
            let mut db = ReadOnlyDatabase::open(path).unwrap();
            let mut scan = db.scan("main", "persisted", Limits::default()).unwrap();
            let mut rows = 0;
            while let Some(batch) = scan.next_batch().unwrap() {
                rows += batch.num_rows();
            }
            rows
        };
        assert_eq!(
            count(&path),
            2,
            "READ_ONLY must replay the original committed WAL"
        );
        assert_eq!(
            count(&copy),
            1,
            "blind main-file copy silently omits the committed WAL row"
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::read(&wal_path).unwrap(), wal);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn admitted_fd_snapshot_streams_through_native_engine_and_cleans_on_retirement() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().canonicalize().unwrap().join("original.duckdb");
        fixture(&source);
        let original = fs::read(&source).unwrap();
        let scratch = temp.path().join("scratch");
        fs::create_dir(&scratch).unwrap();
        let mut peer = Command::new("python3")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("source_probe.py"))
            .arg("--holding-snapshot")
            .arg(&source)
            .arg(scratch.canonicalize().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(peer.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let evidence: serde_json::Value = serde_json::from_str(&line).unwrap();
        let snapshot = Path::new(evidence["snapshot_path"].as_str().unwrap());
        assert_eq!(
            evidence["actual_read_bytes"].as_u64().unwrap(),
            original.len() as u64
        );
        assert_eq!(fs::read(snapshot).unwrap(), original);
        assert!(
            writer_result(&source).is_err(),
            "source lease remains held while native snapshot reads run"
        );
        let audit = Audit::default();
        {
            let mut db = ReadOnlyDatabase::open_with_audit(snapshot, &audit).unwrap();
            let mut scan = db.scan("a\"b", "data.\"table", Limits::default()).unwrap();
            let batch = scan.next_batch().unwrap().unwrap();
            assert_eq!(batch.num_rows(), 3);
            assert_eq!(
                batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .value(0),
                1
            );
            assert_eq!(
                batch
                    .column(1)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap()
                    .value(0),
                "你好"
            );
            assert!(scan.next_batch().unwrap().is_none());
        }
        assert_drained(&audit);
        // Close native ownership before instructing the lease owner to remove
        // the immutable snapshot and release its original-source descriptor.
        peer.stdin.take().unwrap().write_all(b"x").unwrap();
        assert!(peer.wait().unwrap().success());
        assert!(!snapshot.exists());
        assert_eq!(fs::read_dir(&scratch).unwrap().count(), 0);
        assert!(writer_result(&source).is_ok());
        assert_eq!(fs::read(&source).unwrap(), original);
    }
}
