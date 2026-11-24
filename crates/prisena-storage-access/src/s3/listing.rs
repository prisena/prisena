//! Bounded ListObjectsV2 decoding with the archive's literal key semantics.

use chrono::DateTime;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::{
    DirectoryBatch, EntryKind, EntryObservation, LimitAxis, ListContinuation, ListRequest,
    StorageFailure,
};

use super::encoding::{ListedName, listed_name};
use super::range::decimal;
use super::{S3EntryFacts, S3ModifiedTime};

pub(super) const MAX_LIST_ITEMS: u32 = 1_000;
pub(super) const MAX_LIST_BODY_BYTES: usize = 8 * 1024 * 1024;
pub(super) const MAX_TOKEN_BYTES: usize = 2_048;
const MAX_XML_DEPTH: usize = 16;
const MAX_FIELD_BYTES: usize = 4_096;

pub(super) fn parse(
    body: &[u8],
    request: &ListRequest,
    prefix: &[u8],
    max_items: u32,
) -> Result<DirectoryBatch, StorageFailure> {
    if body.len() > MAX_LIST_BODY_BYTES {
        return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
    }
    let body = std::str::from_utf8(body).map_err(|_| StorageFailure::Protocol)?;
    if !body.chars().all(xml_char) {
        return Err(StorageFailure::Protocol);
    }
    let mut xml = Reader::from_str(body);
    xml.config_mut().expand_empty_elements = true;
    xml.config_mut().check_comments = true;
    let root = document_root(&mut xml)?;
    if root.name().as_ref() != b"ListBucketResult" {
        return Err(StorageFailure::Protocol);
    }

    let mut entries = Vec::new();
    let mut inspected_entries = 0;
    let mut unrepresentable_entries = 0;
    let mut encoding = None;
    let mut truncated = None;
    let mut token = None;
    while let Some(tag) = child(&mut xml)? {
        match tag.name().as_ref() {
            b"EncodingType" => {
                let value = scalar(&mut xml, 16)?;
                if value != "url" {
                    return Err(StorageFailure::Protocol);
                }
                put_once(&mut encoding, ())?;
            }
            b"IsTruncated" => {
                let value = match scalar(&mut xml, 8)?.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err(StorageFailure::Protocol),
                };
                put_once(&mut truncated, value)?;
            }
            b"NextContinuationToken" => {
                let value = scalar(&mut xml, MAX_TOKEN_BYTES)?;
                if value.is_empty() {
                    return Err(StorageFailure::Protocol);
                }
                put_once(&mut token, value.into_bytes().into_boxed_slice())?;
            }
            b"Contents" | b"CommonPrefixes" => {
                if inspected_entries == max_items {
                    return Err(StorageFailure::Limit(LimitAxis::DirectoryEntries));
                }
                inspected_entries += 1;
                let is_prefix = tag.name().as_ref() == b"CommonPrefixes";
                let (key, facts) = item(&mut xml, is_prefix)?;
                match listed_name(key.as_bytes(), prefix, is_prefix)? {
                    ListedName::Child(name) => entries.push(EntryObservation {
                        name,
                        kind: if is_prefix {
                            EntryKind::Directory
                        } else {
                            EntryKind::File
                        },
                        hdfs: None,
                        attributes: None,
                        s3: (!is_prefix).then_some(facts),
                    }),
                    ListedName::Marker => {}
                    ListedName::Unrepresentable => unrepresentable_entries += 1,
                }
            }
            b"ListBucketResult" => return Err(StorageFailure::Protocol),
            _ => skip(&mut xml, 2)?,
        }
    }
    end_document(&mut xml)?;
    if encoding.is_none() || truncated != Some(token.is_some()) {
        return Err(StorageFailure::Protocol);
    }
    let continuation = token
        .map(|token| {
            if request
                .continuation
                .as_ref()
                .is_some_and(|sent| sent.cursor() == token.as_ref())
            {
                return Err(StorageFailure::Protocol);
            }
            ListContinuation::for_request(request, token)
        })
        .transpose()?;

    Ok(DirectoryBatch {
        entries,
        continuation,
        partial_limit: None,
        inspected_entries,
        #[cfg(feature = "ftps")]
        ftps: None,
        unrepresentable_entries,
    })
}

