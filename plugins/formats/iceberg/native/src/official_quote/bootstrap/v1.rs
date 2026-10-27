//! Permanent ORIGINAL canonical V1 schema ownership; no Open account, input,
//! resolver, fake Schema or global Open lock. Only the existing constructor gate
//! may force the actual getter. Requested sums still require source/ABI gates.
use super::{BootstrapError, enter_constructor};
use crate::official_quote::layout_math as m;
use apache_avro::schema::{RecordField, SchemaKind};
use apache_avro::{Schema as AvroSchema, schema_equality::StructFieldEq};
use iceberg::spec::checked_records;
use iceberg::spec::checked_records::requested_layouts::constructor_layouts;
use iceberg::spec::{NestedField, Type};
use std::alloc::Layout;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct V1ProcessBill {
    pub fixed_fields_and_types: usize,
    pub schema_indexes: usize,
    pub schema_index_strings: usize,
    pub avro_visitor_and_fields: usize,
    pub avro_unions: usize,
    pub avro_maps_and_array: usize,
    pub avro_names_and_captures: usize,
    pub default_comparator: usize,
    pub total: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct V1ProcessUsage {
    pub reserved_bytes: usize,
    pub ready: bool,
    pub fault: bool,
}
// Permanent process credits publish BEFORE the original static initializer.
// Partial initialization/panic/poison never refunds this separate payment.
static PAYMENT: OnceLock<V1ProcessBill> = OnceLock::new();
static READY: AtomicBool = AtomicBool::new(false);
static FAULT: AtomicBool = AtomicBool::new(false);
// Exact longest original _const_schema.rs V1 field. The cold source test borrows
// the ORIGINAL canonical tree and checks this upper across all17 actual fields.
const FIELD_NAME_BYTES: usize = "existing_data_files_count".len();

/// Pure source request sum for the fixed _const_schema.rs V1 graph. No fixture,
/// observation/ceiling multiplier, parser or private enum mirror is used.
pub fn v1_process_bill() -> Result<V1ProcessBill, BootstrapError> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err(BootstrapError::Profile);
    }
    let layouts = constructor_layouts();
    let find = |name| {
        layouts
            .schema
            .iter()
            .find(|v| v.name == name)
            .map(|v| v.layout)
            .ok_or(BootstrapError::Profile)
    };
    let accessor = find("StructAccessor")?;
    let accessor_entry = find("StructAccessorMapEntry")?;
    let visitor = layouts
        .v1_process
        .iter()
        .find(|v| v.name == "CanonicalV1AvroVisitor")
        .ok_or(BootstrapError::Profile)?
        .layout;
    //12 top fields +required PARTITIONS element +4 children =17. All names
    //are ASCII<=25B; Struct Vecs have12/4 Arc entries. Each field boxes Type.
    const NAME: usize = FIELD_NAME_BYTES;
    const PATH: usize = 3 * NAME + 2;
    let fixed_fields_and_types = m::sum(&[
        m::mul(17, m::arc(Layout::new::<NestedField>())?)?,
        m::mul(17, Layout::new::<Type>().size())?,
        m::mul(17, m::vector(NAME, Layout::new::<u8>())?)?,
        //Initial vec![12 Arcs] AND the separate initially-empty SchemaBuilder
        //fields.extend(IntoIter) allocation overlap; both requests are real.
        m::vector(12, Layout::new::<Arc<NestedField>>())?,
        m::vector(12, Layout::new::<Arc<NestedField>>())?,
        m::vector(4, Layout::new::<Arc<NestedField>>())?,
    ])?;
    //11 primitive top fields get accessors; list gets none. ID index17,
    //parent edges5, full names17, short+full<=34; insert-only growth/reserve.
    let schema_indexes = m::sum(&[
        m::mul(11, m::arc(accessor)?)?,
        m::hash(11, accessor_entry)?,
        m::hash(17, Layout::new::<(i32, Arc<NestedField>)>())?,
        m::hash(5, Layout::new::<(i32, i32)>())?,
        m::vector(3, Layout::new::<i32>())?,
        m::hash(17, Layout::new::<(String, i32)>())?,
        m::hash(34, Layout::new::<(String, i32)>())?,
        m::hash(17, Layout::new::<(i32, String)>())?,
        m::hash(34, Layout::new::<(String, i32)>())?,
        m::mul(2, m::vector(3, Layout::new::<String>())?)?,
        //Two actual vec![&str] per IndexByName::add_field, including element.
        m::mul(34, m::vector(1, Layout::new::<&str>())?)?,
    ])?;
    let schema_index_strings = m::sum(&[
        m::mul(34, m::vector(NAME, Layout::new::<u8>())?)?,
        //2 joined paths/ID +17 clone keys +<=34 ASCII lowercase strings.
        m::mul(34 + 17 + 34, m::vector(PATH, Layout::new::<u8>())?)?,
    ])?;
    //Actual Either visitor Vecs12/4, then RecordField Vecs. defined_names
    //stays EMPTY: the fixed graph has no Fixed/Decimal, hence no Name HashSet.
    let avro_visitor_and_fields = m::sum(&[
        m::vector(12, visitor)?,
        m::vector(4, visitor)?,
        m::vector(12, Layout::new::<RecordField>())?,
        m::vector(4, Layout::new::<RecordField>())?,
        m::mul(32, m::vector(NAME, Layout::new::<u8>())?)?,
    ])?;
    //8 optional top fields+3 optional children. Each helper's vec![Null,T],
    //builder Vec and shrink are distinct requests. All branches are unnamed;
    //UnionBuilder.names and named_index stay EMPTY, not a guessed heap Layout.
    let avro_unions = m::mul(
        11,
        m::sum(&[
            m::mul(3, m::vector(2, Layout::new::<AvroSchema>())?)?,
            m::btree(2, Layout::new::<SchemaKind>(), Layout::new::<usize>())?,
        ])?,
    )?;
    let avro_maps_and_array = m::sum(&[
        m::btree(12, Layout::new::<String>(), Layout::new::<usize>())?,
        m::btree(4, Layout::new::<String>(), Layout::new::<usize>())?,
        //BTreeMap::from_iter collects/sorts an actual pair Vec first. Count
        //the two record lookups and their full-size stable-sort scratch upper.
        m::mul(2, m::vector(12, Layout::new::<(String, usize)>())?)?,
        m::mul(2, m::vector(4, Layout::new::<(String, usize)>())?)?,
        m::mul(
            2,
            m::vector(1, Layout::new::<(String, serde_json::Value)>())?,
        )?,
        //16 field-id BTree maps+1 element-id map. Number::from(i32) has no
        //heap in the admitted serde_json151 non-arbitrary-precision cohort.
        m::mul(
            17,
            m::btree(
                1,
                Layout::new::<String>(),
                Layout::new::<serde_json::Value>(),
            )?,
        )?,
        m::mul(16, m::vector("field-id".len(), Layout::new::<u8>())?)?,
        m::vector("element-id".len(), Layout::new::<u8>())?,
        Layout::new::<AvroSchema>().size(),
    ])?;
    //Name::new:2 temporary null records, r508 rename, manifest_file rename;
    //converter.schema owns one String. Each name has6 captured groups. The
    //Regex/NFA/cache itself stays under the EXISTING separate31,510 payment.
    let avro_names_and_captures = m::sum(&[
        m::mul(5, m::vector("manifest_file".len(), Layout::new::<u8>())?)?,
        m::mul(4, m::vector(12, Layout::new::<Option<usize>>())?)?,
    ])?;
    //Schema Eq's ORIGINAL OnceLock default Box is first used by the real input
    //normalizer. No artificial self-comparison prewarms it. Closed Worker has
    //no custom comparator setter; diagnostics-off qualification stays required.
    let default_comparator = Layout::new::<StructFieldEq>().size();
    let total = m::sum(&[
        fixed_fields_and_types,
        schema_indexes,
        schema_index_strings,
        avro_visitor_and_fields,
        avro_unions,
        avro_maps_and_array,
        avro_names_and_captures,
        default_comparator,
    ])?;
    Ok(V1ProcessBill {
        fixed_fields_and_types,
        schema_indexes,
        schema_index_strings,
        avro_visitor_and_fields,
        avro_unions,
        avro_maps_and_array,
        avro_names_and_captures,
        default_comparator,
        total,
    })
}

