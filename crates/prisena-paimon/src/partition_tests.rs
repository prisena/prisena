use super::*;
use serde_json::json;
use std::cell::Cell;
use std::convert::Infallible;

// Measure only the synchronous protocol call on this test thread. Input/schema
// fixtures and assertion formatting remain outside the observed interval. This
// is not an allocator, native constructor, process or RSS qualification.
struct Allocator;
thread_local! {
    static TRACK_ALLOCATIONS: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}
fn allocation() {
    if TRACK_ALLOCATIONS.try_with(Cell::get).unwrap_or(false) {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
    }
}
#[global_allocator]
static ALLOCATOR: Allocator = Allocator;
unsafe impl std::alloc::GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        allocation();
        unsafe { std::alloc::GlobalAlloc::alloc(&std::alloc::System, layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
        allocation();
        unsafe { std::alloc::GlobalAlloc::alloc_zeroed(&std::alloc::System, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, size: usize) -> *mut u8 {
        allocation();
        unsafe { std::alloc::GlobalAlloc::realloc(&std::alloc::System, ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        unsafe { std::alloc::GlobalAlloc::dealloc(&std::alloc::System, ptr, layout) }
    }
}
pub(crate) fn measured<T>(run: impl FnOnce() -> T) -> (T, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TRACK_ALLOCATIONS.with(|tracking| tracking.set(false));
        }
    }
    ALLOCATIONS.with(|count| count.set(0));
    TRACK_ALLOCATIONS.with(|tracking| tracking.set(true));
    let reset = Reset;
    let value = run();
    drop(reset);
    (value, ALLOCATIONS.with(Cell::get))
}
fn live() -> Result<(), Infallible> {
    Ok(())
}
fn schema(fields: &[(&str, &str)], keys: &[&str]) -> Schema {
    let fields: Vec<_> = fields
        .iter()
        .enumerate()
        .map(|(id, (name, data_type))| json!({"id":id,"name":name,"type":data_type}))
        .collect();
    crate::json::parse_schema(
        &serde_json::to_vec(&json!({
            "version":3,"id":0,"fields":fields,"highestFieldId":fields.len().saturating_sub(1),
            "partitionKeys":keys,"primaryKeys":[],"options":{},"timeMillis":0
        }))
        .unwrap(),
        0,
        live,
    )
    .unwrap()
}
fn scalar(number: i64) -> Vec<u8> {
    // Independently encoded one-field row: BE arity1, 8-byte bitmap, LE slot.
    let mut bytes = vec![0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
    bytes.extend_from_slice(&number.to_le_bytes());
    bytes
}
fn string(text: &[u8]) -> Vec<u8> {
    let mut bytes = scalar(0);
    if text.len() <= 7 {
        bytes[12..12 + text.len()].copy_from_slice(text);
        bytes[19] = 0x80 | text.len() as u8;
    } else {
        let slot = (16_u64 << 32) | text.len() as u64;
        bytes[12..20].copy_from_slice(&slot.to_le_bytes());
        bytes.extend_from_slice(text);
        bytes.resize((bytes.len() - 4).div_ceil(8) * 8 + 4, 0);
    }
    bytes
}
fn decoded<'a>(schema: &Schema, bytes: &'a [u8]) -> Partition<'a> {
    decode(schema, bytes, Options::default(), Limits::default(), live).unwrap()
}
fn refused_without_allocation(schema: &Schema, bytes: &[u8], limits: Limits) -> Error<Infallible> {
    let (result, allocations) =
        measured(|| decode(schema, bytes, Options::default(), limits, live));
    assert_eq!(
        allocations, 0,
        "preflight must precede either output constructor"
    );
    result.unwrap_err()
}

#[test]
fn empty_partition_is_the_real_twelve_byte_row_and_not_snapshot_zero() {
    let schema = schema(&[("payload", "INT")], &[]);
    let row = [0; 12];
    let (partition, allocations) = measured(|| decoded(&schema, &row));
    assert_eq!(allocations, 0);
    assert_eq!(partition.relative_path(), "");
    assert!(partition.values().is_empty());
    assert_eq!(
        partition.requested_storage_bytes(),
        size_of::<Partition<'_>>()
    );
    for size in 0..12 {
        assert!(matches!(
            refused_without_allocation(&schema, &row[..size], Limits::default()),
            Error::Invalid(_)
        ));
    }
    let mut trailing = row.to_vec();
    trailing.extend_from_slice(&[0; 8]);
    assert!(matches!(
        refused_without_allocation(&schema, &trailing, Limits::default()),
        Error::Unsupported(_)
    ));
}

#[test]
fn int_bigint_boolean_and_legacy_date_preserve_typed_values() {
    for (data_type, raw, value, path) in [
        (
            "INT NOT NULL",
            i64::from(i32::MIN),
            Value::Int(i32::MIN),
            "p=-2147483648/",
        ),
        (
            "INT",
            i64::from(i32::MAX),
            Value::Int(i32::MAX),
            "p=2147483647/",
        ),
        (
            "BIGINT",
            i64::MIN,
            Value::BigInt(i64::MIN),
            "p=-9223372036854775808/",
        ),
        (
            "BIGINT",
            i64::MAX,
            Value::BigInt(i64::MAX),
            "p=9223372036854775807/",
        ),
        ("BOOLEAN", 1, Value::Boolean(true), "p=true/"),
        ("BOOLEAN", 0, Value::Boolean(false), "p=false/"),
        ("DATE", -1, Value::Date(-1), "p=-1/"),
    ] {
        let schema = schema(&[("p", data_type)], &["p"]);
        let bytes = scalar(raw);
        let partition = decoded(&schema, &bytes);
        assert_eq!(partition.relative_path(), path);
        assert_eq!(partition.values(), &[value]);
    }
    let bool_schema = schema(&[("p", "BOOLEAN")], &["p"]);
    assert!(matches!(
        refused_without_allocation(&bool_schema, &scalar(2), Limits::default()),
        Error::Unsupported(_)
    ));
}

#[test]
fn null_uses_default_without_reading_ignored_field_payload_and_respects_not_null() {
    let nullable = schema(&[("p", "STRING")], &["p"]);
    let required = schema(&[("p", "STRING NOT NULL")], &["p"]);
    let mut bytes = scalar(-1);
    bytes[5] = 1; // First null flag is bit8 of BinaryRow memory, not bit0.
    let partition = decoded(&nullable, &bytes);
    assert_eq!(partition.values(), &[Value::Null]);
    assert_eq!(partition.relative_path(), "p=__DEFAULT_PARTITION__/");
    assert!(matches!(
        refused_without_allocation(&required, &bytes, Limits::default()),
        Error::Invalid(_)
    ));
    let custom = decode(
        &nullable,
        &bytes,
        Options {
            default_name: "null/a%",
            legacy_name: false,
        },
        Limits::default(),
        live,
    )
    .unwrap();
    assert_eq!(custom.relative_path(), "p=null%2Fa%25/");
}

#[test]
fn java_whitespace_is_not_rust_trim_and_original_strings_remain_borrowed() {
    let schema = schema(&[("p", "STRING")], &["p"]);
    for text in [
        "",
        " \t\r\n",
        "\u{001c}",
        "\u{1680}",
        "\u{2000}\u{2006}",
        "\u{2008}\u{2028}\u{205f}\u{3000}",
    ] {
        let bytes = string(text.as_bytes());
        let partition = decoded(&schema, &bytes);
        assert_eq!(partition.relative_path(), "p=__DEFAULT_PARTITION__/");
        assert_eq!(partition.values(), &[Value::String(text)]);
    }
    for text in [
        "\u{0085}", "\u{00a0}", "\u{180e}", "\u{2007}", "\u{202f}", " abc ", "界🙂",
    ] {
        let bytes = string(text.as_bytes());
        let partition = decoded(&schema, &bytes);
        assert_eq!(partition.relative_path(), format!("p={text}/"));
        let Value::String(actual) = partition.values()[0] else {
            panic!("STRING value must remain typed")
        };
        assert_eq!(actual, text);
        assert!(actual.as_ptr() >= bytes.as_ptr());
        assert!(actual.as_bytes().as_ptr_range().end <= bytes.as_ptr_range().end);
    }
}

#[test]
fn inline_and_variable_strings_use_the_actual_fixed_and_variable_ranges() {
    let schema = schema(&[("p", "STRING")], &["p"]);
    for text in ["1234567", "12345678", "a界🙂", "a界🙂z"] {
        let bytes = string(text.as_bytes());
        let partition = decoded(&schema, &bytes);
        assert_eq!(partition.relative_path(), format!("p={text}/"));
        assert_eq!(partition.values(), &[Value::String(text)]);
        let expected = if text.len() <= 7 { 12 } else { 20 };
        let Value::String(actual) = partition.values()[0] else {
            unreachable!()
        };
        assert_eq!(actual.as_ptr(), bytes[expected..].as_ptr());
    }
    let full = string(b"123456789");
    for size in 0..full.len() {
        assert!(
            refused_without_allocation(&schema, &full[..size], Limits::default())
                .to_string()
                .starts_with("Invalid Paimon partition")
        );
    }
    let mut inline = string(b"abc");
    inline[19] = 0x88;
    assert_eq!(
        refused_without_allocation(&schema, &inline, Limits::default()),
        Error::Invalid("inline string length")
    );
    let mut invalid_utf8 = string(b"abc");
    invalid_utf8[12] = 0xff;
    assert_eq!(
        refused_without_allocation(&schema, &invalid_utf8, Limits::default()),
        Error::Unsupported("partition string UTF-8")
    );
}

#[test]
fn forged_ranges_arity_header_and_padding_refuse_before_growth() {
    let schema = schema(&[("p", "STRING")], &["p"]);
    for slot in [
        (8_u64 << 32) | 8,  // Points inside the fixed row.
        (17_u64 << 32) | 8, // Variable memory must be word aligned.
        (0x7fff_fff8_u64 << 32) | 8,
        (16_u64 << 32) | 0xffff_ffff,
    ] {
        let mut bytes = string(b"12345678");
        bytes[12..20].copy_from_slice(&slot.to_le_bytes());
        assert!(matches!(
            refused_without_allocation(&schema, &bytes, Limits::default()),
            Error::Invalid(_) | Error::Unsupported(_) | Error::Limit(_)
        ));
    }
    for arity in [-1_i32, 0, 2, i32::MAX] {
        let mut bytes = string(b"abc");
        bytes[..4].copy_from_slice(&arity.to_be_bytes());
        assert_eq!(
            refused_without_allocation(&schema, &bytes, Limits::default()),
            Error::Invalid("partition row arity")
        );
    }
    let mut bytes = string(b"abc");
    bytes[4] = 4;
    assert_eq!(
        refused_without_allocation(&schema, &bytes, Limits::default()),
        Error::Unsupported("row kind")
    );
    bytes[4] = 0;
    bytes[5] = 0x80;
    assert_eq!(
        refused_without_allocation(&schema, &bytes, Limits::default()),
        Error::Unsupported("nonzero unused null bits")
    );
}

#[test]
fn hive_escaping_is_literal_uppercase_and_never_uri_decoded() {
    let schema = schema(&[("a/b%=", "STRING")], &["a/b%="]);
    let bytes = string(b"%2F/\\:#\"?=[]^{}'*");
    let partition = decoded(&schema, &bytes);
    assert_eq!(
        partition.relative_path(),
        "a%2Fb%25%3D=%252F%2F%5C%3A%23%22%3F%3D%5B%5D%5E%7B%7D%27%2A/"
    );
    for value in [".", "..", " a+b "] {
        let bytes = string(value.as_bytes());
        assert_eq!(
            decoded(&schema, &bytes).relative_path(),
            format!("a%2Fb%25%3D={value}/")
        );
    }
    let bytes = string(&[0, 1, 31, 127]);
    assert_eq!(
        decoded(&schema, &bytes).relative_path(),
        "a%2Fb%25%3D=%00%01%1F%7F/"
    );
}

#[test]
fn schema_partition_key_order_selects_the_corresponding_types() {
    let schema = schema(
        &[("i", "INT"), ("payload", "DOUBLE"), ("s", "STRING")],
        &["s", "i"],
    );
    let mut bytes = vec![0, 0, 0, 2];
    bytes.extend_from_slice(&[0; 8]);
    bytes.extend_from_slice(&[b'x', 0, 0, 0, 0, 0, 0, 0x81]);
    bytes.extend_from_slice(&42_i64.to_le_bytes());
    let partition = decoded(&schema, &bytes);
    assert_eq!(partition.values(), &[Value::String("x"), Value::Int(42)]);
    assert_eq!(partition.relative_path(), "s=x/i=42/");
    let mut missing = schema.clone();
    missing.partition_keys[0] = "absent".into();
    assert!(matches!(
        refused_without_allocation(&missing, &bytes, Limits::default()),
        Error::Invalid(_)
    ));
    let mut duplicate = schema.clone();
    duplicate.partition_keys[1] = "s".into();
    assert!(matches!(
        refused_without_allocation(&duplicate, &bytes, Limits::default()),
        Error::Invalid(_)
    ));
    let mut ambiguous = schema;
    ambiguous.fields.push(ambiguous.fields[2].clone());
    assert!(matches!(
        refused_without_allocation(&ambiguous, &bytes, Limits::default()),
        Error::Invalid(_)
    ));
}

#[test]
fn unsupported_types_are_not_silently_cast_or_lossily_decoded() {
    for data_type in [
        "TINYINT",
        "SMALLINT",
        "FLOAT",
        "DOUBLE",
        "DECIMAL(10, 2)",
        "TIMESTAMP(3)",
        "VARCHAR(12)",
        "CHAR(4)",
        "BINARY(4)",
    ] {
        let schema = schema(&[("p", data_type)], &["p"]);
        assert_eq!(
            refused_without_allocation(&schema, &scalar(0), Limits::default()),
            Error::Unsupported("partition type")
        );
    }
    let schema = schema(&[("p", "DATE")], &["p"]);
    for value in [i32::MIN, -719_163, 2_932_897, i32::MAX] {
        let bytes = scalar(i64::from(value));
        let (result, allocations) = measured(|| {
            decode(
                &schema,
                &bytes,
                Options {
                    legacy_name: false,
                    ..Options::default()
                },
                Limits::default(),
                live,
            )
        });
        assert_eq!(allocations, 0);
        assert_eq!(
            result.unwrap_err(),
            Error::Unsupported("DATE outside year 0001..9999")
        );
        assert_eq!(
            decoded(&schema, &bytes).relative_path(),
            format!("p={value}/")
        );
    }
}

#[test]
fn iso_dates_use_a_finite_gregorian_range_and_keep_epoch_evidence() {
    let schema = schema(&[("p", "DATE")], &["p"]);
    for (day, path) in [
        (-719_162, "0001-01-01"),
        (-1, "1969-12-31"),
        (0, "1970-01-01"),
        (11_016, "2000-02-29"),
        (2_932_896, "9999-12-31"),
    ] {
        let bytes = scalar(day);
        let partition = decode(
            &schema,
            &bytes,
            Options {
                legacy_name: false,
                ..Options::default()
            },
            Limits::default(),
            live,
        )
        .unwrap();
        assert_eq!(partition.relative_path(), format!("p={path}/"));
        assert_eq!(partition.values(), &[Value::Date(day as i32)]);
    }
}

#[test]
fn every_numeric_axis_narrows_and_the_exact_output_quote_precedes_allocations() {
    let schema = schema(&[("p", "STRING")], &["p"]);
    let bytes = string(b"12345678");
    let partition = decoded(&schema, &bytes);
    let quote = partition.requested_storage_bytes();
    let exact = Limits {
        max_schema_fields: 1,
        max_fields: 1,
        max_row_bytes: bytes.len(),
        max_string_bytes: 8,
        max_name_bytes: 1,
        max_component_bytes: 10,
        max_path_bytes: 11,
        max_output_bytes: quote,
        ..Limits::default()
    };
    // Narrow default-name bytes independently of the unused configured value.
    let options = Options {
        default_name: "D",
        ..Options::default()
    };
    assert_eq!(
        decode(&schema, &bytes, options, exact, live)
            .unwrap()
            .relative_path(),
        "p=12345678/"
    );
    for limits in [
        Limits {
            max_schema_fields: 0,
            ..exact
        },
        Limits {
            max_fields: 0,
            ..exact
        },
        Limits {
            max_row_bytes: bytes.len() - 1,
            ..exact
        },
        Limits {
            max_string_bytes: 7,
            ..exact
        },
        Limits {
            max_name_bytes: 0,
            ..exact
        },
        Limits {
            max_component_bytes: 9,
            ..exact
        },
        Limits {
            max_path_bytes: 10,
            ..exact
        },
        Limits {
            max_output_bytes: quote - 1,
            ..exact
        },
        Limits {
            max_work_steps: 0,
            ..exact
        },
    ] {
        let (result, allocations) = measured(|| decode(&schema, &bytes, options, limits, live));
        assert_eq!(allocations, 0);
        assert!(matches!(result, Err(Error::Limit(_))));
    }
    let hard = Limits::default();
    let wider = [
        Limits {
            max_schema_fields: hard.max_schema_fields + 1,
            ..hard
        },
        Limits {
            max_fields: hard.max_fields + 1,
            ..hard
        },
        Limits {
            max_row_bytes: hard.max_row_bytes + 1,
            ..hard
        },
        Limits {
            max_string_bytes: hard.max_string_bytes + 1,
            ..hard
        },
        Limits {
            max_name_bytes: hard.max_name_bytes + 1,
            ..hard
        },
        Limits {
            max_component_bytes: hard.max_component_bytes + 1,
            ..hard
        },
        Limits {
            max_path_bytes: hard.max_path_bytes + 1,
            ..hard
        },
        Limits {
            max_output_bytes: hard.max_output_bytes + 1,
            ..hard
        },
        Limits {
            max_work_steps: hard.max_work_steps + 1,
            ..hard
        },
    ];
    for limits in wider {
        assert_eq!(
            refused_without_allocation(&schema, &bytes, limits),
            Error::Limit("policy")
        );
    }
    assert!(working_storage_bytes() < 4096);
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Stop(usize);
#[test]
fn each_checkpoint_preserves_the_original_typed_interruption() {
    let schema = schema(&[("p", "STRING")], &["p"]);
    let bytes = string("中文/%example".as_bytes());
    let mut total = 0;
    decode(
        &schema,
        &bytes,
        Options::default(),
        Limits::default(),
        || {
            total += 1;
            Ok::<_, Stop>(())
        },
    )
    .unwrap();
    for target in 1..=total {
        let mut calls = 0;
        let result = decode(
            &schema,
            &bytes,
            Options::default(),
            Limits::default(),
            || {
                calls += 1;
                if calls == target {
                    Err(Stop(target))
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result.unwrap_err(), Error::Interrupted(Stop(target)));
    }
}

fn hex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2));
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}
#[test]
fn exact_official_java_21_vectors_match_all_paths_and_original_typed_values() {
    // Trusted repository artifact, produced independently by the official Java
    // serializer/projector/partition computer/PathUtils. This is not an
    // untrusted-JSON entrance, source witness, provider or row qualification.
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-partition-binary-v1/oracle.json"
    ))
    .unwrap();
    assert_eq!(
        oracle["schemaVersion"],
        "prisena-paimon-partition-binary-oracle-v1"
    );
    assert_eq!(oracle["caseCount"], 108);
    assert_eq!(oracle["javaRuntime"]["binaryRowLittleEndian"], true);
    assert_eq!(
        oracle["defaults"][0]["defaultValue"],
        Options::default().default_name
    );
    assert_eq!(
        oracle["defaults"][1]["defaultValue"],
        Options::default().legacy_name
    );
    assert_eq!(oracle["defaults"][2]["defaultValue"], false);
    let mut accepted = 0;
    let mut outside = 0;
    for case in oracle["cases"].as_array().unwrap() {
        let schema =
            crate::json::parse_schema(&serde_json::to_vec(&case["schema"]).unwrap(), 0, live)
                .unwrap();
        let bytes = hex(case["wireHex"].as_str().unwrap());
        assert_eq!(&bytes[4..], hex(case["memoryHex"].as_str().unwrap()));
        assert_eq!(
            i32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize,
            schema.partition_keys.len()
        );
        let options = Options {
            default_name: case["defaultName"].as_str().unwrap(),
            legacy_name: case["legacyName"].as_bool().unwrap(),
        };
        assert_eq!(case["onlyValueInPath"], false);
        let (measurement, measure_allocations) =
            measured(|| measure(&schema, &bytes, options, Limits::default(), live));
        assert_eq!(measure_allocations, 0);
        let (result, allocations) =
            measured(|| decode(&schema, &bytes, options, Limits::default(), live));
        if !case["boundedProfile"].as_bool().unwrap() {
            assert_eq!(
                measurement.unwrap_err(),
                Error::Unsupported("DATE outside year 0001..9999")
            );
            assert_eq!(
                result.unwrap_err(),
                Error::Unsupported("DATE outside year 0001..9999"),
                "{}",
                case["id"]
            );
            assert_eq!(allocations, 0);
            outside += 1;
            continue;
        }
        let result = result.unwrap_or_else(|error| panic!("{}: {error}", case["id"]));
        let measurement = measurement.unwrap();
        assert_eq!(measurement.path_bytes(), result.relative_path().len());
        assert_eq!(
            measurement.requested_storage_bytes(),
            result.requested_storage_bytes()
        );
        let mut destination = String::new();
        destination
            .try_reserve_exact(5 + measurement.path_bytes())
            .unwrap();
        destination.push_str("head:");
        let capacity = destination.capacity();
        let render_work = 2 * measurement.work_steps() + 2;
        let (rendered, render_allocations) = measured(|| {
            render_path_into(
                &schema,
                &bytes,
                options,
                Limits {
                    max_work_steps: render_work,
                    ..Limits::default()
                },
                &mut destination,
                live,
            )
        });
        rendered.unwrap();
        assert_eq!(render_allocations, 0);
        assert_eq!(destination.capacity(), capacity);
        assert_eq!(&destination[5..], result.relative_path());
        assert_eq!(
            result.relative_path(),
            case["relativePath"].as_str().unwrap(),
            "{}",
            case["id"]
        );
        assert_eq!(
            result.relative_path().strip_suffix('/').unwrap_or(""),
            case["partitionName"].as_str().unwrap()
        );
        let values: Vec<serde_json::Value> = result
            .values()
            .iter()
            .map(|value| match value {
                Value::Null => serde_json::Value::Null,
                Value::Boolean(value) => json!(value),
                Value::Int(value) | Value::Date(value) => json!(value),
                Value::BigInt(value) => json!(value),
                Value::String(value) => json!(value),
            })
            .collect();
        assert_eq!(
            values,
            case["values"].as_array().unwrap().as_slice(),
            "{}",
            case["id"]
        );
        accepted += 1;
    }
    assert_eq!((accepted, outside), (104, 4));
    for case in oracle["negativeCases"].as_array().unwrap() {
        assert_eq!(
            case["pathFailure"]["class"],
            "java.lang.IllegalArgumentException"
        );
        let schema =
            crate::json::parse_schema(&serde_json::to_vec(&case["schema"]).unwrap(), 0, live)
                .unwrap();
        let bytes = hex(case["wireHex"].as_str().unwrap());
        let (result, allocations) = measured(|| {
            decode(
                &schema,
                &bytes,
                Options {
                    default_name: case["defaultName"].as_str().unwrap(),
                    legacy_name: case["legacyName"].as_bool().unwrap(),
                },
                Limits::default(),
                live,
            )
        });
        assert_eq!(
            result.unwrap_err(),
            Error::Unsupported("empty default partition name")
        );
        assert_eq!(allocations, 0);
    }
}