fn item(
    xml: &mut Reader<&[u8]>,
    is_prefix: bool,
) -> Result<(String, S3EntryFacts), StorageFailure> {
    let mut key = None;
    let mut facts = S3EntryFacts::default();
    while let Some(tag) = child(xml)? {
        match tag.name().as_ref() {
            b"Key" if !is_prefix => put_once(&mut key, scalar(xml, MAX_FIELD_BYTES)?)?,
            b"Prefix" if is_prefix => put_once(&mut key, scalar(xml, MAX_FIELD_BYTES)?)?,
            b"Size" if !is_prefix => put_once(&mut facts.length, decimal(&scalar(xml, 32)?)?)?,
            b"LastModified" if !is_prefix => {
                put_once(&mut facts.modified, list_modified(&scalar(xml, 128)?)?)?;
            }
            b"ETag" if !is_prefix => put_once(&mut facts.etag, scalar(xml, 1_024)?)?,
            b"Key" | b"Prefix" | b"Contents" | b"CommonPrefixes" | b"ListBucketResult" => {
                return Err(StorageFailure::Protocol);
            }
            _ => skip(xml, 3)?,
        }
    }
    Ok((key.ok_or(StorageFailure::Protocol)?, facts))
}

fn list_modified(value: &str) -> Result<S3ModifiedTime, StorageFailure> {
    let date = DateTime::parse_from_rfc3339(value).map_err(|_| StorageFailure::Protocol)?;
    let digits = value.split_once('.').map_or(0, |(_, tail)| {
        tail.bytes().take_while(u8::is_ascii_digit).count()
    });
    if digits > 9 || date.timestamp_subsec_nanos() >= 1_000_000_000 {
        return Err(StorageFailure::Protocol);
    }
    Ok(S3ModifiedTime {
        unix_seconds: date.timestamp(),
        nanoseconds: date.timestamp_subsec_nanos(),
        fractional_digits: digits as u8,
    })
}

fn document_root<'a>(xml: &mut Reader<&'a [u8]>) -> Result<BytesStart<'a>, StorageFailure> {
    let mut event = next(xml)?;
    if let Event::Decl(decl) = event {
        if decl.version().ok().as_deref() != Some(b"1.0")
            || decl.encoding().is_some_and(|encoding| {
                encoding.is_err()
                    || encoding.is_ok_and(|value| !value.eq_ignore_ascii_case(b"UTF-8"))
            })
        {
            return Err(StorageFailure::Protocol);
        }
        event = next(xml)?;
    }
    loop {
        match event {
            Event::Start(tag) => {
                check_tag(&tag)?;
                return Ok(tag);
            }
            Event::Text(text) if space(&text) => {}
            Event::Comment(_) => {}
            _ => return Err(StorageFailure::Protocol),
        }
        event = next(xml)?;
    }
}

fn end_document(xml: &mut Reader<&[u8]>) -> Result<(), StorageFailure> {
    loop {
        match next(xml)? {
            Event::Eof => return Ok(()),
            Event::Text(text) if space(&text) => {}
            Event::Comment(_) => {}
            _ => return Err(StorageFailure::Protocol),
        }
    }
}

fn child<'a>(xml: &mut Reader<&'a [u8]>) -> Result<Option<BytesStart<'a>>, StorageFailure> {
    loop {
        match next(xml)? {
            Event::Start(tag) => {
                check_tag(&tag)?;
                return Ok(Some(tag));
            }
            Event::End(_) => return Ok(None),
            Event::Text(text) if space(&text) => {}
            Event::Comment(_) => {}
            _ => return Err(StorageFailure::Protocol),
        }
    }
}

