//! Closed Schema DTO decoder. Whole JSON syntax and exact decoded UTF-8 lengths
//! are checked without heap work; each real String backing is reserved from the
//! genuine CURRENT callback before construction. The original paid text is kept
//! before its move-only permits in the owning request; no serde scratch/errors.
use crate::hdfs_numeric_projection::{Error, Parser};
use crate::{OutlineListing, SchemaRequest};
use prisena_format_worker_runtime::{
    PayloadMemoryError, RetainedProjectionContext, RetainedProjectionPermit,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Failure {
    Syntax,
    Memory(PayloadMemoryError),
    Allocation,
    Capacity,
}
impl From<Error> for Failure {
    fn from(_: Error) -> Self {
        Self::Syntax
    }
}
#[derive(Clone, Copy)]
struct Text {
    start: usize,
    end: usize,
    bytes: usize,
}
struct Parts {
    field: Option<Text>,
    outline: bool,
    parent: Option<Text>,
    child_offset: usize,
    child_limit: usize,
    offset: Option<usize>,
    limit: Option<usize>,
}
pub(crate) struct Request {
    pub(crate) value: SchemaRequest,
    // The only two possibly allocating fields of the SAME existing Rust DTO.
    _field: Option<RetainedProjectionPermit>,
    _parent: Option<RetainedProjectionPermit>,
}
fn hex(p: &mut Parser<'_>) -> Result<u16, Failure> {
    let mut value = 0u16;
    for _ in 0..4 {
        let b = *p.bytes.get(p.at).ok_or(Failure::Syntax)?;
        p.at += 1;
        let n = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return Err(Failure::Syntax),
        };
        value = value * 16 + u16::from(n);
    }
    Ok(value)
}
/// Exactly one JSON String scan; `out` is present only after the first scan's
/// exact byte demand has been granted. push cannot grow this fixed backing.
fn string(p: &mut Parser<'_>, mut out: Option<&mut String>) -> Result<Text, Failure> {
    p.byte(b'"')?;
    let start = p.at - 1;
    let mut bytes = 0usize;
    loop {
        let b = *p.bytes.get(p.at).ok_or(Failure::Syntax)?;
        p.at += 1;
        if b == b'"' {
            return Ok(Text {
                start,
                end: p.at,
                bytes,
            });
        }
        let c = if b == b'\\' {
            let b = *p.bytes.get(p.at).ok_or(Failure::Syntax)?;
            p.at += 1;
            match b {
                b'"' => '"',
                b'\\' => '\\',
                b'/' => '/',
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => {
                    let a = hex(p)?;
                    let scalar = if (0xd800..=0xdbff).contains(&a) {
                        if p.bytes.get(p.at..p.at.saturating_add(2)) != Some(b"\\u") {
                            return Err(Failure::Syntax);
                        }
                        p.at += 2;
                        let b = hex(p)?;
                        if !(0xdc00..=0xdfff).contains(&b) {
                            return Err(Failure::Syntax);
                        }
                        0x10000 + ((u32::from(a) - 0xd800) << 10) + u32::from(b) - 0xdc00
                    } else {
                        u32::from(a)
                    };
                    char::from_u32(scalar).ok_or(Failure::Syntax)?
                }
                _ => return Err(Failure::Syntax),
            }
        } else {
            if b < 0x20 {
                return Err(Failure::Syntax);
            }
            if b.is_ascii() {
                char::from(b)
            } else {
                let tail =
                    std::str::from_utf8(&p.bytes[p.at - 1..]).map_err(|_| Failure::Syntax)?;
                let c = tail.chars().next().ok_or(Failure::Syntax)?;
                p.at += c.len_utf8() - 1;
                c
            }
        };
        bytes = bytes.checked_add(c.len_utf8()).ok_or(Failure::Capacity)?;
        if let Some(output) = out.as_deref_mut() {
            if bytes > output.capacity() {
                return Err(Failure::Capacity);
            }
            output.push(c);
        }
    }
}
fn null(p: &mut Parser<'_>) -> Result<bool, Failure> {
    p.space();
    if p.bytes[p.at..].starts_with(b"null") {
        p.word(b"null")?;
        Ok(true)
    } else {
        Ok(false)
    }
}
fn text(p: &mut Parser<'_>) -> Result<Option<Text>, Failure> {
    if null(p)? {
        Ok(None)
    } else {
        string(p, None).map(Some)
    }
}
fn numeric(p: &mut Parser<'_>) -> Result<Option<usize>, Failure> {
    if null(p)? {
        Ok(None)
    } else {
        p.number().map(Some).map_err(Into::into)
    }
}
fn outline(p: &mut Parser<'_>, out: &mut Parts) -> Result<(), Failure> {
    if null(p)? {
        return Ok(());
    }
    out.outline = true;
    p.space();
    let sequence = p.bytes.get(p.at) == Some(&b'[');
    let close = if sequence { b']' } else { b'}' };
    p.byte(if sequence { b'[' } else { b'{' })?;
    let mut index = 0u8;
    let mut seen = 0u8;
    p.space();
    if p.bytes.get(p.at) != Some(&close) {
        loop {
            let field = if sequence {
                if index >= 3 {
                    return Err(Failure::Syntax);
                }
                let field = index;
                index += 1;
                field
            } else {
                let mut key = [0; 16];
                let n = p.key(&mut key)?;
                p.byte(b':')?;
                match &key[..n] {
                    b"parent" => 0,
                    b"offset" => 1,
                    b"limit" => 2,
                    _ => return Err(Failure::Syntax),
                }
            };
            if seen & (1 << field) != 0 {
                return Err(Failure::Syntax);
            }
            seen |= 1 << field;
            match field {
                0 => out.parent = text(p)?,
                1 => out.child_offset = p.number()?,
                2 => out.child_limit = p.number()?,
                _ => return Err(Failure::Syntax),
            }
            p.space();
            if p.bytes.get(p.at) == Some(&b',') {
                p.at += 1;
                continue;
            }
            break;
        }
    }
    p.byte(close)?;
    Ok(())
}
fn parts(bytes: &[u8]) -> Result<Parts, Failure> {
    std::str::from_utf8(bytes).map_err(|_| Failure::Syntax)?;
    let mut p = Parser { bytes, at: 0 };
    p.space();
    let sequence = p.bytes.get(p.at) == Some(&b'[');
    let close = if sequence { b']' } else { b'}' };
    p.byte(if sequence { b'[' } else { b'{' })?;
    let mut index = 0u8;
    let mut out = Parts {
        field: None,
        outline: false,
        parent: None,
        child_offset: 0,
        child_limit: 100,
        offset: None,
        limit: None,
    };
    let mut seen = 0u8;
    p.space();
    if p.bytes.get(p.at) != Some(&close) {
        loop {
            let field = if sequence {
                if index >= 4 {
                    return Err(Failure::Syntax);
                }
                let field = index;
                index += 1;
                field
            } else {
                let mut key = [0; 16];
                let n = p.key(&mut key)?;
                p.byte(b':')?;
                match &key[..n] {
                    b"fieldPath" => 0,
                    b"outline" => 1,
                    b"offset" => 2,
                    b"limit" => 3,
                    _ => return Err(Failure::Syntax),
                }
            };
            if seen & (1 << field) != 0 {
                return Err(Failure::Syntax);
            }
            seen |= 1 << field;
            match field {
                0 => out.field = text(&mut p)?,
                1 => outline(&mut p, &mut out)?,
                2 => out.offset = numeric(&mut p)?,
                3 => out.limit = numeric(&mut p)?,
                _ => return Err(Failure::Syntax),
            }
            p.space();
            if p.bytes.get(p.at) == Some(&b',') {
                p.at += 1;
                continue;
            }
            break;
        }
    }
    p.byte(close)?;
    p.space();
    if p.at != bytes.len() {
        return Err(Failure::Syntax);
    }
    Ok(out)
}
struct OwnedText {
    value: Option<String>,
    loan: Option<RetainedProjectionPermit>,
}
fn owned_text(
    bytes: &[u8],
    value: Option<Text>,
    current: &RetainedProjectionContext,
) -> Result<OwnedText, Failure> {
    let Some(value) = value else {
        return Ok(OwnedText {
            value: None,
            loan: None,
        });
    };
    current.checkpoint().map_err(Failure::Memory)?;
    let permit = if value.bytes == 0 {
        None
    } else {
        Some(
            current
                .reserve(value.bytes as u64)
                .map_err(Failure::Memory)?,
        )
    };
    let mut output = String::new();
    output
        .try_reserve_exact(value.bytes)
        .map_err(|_| Failure::Allocation)?;
    if output.capacity() != value.bytes {
        return Err(Failure::Capacity);
    }
    let mut p = Parser {
        bytes,
        at: value.start,
    };
    let actual = string(&mut p, Some(&mut output))?;
    if actual.end != value.end || actual.bytes != value.bytes {
        return Err(Failure::Syntax);
    }
    Ok(OwnedText {
        value: Some(output),
        loan: permit,
    })
}
pub(crate) fn decode(
    bytes: &[u8],
    current: &RetainedProjectionContext,
) -> Result<Request, Failure> {
    let parsed = parts(bytes)?;
    let field = owned_text(bytes, parsed.field, current)?;
    let parent = owned_text(bytes, parsed.parent, current)?;
    Ok(Request {
        value: SchemaRequest {
            field_path: field.value,
            outline: parsed.outline.then_some(OutlineListing {
                parent: parent.value,
                offset: parsed.child_offset,
                limit: parsed.child_limit,
            }),
            offset: parsed.offset,
            limit: parsed.limit,
        },
        _field: field.loan,
        _parent: parent.loan,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn decoded(bytes: &[u8], t: Option<Text>) -> Option<String> {
        t.map(|t| {
            let mut s = String::with_capacity(t.bytes);
            let mut p = Parser { bytes, at: t.start };
            string(&mut p, Some(&mut s)).unwrap();
            assert_eq!(s.len(), t.bytes);
            s
        })
    }
    #[test]
    fn schema_json_first_pass_is_allocation_free_and_matches_existing_dto() {
        for bytes in [
            br"{}".as_slice(),
            br"[]".as_slice(),
            br#"["x"]"#.as_slice(),
            br#"[null,[]]"#.as_slice(),
            br#"[null,["a",3,9],null,17]"#.as_slice(),
            br#"["x",null,2,7]"#.as_slice(),
            br#"{"outline":[null,3]}"#.as_slice(),
            r#"{"fieldPath":"a.\"b\".水.\uD834\uDD1E","offset":2,"limit":7}"#.as_bytes(),
            r#"{"outline":{"parent":"\u0000.\n.水","offset":3,"limit":9}}"#.as_bytes(),
            br#"{"fieldPath":null,"outline":null,"offset":null,"limit":null}"#,
            br#"{"out\u006cine":{},"fieldPath":""}"#,
        ] {
            let (a, calls) = crate::retained_allocation_probe::measure(|| parts(bytes));
            assert_eq!(calls, 0);
            let a = a.unwrap();
            let b: SchemaRequest = serde_json::from_slice(bytes).unwrap();
            assert_eq!(decoded(bytes, a.field), b.field_path);
            assert_eq!((a.offset, a.limit), (b.offset, b.limit));
            assert_eq!(a.outline, b.outline.is_some());
            if let Some(b) = b.outline {
                assert_eq!(decoded(bytes, a.parent), b.parent);
                assert_eq!((a.child_offset, a.child_limit), (b.offset, b.limit));
            }
        }
    }
    #[test]
    fn malformed_schema_text_refuses_before_any_request_heap() {
        for bytes in [
            b"".as_slice(),
            b"[null,null,null,null,0]",
            b"[null,[null,null]]",
            b"[null,[null,0,100,1]]",
            b"[null,]",
            br#"{"fieldPath":"\uD800"}"#,
            br#"{"fieldPath":"\uDC00"}"#,
            br#"{"fieldPath":"\uD800\u0020"}"#,
            br#"{"fieldPath":"\q"}"#,
            br#"{"fieldPath":1}"#,
            br#"{"fieldPath":null,"fieldPath":"x"}"#,
            br#"{"outline":{"parent":null,"parent":"x"}}"#,
            br#"{"outline":{"offset":null}}"#,
            br#"{"outline":{"limit":01}}"#,
            br#"{"outline":{"x":1}}"#,
            br#"{"outline":{},}"#,
            b"{}{}",
            b"{\"fieldPath\":\"\xff\"}",
        ] {
            let (value, calls) = crate::retained_allocation_probe::measure(|| parts(bytes));
            assert_eq!(calls, 0);
            assert!(value.is_err());
            assert!(
                serde_json::from_slice::<SchemaRequest>(bytes).is_err(),
                "existing SchemaRequest accepts {:?}",
                String::from_utf8_lossy(bytes)
            );
        }
    }
}
