//! One cumulative original working account and value-only retirement anchors.
use super::*;
use crate::admission::{Lease, ManagedOwner, ManagedVec, NATIVE_MUTEX_BYTES};
use crate::{ManagedBytesBuilder, ScanLimits};
use arrow_array::{Array, ArrayRef};
use arrow_buffer::Buffer;
use arrow_schema::{DataType, Field, SchemaRef};
use std::alloc::Layout;

struct BufferAnchor {
    value: Buffer,
    // Declaration order matters: synchronous node destruction precedes refund.
    _control: Lease,
}
struct ArrayAnchor {
    value: ArrayRef,
    _control: Lease,
}
struct TimezoneAnchor {
    value: Arc<str>,
    _control: Lease,
}
struct Anchors {
    buffers: ManagedVec<BufferAnchor>,
    arrays: ManagedVec<ArrayAnchor>,
    timezones: ManagedVec<TimezoneAnchor>,
    fields: ManagedVec<Arc<Field>>,
    // These distinct schema datatype allocations use the prior retained
    // schema-construction quote, not the reusable Array timezone tickets.
    schema_timezones: ManagedVec<Arc<str>>,
    schema: Option<SchemaRef>,
    started: bool,
}
struct Registry {
    budget: ManagedBudget,
    limits: ScanLimits,
    closed: AtomicBool,
    active: AtomicBool,
    base_live: AtomicUsize,
    anchors: Mutex<Anchors>,
    _native_control: Lease,
}

/// Move-only per-execution account. K is the caller's original prepaid working
/// lease; it grants no extra capacity, source authority or native heap bound.
pub struct ScanAccount {
    registry: ManagedOwner<Registry>,
}
/// Value/account state only: no Database, source, Job or native handles.
pub struct ScanValueRetirement {
    registry: ManagedOwner<Registry>,
}
pub(super) struct ScanActivity(ManagedOwner<Registry>);
impl Drop for ScanActivity {
    fn drop(&mut self) {
        self.0.get().active.store(false, Ordering::Release);
    }
}

fn lock_error() -> Error {
    Error::new(ErrorCode::AccountingUnavailable, "scan-values-lock")
}
fn arc_control<T>() -> Result<usize> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| Error::new(ErrorCode::CapacityExceeded, "scan-array-layout"))
}