fn scalar(xml: &mut Reader<&[u8]>, max_bytes: usize) -> Result<String, StorageFailure> {
    let mut value = String::new();
    loop {
        match next(xml)? {
            Event::Text(text) => {
                if text.as_ref().windows(3).any(|window| window == b"]]>") {
                    return Err(StorageFailure::Protocol);
                }
                append(&mut value, &text, max_bytes)?;
            }
            Event::CData(data) => append(&mut value, &data, max_bytes)?,
            Event::GeneralRef(reference) => {
                let character = resolve_entity(&reference)?;
                append(
                    &mut value,
                    character.encode_utf8(&mut [0; 4]).as_bytes(),
                    max_bytes,
                )?;
            }
            Event::Comment(_) => {}
            Event::End(_) => return Ok(value),
            _ => return Err(StorageFailure::Protocol),
        }
    }
}

fn skip(xml: &mut Reader<&[u8]>, mut depth: usize) -> Result<(), StorageFailure> {
    let start = depth;
    loop {
        match next(xml)? {
            Event::Start(tag) => {
                depth += 1;
                if depth > MAX_XML_DEPTH {
                    return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
                }
                check_tag(&tag)?;
            }
            Event::End(_) if depth == start => return Ok(()),
            Event::End(_) => depth -= 1,
            Event::GeneralRef(reference) => {
                resolve_entity(&reference)?;
            }
            Event::Text(_) | Event::CData(_) | Event::Comment(_) => {}
            _ => return Err(StorageFailure::Protocol),
        }
    }
}

fn next<'a>(xml: &mut Reader<&'a [u8]>) -> Result<Event<'a>, StorageFailure> {
    xml.read_event().map_err(|_| StorageFailure::Protocol)
}

fn check_tag(tag: &BytesStart<'_>) -> Result<(), StorageFailure> {
    let name = tag.name();
    let name = name.as_ref();
    if !name.first().is_some_and(u8::is_ascii_alphabetic)
        || name.len() > 64
        || !name
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    {
        return Err(StorageFailure::Protocol);
    }
    for (index, attribute) in tag.attributes().enumerate() {
        if index == 16 {
            return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
        }
        attribute.map_err(|_| StorageFailure::Protocol)?;
    }
    Ok(())
}

fn append(value: &mut String, text: &[u8], max_bytes: usize) -> Result<(), StorageFailure> {
    if text.len() > max_bytes - value.len() {
        return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
    }
    value.push_str(std::str::from_utf8(text).map_err(|_| StorageFailure::Protocol)?);
    Ok(())
}

fn put_once<T>(slot: &mut Option<T>, value: T) -> Result<(), StorageFailure> {
    if slot.is_some() {
        return Err(StorageFailure::Protocol);
    }
    *slot = Some(value);
    Ok(())
}

fn resolve_entity(reference: &quick_xml::events::BytesRef<'_>) -> Result<char, StorageFailure> {
    reference
        .resolve_char_ref()
        .ok()
        .flatten()
        .or_else(|| match reference.as_ref() {
            b"amp" => Some('&'),
            b"lt" => Some('<'),
            b"gt" => Some('>'),
            b"quot" => Some('"'),
            b"apos" => Some('\''),
            _ => None,
        })
        .filter(|character| xml_char(*character))
        .ok_or(StorageFailure::Protocol)
}

