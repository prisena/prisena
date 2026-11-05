//! Same existing Quick Look DTO grammar, without the internally tagged enum's
//! unbounded Content tree. Named pinned Serde scratch/number/error constructors
//! are paid BEFORE each pass. The only DTO String is separately CURRENT-paid
//! before construction; unknown values keep the original ignored semantics.
use prisena_format_worker_runtime::{
    PayloadMemoryError, RetainedProjectionContext, RetainedProjectionPermit,
};
use prisena_plugin_parquet_wire::quick_look::{
    QuickLookDetail, QuickLookRequest, QuickLookSubject,
};
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Failure {
    Syntax,
    Memory(PayloadMemoryError),
    Arithmetic,
    Allocation,
}
pub(crate) struct Request<P> {
    pub(crate) value: QuickLookRequest,
    _filter: Option<P>,
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Target,
    Group,
    Column,
}
#[derive(Clone, Copy)]
enum Field {
    Subject,
    Detail,
    Kind,
    Filter,
    Group,
    Column,
    Other,
}
impl<'de> Deserialize<'de> for Field {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Key;
        impl Visitor<'_> for Key {
            type Value = Field;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a field name")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Field, E> {
                Ok(match v {
                    "subject" => Field::Subject,
                    "detail" => Field::Detail,
                    "kind" => Field::Kind,
                    "rowFilter" => Field::Filter,
                    "rowGroup" => Field::Group,
                    "column" => Field::Column,
                    _ => Field::Other,
                })
            }
        }
        d.deserialize_identifier(Key)
    }
}
struct Tag;
impl<'de> DeserializeSeed<'de> for Tag {
    type Value = Kind;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Kind, D::Error> {
        d.deserialize_identifier(self)
    }
}
impl Visitor<'_> for Tag {
    type Value = Kind;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a Quick Look subject tag")
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Kind, E> {
        match v {
            "target" => Ok(Kind::Target),
            "parquetRowGroup" => Ok(Kind::Group),
            "parquetColumnChunk" => Ok(Kind::Column),
            _ => Err(E::custom("unknown subject tag")),
        }
    }
}
/// Subject ContentVisitor parses all nested JSON, including its depth checks.
/// This discard visitor preserves that syntax without allocating a Content Vec
/// or owned keys/strings. Unknown top-level fields use ordinary IgnoredAny.
struct DeepDiscard;
impl<'de> Deserialize<'de> for DeepDiscard {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(self::DeepDiscard)
    }
}
impl<'de> Visitor<'de> for DeepDiscard {
    type Value = DeepDiscard;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any JSON value")
    }
    fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(self)
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(self)
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(self)
    }
    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(self)
    }
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(self)
    }
    fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(self)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
        while a.next_element::<DeepDiscard>()?.is_some() {}
        Ok(self)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
        while a.next_key::<Field>()?.is_some() {
            a.next_value::<DeepDiscard>()?;
        }
        Ok(self)
    }
}
struct ScoutSubject;
impl<'de> DeserializeSeed<'de> for ScoutSubject {
    type Value = Kind;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Kind, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for ScoutSubject {
    type Value = Kind;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a Quick Look subject")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Kind, A::Error> {
        let kind = a
            .next_element_seed(Tag)?
            .ok_or_else(|| de::Error::custom("missing kind"))?;
        while a.next_element::<DeepDiscard>()?.is_some() {}
        Ok(kind)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Kind, A::Error> {
        let mut kind = None;
        while let Some(field) = a.next_key::<Field>()? {
            if matches!(field, Field::Kind) {
                if kind.is_some() {
                    return Err(de::Error::custom("duplicate kind"));
                }
                kind = Some(a.next_value_seed(Tag)?);
            } else {
                a.next_value::<DeepDiscard>()?;
            }
        }
        kind.ok_or_else(|| de::Error::custom("missing kind"))
    }
}
struct Scout;
impl<'de> DeserializeSeed<'de> for Scout {
    type Value = Kind;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Kind, D::Error> {
        d.deserialize_struct("QuickLookRequest", &["subject", "detail"], self)
    }
}
impl<'de> Visitor<'de> for Scout {
    type Value = Kind;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a Quick Look request")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Kind, A::Error> {
        let kind = a
            .next_element_seed(ScoutSubject)?
            .ok_or_else(|| de::Error::custom("missing subject"))?;
        a.next_element::<IgnoredAny>()?;
        if a.next_element::<IgnoredAny>()?.is_some() {
            return Err(de::Error::custom("unsupported request shape"));
        }
        Ok(kind)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Kind, A::Error> {
        let (mut kind, mut detail) = (None, false);
        while let Some(field) = a.next_key::<Field>()? {
            match field {
                Field::Subject => {
                    if kind.is_some() {
                        return Err(de::Error::custom("duplicate subject"));
                    }
                    kind = Some(a.next_value_seed(ScoutSubject)?);
                }
                Field::Detail => {
                    if detail {
                        return Err(de::Error::custom("duplicate detail"));
                    }
                    detail = true;
                    a.next_value::<IgnoredAny>()?;
                }
                _ => {
                    a.next_value::<IgnoredAny>()?;
                }
            }
        }
        kind.ok_or_else(|| de::Error::custom("missing subject"))
    }
}
trait FilterFunding {
    type Permit;
    fn reserve_filter(&self, bytes: usize) -> Result<Option<Self::Permit>, Failure>;
}
struct Current<'a>(&'a RetainedProjectionContext);
impl FilterFunding for Current<'_> {
    type Permit = RetainedProjectionPermit;
    fn reserve_filter(&self, bytes: usize) -> Result<Option<Self::Permit>, Failure> {
        self.0.checkpoint().map_err(Failure::Memory)?;
        if bytes == 0 {
            Ok(None)
        } else {
            self.0
                .reserve(bytes as u64)
                .map(Some)
                .map_err(Failure::Memory)
        }
    }
}
struct State<'a, F: FilterFunding> {
    funding: &'a F,
    loan: Option<F::Permit>,
    failure: Option<Failure>,
}
struct Text<'a, 'f, F: FilterFunding>(&'a mut State<'f, F>);
impl<'de, F: FilterFunding> DeserializeSeed<'de> for Text<'_, '_, F> {
    type Value = String;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<String, D::Error> {
        d.deserialize_string(self)
    }
}
impl<F: FilterFunding> Visitor<'_> for Text<'_, '_, F> {
    type Value = String;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a row filter string")
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<String, E> {
        self.0.loan = match self.0.funding.reserve_filter(v.len()) {
            Ok(loan) => loan,
            Err(error) => {
                self.0.failure = Some(error);
                return Err(E::custom("request memory refused"));
            }
        };
        let mut value = String::new();
        if value.try_reserve_exact(v.len()).is_err() {
            self.0.failure = Some(Failure::Allocation);
            return Err(E::custom("request allocation refused"));
        }
        if value.capacity() != v.len() {
            self.0.failure = Some(Failure::Arithmetic);
            return Err(E::custom("request capacity refused"));
        }
        value.push_str(v);
        Ok(value)
    }
}
struct NullableText<'a, 'f, F: FilterFunding>(&'a mut State<'f, F>);
impl<'de, F: FilterFunding> DeserializeSeed<'de> for NullableText<'_, '_, F> {
    type Value = Option<String>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_option(self)
    }
}
impl<'de, F: FilterFunding> Visitor<'de> for NullableText<'_, '_, F> {
    type Value = Option<String>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a nullable row filter")
    }
    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        Text(self.0).deserialize(d).map(Some)
    }
}
struct Subject<'a, 'f, F: FilterFunding> {
    state: &'a mut State<'f, F>,
    kind: Kind,
}
impl<'de, F: FilterFunding> DeserializeSeed<'de> for Subject<'_, '_, F> {
    type Value = QuickLookSubject;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de, F: FilterFunding> Visitor<'de> for Subject<'_, '_, F> {
    type Value = QuickLookSubject;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a Quick Look subject")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
        if a.next_element_seed(Tag)? != Some(self.kind) {
            return Err(de::Error::custom("missing kind"));
        }
        let value = match self.kind {
            Kind::Target => QuickLookSubject::Target {
                row_filter: a.next_element_seed(NullableText(self.state))?.flatten(),
            },
            Kind::Group => QuickLookSubject::ParquetRowGroup {
                row_group: a
                    .next_element()?
                    .ok_or_else(|| de::Error::custom("missing rowGroup"))?,
            },
            Kind::Column => QuickLookSubject::ParquetColumnChunk {
                row_group: a
                    .next_element()?
                    .ok_or_else(|| de::Error::custom("missing rowGroup"))?,
                column: a
                    .next_element()?
                    .ok_or_else(|| de::Error::custom("missing column"))?,
            },
        };
        if a.next_element::<IgnoredAny>()?.is_some() {
            return Err(de::Error::custom("unsupported subject shape"));
        }
        Ok(value)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
        let (mut kind, mut filter_seen, mut filter, mut row, mut column) =
            (None, false, None, None, None);
        while let Some(field) = a.next_key::<Field>()? {
            match field {
                Field::Kind => {
                    if kind.is_some() {
                        return Err(de::Error::custom("duplicate kind"));
                    }
                    kind = Some(a.next_value_seed(Tag)?);
                }
                Field::Filter if self.kind == Kind::Target => {
                    if filter_seen {
                        return Err(de::Error::custom("duplicate rowFilter"));
                    }
                    filter_seen = true;
                    filter = a.next_value_seed(NullableText(self.state))?;
                }
                Field::Group if self.kind != Kind::Target => {
                    if row.is_some() {
                        return Err(de::Error::custom("duplicate rowGroup"));
                    }
                    row = Some(a.next_value()?);
                }
                Field::Column if self.kind == Kind::Column => {
                    if column.is_some() {
                        return Err(de::Error::custom("duplicate column"));
                    }
                    column = Some(a.next_value()?);
                }
                _ => {
                    a.next_value::<IgnoredAny>()?;
                }
            }
        }
        if kind != Some(self.kind) {
            return Err(de::Error::custom("missing kind"));
        }
        match self.kind {
            Kind::Target => Ok(QuickLookSubject::Target { row_filter: filter }),
            Kind::Group => Ok(QuickLookSubject::ParquetRowGroup {
                row_group: row.ok_or_else(|| de::Error::custom("missing rowGroup"))?,
            }),
            Kind::Column => Ok(QuickLookSubject::ParquetColumnChunk {
                row_group: row.ok_or_else(|| de::Error::custom("missing rowGroup"))?,
                column: column.ok_or_else(|| de::Error::custom("missing column"))?,
            }),
        }
    }
}
struct Decode<'a, 'f, F: FilterFunding> {
    state: &'a mut State<'f, F>,
    kind: Kind,
}
impl<'de, F: FilterFunding> DeserializeSeed<'de> for Decode<'_, '_, F> {
    type Value = QuickLookRequest;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        d.deserialize_struct("QuickLookRequest", &["subject", "detail"], self)
    }
}
impl<'de, F: FilterFunding> Visitor<'de> for Decode<'_, '_, F> {
    type Value = QuickLookRequest;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a Quick Look request")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
        let subject = a
            .next_element_seed(Subject {
                state: self.state,
                kind: self.kind,
            })?
            .ok_or_else(|| de::Error::custom("missing subject"))?;
        let detail = a.next_element::<QuickLookDetail>()?.unwrap_or_default();
        if a.next_element::<IgnoredAny>()?.is_some() {
            return Err(de::Error::custom("unsupported request shape"));
        }
        Ok(QuickLookRequest { subject, detail })
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
        let (mut subject, mut detail) = (None, None);
        while let Some(field) = a.next_key::<Field>()? {
            match field {
                Field::Subject => {
                    if subject.is_some() {
                        return Err(de::Error::custom("duplicate subject"));
                    }
                    subject = Some(a.next_value_seed(Subject {
                        state: self.state,
                        kind: self.kind,
                    })?);
                }
                Field::Detail => {
                    if detail.is_some() {
                        return Err(de::Error::custom("duplicate detail"));
                    }
                    detail = Some(a.next_value::<QuickLookDetail>()?);
                }
                _ => {
                    a.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(QuickLookRequest {
            subject: subject.ok_or_else(|| de::Error::custom("missing subject"))?,
            detail: detail.unwrap_or_default(),
        })
    }
}
fn scout(bytes: &[u8]) -> Result<Kind, Failure> {
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let kind = Scout.deserialize(&mut de).map_err(|error| {
        drop(error);
        Failure::Syntax
    })?;
    de.end().map_err(|error| {
        drop(error);
        Failure::Syntax
    })?;
    Ok(kind)
}
fn parse<F: FilterFunding>(
    bytes: &[u8],
    kind: Kind,
    funding: &F,
) -> Result<Request<F::Permit>, Failure> {
    let mut state = State {
        funding,
        loan: None,
        failure: None,
    };
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let value = Decode {
        state: &mut state,
        kind,
    }
    .deserialize(&mut de)
    .map_err(|error| {
        drop(error);
        state.failure.unwrap_or(Failure::Syntax)
    })?;
    de.end().map_err(|error| {
        drop(error);
        Failure::Syntax
    })?;
    drop(de);
    Ok(Request {
        value,
        _filter: state.loan,
    })
}
fn add(a: usize, b: usize) -> Result<usize, Failure> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Failure::Arithmetic)
}
fn mul(a: usize, b: usize) -> Result<usize, Failure> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Failure::Arithmetic)
}
/// Named serde_json1.0.151 parse_any_number String::with_capacity(16) families.
/// The lexical walk allocates nothing and leaves all syntax to the real parser.
fn numeric_families(bytes: &[u8]) -> Result<usize, Failure> {
    let (mut at, mut quoted, mut escaped, mut total) = (0, false, false, 0);
    while let Some(&b) = bytes.get(at) {
        if quoted {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                quoted = false;
            }
            at += 1;
            continue;
        }
        if b == b'"' {
            quoted = true;
            at += 1;
            continue;
        }
        if b == b'-' || b.is_ascii_digit() {
            let start = at;
            at += 1;
            while bytes.get(at).is_some_and(|b| {
                b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E')
            }) {
                at += 1;
            }
            let mut cap = 16;
            total = add(total, cap)?;
            // scan_or_eof appends one rejected raw u8 as char before it
            // reports an invalid decimal/exponent. Its UTF-8 width is at most2;
            // retain every old/new String extent before the first Deserializer.
            let required = add(at - start, 2)?;
            while cap < required {
                cap = mul(cap, 2)?;
                total = add(total, cap)?;
            }
        } else {
            at += 1;
        }
    }
    Ok(total)
}
fn codec_demands(bytes: &[u8]) -> Result<[usize; 3], Failure> {
    // One selected Deserializer scratch Vec is reused for escaped strings AND
    // ignore_value's enclosing-frame stack. Every request is within4*max(8,N).
    let scratch = mul(4, bytes.len().max(8))?;
    let numeric = numeric_families(bytes)?;
    // Complete static vocabulary of these visitors and the delegated usize/unit
    // enum error formatters. Debug escaping emits at most12 bytes per input byte.
    // IEEE f64's exact finite decimal expansion has <=1074 fraction digits and53
    // significand bits; this source upper dominates its default Display field.
    const PREFIXES: &[&str] = &[
        "a field name",
        "any JSON value",
        "a Quick Look subject tag",
        "a Quick Look subject",
        "a Quick Look request",
        "a row filter string",
        "a nullable row filter",
        "unknown subject tag",
        "missing kind",
        "missing subject",
        "missing rowGroup",
        "missing column",
        "duplicate kind",
        "duplicate subject",
        "duplicate detail",
        "duplicate rowFilter",
        "duplicate rowGroup",
        "duplicate column",
        "unsupported request shape",
        "unsupported subject shape",
        "request memory refused",
        "request allocation refused",
        "request capacity refused",
        "usize",
        "variant identifier",
        "folded",
        "all",
        "invalid type: ",
        "invalid value: ",
        "unknown variant ",
        ", expected ",
        " or ",
        "boolean",
        "integer",
        "floating point",
        "string",
        "sequence",
        "map",
        "unit",
        "null",
        " at line ",
        " column ",
    ];
    let prefixes = PREFIXES
        .iter()
        .try_fold(0usize, |n, s| add(n, add(s.len(), 8)?))?;
    let float = 1
        + 2
        + (f64::MIN_EXP - f64::MANTISSA_DIGITS as i32).unsigned_abs() as usize
        + f64::MANTISSA_DIGITS as usize;
    let message = add(add(mul(12, bytes.len())?, prefixes)?, float)?;
    // make_error's String format/growth, into_boxed_str shrink, and at most2
    // ErrorImpl Boxes (fix_position replaces a zero-position Error only once).
    let union = std::mem::size_of::<Box<str>>().max(std::mem::size_of::<std::io::Error>());
    let error_box = add(union, 5 * std::mem::size_of::<usize>() + 4 * 15)?;
    let errors = add(
        add(mul(4, message.max(mul(2, prefixes)?).max(8))?, message)?,
        mul(2, error_box)?,
    )?;
    Ok([scratch, numeric, errors])
}
struct PassFees {
    _scratch: Option<RetainedProjectionPermit>,
    _numeric: Option<RetainedProjectionPermit>,
    _errors: Option<RetainedProjectionPermit>,
}
fn pay_pass(bytes: &[u8], current: &RetainedProjectionContext) -> Result<PassFees, Failure> {
    current.checkpoint().map_err(Failure::Memory)?;
    let [scratch, numeric, errors] = codec_demands(bytes)?;
    let pay = |bytes| {
        if bytes == 0 {
            Ok(None)
        } else {
            current
                .reserve(bytes as u64)
                .map(Some)
                .map_err(Failure::Memory)
        }
    };
    Ok(PassFees {
        _scratch: pay(scratch)?,
        _numeric: pay(numeric)?,
        _errors: pay(errors)?,
    })
}
pub(crate) fn decode(
    bytes: &[u8],
    current: &RetainedProjectionContext,
) -> Result<Request<RetainedProjectionPermit>, Failure> {
    // Same fixed selected SDK contribution max_request_bytes; Runtime's genuine
    // marker is issued only after that declaration's check. Repeat before pricing.
    if bytes.len() > 1024 * 1024 {
        return Err(Failure::Syntax);
    }
    let first = pay_pass(bytes, current)?;
    let kind = scout(bytes)?;
    drop(first);
    let second = pay_pass(bytes, current)?;
    let value = parse(bytes, kind, &Current(current))?;
    drop(second);
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Fixture {
        maximum: usize,
        requested: Cell<usize>,
    }
    impl FilterFunding for Fixture {
        type Permit = ();
        fn reserve_filter(&self, bytes: usize) -> Result<Option<()>, Failure> {
            if bytes > self.maximum {
                return Err(Failure::Memory(PayloadMemoryError::Capacity));
            }
            self.requested.set(self.requested.get() + bytes);
            Ok((bytes > 0).then_some(()))
        }
    }
    fn sum(bytes: &[u8]) -> usize {
        codec_demands(bytes).unwrap().into_iter().sum()
    }
    fn check(bytes: &[u8]) {
        let quote = sum(bytes);
        let (kind, _, requested) =
            crate::retained_allocation_probe::measure_requested(|| scout(bytes));
        assert!(
            requested <= quote,
            "QuickLook scout {requested} > named codec source {quote}"
        );
        let expected = serde_json::from_slice::<QuickLookRequest>(bytes);
        let Ok(kind) = kind else {
            assert!(
                expected.is_err(),
                "scout rejects existing DTO {:?}",
                String::from_utf8_lossy(bytes)
            );
            return;
        };
        let funding = Fixture {
            maximum: usize::MAX,
            requested: Cell::new(0),
        };
        let (actual, _, requested) =
            crate::retained_allocation_probe::measure_requested(|| parse(bytes, kind, &funding));
        assert!(
            requested <= quote + funding.requested.get(),
            "QuickLook second pass {requested} > codec/text source {}",
            quote + funding.requested.get()
        );
        match (actual, expected) {
            (Ok(a), Ok(b)) => assert_eq!(
                serde_json::to_value(a.value).unwrap(),
                serde_json::to_value(b).unwrap()
            ),
            (Err(_), Err(_)) => {}
            _ => panic!(
                "QuickLook existing DTO semantics differ for {:?}",
                String::from_utf8_lossy(bytes)
            ),
        }
    }
    #[test]
    fn current_quicklook_decoder_preserves_existing_unknowns_order_sequences_unicode_and_defaults()
    {
        for bytes in[
   br#"{"subject":{"kind":"target"}}"#.as_slice(),
   br#"{"subject":{"kind":"target","rowFilter":null},"detail":"all"}"#,
   br#"{"subject":{"rowFilter":"a.\"b\".\uD834\uDD1E","rowGroup":[0],"column":{},"kind":"tar\u0067et"},"detail":{"all":null},"unknown":[{"x":9}]}"#,
   br#"{"subject":{"kind":"target","column":0,"column":1,"extra":{"large":1844674407370955161600000000,"float":1e-9999999}}}"#,
   br#"{"subject":{"rowFilter":[],"column":{},"kind":"parquetRowGroup","rowGroup":3}}"#,
   br#"{"subject":{"rowGroup":3,"column":2,"kind":"parquetColumnChunk","rowFilter":{}}}"#,
   br#"[["target"]]"#,
   br#"[["target",null]]"#,
   br#"[["target","x"],"all"]"#,
   br#"[{"kind":"target"},{"folded":null}]"#,
   br#"{"subject":["parquetRowGroup",3]}"#,
   br#"[["parquetColumnChunk",3,2],"folded"]"#,
   br#"{"subject":{"kind":"target","rowFilter":""}}"#,
   br#"{"subject":{"kind":"target","rowFilter":"   "}}"#,
   b"",b"[]",b"{}",b"null",b"{}{}",
   br#"{"subject":{"kind":"target"},"subject":{"kind":"target"}}"#,
   br#"{"subject":{"kind":"target"},"detail":null}"#,
   br#"{"subject":{"kind":"target"},"detail":"all","detail":"all"}"#,
   br#"{"subject":{"kind":"target","kind":"target"}}"#,
   br#"{"subject":{"kind":"target","rowFilter":null,"rowFilter":"x"}}"#,
   br#"{"subject":{"kind":0}}"#,
   br#"{"subject":{"kind":"other"}}"#,
   br#"{"subject":{"kind":"parquetRowGroup"}}"#,
   br#"{"subject":{"kind":"parquetColumnChunk","rowGroup":0}}"#,
   br#"{"subject":{"kind":"parquetRowGroup","rowGroup":1.0}}"#,
   br#"{"subject":{"kind":"parquetRowGroup","rowGroup":null}}"#,
   br#"{"subject":["target",null,9]}"#,
   br#"[["target"],"all",9]"#,
   br#"{"subject":{"kind":"target","rowFilter":"\uD800"}}"#,
   b"{\"subject\":{\"kind\":\"target\",\"rowFilter\":\"\xff\"}}",
  ]{check(bytes);}
        for depth in [2, 124, 126, 128, 200] {
            let nested = format!("{}0{}", "[".repeat(depth), "]".repeat(depth));
            check(
                format!("{{\"subject\":{{\"kind\":\"target\",\"unknown\":{nested}}}}}").as_bytes(),
            );
            check(
                format!("{{\"subject\":{{\"kind\":\"target\"}},\"unknown\":{nested}}}").as_bytes(),
            );
        }
        check(
            format!(
                "{{\"subject\":{{\"kind\":\"parquetRowGroup\",\"rowGroup\":{}}}}}",
                usize::MAX
            )
            .as_bytes(),
        );
    }
    #[test]
    fn quicklook_codec_census_is_allocation_free_and_short_text_grant_refuses_before_copy() {
        let bytes=br#"{"subject":{"kind":"target","rowFilter":"\"\u0000\uD834\uDD1E","ignored":[{"n":123456789012345678901234567890}]} ,"detail":"all"}"#;
        let (_, calls) = crate::retained_allocation_probe::measure(|| codec_demands(bytes));
        assert_eq!(calls, 0);
        check(bytes);
        // Isolate the numeric String family from the independent fixed
        // parser-syntax ErrorImpl Box. Empty input and malformed numeric input
        // both construct that same typed syntax box; neither formats a message.
        // Observed bytes are ONLY a test oracle, never an admission input.
        let (empty, _, syntax_box) = crate::retained_allocation_probe::measure_requested(|| {
            DeepDiscard::deserialize(&mut serde_json::Deserializer::from_slice(b""))
        });
        assert!(empty.is_err());
        for malformed in [
            b"12345678901234e\xff".as_slice(),
            b"12345678901234.\xff",
            b"123456789012345ex",
        ] {
            let quoted = numeric_families(malformed).unwrap();
            let (invalid, _, requested) =
                crate::retained_allocation_probe::measure_requested(|| {
                    DeepDiscard::deserialize(&mut serde_json::Deserializer::from_slice(malformed))
                });
            assert!(invalid.is_err());
            let numeric = requested.checked_sub(syntax_box).unwrap();
            assert!(
                numeric <= quoted,
                "numeric family alone requested {numeric} > {quoted}"
            );
            let mut request = br#"{"subject":{"kind":"target","ignored":"#.to_vec();
            request.extend_from_slice(malformed);
            request.extend_from_slice(b"}}");
            check(&request);
        }
        let text = "x".repeat(1003);
        let bytes = format!("{{\"subject\":{{\"kind\":\"target\",\"rowFilter\":\"{text}\"}}}}");
        let kind = scout(bytes.as_bytes()).unwrap();
        let funding = Fixture {
            maximum: text.len() - 1,
            requested: Cell::new(0),
        };
        let (result, _, requested) = crate::retained_allocation_probe::measure_requested(|| {
            parse(bytes.as_bytes(), kind, &funding)
        });
        assert!(matches!(
            result,
            Err(Failure::Memory(PayloadMemoryError::Capacity))
        ));
        assert_eq!(funding.requested.get(), 0);
        assert!(
            requested <= sum(bytes.as_bytes()),
            "only the prior-paid codec error is constructed"
        );
    }
}