#[test]
fn measurement_limits_and_interruptions_are_allocation_free_and_renderer_refuses_before_mutation() {
    let schema = schema(&[("p", "STRING")], &["p"]);
    let bytes = string("中文/%example".as_bytes());
    let mut calls = 0;
    let quote = measure(
        &schema,
        &bytes,
        Options::default(),
        Limits::default(),
        || {
            calls += 1;
            Ok::<_, Stop>(())
        },
    )
    .unwrap();
    for target in 1..=calls {
        let mut count = 0;
        let (result, allocations) = measured(|| {
            measure(
                &schema,
                &bytes,
                Options::default(),
                Limits::default(),
                || {
                    count += 1;
                    if count == target {
                        Err(Stop(target))
                    } else {
                        Ok(())
                    }
                },
            )
        });
        assert_eq!(allocations, 0);
        assert_eq!(result.unwrap_err(), Error::Interrupted(Stop(target)));
    }
    let (result, allocations) = measured(|| {
        measure(
            &schema,
            &bytes,
            Options::default(),
            Limits {
                max_work_steps: quote.work_steps() - 1,
                ..Limits::default()
            },
            live,
        )
    });
    assert_eq!(allocations, 0);
    assert_eq!(result.unwrap_err(), Error::Limit("work"));
    assert_eq!(
        measure(
            &schema,
            &bytes,
            Options::default(),
            Limits {
                max_work_steps: quote.work_steps(),
                ..Limits::default()
            },
            live
        )
        .unwrap(),
        quote
    );
    for limits in [
        Limits {
            max_path_bytes: quote.path_bytes() - 1,
            ..Limits::default()
        },
        Limits {
            max_output_bytes: quote.requested_storage_bytes() - 1,
            ..Limits::default()
        },
    ] {
        let (result, allocations) =
            measured(|| measure(&schema, &bytes, Options::default(), limits, live));
        assert_eq!(allocations, 0);
        assert!(matches!(result, Err(Error::Limit(_))));
    }
    let mut destination = String::with_capacity(quote.path_bytes() - 1);
    let (result, allocations) = measured(|| {
        render_path_into(
            &schema,
            &bytes,
            Options::default(),
            Limits::default(),
            &mut destination,
            live,
        )
    });
    assert_eq!(result.unwrap_err(), Error::Limit("destination capacity"));
    assert_eq!(allocations, 0);
    assert!(destination.is_empty());
    let mut malformed = bytes.clone();
    malformed[0] = 255;
    let mut destination = String::with_capacity(quote.path_bytes() + 10);
    destination.push_str("retained");
    let (result, allocations) = measured(|| {
        render_path_into(
            &schema,
            &malformed,
            Options::default(),
            Limits::default(),
            &mut destination,
            live,
        )
    });
    assert!(matches!(result, Err(Error::Invalid(_))));
    assert_eq!(allocations, 0);
    assert_eq!(destination, "retained");
}
