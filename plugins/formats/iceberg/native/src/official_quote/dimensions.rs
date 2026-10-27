//! Borrowed dimensions of the already Complete, separately funded Value forest.
//! No DTO/Schema/reader is constructed. These dimensions are inputs to source
//! terms, NOT a complete quote and NOT constructor, source or row authority.
use apache_avro::types::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Arithmetic,
    Depth,
    Representation,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Dimensions {
    pub rows: usize,
    pub nodes: usize,
    pub records: usize,
    pub record_fields: usize,
    pub arrays: usize,
    pub array_items: usize,
    pub unions: usize,
    pub max_union_ancestors: usize,
    pub payload_bytes: usize,
    pub field_name_bytes: usize,
    /// Sum of each distinct fresh record Vec's amortized requested-sum (therefore old+new peak) slot bound.
    pub record_growth_slots: usize,
    /// Sum of each distinct fresh array Vec's amortized requested-sum (therefore old+new peak) slot bound.
    pub array_growth_slots: usize,
    /// Rust Debug upper length for the whole synthetic root Array. Derived
    /// from variant punctuation, maximum primitive decimal lengths, and at
    /// most ten escaped characters for each input UTF-8 byte of a string.
    pub debug_bytes: usize,
}
fn plus(a: usize, b: usize) -> Result<usize, Refusal> {
    a.checked_add(b)
        .filter(|&n| n <= isize::MAX as usize)
        .ok_or(Refusal::Arithmetic)
}
fn times(a: usize, b: usize) -> Result<usize, Refusal> {
    a.checked_mul(b)
        .filter(|&n| n <= isize::MAX as usize)
        .ok_or(Refusal::Arithmetic)
}
fn accumulate(to: &mut usize, n: usize) -> Result<(), Refusal> {
    *to = plus(*to, n)?;
    Ok(())
}
fn growth(n: usize) -> Result<usize, Refusal> {
    if n == 0 {
        Ok(0)
    } else {
        Ok(times(n, 4)?.max(4))
    }
}
fn string_debug(n: usize) -> Result<usize, Refusal> {
    plus(2, times(10, n)?)
}
fn value(v: &Value, depth: usize, unions: usize, out: &mut Dimensions) -> Result<usize, Refusal> {
    if depth > 64 {
        return Err(Refusal::Depth);
    }
    accumulate(&mut out.nodes, 1)?;
    let debug = match v {
        Value::Null => 4,
        Value::Boolean(_) => "Boolean(false)".len(),
        Value::Int(_) => plus("Int()".len(), 11)?,
        Value::Long(_) => plus("Long()".len(), 20)?,
        // Even fully fixed notation fits: sign + "0." + 149/1074 digits;
        // scientific notation and integral maximum values are shorter.
        Value::Float(_) => plus("Float()".len(), 152)?,
        Value::Double(_) => plus("Double()".len(), 1077)?,
        Value::String(s) => {
            accumulate(&mut out.payload_bytes, s.len())?;
            plus("String()".len(), string_debug(s.len())?)?
        }
        Value::Bytes(b) => {
            accumulate(&mut out.payload_bytes, b.len())?;
            // Each u8 is at most three digits plus comma/space.
            plus("Bytes([])".len(), times(5, b.len())?)?
        }
        Value::Union(_, inner) => {
            accumulate(&mut out.unions, 1)?;
            let current = plus(unions, 1)?;
            out.max_union_ancestors = out.max_union_ancestors.max(current);
            plus(
                plus("Union(, )".len(), 10)?,
                value(inner, depth + 1, current, out)?,
            )?
        }
        Value::Array(values) => {
            accumulate(&mut out.arrays, 1)?;
            accumulate(&mut out.array_items, values.len())?;
            accumulate(&mut out.array_growth_slots, growth(values.len())?)?;
            let mut n = "Array([])".len();
            for child in values {
                n = plus(n, plus(2, value(child, depth + 1, unions, out)?)?)?;
            }
            n
        }
        Value::Record(fields) => {
            accumulate(&mut out.records, 1)?;
            accumulate(&mut out.record_fields, fields.len())?;
            accumulate(&mut out.record_growth_slots, growth(fields.len())?)?;
            let mut n = "Record([])".len();
            for (name, child) in fields {
                accumulate(&mut out.field_name_bytes, name.len())?;
                // A pair has parentheses, comma/space; list separator adds two.
                n = plus(
                    n,
                    plus(
                        6,
                        plus(
                            string_debug(name.len())?,
                            value(child, depth + 1, unions, out)?,
                        )?,
                    )?,
                )?;
            }
            n
        }
        _ => return Err(Refusal::Representation),
    };
    Ok(debug)
}
pub fn dimensions(values: &[Value]) -> Result<Dimensions, Refusal> {
    let mut out = Dimensions {
        rows: values.len(),
        ..Dimensions::default()
    };
    let mut debug = "Array([])".len();
    for v in values {
        debug = plus(debug, plus(2, value(v, 0, 0, &mut out)?)?)?;
    }
    out.debug_bytes = debug;
    Ok(out)
}

