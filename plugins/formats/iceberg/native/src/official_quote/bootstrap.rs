//! Two original Apache default validator statics: fixed process ownership and
//! constructor-only serialization. No custom validator, parser or source grant.
use apache_avro::validator::{RecordFieldNameValidator, SchemaNameValidator};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
mod bill;
mod v1;
pub use bill::{FixedProcessBill, PatternBill, fixed_process_bill};
pub use v1::{V1ProcessBill, V1ProcessUsage, ensure_v1_schema, v1_process_bill, v1_process_usage};
const NAME_PATTERN: &str = r"^((?P<namespace>([A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z_][A-Za-z0-9_]*)*)?)\.)?(?P<name>[A-Za-z_][A-Za-z0-9_]*)$";
const FIELD_PATTERN: &str = r"^[A-Za-z_][A-Za-z0-9_]*$";
struct ExistingDefaults;
impl SchemaNameValidator for ExistingDefaults {}
impl RecordFieldNameValidator for ExistingDefaults {}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixedValidatorFacts {
    pub name_pattern_bytes: usize,
    pub name_capture_groups: usize,
    pub field_pattern_bytes: usize,
    pub field_capture_groups: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProfileMismatch;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BootstrapError {
    Profile,
    Arithmetic,
    Poisoned,
    Reentrant,
    OwnerMismatch,
}
impl std::fmt::Display for BootstrapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Profile => "Fixed Apache validator source profile mismatch",
            Self::Arithmetic => "Fixed Apache process quote overflow",
            Self::Poisoned => "Apache constructor gate is poisoned",
            Self::Reentrant => "Apache constructor gate cannot be entered recursively",
            Self::OwnerMismatch => "Fixed Apache process owner mismatch",
        })
    }
}
impl std::error::Error for BootstrapError {}
// This permanent owner is published BEFORE the first mutex/Regex construction.
// Statics are never dropped; failed/partial initialization therefore also keeps
// its original process credit. No Open/Query reservation is borrowed/refunded.
static PAYMENT: OnceLock<FixedProcessBill> = OnceLock::new();
static OWNER: OnceLock<ProcessOwner> = OnceLock::new();
static CONSTRUCTOR: Mutex<()> = Mutex::new(());
struct ProcessOwner {
    payment: &'static FixedProcessBill,
    facts: Result<FixedValidatorFacts, BootstrapError>,
    active: AtomicUsize,
    max_active: AtomicUsize,
    fault: AtomicBool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessUsage {
    pub reserved_bytes: usize,
    pub ready: bool,
    pub active: usize,
    pub max_active: usize,
    pub fault: bool,
}
fn original_facts() -> Result<FixedValidatorFacts, BootstrapError> {
    let name = SchemaNameValidator::regex(&ExistingDefaults);
    let field = RecordFieldNameValidator::regex(&ExistingDefaults);
    if name.as_str() != NAME_PATTERN
        || field.as_str() != FIELD_PATTERN
        || name.captures_len() != 6
        || field.captures_len() != 1
    {
        return Err(BootstrapError::Profile);
    }
    // Not maximum-cache warming: the prior permanent bill covers every future
    // fixed-pattern stack growth. These searches create the one pooled cache.
    let _ = name.is_match("");
    let _ = field.is_match("");
    Ok(FixedValidatorFacts {
        name_pattern_bytes: name.as_str().len(),
        name_capture_groups: name.captures_len(),
        field_pattern_bytes: field.as_str().len(),
        field_capture_groups: field.captures_len(),
    })
}
fn owner() -> Result<&'static ProcessOwner, BootstrapError> {
    let bill = fixed_process_bill()?;
    let payment = PAYMENT.get_or_init(|| bill);
    if *payment != bill {
        return Err(BootstrapError::OwnerMismatch);
    }
    let owner = OWNER.get_or_init(|| {
        // OnceLock serializes this initial backend lock construction; no race
        // creates unbounded losing pthread boxes. Later constructors wait only
        // around Apache Schema construction, never source I/O or whole Opens.
        let facts = match CONSTRUCTOR.lock() {
            Ok(_guard) => original_facts(),
            Err(_) => Err(BootstrapError::Poisoned),
        };
        ProcessOwner {
            payment,
            facts,
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
            fault: AtomicBool::new(false),
        }
    });
    owner.facts?;
    if owner.fault.load(Ordering::Acquire) {
        return Err(BootstrapError::OwnerMismatch);
    }
    Ok(owner)
}
// This plain const TLS Cell has no destructor or allocation. Acquire before
// owner initialization as well as before Mutex::lock: recursive same-thread
// admission must refuse before it can wait for its own non-reentrant mutex.
thread_local! {
    static ENTERED: Cell<bool> = const { Cell::new(false) };
}
struct EntryMark;
impl EntryMark {
    fn acquire() -> Result<Self, BootstrapError> {
        ENTERED
            .try_with(|entered| {
                if entered.replace(true) {
                    Err(BootstrapError::Reentrant)
                } else {
                    Ok(Self)
                }
            })
            .unwrap_or(Err(BootstrapError::OwnerMismatch))
    }
}
impl Drop for EntryMark {
    fn drop(&mut self) {
        let _ = ENTERED.try_with(|entered| entered.set(false));
    }
}
/// A lexical guard for the exact regex-bearing official constructor only.
/// No source, Job, Schema or haystack enters this process owner/gate.
pub struct ConstructorGuard {
    _lock: MutexGuard<'static, ()>,
    owner: &'static ProcessOwner,
    _entry: EntryMark,
}
impl Drop for ConstructorGuard {
    fn drop(&mut self) {
        if self
            .owner
            .active
            .compare_exchange(1, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            self.owner.fault.store(true, Ordering::Release);
        }
    }
}
pub fn enter_constructor() -> Result<ConstructorGuard, BootstrapError> {
    let entry = EntryMark::acquire()?;
    let owner = owner()?;
    let lock = CONSTRUCTOR.lock().map_err(|_| BootstrapError::Poisoned)?;
    if owner
        .active
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        owner.fault.store(true, Ordering::Release);
        return Err(BootstrapError::OwnerMismatch);
    }
    owner.max_active.fetch_max(1, Ordering::AcqRel);
    Ok(ConstructorGuard {
        _lock: lock,
        owner,
        _entry: entry,
    })
}
/// Existing source-only helper now participates in the same original process
/// owner/constructor gate; it never registers a different default validator.
pub fn force_existing_fixed_validators() -> Result<FixedValidatorFacts, ProfileMismatch> {
    let _guard = enter_constructor().map_err(|_| ProfileMismatch)?;
    owner()
        .and_then(|value| value.facts)
        .map_err(|_| ProfileMismatch)
}
pub fn process_usage() -> ProcessUsage {
    let reserved_bytes = PAYMENT.get().map_or(0, |bill| bill.total);
    OWNER.get().map_or(
        ProcessUsage {
            reserved_bytes,
            ready: false,
            active: 0,
            max_active: 0,
            fault: false,
        },
        |owner| {
            let fault = owner.fault.load(Ordering::Acquire) || CONSTRUCTOR.is_poisoned();
            ProcessUsage {
                reserved_bytes: owner.payment.total,
                ready: owner.facts.is_ok() && !fault,
                active: owner.active.load(Ordering::Acquire),
                max_active: owner.max_active.load(Ordering::Acquire),
                fault,
            }
        },
    )
}

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
mod tests;
