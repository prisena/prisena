//! Closed allocation-free numeric retained-request decoder. It constructs the
//! SAME existing Rust DTOs; no mirrored wire type, arbitrary JSON normalizer,
//! Source/Task/account or error String is created. Schema text requests have
//! their separate current-owned decoder gate, never a silent fallback.
use crate::{ColumnPageRequest, PageRequest, PhysicalPageRequest};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    UnknownOperation,
    InvalidRequest,
}
pub(crate) enum Decoded {
    RowGroups(PageRequest),
    ColumnChunks(ColumnPageRequest),
    Pages(PhysicalPageRequest),
}
pub(super) struct Parser<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) at: usize,
}
impl Parser<'_> {
    pub(super) fn space(&mut self) {
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| matches!(b, b' ' | b'\n' | b'\r' | b'\t'))
        {
            self.at += 1;
        }
    }
    pub(super) fn byte(&mut self, b: u8) -> Result<(), Error> {
        self.space();
        if self.bytes.get(self.at) != Some(&b) {
            return Err(Error::InvalidRequest);
        }
        self.at += 1;
        Ok(())
    }
    pub(super) fn word(&mut self, w: &[u8]) -> Result<(), Error> {
        self.space();
        if !self.bytes[self.at..].starts_with(w) {
            return Err(Error::InvalidRequest);
        }
        self.at += w.len();
        Ok(())
    }
    pub(super) fn number(&mut self) -> Result<usize, Error> {
        self.space();
        let start = self.at;
        let mut n = 0usize;
        while let Some(b'0'..=b'9') = self.bytes.get(self.at) {
            if self.at > start && self.bytes[start] == b'0' {
                return Err(Error::InvalidRequest);
            }
            n = n
                .checked_mul(10)
                .and_then(|n| n.checked_add(usize::from(self.bytes[self.at] - b'0')))
                .ok_or(Error::InvalidRequest)?;
            self.at += 1;
        }
        if self.at == start {
            return Err(Error::InvalidRequest);
        }
        Ok(n)
    }
    pub(super) fn key(&mut self, out: &mut [u8; 16]) -> Result<usize, Error> {
        self.byte(b'"')?;
        let mut n = 0;
        loop {
            let b = *self.bytes.get(self.at).ok_or(Error::InvalidRequest)?;
            self.at += 1;
            if b == b'"' {
                return Ok(n);
            }
            let b = if b == b'\\' {
                let escape = *self.bytes.get(self.at).ok_or(Error::InvalidRequest)?;
                self.at += 1;
                match escape {
                    b'"' | b'\\' | b'/' => escape,
                    b'b' => 8,
                    b'f' => 12,
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    b'u' => {
                        let mut value = 0u16;
                        for _ in 0..4 {
                            let digit = *self.bytes.get(self.at).ok_or(Error::InvalidRequest)?;
                            self.at += 1;
                            let hex = match digit {
                                b'0'..=b'9' => digit - b'0',
                                b'a'..=b'f' => digit - b'a' + 10,
                                b'A'..=b'F' => digit - b'A' + 10,
                                _ => return Err(Error::InvalidRequest),
                            };
                            value = value * 16 + u16::from(hex);
                        }
                        // Every admitted DTO field name is ASCII. Non-ASCII
                        // names are unknown fields and refuse without copying.
                        u8::try_from(value)
                            .ok()
                            .filter(|b| b.is_ascii())
                            .ok_or(Error::InvalidRequest)?
                    }
                    _ => return Err(Error::InvalidRequest),
                }
            } else {
                if b < 0x20 || !b.is_ascii() {
                    return Err(Error::InvalidRequest);
                }
                b
            };
            if n == out.len() {
                return Err(Error::InvalidRequest);
            }
            out[n] = b;
            n += 1;
        }
    }
}
pub(crate) fn decode(operation: &str, bytes: &[u8]) -> Result<Decoded, Error> {
    let mode = match operation {
        "parquet.row-groups.v1" => 0,
        "parquet.column-chunks.v1" => 1,
        "parquet.pages.v1" => 2,
        _ => return Err(Error::UnknownOperation),
    };
    let mut p = Parser { bytes, at: 0 };
    p.space();
    // Serde's existing derived struct visitor also accepts a JSON sequence in
    // declaration order. Preserve that representation without allocating DTO
    // scratch or changing ordinary Local/S3 request semantics.
    let sequence = p.bytes.get(p.at) == Some(&b'[');
    let close = if sequence { b']' } else { b'}' };
    p.byte(if sequence { b'[' } else { b'{' })?;
    let fields: &[u8] = match mode {
        0 => &[0, 1, 2],          // offset, limit, outline
        1 => &[3, 0, 1, 2],       // rowGroup, offset, limit, outline
        _ => &[3, 4, 0, 1, 5, 2], // rowGroup, column, offset, limit, page, outline
    };
    let mut index = 0usize;
    let (mut seen, mut offset, mut limit, mut outline, mut row, mut column, mut page) =
        (0u8, 0, 100, false, 0, 0, None);
    p.space();
    if p.bytes.get(p.at) != Some(&close) {
        loop {
            let field = if sequence {
                let field = *fields.get(index).ok_or(Error::InvalidRequest)?;
                index += 1;
                field
            } else {
                let mut name = [0; 16];
                let len = p.key(&mut name)?;
                p.byte(b':')?;
                match &name[..len] {
                    b"offset" => 0,
                    b"limit" => 1,
                    b"outline" => 2,
                    b"rowGroup" if mode >= 1 => 3,
                    b"column" if mode == 2 => 4,
                    b"page" if mode == 2 => 5,
                    _ => return Err(Error::InvalidRequest),
                }
            };
            let bit = 1 << field;
            if seen & bit != 0 {
                return Err(Error::InvalidRequest);
            }
            seen |= bit;
            match field {
                0 => offset = p.number()?,
                1 => limit = p.number()?,
                2 => {
                    p.space();
                    if p.bytes[p.at..].starts_with(b"true") {
                        p.word(b"true")?;
                        outline = true;
                    } else {
                        p.word(b"false")?;
                        outline = false;
                    }
                }
                3 => row = p.number()?,
                4 => column = p.number()?,
                5 => {
                    p.space();
                    page = if p.bytes[p.at..].starts_with(b"null") {
                        p.word(b"null")?;
                        None
                    } else {
                        Some(p.number()?)
                    };
                }
                _ => return Err(Error::InvalidRequest),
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
        return Err(Error::InvalidRequest);
    }
    match mode {
        0 => Ok(Decoded::RowGroups(PageRequest {
            offset,
            limit,
            outline,
        })),
        1 if seen & (1 << 3) != 0 => Ok(Decoded::ColumnChunks(ColumnPageRequest {
            row_group: row,
            offset,
            limit,
            outline,
        })),
        2 if seen & ((1 << 3) | (1 << 4)) == ((1 << 3) | (1 << 4)) => {
            Ok(Decoded::Pages(PhysicalPageRequest {
                row_group: row,
                column,
                offset,
                limit,
                page,
                outline,
            }))
        }
        _ => Err(Error::InvalidRequest),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_numeric_routes_decode_existing_dtos_without_any_allocation() {
        let cases = [
            ("parquet.row-groups.v1", br"{}".as_slice()),
            ("parquet.row-groups.v1", br"[]".as_slice()),
            ("parquet.row-groups.v1", br"[2]".as_slice()),
            ("parquet.row-groups.v1", br"[2,7,true]".as_slice()),
            ("parquet.column-chunks.v1", br"[9]".as_slice()),
            ("parquet.column-chunks.v1", br"[9,2,7,true]".as_slice()),
            ("parquet.pages.v1", br"[9,2]".as_slice()),
            ("parquet.pages.v1", br"[9,2,3,7,null,true]".as_slice()),
            ("parquet.pages.v1", br"[9,2,3,7,5,false]".as_slice()),
            (
                "parquet.row-groups.v1",
                br#"{ "outline":true,"limit":17,"offset":3 }"#.as_slice(),
            ),
            (
                "parquet.column-chunks.v1",
                br#"{"rowGroup":9,"offset":1}"#.as_slice(),
            ),
            (
                "parquet.pages.v1",
                br#"{"column":2,"row\u0047roup":9,"page":null,"outline":false}"#.as_slice(),
            ),
        ];
        for (operation, bytes) in cases {
            let (actual, calls) =
                crate::retained_allocation_probe::measure(|| decode(operation, bytes));
            assert_eq!(calls, 0);
            match actual.unwrap() {
                Decoded::RowGroups(a) => {
                    let b: PageRequest = serde_json::from_slice(bytes).unwrap();
                    assert_eq!(
                        (a.offset, a.limit, a.outline),
                        (b.offset, b.limit, b.outline)
                    );
                }
                Decoded::ColumnChunks(a) => {
                    let b: ColumnPageRequest = serde_json::from_slice(bytes).unwrap();
                    assert_eq!(
                        (a.row_group, a.offset, a.limit, a.outline),
                        (b.row_group, b.offset, b.limit, b.outline)
                    );
                }
                Decoded::Pages(a) => {
                    let b: PhysicalPageRequest = serde_json::from_slice(bytes).unwrap();
                    assert_eq!(
                        (a.row_group, a.column, a.offset, a.limit, a.page, a.outline),
                        (b.row_group, b.column, b.offset, b.limit, b.page, b.outline)
                    );
                }
            }
        }
    }
    #[test]
    fn numeric_refusals_are_strict_and_allocation_free_before_current_model_work() {
        for bytes in [
            b"".as_slice(),
            b"[0,100,false,1]",
            b"[0,null]",
            b"[0,100,null]",
            b"[0,]",
            b"{\"offset\":01}",
            b"{\"offset\":1.0}",
            b"{\"offset\":-1}",
            b"{\"offset\":null}",
            b"{\"offset\":0,\"offset\":1}",
            b"{\"unknown\":0}",
            b"{\"outline\":true,}",
            b"{}{}",
            b"{\"offset\":18446744073709551616}",
        ] {
            let (value, calls) = crate::retained_allocation_probe::measure(|| {
                decode("parquet.row-groups.v1", bytes)
            });
            assert_eq!(calls, 0);
            assert!(matches!(value, Err(Error::InvalidRequest)));
            assert!(
                serde_json::from_slice::<PageRequest>(bytes).is_err(),
                "existing PageRequest accepts {:?}",
                String::from_utf8_lossy(bytes)
            );
        }
        assert!(matches!(
            decode("parquet.pages.v1", b"{\"rowGroup\":0}"),
            Err(Error::InvalidRequest)
        ));
        assert!(matches!(
            decode("parquet.preview.v1", b"{}"),
            Err(Error::UnknownOperation)
        ));
    }
}