/// One source-derived PARTIAL term for Apache serde/de.rs union error wrapping.
/// The caller still needs a proved bound for the original leaf error's Debug
/// text, details payload, anyhow ErrorImpl, and outer Iceberg typed error.
/// This models every nullable ancestor copying its subtree Debug and previous
/// Apache Error Debug; it does not silently treat all errors as a fixed box.
pub fn nullable_message_lengths(
    d: Dimensions,
    leaf_error_debug_bytes: usize,
) -> Result<usize, Refusal> {
    let prefix = "Attempted to deserialize Value::Union(".len();
    let suffix = ", ".len() + ") as string: ".len(); // longest admitted de.rs tag
    let error_debug =
        "Error { details:  }".len() + "Failed to deserialize Avro value into value: ".len();
    let mut length = leaf_error_debug_bytes;
    for _ in 0..d.max_union_ancestors {
        length = plus(
            error_debug,
            plus(prefix + 10 + suffix, plus(d.debug_bytes, length)?)?,
        )?;
    }
    Ok(length)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dimensions_preserve_nullable_depth_order_and_payload_bytes() {
        let values = vec![Value::Record(vec![(
            "a".into(),
            Value::Union(
                1,
                Box::new(Value::Array(vec![
                    Value::Bytes(vec![0, 255]),
                    Value::String("列\n".into()),
                ])),
            ),
        )])];
        let d = dimensions(&values).unwrap();
        assert_eq!(d.rows, 1);
        assert_eq!(d.records, 1);
        assert_eq!(d.record_fields, 1);
        assert_eq!(d.arrays, 1);
        assert_eq!(d.array_items, 2);
        assert_eq!(d.unions, 1);
        assert_eq!(d.max_union_ancestors, 1);
        assert_eq!(d.payload_bytes, 6);
        assert_eq!(d.record_growth_slots, 4);
        assert_eq!(d.array_growth_slots, 8);
        assert!(format!("{:?}", Value::Array(values)).len() <= d.debug_bytes);
    }
    #[test]
    fn primitive_debug_upper_handles_escaped_strings_extreme_bits_and_empty_containers() {
        let values = vec![
            Value::String("\0\n\r\t\\\"列\u{10ffff}".into()),
            Value::Bytes(vec![0, 9, 99, 255]),
            Value::Float(f32::from_bits(1)),
            Value::Float(f32::MAX),
            Value::Double(f64::from_bits(1)),
            Value::Double(-f64::MAX),
            Value::Double(f64::NAN),
            Value::Record(vec![]),
            Value::Array(vec![]),
        ];
        let d = dimensions(&values).unwrap();
        assert!(format!("{:?}", Value::Array(values)).len() <= d.debug_bytes);
        assert_eq!(dimensions(&[]).unwrap().array_growth_slots, 0);
    }
    #[test]
    fn unsupported_representation_and_overflow_are_typed_allocation_free_refusals() {
        assert_eq!(dimensions(&[Value::Date(1)]), Err(Refusal::Representation));
        assert_eq!(plus(usize::MAX, 1), Err(Refusal::Arithmetic));
        assert_eq!(times(usize::MAX, 2), Err(Refusal::Arithmetic));
        let d = Dimensions {
            max_union_ancestors: 64,
            debug_bytes: isize::MAX as usize,
            ..Dimensions::default()
        };
        assert_eq!(nullable_message_lengths(d, 1), Err(Refusal::Arithmetic));
    }
    #[test]
    fn nullable_error_text_is_not_a_constant_sized_wrapper() {
        let a = dimensions(&[Value::Union(0, Box::new(Value::Long(1)))]).unwrap();
        let b = dimensions(&[Value::Union(0, Box::new(Value::String("x".repeat(1000))))]).unwrap();
        assert!(
            nullable_message_lengths(b, 128).unwrap() > nullable_message_lengths(a, 128).unwrap()
        );
        assert!(nullable_message_lengths(a, 128).unwrap() > 128);
    }
}