fn xml_char(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

fn space(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt;
    use std::time::Instant;

    use crate::{OperationId, RequestScope, StorageSessionHandle};

    use super::super::S3Location;
    use super::*;

    fn request() -> ListRequest {
        ListRequest {
            scope: RequestScope {
                session: StorageSessionHandle {
                    serial: 1,
                    vault_admission: crate::session::VaultAdmission::Required,
                },
                operation: OperationId {
                    serial: 2,
                    deadline: Instant::now(),
                },
            },
            directory: S3Location::new_prefix("bucket", "us-east-1", b"p/")
                .unwrap()
                .into(),
            max_entries: 5,
            continuation: None,
        }
    }

    #[test]
    fn list_preserves_literal_facets_and_reports_known_unrepresentable_entries() {
        let mut request = request();
        let body = br#"<?xml version="1.0" encoding="UTF-8"?>
        <ListBucketResult>
          <Contents><Key>p/</Key><Size>0</Size></Contents>
          <Contents><Key>p/%FF+%2541</Key><Size>17</Size>
            <LastModified>2026-10-31T12:00:00.125Z</LastModified><ETag>&quot;tag&quot;</ETag>
            <Owner><ID>fixture</ID></Owner></Contents>
          <CommonPrefixes><Prefix>p/x/</Prefix></CommonPrefixes>
          <Contents><Key>p/bad%ZZ</Key></Contents>
          <EncodingType>url</EncodingType><IsTruncated>true</IsTruncated>
          <NextContinuationToken>a+/=&amp;opaque</NextContinuationToken>
        </ListBucketResult>"#;
        let page = parse(body, &request, b"p/", request.max_entries).unwrap();
        assert_eq!(page.inspected_entries, 4);
        assert_eq!(page.unrepresentable_entries, 1);
        assert_eq!(page.entries.len(), 2);
        let file = &page.entries[0];
        assert_eq!(file.name.as_bytes(), b"\xff %41");
        let facts = file.s3.as_ref().unwrap();
        assert_eq!(facts.length, Some(17));
        assert_eq!(facts.modified.unwrap().nanoseconds, 125_000_000);
        assert_eq!(facts.modified.unwrap().fractional_digits, 3);
        assert_eq!(facts.etag.as_deref(), Some("\"tag\""));
        assert_eq!(page.entries[1].name.as_bytes(), b"x/");
        assert_eq!(page.entries[1].kind, EntryKind::Directory);
        request.continuation = page.continuation;
        assert_eq!(
            request.continuation.as_ref().unwrap().cursor(),
            b"a+/=&opaque"
        );
        assert_eq!(
            parse(body, &request, b"p/", request.max_entries).unwrap_err(),
            StorageFailure::Protocol,
        );
    }

    #[test]
    fn list_rejects_ambiguous_or_incomplete_documents_without_a_partial_page() {
        let request = request();
        let fields = "<EncodingType>url</EncodingType><IsTruncated>false</IsTruncated>";
        let valid = format!("<ListBucketResult>{fields}</ListBucketResult>");
        let malformed = [
            valid.replace("<EncodingType>url</EncodingType>", ""),
            valid.replace("false", "true"),
            valid.replace("</ListBucketResult>", ""),
            format!("<?xml version=\"1.1\"?>{valid}"),
            format!("<!DOCTYPE ListBucketResult [<!ENTITY x 'foreign'>]>{valid}"),
            format!("{valid}<ListBucketResult/>"),
            valid.replace(
                fields,
                &format!("{fields}<Contents><Key>outside</Key></Contents>"),
            ),
            valid.replace(
                fields,
                &format!("{fields}<Contents><Key>p/x</Key><Key>p/y</Key></Contents>"),
            ),
            valid.replace(
                fields,
                &format!("{fields}<Contents><Key>p/&unknown;</Key></Contents>"),
            ),
        ];
        for body in malformed {
            assert_eq!(
                parse(body.as_bytes(), &request, b"p/", request.max_entries).unwrap_err(),
                StorageFailure::Protocol,
            );
        }
        let overfilled = format!(
            "<ListBucketResult>{fields}{}{}</ListBucketResult>",
            "<Contents><Key>p/a</Key></Contents>", "<Contents><Key>p/b</Key></Contents>"
        );
        assert_eq!(
            parse(overfilled.as_bytes(), &request, b"p/", 1).unwrap_err(),
            StorageFailure::Limit(LimitAxis::DirectoryEntries),
        );
    }
}
