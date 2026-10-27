//! Closed fixed-projection native scans; user SQL remains outside this module.
use super::*;
use crate::admission::{Lease, ManagedOwner, ManagedVec, ManagedWeak, NATIVE_MUTEX_BYTES};
use crate::{PrimitiveType, TimestampUnit};
use arrow_array::RecordBatch;
use arrow_schema::SchemaRef;
use std::ffi::CStr;
use std::sync::TryLockError;

#[path = "scan_arrow.rs"]
mod arrow;
#[path = "scan_values.rs"]
mod values;
pub use values::{ScanAccount, ScanValueRetirement};

static NEXT_SCAN: AtomicU64 = AtomicU64::new(1);
const MAX_CONNECTIONS: usize = 8;

struct ConnectionPermit {
    database: Database,
}
impl ConnectionPermit {
    fn new(database: &Database) -> Result<Self> {
        let database = database.share()?;
        database
            .owner
            .get()
            .scans
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_CONNECTIONS).then_some(n + 1)
            })
            .map_err(|_| Error::new(ErrorCode::NativeOwnerLimit, "active-scan-connections"))?;
        Ok(Self { database })
    }
}
impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        self.database
            .owner
            .get()
            .scans
            .fetch_sub(1, Ordering::AcqRel);
    }
}
struct Slot {
    raw: ffi::duckdb_connection,
    permit: Option<ConnectionPermit>,
    generation: u64,
}
// SAFETY: ordinary calls are serialized by the database call mutex and one
// exclusively borrowed Cursor. Slot transitions/interrupt/disconnect share its
// own short gate; the pinned interrupt call only sets a native atomic flag.
unsafe impl Send for Slot {}
struct ConnectionState {
    slot: Mutex<Slot>,
    stopped: AtomicBool,
    _native_control: Lease,
}

/// Weak, connection/query-specific stop ownership. Sharing allocates nothing
/// and creates no allowance. A dead generation can never interrupt a new scan.
pub struct ScanStopHandle {
    state: ManagedWeak<ConnectionState>,
    generation: u64,
}
impl ScanStopHandle {
    pub fn share(&self) -> Result<Self> {
        Ok(Self {
            state: self.state.share()?,
            generation: self.generation,
        })
    }
    pub fn request_stop(&self) {
        let Ok(Some(state)) = self.state.upgrade() else {
            return;
        };
        state.get().stopped.store(true, Ordering::Release);
        match state.get().slot.try_lock() {
            Ok(slot) => {
                if slot.generation == self.generation && !slot.raw.is_null() {
                    unsafe { ffi::duckdb_interrupt(slot.raw) };
                }
            }
            Err(TryLockError::WouldBlock | TryLockError::Poisoned(_)) => {}
        }
    }
}

impl ConnectionState {
    // Teardown must run even after cancellation/deadline/source refusal. It
    // uses the same short native gate but never authorizes a new source read.
    fn cleanup(&self, run: impl FnOnce()) -> Result<()> {
        let database = {
            let slot = self.slot.lock().unwrap_or_else(|p| p.into_inner());
            slot.permit
                .as_ref()
                .ok_or_else(|| Error::new(ErrorCode::NativeUnavailable, "scan-closed"))?
                .database
                .share()?
        };
        let _native = database
            .owner
            .get()
            .native
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        run();
        Ok(())
    }

    fn call<T>(
        &self,
        control: &OperationControl<'_>,
        run: impl FnOnce(ffi::duckdb_connection) -> Result<T>,
    ) -> Result<T> {
        control.check_live()?;
        if self.stopped.load(Ordering::Acquire) {
            return Err(Error::new(ErrorCode::Cancelled, "native-scan"));
        }
        let (connection, database) = {
            let slot = self
                .slot
                .lock()
                .map_err(|_| Error::new(ErrorCode::NativeUnavailable, "scan-slot"))?;
            let database = slot
                .permit
                .as_ref()
                .ok_or_else(|| Error::new(ErrorCode::NativeUnavailable, "scan-closed"))?
                .database
                .share()?;
            (slot.raw, database)
        };
        if connection.is_null() {
            return Err(Error::new(ErrorCode::NativeUnavailable, "scan-closed"));
        }
        let native = database
            .owner
            .get()
            .native
            .lock()
            .map_err(|_| Error::new(ErrorCode::NativeUnavailable, "native-call-lock"))?;
        // Another connection may occupy this gate. Recheck after waiting,
        // before any new native work on the original source.
        control.check_live()?;
        native.check_source()?;
        if self.stopped.load(Ordering::Acquire) {
            return Err(Error::new(ErrorCode::Cancelled, "native-scan"));
        }
        let outcome = run(connection);
        let source = native.check_source();
        drop(native);
        control.check_live()?;
        source?;
        if self.stopped.load(Ordering::Acquire) {
            return Err(Error::new(ErrorCode::Cancelled, "native-scan"));
        }
        outcome
    }
}