/// Existing constructor-only gate serializes all default regex uses, including
/// canonical conversion. Permanent payment precedes force and every later real
/// writer equality; no resolver family is admitted by this entry.
pub fn ensure_v1_schema() -> Result<&'static AvroSchema, BootstrapError> {
    let bill = v1_process_bill()?;
    let _constructor = enter_constructor()?;
    if FAULT.load(Ordering::Acquire) {
        return Err(BootstrapError::OwnerMismatch);
    }
    if PAYMENT.get().is_none()
        && checked_records::manifest_list_v1_schema_if_initialized().is_some()
    {
        FAULT.store(true, Ordering::Release);
        return Err(BootstrapError::OwnerMismatch);
    }
    let payment = PAYMENT.get_or_init(|| bill);
    if *payment != bill {
        FAULT.store(true, Ordering::Release);
        return Err(BootstrapError::OwnerMismatch);
    }
    let schema = checked_records::initialize_manifest_list_v1_schema();
    READY.store(true, Ordering::Release);
    Ok(schema)
}
pub fn v1_process_usage() -> V1ProcessUsage {
    let fault = FAULT.load(Ordering::Acquire) || super::CONSTRUCTOR.is_poisoned();
    V1ProcessUsage {
        reserved_bytes: PAYMENT.get().map_or(0, |p| p.total),
        ready: READY.load(Ordering::Acquire) && !fault,
        fault,
    }
}

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
mod tests {
    use super::*;
    #[test]
    fn v1_fixed_original_process_invoice_is_pure_and_every_source_family_is_named() {
        let (bill, bytes, count) = crate::ocf_import::observe_test_requests(v1_process_bill);
        let bill = bill.unwrap();
        assert_eq!((bytes, count), (0, 0));
        assert_eq!(
            bill.total,
            bill.fixed_fields_and_types
                + bill.schema_indexes
                + bill.schema_index_strings
                + bill.avro_visitor_and_fields
                + bill.avro_unions
                + bill.avro_maps_and_array
                + bill.avro_names_and_captures
                + bill.default_comparator
        );
        assert_eq!(
            bill.default_comparator,
            Layout::new::<StructFieldEq>().size()
        );
        assert!(
            bill.fixed_fields_and_types > 0
                && bill.schema_indexes > 0
                && bill.schema_index_strings > 0
                && bill.avro_visitor_and_fields > 0
                && bill.avro_unions > 0
                && bill.avro_maps_and_array > 0
                && bill.avro_names_and_captures > 0
        );
    }
    #[test]
    fn v1_public_original_either_layout_is_not_a_native_private_enum_mirror() {
        let layouts = constructor_layouts();
        let actual = layouts.v1_process[0];
        assert_eq!(actual.name, "CanonicalV1AvroVisitor");
        assert!(actual.layout.size() >= Layout::new::<AvroSchema>().size());
        assert!(actual.layout.size() >= Layout::new::<RecordField>().size());
        assert_eq!(
            actual.layout.align(),
            Layout::new::<RecordField>()
                .align()
                .max(Layout::new::<AvroSchema>().align())
        );
    }
}

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
#[path = "v1_cold_tests.rs"]
mod cold_tests;
