//! Fresh-process observation of the ORIGINAL fixed initializer, not a dummy
//! Schema, warmed-cache attribution, Job authority or full-C certification.
use super::*;
const CHILD: &str = "PRISENA_CANONICAL_V1_PROCESS_CHILD";
const ENTRY: &str = "official_quote::bootstrap::v1::cold_tests::cold_original_v1_process_entry";
#[test]
#[ignore = "fresh child entry; no Apache fixture setup in child"]
fn cold_original_v1_process_entry() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    assert_eq!(v1_process_usage().reserved_bytes, 0);
    assert!(checked_records::manifest_list_v1_schema_if_initialized().is_none());
    let (bill, bytes, count) = crate::ocf_import::observe_test_requests(v1_process_bill);
    let bill = bill.unwrap();
    assert_eq!((bytes, count), (0, 0));
    let regex = super::super::fixed_process_bill().unwrap();
    let (canonical, bytes, count) = crate::ocf_import::observe_test_requests(ensure_v1_schema);
    let canonical = canonical.unwrap();
    assert!(
        count > 0 && bytes <= bill.total + regex.total,
        "actual cold ORIGINAL source initializer requests {bytes}, bill {bill:?}, regex {regex:?}"
    );
    assert!(std::ptr::eq(
        canonical,
        checked_records::manifest_list_v1_schema_if_initialized().unwrap()
    ));
    let usage = v1_process_usage();
    assert!(usage.ready && !usage.fault);
    assert_eq!(usage.reserved_bytes, bill.total);
    let (same, bytes, count) = crate::ocf_import::observe_test_requests(ensure_v1_schema);
    assert!(std::ptr::eq(canonical, same.unwrap()));
    assert_eq!(
        (bytes, count),
        (0, 0),
        "repeat must borrow the actual permanently funded schema"
    );
    assert_eq!(
        v1_process_usage().reserved_bytes,
        bill.total,
        "process payment is never a task refund"
    );
    assert_eq!(
        super::super::process_usage().max_active,
        1,
        "same constructor-only gate protects default regex cache premise"
    );
    assert_actual_canonical_names(canonical);
    original_v1_list_invoice(canonical, bill.default_comparator);
}
#[test]
fn original_v1_canonical_initialization_runs_cold_in_its_own_process() {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", ENTRY, "--ignored", "--nocapture"])
        .env_clear()
        .env(CHILD, "1")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let timeout = loop {
        if child.try_wait().unwrap().is_some() {
            break false;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            break true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !timeout && output.status.success() && stdout.contains("1 passed"),
        "cold canonical: timeout={timeout} stdout={stdout} stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// Constructor-invoice check only. Trusted fixture Values precede observation;
// Complete/SDK source provenance is separately exercised by real Host children.
fn original_v1_list_invoice(canonical: &apache_avro::Schema, comparator_credit: usize) {
    use crate::ocf_import::{Control, OfficialInput};
    use crate::source_control::OriginalCaptureControl;
    use iceberg::spec::FormatVersion;
    let fixture = crate::ocf_import::fixtures::list_fixture(
        FormatVersion::V1,
        true,
        apache_avro::Codec::Null,
    );
    let (q, bytes, count) = crate::ocf_import::observe_test_requests(|| {
        crate::official_quote::list_v2::quote_v1(&fixture.writer, &fixture.values, canonical)
    });
    let q = q.unwrap();
    assert_eq!((bytes, count), (0, 0));
    let runtime = crate::ocf_import::exact_quote_test_runtime(q.total as u64);
    let mut control = OriginalCaptureControl::fixture(runtime.clone());
    let (prior, bytes, count) = crate::ocf_import::observe_test_requests(|| {
        control.reserve_official(OfficialInput::ManifestList {
            writer: &fixture.writer,
            values: &fixture.values,
            version: FormatVersion::V1,
        })
    });
    let prior = prior.unwrap();
    assert_eq!((bytes, count), (0, 0));
    let (actual, bytes, _) = crate::ocf_import::observe_test_requests(|| {
        let _gate = super::super::enter_constructor().unwrap();
        checked_records::manifest_list(&fixture.writer, fixture.values, FormatVersion::V1).unwrap()
    });
    // The actual ORIGINAL Schema Eq may first allocate its permanent1B Box.
    // It has its separate standing process credit; no observation is subtracted.
    assert!(bytes <= q.total + comparator_credit);
    drop(actual);
    drop(prior);
    assert_eq!(runtime.progress().working_bytes, 0);
    let short = crate::ocf_import::exact_quote_test_runtime(q.total as u64 - 1);
    let mut control = OriginalCaptureControl::fixture(short.clone());
    let fresh = crate::ocf_import::fixtures::list_fixture(
        FormatVersion::V1,
        true,
        apache_avro::Codec::Null,
    );
    let (refused, bytes, count) = crate::ocf_import::observe_test_requests(|| {
        control.reserve_official(OfficialInput::ManifestList {
            writer: &fresh.writer,
            values: &fresh.values,
            version: FormatVersion::V1,
        })
    });
    assert!(refused.is_err());
    assert_eq!((bytes, count), (0, 0));
    assert_eq!(short.progress().working_bytes, 0);
    let mut wrong = fresh.writer.clone();
    let apache_avro::Schema::Record(record) = &mut wrong else {
        unreachable!()
    };
    record.name = apache_avro::schema::Name::new("noncanonical_list").unwrap();
    let (refused, bytes, count) = crate::ocf_import::observe_test_requests(|| {
        crate::official_quote::list_v2::quote_v1(&wrong, &fresh.values, canonical)
    });
    assert!(refused.is_err());
    assert_eq!((bytes, count), (0, 0));
}

// No dummy schema or mirrored name array: inspect the original forced source.
fn assert_actual_canonical_names(schema: &apache_avro::Schema) {
    fn walk(schema: &apache_avro::Schema, count: &mut usize, max: &mut usize) {
        use apache_avro::Schema;
        match schema {
            Schema::Record(record) => {
                for field in &record.fields {
                    assert!(field.name.is_ascii());
                    assert!(field.name.len() <= FIELD_NAME_BYTES);
                    *count += 1;
                    *max = (*max).max(field.name.len());
                    walk(&field.schema, count, max);
                }
            }
            Schema::Union(union) => {
                for schema in union.variants() {
                    walk(schema, count, max);
                }
            }
            Schema::Array(array) => walk(&array.items, count, max),
            _ => (),
        }
    }
    let (mut fields, mut max) = (0, 0);
    walk(schema, &mut fields, &mut max);
    // The17 NestedFields include the array element (whose Avro representation
    // is element-id metadata, not a RecordField);16 actual Avro field names.
    assert_eq!(fields, 16);
    assert_eq!(max, FIELD_NAME_BYTES);
    let apache_avro::Schema::Record(record) = schema else {
        unreachable!()
    };
    assert!(
        record
            .fields
            .iter()
            .any(|f| f.name == "existing_data_files_count")
    );
}