/// A fresh owned connection/cursor, moved to one blocking producer. No database
/// or native call mutex is held while a batch is returned or a channel waits.
pub struct ScanCursor {
    state: Option<ManagedOwner<ConnectionState>>,
    account: Option<ScanAccount>,
    activity: Option<values::ScanActivity>,
    schema: Option<SchemaRef>,
    types: Option<ManagedVec<PrimitiveType>>,
    sql: Option<ManagedBytes>,
    prepared: ffi::duckdb_prepared_statement,
    pending: ffi::duckdb_pending_result,
    result: ffi::duckdb_result,
    result_live: bool,
    chunk: ffi::duckdb_data_chunk,
    chunk_offset: usize,
    closed: bool,
}
// SAFETY: no raw handle is exposed or cloned; ordinary methods require &mut
// Cursor, calls serialize on the database gate, and Stop owns a pinned weak
// generation whose only concurrent native operation is the atomic interrupt.
unsafe impl Send for ScanCursor {}

impl Database {
    pub fn scan(
        &self,
        table: TableId,
        projection: &[usize],
        account: ScanAccount,
        control: &OperationControl<'_>,
    ) -> Result<ScanCursor> {
        control.check_live()?;
        let table = self.table(table)?;
        let quote = table.scan_schema_bytes()?;
        if projection.len() > 64
            || projection
                .iter()
                .any(|i| *i >= table.table.columns.as_slice().len())
        {
            return Err(Error::new(
                ErrorCode::InvalidProjection,
                "native-column-ordinals",
            ));
        }
        // Schema/Fields/RecordBatch are the explicit bounded framework header
        // boundary. Prepay constructor overlap and keep original charge; buffer
        // and source Array nodes are separately anchored through physical free.
        let projected_headers =
            2 * projection.len() * std::mem::size_of::<Arc<arrow_schema::Field>>()
                + 2 * std::mem::size_of::<usize>()
                + std::mem::size_of::<arrow_schema::Schema>()
                + 2 * std::mem::size_of::<usize>();
        account.budget().retain_control(
            quote
                .checked_add(projected_headers)
                .ok_or_else(|| Error::new(ErrorCode::CapacityExceeded, "scan-schema-layout"))?,
        )?;
        let full = table.scan_schema()?;
        // Arrow Schema::project collects a fallible iterator whose lower size
        // hint is zero; its Vec can grow beyond the already-paid cardinality.
        // Ordinals were validated above, so construct the exact capacity here.
        let mut fields = Vec::with_capacity(projection.len());
        for &ordinal in projection {
            fields.push(Arc::clone(&full.fields()[ordinal]));
        }
        let schema = Arc::new(arrow_schema::Schema::new(fields));
        account.schema(Arc::clone(&schema))?;
        let mut types = ManagedVec::new(account.budget(), projection.len())?;
        for &ordinal in projection {
            let TypeSupport::Primitive(kind) = table.table.columns.as_slice()[ordinal].support
            else {
                return Err(Error::new(
                    ErrorCode::UnsupportedRows,
                    "whole-table-row-policy",
                ));
            };
            types.push(kind)?;
        }
        let sql = scan_sql(&table, projection, &account)?;
        let permit = ConnectionPermit::new(self)?;
        let generation = NEXT_SCAN
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| Error::new(ErrorCode::CounterOverflow, "scan-generation"))?;
        let native_control = account.budget().reserve(NATIVE_MUTEX_BYTES)?;
        let state = ManagedOwner::new(
            account.budget(),
            ConnectionState {
                slot: Mutex::new(Slot {
                    raw: ptr::null_mut(),
                    permit: Some(permit),
                    generation,
                }),
                stopped: AtomicBool::new(false),
                _native_control: native_control,
            },
        )?;
        let activity = account.begin()?;
        let mut cursor = ScanCursor {
            state: Some(state),
            account: Some(account),
            activity: Some(activity),
            schema: Some(schema),
            types: Some(types),
            sql: Some(sql),
            prepared: ptr::null_mut(),
            pending: ptr::null_mut(),
            result: unsafe { std::mem::zeroed() },
            result_live: false,
            chunk: ptr::null_mut(),
            chunk_offset: 0,
            closed: false,
        };
        cursor.initialize(control)?;
        Ok(cursor)
    }
}