impl ScanAccount {
    pub fn new<K: Send + Sync + 'static>(
        limits: ScanLimits,
        keeper: K,
    ) -> Result<(Self, ScanValueRetirement)> {
        let limits = limits.validate()?;
        let budget = ManagedBudget::new_retaining(limits.working_bytes()?, keeper)?;
        let native_control = budget.reserve(NATIVE_MUTEX_BYTES)?;
        let anchors = Anchors {
            buffers: ManagedVec::new(&budget, limits.buffer_slots)?,
            arrays: ManagedVec::new(&budget, limits.array_slots)?,
            timezones: ManagedVec::new(&budget, limits.array_slots)?,
            fields: ManagedVec::new(&budget, 64)?,
            schema_timezones: ManagedVec::new(&budget, 64)?,
            schema: None,
            started: false,
        };
        let registry = ManagedOwner::new(
            &budget,
            Registry {
                budget: budget.share()?,
                limits,
                closed: AtomicBool::new(false),
                active: AtomicBool::new(false),
                base_live: AtomicUsize::new(0),
                anchors: Mutex::new(anchors),
                _native_control: native_control,
            },
        )?;
        drop(registry.get().anchors.lock().map_err(|_| lock_error())?);
        registry
            .get()
            .base_live
            .store(budget.snapshot()?.live_capacity, Ordering::Release);
        Ok((
            Self {
                registry: registry.share()?,
            },
            ScanValueRetirement { registry },
        ))
    }

    pub fn limits(&self) -> ScanLimits {
        self.registry.get().limits
    }

    pub(super) fn check_open(&self) -> Result<()> {
        let r = self.registry.get();
        if r.closed.load(Ordering::Acquire) {
            return Err(Error::new(
                ErrorCode::AccountingUnavailable,
                "scan-values-closed",
            ));
        }
        Ok(())
    }
    pub(super) fn begin(&self) -> Result<ScanActivity> {
        let r = self.registry.get();
        let mut anchors = r.anchors.lock().map_err(|_| lock_error())?;
        self.check_open()?;
        if anchors.started {
            return Err(Error::new(
                ErrorCode::InvalidProjection,
                "scan-account-reused",
            ));
        }
        let activity = ScanActivity(self.registry.share()?);
        anchors.started = true;
        r.active.store(true, Ordering::Release);
        Ok(activity)
    }
    pub(super) fn budget(&self) -> &ManagedBudget {
        &self.registry.get().budget
    }
    pub(super) fn allocate(&self, bytes: usize, alignment: usize) -> Result<ManagedBytesBuilder> {
        self.check_open()?;
        self.budget().allocate(bytes, alignment)
    }

    pub(super) fn buffer(&self, storage: ManagedBytes) -> Result<Buffer> {
        if !storage.belongs_to(self.budget()) {
            return Err(Error::new(
                ErrorCode::AccountingUnavailable,
                "foreign-scan-buffer",
            ));
        }
        let mut anchors = self
            .registry
            .get()
            .anchors
            .lock()
            .map_err(|_| lock_error())?;
        self.check_open()?;
        if anchors.buffers.as_slice().len() == self.limits().buffer_slots {
            return Err(Error::new(ErrorCode::CapacityExceeded, "scan-buffer-slots"));
        }
        // Same source-qualified no-pool bound as arrow_storage.rs, held in a
        // move-only ticket outside BOTH Arcs instead of refunding at payload Drop.
        let control = self.budget().reserve(16 * std::mem::size_of::<usize>())?;
        let pointer = storage.pointer();
        let len = storage.as_slice().len();
        let owner = Arc::new(storage);
        let buffer = unsafe { Buffer::from_custom_allocation(pointer, len, owner) };
        anchors.buffers.push(BufferAnchor {
            value: buffer.clone(),
            _control: control,
        })?;
        Ok(buffer)
    }

    pub(super) fn array<T: Array + 'static>(
        &self,
        build: impl FnOnce() -> Result<T>,
    ) -> Result<ArrayRef> {
        let mut anchors = self
            .registry
            .get()
            .anchors
            .lock()
            .map_err(|_| lock_error())?;
        self.check_open()?;
        if anchors.arrays.as_slice().len() == self.limits().array_slots
            || anchors.timezones.as_slice().len() == self.limits().array_slots
        {
            return Err(Error::new(ErrorCode::CapacityExceeded, "scan-array-slots"));
        }
        let control = self.budget().reserve(arc_control::<T>()?)?;
        // UTC Arc<str> is independently cloneable through Array::data_type,
        // including Weak aliases. Price it before construction, then anchor
        // its physical allocation separately from the outer Array Arc.
        let timezone_control = self.budget().reserve(4 * std::mem::size_of::<usize>())?;
        let value = build()?;
        if let DataType::Timestamp(_, Some(timezone)) = value.data_type() {
            if timezone.as_ref() != "UTC" {
                return Err(Error::new(ErrorCode::NativeProtocol, "scan-timezone"));
            }
            anchors.timezones.push(TimezoneAnchor {
                value: Arc::clone(timezone),
                _control: timezone_control,
            })?;
        } else {
            drop(timezone_control);
        }
        let value: ArrayRef = Arc::new(value);
        anchors.arrays.push(ArrayAnchor {
            value: Arc::clone(&value),
            _control: control,
        })?;
        Ok(value)
    }

    pub(super) fn schema(&self, schema: SchemaRef) -> Result<()> {
        let mut anchors = self
            .registry
            .get()
            .anchors
            .lock()
            .map_err(|_| lock_error())?;
        self.check_open()?;
        if anchors.schema.is_some() || !anchors.fields.as_slice().is_empty() {
            return Err(Error::new(
                ErrorCode::InvalidProjection,
                "scan-schema-reused",
            ));
        }
        for field in schema.fields() {
            if !anchors
                .fields
                .as_slice()
                .iter()
                .any(|existing| Arc::ptr_eq(existing, field))
            {
                anchors.fields.push(Arc::clone(field))?;
            }
            if let DataType::Timestamp(_, Some(timezone)) = field.data_type() {
                if timezone.as_ref() != "UTC" {
                    return Err(Error::new(
                        ErrorCode::NativeProtocol,
                        "scan-schema-timezone",
                    ));
                }
                if !anchors
                    .schema_timezones
                    .as_slice()
                    .iter()
                    .any(|existing| Arc::ptr_eq(existing, timezone))
                {
                    anchors.schema_timezones.push(Arc::clone(timezone))?;
                }
            }
        }
        anchors.schema = Some(schema);
        Ok(())
    }

    /// Called between bounded work units, never while a native/queue lock is
    /// held. Destructors and original credit return run outside this lock.
    pub(super) fn reap(&self) -> Result<()> {
        reap(self.registry.get())
    }
}

