//! Source-derived ManifestMetadata + eager flat-schema-cache quote. No source
//! is opened; no Value/Schema/Error is made while deriving the original split.
use super::{
    layout_math as m,
    writer_header::{Raw, raw},
};
use iceberg::spec::checked_records::requested_layouts::constructor_layouts;
use iceberg::spec::{ManifestMetadata, NestedField, Schema, Type};
use prisena_ocf::OcfInspection;
use std::{alloc::Layout, sync::Arc};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Profile,
    Arithmetic,
}
impl From<m::Overflow> for Error {
    fn from(_: m::Overflow) -> Self {
        Self::Arithmetic
    }
}
#[derive(Clone, Copy, Debug, Default)]
struct Flat<'a> {
    source_ids: [i32; 16],
    source_names: [&'a str; 16],
    source_types: [&'a str; 16],
    fields: usize,
    names: usize,
    docs: usize,
}
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl<'a> Cursor<'a> {
    fn ws(&mut self) {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1
        }
    }
    fn take(&mut self, b: u8) -> Result<(), Error> {
        self.ws();
        if self.bytes.get(self.at) != Some(&b) {
            return Err(Error::Profile);
        }
        self.at += 1;
        Ok(())
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.bytes.get(self.at).copied()
    }
    fn text(&mut self) -> Result<&'a str, Error> {
        self.take(b'"')?;
        let start = self.at;
        while let Some(&b) = self.bytes.get(self.at) {
            if b == b'"' {
                let result =
                    std::str::from_utf8(&self.bytes[start..self.at]).map_err(|_| Error::Profile)?;
                self.at += 1;
                return Ok(result);
            }
            if b < 0x20 || b == b'\\' {
                return Err(Error::Profile);
            }
            self.at += 1
        }
        Err(Error::Profile)
    }
    fn int(&mut self) -> Result<i32, Error> {
        self.ws();
        let start = self.at;
        if self.bytes.get(self.at) == Some(&b'-') {
            self.at += 1
        }
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).map_err(|_| Error::Profile)?;
        if text.is_empty()
            || text == "-"
            || text.strip_prefix('-').unwrap_or(text).starts_with('0')
                && text.strip_prefix('-').unwrap_or(text).len() > 1
        {
            return Err(Error::Profile);
        }
        text.parse().map_err(|_| Error::Profile)
    }
    fn boolean(&mut self) -> Result<(), Error> {
        self.ws();
        let rest = &self.bytes[self.at..];
        if rest.starts_with(b"true") {
            self.at += 4;
            Ok(())
        } else if rest.starts_with(b"false") {
            self.at += 5;
            Ok(())
        } else {
            Err(Error::Profile)
        }
    }
    fn end(&mut self) -> Result<(), Error> {
        self.ws();
        if self.at == self.bytes.len() {
            Ok(())
        } else {
            Err(Error::Profile)
        }
    }
}
fn identifier(s: &str) -> bool {
    let mut b = s.bytes();
    matches!(b.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_'))
        && b.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
fn primitive(s: &str) -> bool {
    matches!(
        s,
        "boolean" | "int" | "long" | "float" | "double" | "string" | "binary"
    )
}
fn flat_schema(bytes: &[u8]) -> Result<Flat<'_>, Error> {
    if bytes.len() > 8192 {
        return Err(Error::Profile);
    }
    let mut c = Cursor { bytes, at: 0 };
    let mut seen = 0u8;
    let mut out = Flat::default();
    let mut ids = [0i32; 16];
    let mut names = [""; 16];
    c.take(b'{')?;
    loop {
        let key = c.text()?;
        c.take(b':')?;
        match key {
            "schema-id" => {
                if seen & 1 != 0 {
                    return Err(Error::Profile);
                }
                seen |= 1;
                if c.int()? < 0 {
                    return Err(Error::Profile);
                }
            }
            "type" => {
                if seen & 2 != 0 || c.text()? != "struct" {
                    return Err(Error::Profile);
                }
                seen |= 2;
            }
            "fields" => {
                if seen & 4 != 0 {
                    return Err(Error::Profile);
                }
                seen |= 4;
                c.take(b'[')?;
                if c.peek() != Some(b']') {
                    loop {
                        if out.fields == 16 {
                            return Err(Error::Profile);
                        }
                        let mut fseen = 0u8;
                        let mut id = 0;
                        let mut name = "";
                        let mut ty = "";
                        c.take(b'{')?;
                        loop {
                            let k = c.text()?;
                            c.take(b':')?;
                            match k {
                                "id" => {
                                    if fseen & 1 != 0 {
                                        return Err(Error::Profile);
                                    }
                                    fseen |= 1;
                                    id = c.int()?;
                                }
                                "name" => {
                                    if fseen & 2 != 0 {
                                        return Err(Error::Profile);
                                    }
                                    fseen |= 2;
                                    name = c.text()?;
                                    if !identifier(name) {
                                        return Err(Error::Profile);
                                    }
                                }
                                "required" => {
                                    if fseen & 4 != 0 {
                                        return Err(Error::Profile);
                                    }
                                    fseen |= 4;
                                    c.boolean()?;
                                }
                                "type" => {
                                    if fseen & 8 != 0 {
                                        return Err(Error::Profile);
                                    }
                                    fseen |= 8;
                                    ty = c.text()?;
                                    if !primitive(ty) {
                                        return Err(Error::Profile);
                                    }
                                }
                                "doc" => {
                                    if fseen & 16 != 0 {
                                        return Err(Error::Profile);
                                    }
                                    fseen |= 16;
                                    out.docs = m::add(out.docs, c.text()?.len())?;
                                }
                                _ => return Err(Error::Profile),
                            }
                            match c.peek() {
                                Some(b',') => c.take(b',')?,
                                Some(b'}') => {
                                    c.take(b'}')?;
                                    break;
                                }
                                _ => return Err(Error::Profile),
                            }
                        }
                        if fseen & 15 != 15
                            || id <= 0
                            || ids[..out.fields].contains(&id)
                            || names[..out.fields].contains(&name)
                        {
                            return Err(Error::Profile);
                        }
                        ids[out.fields] = id;
                        names[out.fields] = name;
                        out.source_ids[out.fields] = id;
                        out.source_names[out.fields] = name;
                        out.source_types[out.fields] = ty;
                        out.fields += 1;
                        out.names = m::add(out.names, name.len())?;
                        match c.peek() {
                            Some(b',') => c.take(b',')?,
                            Some(b']') => break,
                            _ => return Err(Error::Profile),
                        }
                    }
                }
                c.take(b']')?;
            }
            _ => return Err(Error::Profile),
        }
        match c.peek() {
            Some(b',') => c.take(b',')?,
            Some(b'}') => {
                c.take(b'}')?;
                break;
            }
            _ => return Err(Error::Profile),
        }
    }
    if seen != 7 {
        return Err(Error::Profile);
    }
    c.end()?;
    Ok(out)
}
/// Header's real partition JSON is guarded without a Value/PartitionField
/// construction. The schema cursor's borrowed ID/type facts are the source.
fn identity_spec(
    bytes: &[u8],
    schema: &Flat<'_>,
) -> Result<super::identity_partition::Dimensions, Error> {
    let mut c = Cursor { bytes, at: 0 };
    let mut out = super::identity_partition::Dimensions::default();
    let mut sources = [0i32; 16];
    let mut names = [""; 16];
    c.take(b'[')?;
    if c.peek() != Some(b']') {
        loop {
            if out.fields == 16 {
                return Err(Error::Profile);
            }
            let mut seen = 0u8;
            let mut source = 0;
            let mut id = 0;
            let mut name = "";
            c.take(b'{')?;
            loop {
                let key = c.text()?;
                c.take(b':')?;
                match key {
                    "source-id" if seen & 1 == 0 => {
                        seen |= 1;
                        source = c.int()?;
                    }
                    "field-id" if seen & 2 == 0 => {
                        seen |= 2;
                        id = c.int()?;
                    }
                    "name" if seen & 4 == 0 => {
                        seen |= 4;
                        name = c.text()?;
                    }
                    "transform" if seen & 8 == 0 => {
                        seen |= 8;
                        if c.text()? != "identity" {
                            return Err(Error::Profile);
                        }
                    }
                    _ => return Err(Error::Profile),
                }
                match c.peek() {
                    Some(b',') => c.take(b',')?,
                    Some(b'}') => {
                        c.take(b'}')?;
                        break;
                    }
                    _ => return Err(Error::Profile),
                }
            }
            let index = schema.source_ids[..schema.fields]
                .iter()
                .position(|&v| v == source)
                .ok_or(Error::Profile)?;
            if seen != 15
                || !super::identity_partition::data_id(source)
                || id != 1000 + out.fields as i32
                || !identifier(name)
                || sources[..out.fields].contains(&source)
                || names[..out.fields].contains(&name)
                || !matches!(
                    schema.source_types[index],
                    "boolean" | "int" | "long" | "double" | "string"
                )
                || schema.source_names[..schema.fields]
                    .iter()
                    .enumerate()
                    .any(|(i, &n)| n == name && schema.source_ids[i] != source)
            {
                return Err(Error::Profile);
            }
            sources[out.fields] = source;
            names[out.fields] = name;
            out.fields += 1;
            out.names = m::add(out.names, name.len())?;
            match c.peek() {
                Some(b',') => c.take(b',')?,
                Some(b']') => break,
                _ => return Err(Error::Profile),
            }
        }
    }
    c.take(b']')?;
    c.end()?;
    Ok(out)
}
fn exact_integer(bytes: &[u8]) -> Result<i32, Error> {
    let mut c = Cursor { bytes, at: 0 };
    let n = c.int()?;
    c.end()?;
    Ok(n)
}
fn get<'a>(h: &'a OcfInspection, key: &str) -> Result<Option<&'a [u8]>, Error> {
    let mut found = None;
    for e in &h.metadata {
        if e.key == key {
            if found.is_some() {
                return Err(Error::Profile);
            }
            found = Some(e.value.as_slice());
        }
    }
    Ok(found)
}
#[derive(Clone, Copy, Debug)]
pub struct Quote {
    pub header_clones: usize,
    pub json_preflight: usize,
    pub serde_content: usize,
    pub field_owners: usize,
    pub schema_caches: usize,
    pub temporary_errors: usize,
    pub total: usize,
}
fn named(
    layouts: &[iceberg::spec::checked_records::requested_layouts::NamedLayout],
    name: &str,
) -> Result<Layout, Error> {
    layouts
        .iter()
        .find(|v| v.name == name)
        .map(|v| v.layout)
        .ok_or(Error::Arithmetic)
}
/// Complete supported input-owned scope: cloned metadata map, both real raw
/// JSON preflights, official ManifestMetadata::parse and flat cache prewarming.
/// Actual canonical unpartitioned v1/v2 manifest fixtures are supported. Flat
/// primitive fields (0..16), explicit schema-id, ASCII unique names/positive
/// IDs, optional plain UTF8 doc, no defaults/IDs/aliases/nested types, empty or finite sequential-ID Identity
/// partition spec, spec-id0, exact numeric1/2 format, data/deletes content.
///
/// Raw guard proves official parsing/binding/cache construction cannot return
/// a typed official error in this subset. Original preflight/callback/stop
/// errors remain separately owned fixed classifications/E; no Error Display,
/// Debug or anyhow conversion occurs here. Serde's three failed Type untagged
/// retries DO create temporary serde_json errors on the success route: their
/// source-derived message/Box/shrink envelopes are explicitly included below.
pub fn quote(h: &OcfInspection) -> Result<Quote, Error> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err(Error::Profile);
    }
    let bytes = get(h, "schema")?.ok_or(Error::Profile)?;
    let flat = flat_schema(bytes)?;
    let partition_bytes = get(h, "partition-spec")?.ok_or(Error::Profile)?;
    let partition = identity_spec(partition_bytes, &flat)?;
    if let Some(v) = get(h, "schema-id")?
        && std::str::from_utf8(v)
            .map_err(|_| Error::Profile)?
            .parse::<i32>()
            .map_err(|_| Error::Profile)?
            < 0
    {
        return Err(Error::Profile);
    }
    if let Some(v) = get(h, "partition-spec-id")?
        && std::str::from_utf8(v)
            .map_err(|_| Error::Profile)?
            .parse::<i32>()
            .map_err(|_| Error::Profile)?
            != 0
    {
        return Err(Error::Profile);
    }
    if let Some(v) = get(h, "format-version")?
        && !matches!(exact_integer(v)?, 1 | 2)
    {
        return Err(Error::Profile);
    }
    if let Some(v) = get(h, "content")?
        && !matches!(v, b"data" | b"deletes")
    {
        return Err(Error::Profile);
    }
    let j: Raw = raw(bytes).map_err(|_| Error::Profile)?;
    let p: Raw = raw(partition_bytes).map_err(|_| Error::Profile)?;
    let payload = h.metadata.iter().try_fold(0usize, |n, e| {
        m::add(n, m::add(e.key.len(), e.value.len())?)
    })?;
    let header_clones = m::add(
        m::hash(h.metadata.len(), Layout::new::<(String, Vec<u8>)>())?,
        payload,
    )?;
    // Each admitted preflight key has one String + doubling key-index slots.
    // Partition JSON has its OWN preflight key-index and String histories.
    // The direct PartitionField DTO has no serde Content/untagged forest.
    let json_preflight = m::sum(&[
        m::mul(p.entries, m::mul(4, Layout::new::<String>().size())?)?,
        m::mul(p.bytes, 4)?,
        m::mul(j.entries, m::mul(4, Layout::new::<String>().size())?)?,
        m::mul(j.bytes, 4)?,
    ])?;
    // Actual pinned serde1.0.229 private type, no representation mirror. Original
    // outer SchemaEnum Content and each flatten/Type retry ancestor are expanded
    // by the already established neutral OCF 2*(depth+1)+1 source policy. Flat
    // metadata fixes the nesting shape and introduces no recursive amplification.
    type Content = serde::__private229::de::Content<'static>;
    let forest = m::sum(&[
        m::mul(j.array_items, m::mul(4, Layout::new::<Content>().size())?)?,
        m::mul(
            j.entries,
            m::mul(4, Layout::new::<(Content, Content)>().size())?,
        )?,
        j.bytes,
    ])?;
    let ancestors = m::mul(m::add(j.depth, 1)?, 2)?;
    let serde_content = m::sum(&[
        m::mul(forest, m::add(ancestors, 1)?)?,
        m::mul(
            m::mul(
                j.entries,
                m::mul(4, Layout::new::<(Option<Content>, Content)>().size())?,
            )?,
            ancestors,
        )?,
        m::mul(j.bytes, 4)?,
    ])?;
    let n = flat.fields;
    let reflected = constructor_layouts();
    let accessor = named(&reflected.schema, "StructAccessor")?;
    let accessor_entry = named(&reflected.schema, "StructAccessorMapEntry")?;
    // Name storage: output1 + stacks2 + two growing joins8 + replace1 +
    // lowercase1 + eager cache1 =14*name bytes; two min8 join buffers/field.
    // Apply that same upper also to docs. StructType serde field refs and the
    // builder refs overlap. Each real field
    // has a Type Box and NestedField Arc, not merely an inline public Schema.
    let field_owners = m::sum(&[
        super::identity_partition::header_stores(partition).map_err(|_| Error::Arithmetic)?,
        m::mul(2, m::vector(n, Layout::new::<Arc<NestedField>>())?)?,
        m::mul(n, Layout::new::<Type>().size())?,
        m::mul(n, m::arc(Layout::new::<NestedField>())?)?,
        m::arc(Layout::new::<Schema>())?,
        m::add(m::mul(m::add(flat.names, flat.docs)?, 14)?, m::mul(n, 16)?)?,
    ])?;
    let schema_caches = m::sum(&[
        m::mul(n, m::arc(accessor)?)?,
        m::hash(n, accessor_entry)?, // exact private typed accessor map entry
        m::hash(n, Layout::new::<(i32, Arc<NestedField>)>())?,
        m::hash(n, Layout::new::<(String, i32)>())?,
        m::hash(m::mul(n, 2)?, Layout::new::<(String, i32)>())?, // short.reserve(n) before replacement
        m::hash(n, Layout::new::<(i32, String)>())?,
        m::hash(n, Layout::new::<(String, i32)>())?, // lowercase
        m::hash(n, Layout::new::<(i32, usize)>())?,  // actual StructType eager id cache
        m::hash(n, Layout::new::<(String, usize)>())?, // actual StructType eager name cache
        m::vector(1, Layout::new::<i32>())?,         // index_parents even identifiers empty
        m::mul(2, m::vector(1, Layout::new::<String>())?)?,
        m::mul(m::mul(n, 2)?, Layout::new::<&str>().size())?, // two vec![name] joins per field
    ])?;
    // serde Type's List/Struct/Map variants fail sequentially on one of the seven
    // known <=7-byte primitive names. These source strings overbound each actual
    // unexpected/expected message; no source field/path/default is interpolated.
    const MESSAGE: &str =
        "invalid type: string \"boolean\", expected struct variant SerdeType::Struct";
    let text = m::add(
        MESSAGE.len(),
        " at line 18446744073709551615 column 18446744073709551615".len(),
    )?;
    // serde_json ErrorImpl contains ErrorCode + two usize. ErrorCode's only
    // non-unit payloads are Box<str> and io::Error. Sum them + usize discriminant
    // + field padding is an upper Layout of the private tagged representation.
    let a = Layout::new::<std::io::Error>()
        .align()
        .max(Layout::new::<Box<str>>().align())
        .max(8);
    let error_box = m::align(
        m::sum(&[
            Layout::new::<Box<str>>().size(),
            Layout::new::<std::io::Error>().size(),
            m::mul(3, Layout::new::<usize>().size())?,
            m::mul(4, a - 1)?,
        ])?,
        a,
    )?;
    let one_error = m::sum(&[m::vector(text, Layout::new::<u8>())?, text, error_box])?;
    let temporary_errors = m::mul(m::mul(n, 3)?, one_error)?;
    let total = m::sum(&[
        header_clones,
        json_preflight,
        serde_content,
        field_owners,
        schema_caches,
        temporary_errors,
        Layout::new::<ManifestMetadata>().size(),
    ])?;
    Ok(Quote {
        header_clones,
        json_preflight,
        serde_content,
        field_owners,
        schema_caches,
        temporary_errors,
        total,
    })
}