fn scan_sql(
    table: &TableView<'_>,
    projection: &[usize],
    account: &ScanAccount,
) -> Result<ManagedBytes> {
    fn quoted_len(value: &str) -> usize {
        value.len() + value.bytes().filter(|b| *b == b'"').count() + 2
    }
    let catalog = metadata_text(&table.database.owner.get().catalog.name);
    let mut len = b"SELECT ".len() + b" FROM ".len() + 2 + 1;
    len += quoted_len(catalog) + quoted_len(table.schema()) + quoted_len(table.name());
    if projection.is_empty() {
        len += 1;
    } else {
        len += projection.len() - 1;
        for &index in projection {
            len += quoted_len(metadata_text(&table.table.columns.as_slice()[index].name));
        }
    }
    let mut bytes = account.allocate(len, 1)?;
    let output = bytes.as_mut_slice();
    let mut at = 0;
    fn write(output: &mut [u8], at: &mut usize, value: &[u8]) {
        output[*at..*at + value.len()].copy_from_slice(value);
        *at += value.len();
    }
    fn quote(output: &mut [u8], at: &mut usize, value: &str) {
        write(output, at, b"\"");
        for byte in value.bytes() {
            write(output, at, &[byte]);
            if byte == b'"' {
                write(output, at, b"\"");
            }
        }
        write(output, at, b"\"");
    }
    write(output, &mut at, b"SELECT ");
    if projection.is_empty() {
        write(output, &mut at, b"1");
    } else {
        for (i, index) in projection.iter().copied().enumerate() {
            if i != 0 {
                write(output, &mut at, b",");
            }
            quote(
                output,
                &mut at,
                metadata_text(&table.table.columns.as_slice()[index].name),
            );
        }
    }
    write(output, &mut at, b" FROM ");
    quote(output, &mut at, catalog);
    write(output, &mut at, b".");
    quote(output, &mut at, table.schema());
    write(output, &mut at, b".");
    quote(output, &mut at, table.name());
    write(output, &mut at, &[0]);
    if at != len {
        return Err(Error::new(ErrorCode::NativeProtocol, "scan-sql-layout"));
    }
    Ok(bytes.finish())
}

impl ScanCursor {
    /// Share the already-paid projected schema without native work or a new
    /// allocation. Empty-stream encoders must release this alias before the
    /// account's final value retirement.
    pub fn schema(&self) -> Result<SchemaRef> {
        self.schema
            .as_ref()
            .filter(|_| !self.closed)
            .map(Arc::clone)
            .ok_or_else(|| Error::new(ErrorCode::NativeUnavailable, "scan-closed"))
    }