fn reap(r: &Registry) -> Result<()> {
    loop {
        let ready = {
            let mut a = r.anchors.lock().map_err(|_| lock_error())?;
            let at = a
                .arrays
                .as_mut_slice()
                .iter_mut()
                .position(|entry| Arc::get_mut(&mut entry.value).is_some());
            at.map(|at| a.arrays.swap_remove(at))
        };
        match ready {
            Some(value) => drop(value),
            None => break,
        }
    }
    loop {
        let ready = {
            let mut a = r.anchors.lock().map_err(|_| lock_error())?;
            let at = a
                .timezones
                .as_mut_slice()
                .iter_mut()
                .position(|entry| Arc::get_mut(&mut entry.value).is_some());
            at.map(|at| a.timezones.swap_remove(at))
        };
        match ready {
            Some(value) => drop(value),
            None => break,
        }
    }
    loop {
        let ready = {
            let mut a = r.anchors.lock().map_err(|_| lock_error())?;
            let at = a
                .buffers
                .as_slice()
                .iter()
                .position(|entry| entry.value.strong_count() == 1);
            at.map(|at| a.buffers.swap_remove(at))
        };
        match ready {
            Some(value) => drop(value),
            None => break,
        }
    }
    let schema = {
        let mut a = r.anchors.lock().map_err(|_| lock_error())?;
        if a.schema
            .as_mut()
            .is_some_and(|schema| Arc::get_mut(schema).is_some())
        {
            a.schema.take()
        } else {
            None
        }
    };
    drop(schema);
    loop {
        let ready = {
            let mut a = r.anchors.lock().map_err(|_| lock_error())?;
            let at = a
                .fields
                .as_mut_slice()
                .iter_mut()
                .position(|field| Arc::get_mut(field).is_some());
            at.map(|at| a.fields.swap_remove(at))
        };
        match ready {
            Some(value) => drop(value),
            None => break,
        }
    }
    loop {
        let ready = {
            let mut a = r.anchors.lock().map_err(|_| lock_error())?;
            let at = a
                .schema_timezones
                .as_mut_slice()
                .iter_mut()
                .position(|timezone| Arc::get_mut(timezone).is_some());
            at.map(|at| a.schema_timezones.swap_remove(at))
        };
        match ready {
            Some(value) => drop(value),
            None => break,
        }
    }
    Ok(())
}

impl ScanValueRetirement {
    pub fn share(&self) -> Result<Self> {
        Ok(Self {
            registry: self.registry.share()?,
        })
    }
    pub fn snapshot(&self) -> Result<ManagedSnapshot> {
        self.registry.get().budget.snapshot()
    }