    fn state(&self) -> Result<&ConnectionState> {
        self.state
            .as_ref()
            .map(ManagedOwner::get)
            .ok_or_else(|| Error::new(ErrorCode::NativeUnavailable, "scan-closed"))
    }
    fn initialize(&mut self, control: &OperationControl<'_>) -> Result<()> {
        control.check_live()?;
        {
            let state = self.state()?;
            let mut slot = state
                .slot
                .lock()
                .map_err(|_| Error::new(ErrorCode::NativeUnavailable, "scan-slot"))?;
            let database = slot
                .permit
                .as_ref()
                .ok_or_else(|| Error::new(ErrorCode::NativeUnavailable, "scan-closed"))?
                .database
                .share()?;
            let native = database
                .owner
                .get()
                .native
                .lock()
                .map_err(|_| Error::new(ErrorCode::NativeUnavailable, "native-call-lock"))?;
            control.check_live()?;
            native.check_source()?;
            let status = unsafe { ffi::duckdb_connect(native.raw, &mut slot.raw) };
            native.check_source()?;
            if status != SUCCESS {
                return Err(Error::new(ErrorCode::NativeOpen, "scan-connect"));
            }
        }
        control.check_live()?;
        let sql = CStr::from_bytes_with_nul(self.sql.as_ref().unwrap().as_slice())
            .map_err(|_| Error::new(ErrorCode::NativeProtocol, "scan-sql"))?;
        let state = self.state.as_ref().unwrap().share()?;
        let status = state.get().call(control, |connection| {
            Ok(unsafe { ffi::duckdb_prepare(connection, sql.as_ptr(), &mut self.prepared) })
        });
        let prepared = self.prepared;
        if status? != SUCCESS {
            return Err(native_failure(
                ErrorCode::NativeQuery,
                "scan-prepare",
                unsafe { ffi::duckdb_prepare_error(prepared) },
            ));
        }
        let types = self.types.as_ref().unwrap().as_slice();
        let status = state.get().call(control, |_| {
            if unsafe { ffi::duckdb_prepared_statement_type(prepared) }
                != ffi::duckdb_statement_type_DUCKDB_STATEMENT_TYPE_SELECT
                || unsafe { ffi::duckdb_nparams(prepared) } != 0
                || unsafe { ffi::duckdb_prepared_statement_column_count(prepared) }
                    != types.len().max(1) as u64
            {
                return Err(Error::new(ErrorCode::NativeProtocol, "scan-prepared-shape"));
            }
            for (i, kind) in types.iter().enumerate() {
                if TypeSupport::from_capi_type(unsafe {
                    ffi::duckdb_prepared_statement_column_type(prepared, i as u64)
                }) != TypeSupport::Primitive(*kind)
                {
                    return Err(Error::new(ErrorCode::NativeProtocol, "scan-prepared-type"));
                }
            }
            Ok(unsafe { ffi::duckdb_pending_prepared_streaming(prepared, &mut self.pending) })
        });
        if status? != SUCCESS {
            return Err(native_failure(
                ErrorCode::NativeQuery,
                "scan-pending",
                unsafe { ffi::duckdb_pending_error(self.pending) },
            ));
        }
        // The constructor submits only. The caller publishes Stop before the
        // first next_batch drives any pending task or fetches a chunk.
        Ok(())
    }

    pub fn stop_handle(&self) -> Result<ScanStopHandle> {
        let state = self
            .state
            .as_ref()
            .ok_or_else(|| Error::new(ErrorCode::NativeUnavailable, "scan-closed"))?;
        let generation = state
            .get()
            .slot
            .lock()
            .map_err(|_| Error::new(ErrorCode::NativeUnavailable, "scan-slot"))?
            .generation;
        Ok(ScanStopHandle {
            state: state.downgrade()?,
            generation,
        })
    }