    /// Idempotently close publication and retire unique original nodes. Active
    /// cursors, raw aliases or weak stop controls refuse; never block/join here.
    /// Administrative registry storage stays paid until this handle's last Drop.
    pub fn retire(&self) -> Result<()> {
        let r = self.registry.get();
        {
            let _a = r.anchors.lock().map_err(|_| lock_error())?;
            r.closed.store(true, Ordering::Release);
            if r.active.load(Ordering::Acquire) {
                return Err(Error::new(
                    ErrorCode::AccountingUnavailable,
                    "scan-still-active",
                ));
            }
        }
        reap(r)?;
        let a = r.anchors.lock().map_err(|_| lock_error())?;
        if !a.arrays.as_slice().is_empty()
            || !a.timezones.as_slice().is_empty()
            || !a.buffers.as_slice().is_empty()
            || !a.fields.as_slice().is_empty()
            || !a.schema_timezones.as_slice().is_empty()
            || a.schema.is_some()
        {
            return Err(Error::new(
                ErrorCode::AccountingUnavailable,
                "scan-values-still-aliased",
            ));
        }
        drop(a);
        if r.budget.snapshot()?.live_capacity != r.base_live.load(Ordering::Acquire) {
            return Err(Error::new(
                ErrorCode::AccountingUnavailable,
                "scan-control-still-aliased",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow_array::Int32Array;
    use arrow_buffer::ScalarBuffer;
    use arrow_schema::{DataType, Schema};

    struct Keeper(Arc<AtomicUsize>);
    impl Drop for Keeper {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn raw_sliced_buffer_and_array_aliases_hold_one_original_payment_until_retirement() {
        let drops = Arc::new(AtomicUsize::new(0));
        let (account, retirement) =
            ScanAccount::new(ScanLimits::default(), Keeper(Arc::clone(&drops))).unwrap();
        let base = retirement.snapshot().unwrap();
        let mut bytes = account.allocate(8, 4).unwrap();
        bytes
            .as_mut_slice()
            .copy_from_slice(&[1_i32.to_ne_bytes(), 2_i32.to_ne_bytes()].concat());
        let buffer = account.buffer(bytes.finish()).unwrap();
        let alias = buffer.slice_with_length(4, 4);
        let array = account
            .array(|| Ok(Int32Array::new(ScalarBuffer::new(buffer, 0, 2), None)))
            .unwrap();
        let array_alias = Arc::clone(&array);
        drop(array);
        drop(account);
        assert!(retirement.retire().is_err());
        drop(array_alias);
        assert!(retirement.retire().is_err());
        assert_eq!(alias.as_slice(), &2_i32.to_ne_bytes());
        drop(alias);
        retirement.retire().unwrap();
        retirement.retire().unwrap();
        assert_eq!(
            retirement.snapshot().unwrap().live_capacity,
            base.live_capacity
        );
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        let last = retirement.share().unwrap();
        drop(retirement);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        drop(last);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn field_weak_alias_and_duplicate_projection_have_distinct_retirement_outcomes() {
        let (account, retirement) = ScanAccount::new(ScanLimits::default(), ()).unwrap();
        let field = Arc::new(Field::new("same", DataType::Int32, true));
        let weak = Arc::downgrade(&field);
        let schema = Arc::new(Schema::new(vec![Arc::clone(&field), Arc::clone(&field)]));
        account.schema(Arc::clone(&schema)).unwrap();
        drop(schema);
        drop(field);
        drop(account);
        assert!(
            retirement.retire().is_err(),
            "even a weak Field alias prevents physical control retirement"
        );
        drop(weak);
        retirement.retire().unwrap();
    }

    #[test]
    fn utc_datatype_strong_and_weak_aliases_outlive_the_unique_array_control() {
        let (account, retirement) = ScanAccount::new(ScanLimits::default(), ()).unwrap();
        let bytes = account
            .buffer(account.allocate(8, 8).unwrap().finish())
            .unwrap();
        let array = account
            .array(|| {
                Ok(arrow_array::TimestampMicrosecondArray::new(
                    ScalarBuffer::new(bytes, 0, 1),
                    None,
                )
                .with_timezone("UTC"))
            })
            .unwrap();
        let timezone = match array.data_type() {
            DataType::Timestamp(_, Some(timezone)) => Arc::clone(timezone),
            _ => panic!("fixed UTC constructor must retain its exact datatype"),
        };
        let weak = Arc::downgrade(&timezone);
        drop(array);
        drop(account);
        assert!(retirement.retire().is_err());
        assert_eq!(timezone.as_ref(), "UTC");
        drop(timezone);
        assert!(
            retirement.retire().is_err(),
            "weak datatype controls also remain physically paid"
        );
        drop(weak);
        retirement.retire().unwrap();
    }

    #[test]
    fn separately_created_schema_datatype_aliases_keep_original_w_after_fields_drop() {
        let (account, retirement) = ScanAccount::new(ScanLimits::default(), ()).unwrap();
        // This isolated constructor fixture prepays schema/Field/timezone
        // storage. Database::scan uses scan_schema_bytes before constructing it.
        account.budget().retain_control(4096).unwrap();
        let field = Arc::new(Field::new(
            "time",
            DataType::Timestamp(
                arrow_schema::TimeUnit::Microsecond,
                Some(Arc::<str>::from("UTC")),
            ),
            true,
        ));
        let schema = Arc::new(Schema::new(vec![Arc::clone(&field), Arc::clone(&field)]));
        let escaped = field.data_type().clone();
        let DataType::Timestamp(_, Some(timezone)) = &escaped else {
            unreachable!()
        };
        let weak = Arc::downgrade(timezone);
        account.schema(Arc::clone(&schema)).unwrap();
        assert_eq!(
            account
                .registry
                .get()
                .anchors
                .lock()
                .unwrap()
                .schema_timezones
                .as_slice()
                .len(),
            1,
            "duplicate projections must share the original timezone anchor"
        );
        drop(schema);
        drop(field);
        drop(account);
        assert!(
            retirement.retire().is_err(),
            "schema datatype has distinct ownership from any Array timezone"
        );
        drop(escaped);
        assert!(
            retirement.retire().is_err(),
            "schema timezone Weak control stays physically paid"
        );
        drop(weak);
        retirement.retire().unwrap();
        retirement.retire().unwrap();
    }

    #[test]
    fn active_execution_and_dead_weak_native_controls_refuse_without_publishing_new_values() {
        let (account, retirement) = ScanAccount::new(ScanLimits::default(), ()).unwrap();
        let activity = account.begin().unwrap();
        assert!(account.begin().is_err());
        assert!(retirement.retire().is_err());
        assert!(account.allocate(1, 1).is_err());
        drop(activity);
        retirement.retire().unwrap();

        let (account, retirement) = ScanAccount::new(ScanLimits::default(), ()).unwrap();
        let native = ManagedOwner::new(account.budget(), ()).unwrap();
        let weak = native.downgrade().unwrap();
        drop(native);
        drop(account);
        assert!(retirement.retire().is_err());
        assert!(weak.upgrade().unwrap().is_none());
        drop(weak);
        retirement.retire().unwrap();
    }

    #[test]
    fn finite_registry_slots_and_foreign_storage_refuse_before_arrow_publication() {
        let limits = ScanLimits {
            buffer_slots: 1,
            array_slots: 1,
            ..ScanLimits::default()
        };
        let (account, retirement) = ScanAccount::new(limits, ()).unwrap();
        let foreign = ManagedBudget::new(4096).unwrap();
        assert!(account.buffer(foreign.copy(b"foreign").unwrap()).is_err());
        let first = account
            .buffer(account.allocate(1, 1).unwrap().finish())
            .unwrap();
        assert!(
            account
                .buffer(account.allocate(1, 1).unwrap().finish())
                .is_err()
        );
        let array = account
            .array(|| Ok(arrow_array::NullArray::new(1)))
            .unwrap();
        assert!(
            account
                .array(|| Ok(arrow_array::NullArray::new(1)))
                .is_err()
        );
        drop(first);
        drop(array);
        account.reap().unwrap();
        assert!(
            account
                .buffer(account.allocate(1, 1).unwrap().finish())
                .is_ok()
        );
        drop(account);
        retirement.retire().unwrap();
    }
}