    pub fn next_batch(&mut self, control: &OperationControl<'_>) -> Result<Option<RecordBatch>> {
        if self.closed {
            return Ok(None);
        }
        let outcome = self.next_inner(control);
        if outcome.is_err() {
            let _ = self.close();
        }
        outcome
    }
    fn next_inner(&mut self, control: &OperationControl<'_>) -> Result<Option<RecordBatch>> {
        control.check_live()?;
        self.account.as_ref().unwrap().check_open()?;
        self.account.as_ref().unwrap().reap()?;
        if !self.result_live {
            loop {
                let pending = self.pending;
                let status = self.state()?.call(control, |_| {
                    Ok(unsafe { ffi::duckdb_pending_execute_task(pending) })
                })?;
                match status {
                    ffi::duckdb_pending_state_DUCKDB_PENDING_RESULT_READY => break,
                    ffi::duckdb_pending_state_DUCKDB_PENDING_RESULT_NOT_READY
                    | ffi::duckdb_pending_state_DUCKDB_PENDING_NO_TASKS_AVAILABLE => {
                        std::thread::yield_now()
                    }
                    _ => {
                        return Err(native_failure(
                            ErrorCode::NativeQuery,
                            "scan-execute",
                            unsafe { ffi::duckdb_pending_error(pending) },
                        ));
                    }
                }
            }
            let pending = self.pending;
            // Publish ownership before invoking any callback. A panic in a
            // post-native checkpoint must see this result in Cursor Drop too.
            self.result_live = true;
            let state = self.state.as_ref().unwrap().share()?;
            let status = state.get().call(control, |_| {
                Ok(unsafe { ffi::duckdb_execute_pending(pending, &mut self.result) })
            });
            if status? != SUCCESS {
                return Err(native_failure(
                    ErrorCode::NativeQuery,
                    "scan-result",
                    unsafe { ffi::duckdb_result_error(&mut self.result) },
                ));
            }
            let mut result = self.result;
            let types = self.types.as_ref().unwrap().as_slice();
            self.state()?.call(control, |_| {
                if !unsafe { ffi::duckdb_result_is_streaming(result) } {
                    return Err(Error::new(
                        ErrorCode::UnsupportedRows,
                        "native-streaming-required",
                    ));
                }
                if unsafe { ffi::duckdb_column_count(&mut result) } != types.len().max(1) as u64 {
                    return Err(Error::new(ErrorCode::NativeProtocol, "scan-result-shape"));
                }
                for (i, kind) in types.iter().enumerate() {
                    if TypeSupport::from_capi_type(unsafe {
                        ffi::duckdb_column_type(&mut result, i as u64)
                    }) != TypeSupport::Primitive(*kind)
                    {
                        return Err(Error::new(ErrorCode::NativeProtocol, "scan-result-type"));
                    }
                }
                Ok(())
            })?;
        }
        if !self.chunk.is_null()
            && self.chunk_offset == unsafe { ffi::duckdb_data_chunk_get_size(self.chunk) } as usize
        {
            let state = self.state.as_ref().unwrap().share()?;
            state
                .get()
                .cleanup(|| unsafe { ffi::duckdb_destroy_data_chunk(&mut self.chunk) })?;
            self.chunk_offset = 0;
        }
        if self.chunk.is_null() {
            let result = self.result;
            // Write into the owned field before post-call fences, including
            // their unwind path. Teardown never relies on a bare local pointer.
            let state = self.state.as_ref().unwrap().share()?;
            state.get().call(control, |_| {
                self.chunk = unsafe { ffi::duckdb_fetch_chunk(result) };
                Ok(())
            })?;
            if self.chunk.is_null() {
                let mut result = self.result;
                self.state()?.call(control, |_| {
                    let error = unsafe { ffi::duckdb_result_error(&mut result) };
                    if !error.is_null() {
                        return Err(native_failure(ErrorCode::NativeQuery, "scan-fetch", error));
                    }
                    Ok(())
                })?;
                self.close()?;
                return Ok(None);
            }
        }
        let account = self.account.as_ref().unwrap();
        let (batch, rows) = arrow::copy_chunk(
            self.chunk,
            self.chunk_offset,
            self.types.as_ref().unwrap().as_slice(),
            account,
            Arc::clone(self.schema.as_ref().unwrap()),
            control,
        )?;
        if rows == 0 {
            return Err(Error::new(ErrorCode::NativeProtocol, "scan-no-progress"));
        }
        self.chunk_offset += rows;
        self.state()?.call(control, |_| Ok(()))?;
        Ok(Some(batch))
    }

    pub fn close(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        if let Some(state) = &self.state {
            state.get().stopped.store(true, Ordering::Release);
            let (mut raw, permit) = {
                let mut slot = state.get().slot.lock().unwrap_or_else(|p| p.into_inner());
                let raw = std::mem::replace(&mut slot.raw, ptr::null_mut());
                (raw, slot.permit.take())
            };
            if let Some(permit) = permit {
                let _call = permit
                    .database
                    .owner
                    .get()
                    .native
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                unsafe {
                    ffi::duckdb_destroy_data_chunk(&mut self.chunk);
                    if self.result_live {
                        ffi::duckdb_destroy_result(&mut self.result);
                        self.result_live = false;
                    }
                    ffi::duckdb_destroy_pending(&mut self.pending);
                    ffi::duckdb_destroy_prepare(&mut self.prepared);
                    ffi::duckdb_disconnect(&mut raw);
                }
                drop(_call);
                drop(permit);
            }
        }
        drop(self.schema.take());
        drop(self.types.take());
        drop(self.sql.take());
        drop(self.state.take());
        drop(self.activity.take());
        drop(self.account.take());
        Ok(())
    }
}
impl Drop for ScanCursor {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
