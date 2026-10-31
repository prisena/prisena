//! Bounded, display-only X.509 facts of an FTPS server certificate (WP11b).
//!
//! Trust never depends on anything read here: a pin is the SHA-256 of the
//! exact end-entity DER, compared byte for byte by the verifier, and the
//! handshake signature is verified against that certificate's key on every
//! later connection. This reader only extracts what the confirmation sheet
//! and the trust panel show — subject, issuer, subject alternative names and
//! the validity period — from DER the server chose.
//!
//! It is hand-written over the existing crate graph (no ASN.1 or X.509
//! dependency is added, ADR-0236): it refuses input above
//! [`MAX_CERTIFICATE_DER_BYTES`], walks the certificate's fixed structure
//! with single-byte tags and definite lengths only (no recursion beyond that
//! structure), caps every rendered string and list, and escapes every
//! character a native sheet could lay out as a line break, a reordered run or
//! invisible text. A malformed or unusual field is simply absent; it never
//! fails the pin or the connection.

use std::net::{Ipv4Addr, Ipv6Addr};

/// Larger end-entity certificates show their fingerprint only. rustls itself
/// bounds a handshake message well below this; a real leaf is 1–4 KiB.
pub(crate) const MAX_CERTIFICATE_DER_BYTES: usize = 64 * 1024;
/// A rendered subject or issuer, before the truncation marker.
pub(crate) const MAX_NAME_TEXT_BYTES: usize = 512;
/// Subject alternative names shown; the rest are counted, never dropped silently.
pub(crate) const MAX_ALTERNATIVE_NAMES: usize = 16;
/// One rendered alternative name (`DNS:` plus a 253-byte name, or a URI cut short).
pub(crate) const MAX_ALTERNATIVE_NAME_BYTES: usize = 300;
/// Marks a rendered value that was cut at its bound.
pub(crate) const TRUNCATED: &str = "… (truncated)";
/// Attribute-value pairs of one name rendered at most.
const MAX_NAME_ATTRIBUTES: usize = 32;
/// Alternative-name entries examined at most (shown or counted).
const MAX_ALTERNATIVE_NAME_ENTRIES: usize = 1024;
/// Extensions examined at most.
const MAX_EXTENSIONS: usize = 64;

/// What a certificate says about itself, for people to compare. Every field
/// is optional: absent means not present or not readable, never empty.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct CertificateFacts {
    /// Rendered in DER order (`CN=ftp.example.test, O=Example`), escaped.
    pub subject: Option<String>,
    pub issuer: Option<String>,
    /// `DNS:…`, `IP:…`, `email:…` or `URI:…`, at most [`MAX_ALTERNATIVE_NAMES`].
    pub alternative_names: Vec<String>,
    /// Names not shown: beyond the first [`MAX_ALTERNATIVE_NAMES`], of another
    /// form (directory names, other names) or unreadable.
    pub unshown_alternative_names: u32,
    /// `YYYY-MM-DDTHH:MM:SSZ` (UTC), as the certificate states it.
    pub not_before: Option<String>,
    pub not_after: Option<String>,
}

/// One certificate the verifier saw: the exact pin and its readable facts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservedCertificate {
    pub sha256: [u8; 32],
    pub facts: CertificateFacts,
}

impl ObservedCertificate {
    pub(crate) fn of(der: &[u8]) -> Self {
        Self {
            sha256: super::tls::sha256(der),
            facts: facts(der),
        }
    }
}

/// The readable facts of one end-entity certificate; empty when the DER is
/// oversized or not a certificate this reader understands.
pub(crate) fn facts(der: &[u8]) -> CertificateFacts {
    if der.len() > MAX_CERTIFICATE_DER_BYTES {
        return CertificateFacts::default();
    }
    read(der).unwrap_or_default()
}

const SEQUENCE: u8 = 0x30;
const SET: u8 = 0x31;
const INTEGER: u8 = 0x02;
const OBJECT_IDENTIFIER: u8 = 0x06;
const OCTET_STRING: u8 = 0x04;
const BOOLEAN: u8 = 0x01;
const UTC_TIME: u8 = 0x17;
const GENERALIZED_TIME: u8 = 0x18;
const VERSION: u8 = 0xa0;
const ISSUER_UNIQUE_ID: u8 = 0x81;
const SUBJECT_UNIQUE_ID: u8 = 0x82;
const EXTENSIONS: u8 = 0xa3;
const SUBJECT_ALTERNATIVE_NAME: &[u8] = &[0x55, 0x1d, 0x11];

/// One TLV: single-byte (low-number) tags and definite lengths of at most
/// four bytes, each within the remaining input.
fn tlv(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = input.split_first()?;
    if tag & 0x1f == 0x1f {
        return None;
    }
    let (&first, rest) = rest.split_first()?;
    let (length, rest) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let length = rest[..count]
            .iter()
            .fold(0usize, |length, byte| (length << 8) | usize::from(*byte));
        (length, &rest[count..])
    };
    if length > rest.len() {
        return None;
    }
    Some((tag, &rest[..length], &rest[length..]))
}

/// The next TLV when it carries `tag`.
fn expect(input: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (found, content, rest) = tlv(input)?;
    (found == tag).then_some((content, rest))
}

fn read(der: &[u8]) -> Option<CertificateFacts> {
    let (certificate, _) = expect(der, SEQUENCE)?;
    let (tbs, _) = expect(certificate, SEQUENCE)?;
    let mut rest = tbs;
    if let Some((tag, _, after)) = tlv(rest)
        && tag == VERSION
    {
        rest = after;
    }
    let (_serial, after) = expect(rest, INTEGER)?;
    let (_signature, after) = expect(after, SEQUENCE)?;
    let (issuer, after) = expect(after, SEQUENCE)?;
    let (validity, after) = expect(after, SEQUENCE)?;
    let (subject, after) = expect(after, SEQUENCE)?;
    let (_key, mut rest) = expect(after, SEQUENCE)?;
    let mut facts = CertificateFacts {
        subject: name(subject),
        issuer: name(issuer),
        ..CertificateFacts::default()
    };
    if let Some((not_before, after)) = time(validity) {
        facts.not_before = not_before;
        facts.not_after = time(after).and_then(|(not_after, _)| not_after);
    }
    while let Some((tag, content, after)) = tlv(rest) {
        rest = after;
        match tag {
            ISSUER_UNIQUE_ID | SUBJECT_UNIQUE_ID => {}
            EXTENSIONS => {
                alternative_names(content, &mut facts);
                break;
            }
            _ => break,
        }
    }
    Some(facts)
}

/// `notBefore` or `notAfter` and what follows it.
fn time(input: &[u8]) -> Option<(Option<String>, &[u8])> {
    let (tag, content, rest) = tlv(input)?;
    let text = match tag {
        UTC_TIME => utc_time(content),
        GENERALIZED_TIME => generalized_time(content),
        _ => None,
    };
    Some((text, rest))
}

fn digits(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0u32, |value, byte| {
        byte.is_ascii_digit()
            .then(|| value * 10 + u32::from(byte - b'0'))
    })
}

/// RFC 5280 §4.1.2.5.1: `YYMMDDHHMMSSZ`, years 50–99 are 19YY.
fn utc_time(text: &[u8]) -> Option<String> {
    if text.len() != 13 || text[12] != b'Z' {
        return None;
    }
    let year = digits(&text[..2])?;
    let year = if year >= 50 { 1900 + year } else { 2000 + year };
    calendar(year, &text[2..12])
}

/// RFC 5280 §4.1.2.5.2: `YYYYMMDDHHMMSSZ`, no fractional seconds.
fn generalized_time(text: &[u8]) -> Option<String> {
    if text.len() != 15 || text[14] != b'Z' {
        return None;
    }
    calendar(digits(&text[..4])?, &text[4..14])
}

fn calendar(year: u32, rest: &[u8]) -> Option<String> {
    let field = |at: usize| digits(&rest[at..at + 2]);
    let (month, day, hour, minute, second) =
        (field(0)?, field(2)?, field(4)?, field(6)?, field(8)?);
    let valid = (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour <= 23
        && minute <= 59
        && second <= 60;
    valid.then(|| format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"))
}

/// A Name in DER order: RDNs joined by `, `, attributes of one RDN by `+`.
fn name(input: &[u8]) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut rest = input;
    let mut attributes = 0usize;
    while !rest.is_empty() {
        let (set, after) = expect(rest, SET)?;
        rest = after;
        let mut members: Vec<String> = Vec::new();
        let mut inner = set;
        while !inner.is_empty() {
            attributes += 1;
            if attributes > MAX_NAME_ATTRIBUTES {
                parts.push(TRUNCATED.to_owned());
                return Some(bounded(parts.join(", "), MAX_NAME_TEXT_BYTES));
            }
            let (pair, after) = expect(inner, SEQUENCE)?;
            inner = after;
            let (oid, value) = expect(pair, OBJECT_IDENTIFIER)?;
            let (tag, value, _) = tlv(value)?;
            members.push(format!(
                "{}={}",
                attribute_label(oid),
                directory_string(tag, value)
            ));
        }
        if !members.is_empty() {
            parts.push(members.join("+"));
        }
    }
    (!parts.is_empty()).then(|| bounded(parts.join(", "), MAX_NAME_TEXT_BYTES))
}

fn attribute_label(oid: &[u8]) -> String {
    match oid {
        [0x55, 0x04, 0x03] => "CN".into(),
        [0x55, 0x04, 0x05] => "serialNumber".into(),
        [0x55, 0x04, 0x06] => "C".into(),
        [0x55, 0x04, 0x07] => "L".into(),
        [0x55, 0x04, 0x08] => "ST".into(),
        [0x55, 0x04, 0x09] => "street".into(),
        [0x55, 0x04, 0x0a] => "O".into(),
        [0x55, 0x04, 0x0b] => "OU".into(),
        [0x55, 0x04, 0x0c] => "title".into(),
        [0x55, 0x04, 0x11] => "postalCode".into(),
        [0x09, 0x92, 0x26, 0x89, 0x93, 0xf2, 0x2c, 0x64, 0x01, 0x19] => "DC".into(),
        [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x01] => "emailAddress".into(),
        other => dotted(other).unwrap_or_else(|| "?".into()),
    }
}

/// An unknown attribute type in dotted decimal (at most 16 arcs).
fn dotted(oid: &[u8]) -> Option<String> {
    let (&first, rest) = oid.split_first()?;
    if first & 0x80 != 0 {
        return None;
    }
    let top = u64::from(first / 40).min(2);
    let mut arcs = vec![top, u64::from(first) - 40 * top];
    let mut value = 0u64;
    let mut open = false;
    for byte in rest {
        value = value.checked_mul(128)? | u64::from(byte & 0x7f);
        open = byte & 0x80 != 0;
        if !open {
            arcs.push(value);
            value = 0;
            if arcs.len() > 16 {
                return None;
            }
        }
    }
    (!open).then(|| {
        arcs.iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(".")
    })
}

/// DirectoryString and friends: UTF-8, Printable, IA5, Visible, Teletex
/// (read as Latin-1), BMP (UTF-16BE) and Universal (UTF-32BE). Anything else
/// or anything invalid is shown as `#` and hex, never guessed.
fn directory_string(tag: u8, value: &[u8]) -> String {
    let text = match tag {
        0x0c | 0x13 | 0x16 | 0x1a => std::str::from_utf8(value).ok().map(str::to_owned),
        0x14 => Some(value.iter().map(|byte| char::from(*byte)).collect()),
        0x1e if value.len().is_multiple_of(2) => char::decode_utf16(
            value
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair)),
        )
        .collect::<Result<String, _>>()
        .ok(),
        0x1c if value.len().is_multiple_of(4) => value
            .as_chunks::<4>()
            .0
            .iter()
            .map(|quad| char::from_u32(u32::from_be_bytes(*quad)))
            .collect::<Option<String>>(),
        _ => None,
    };
    match text {
        Some(text) => crate::sftp_settings::escape_for_native_display(&text),
        None => {
            let shown = value.len().min(64);
            let mut text = format!("#{}", hex::encode(&value[..shown]));
            if shown < value.len() {
                text.push_str(TRUNCATED);
            }
            text
        }
    }
}

/// The subjectAltName extension's DNS, IP, email and URI names.
fn alternative_names(extensions_field: &[u8], facts: &mut CertificateFacts) {
    let Some((mut extensions, _)) = expect(extensions_field, SEQUENCE) else {
        return;
    };
    for _ in 0..MAX_EXTENSIONS {
        let Some((extension, after)) = expect(extensions, SEQUENCE) else {
            return;
        };
        extensions = after;
        let Some((oid, rest)) = expect(extension, OBJECT_IDENTIFIER) else {
            continue;
        };
        if oid != SUBJECT_ALTERNATIVE_NAME {
            continue;
        }
        let rest = match tlv(rest) {
            Some((BOOLEAN, _, after)) => after,
            _ => rest,
        };
        let Some((value, _)) = expect(rest, OCTET_STRING) else {
            return;
        };
        let Some((mut names, _)) = expect(value, SEQUENCE) else {
            return;
        };
        let mut seen = 0usize;
        while let Some((tag, content, after)) = tlv(names) {
            names = after;
            seen += 1;
            if seen > MAX_ALTERNATIVE_NAME_ENTRIES {
                break;
            }
            let rendered = match tag {
                0x82 => ascii(content).map(|name| format!("DNS:{name}")),
                0x87 => ip_address(content).map(|address| format!("IP:{address}")),
                0x81 => ascii(content).map(|email| format!("email:{email}")),
                0x86 => ascii(content).map(|uri| format!("URI:{uri}")),
                _ => None,
            };
            match rendered {
                Some(text) if facts.alternative_names.len() < MAX_ALTERNATIVE_NAMES => facts
                    .alternative_names
                    .push(bounded(text, MAX_ALTERNATIVE_NAME_BYTES)),
                _ => {
                    facts.unshown_alternative_names =
                        facts.unshown_alternative_names.saturating_add(1);
                }
            }
        }
        // One subjectAltName extension; a second would be malformed.
        return;
    }
}

/// IA5String content: ASCII only, escaped like any other shown text.
fn ascii(bytes: &[u8]) -> Option<String> {
    bytes
        .is_ascii()
        .then(|| crate::sftp_settings::escape_for_native_display(&String::from_utf8_lossy(bytes)))
}

fn ip_address(bytes: &[u8]) -> Option<String> {
    match bytes.len() {
        4 => Some(Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]).to_string()),
        16 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(bytes);
            Some(Ipv6Addr::from(octets).to_string())
        }
        _ => None,
    }
}

/// Cuts at a character boundary and marks the cut, so a value is never
/// silently shortened.
fn bounded(text: String, limit: usize) -> String {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{TRUNCATED}", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::super::test_pki::pki;
    use super::*;

    fn der(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        let length = content.len();
        if length < 0x80 {
            out.push(length as u8);
        } else if length <= 0xff {
            out.extend_from_slice(&[0x81, length as u8]);
        } else {
            out.extend_from_slice(&[0x82, (length >> 8) as u8, length as u8]);
        }
        out.extend_from_slice(content);
        out
    }

    fn sequence(parts: &[&[u8]]) -> Vec<u8> {
        der(SEQUENCE, &parts.concat())
    }

    fn rdn(oid: &[u8], tag: u8, value: &[u8]) -> Vec<u8> {
        der(
            SET,
            &sequence(&[&der(OBJECT_IDENTIFIER, oid), &der(tag, value)]),
        )
    }

    /// A syntactically complete certificate around the given fields; the
    /// signature is not a signature, which this reader never looks at.
    fn certificate(issuer: &[u8], validity: &[u8], subject: &[u8], extensions: &[u8]) -> Vec<u8> {
        let algorithm = sequence(&[&der(OBJECT_IDENTIFIER, &[0x2b, 0x65, 0x70])]);
        let key = sequence(&[&algorithm, &der(0x03, &[0, 1, 2, 3])]);
        let mut tbs_parts: Vec<&[u8]> = Vec::new();
        let version = der(VERSION, &der(INTEGER, &[2]));
        let serial = der(INTEGER, &[7]);
        tbs_parts.extend([
            version.as_slice(),
            &serial,
            &algorithm,
            issuer,
            validity,
            subject,
            &key,
        ]);
        let wrapped = der(EXTENSIONS, extensions);
        if !extensions.is_empty() {
            tbs_parts.push(&wrapped);
        }
        let tbs = sequence(&tbs_parts);
        sequence(&[&tbs, &algorithm, &der(0x03, &[0, 9])])
    }

    fn validity(not_before: &[u8], not_after: &[u8]) -> Vec<u8> {
        sequence(&[
            &der(UTC_TIME, not_before),
            &der(GENERALIZED_TIME, not_after),
        ])
    }

    fn san(names: &[Vec<u8>]) -> Vec<u8> {
        let names: Vec<&[u8]> = names.iter().map(Vec::as_slice).collect();
        let extension = sequence(&[
            &der(OBJECT_IDENTIFIER, SUBJECT_ALTERNATIVE_NAME),
            &der(OCTET_STRING, &sequence(&names)),
        ]);
        sequence(&[&extension])
    }

    #[test]
    fn the_runtime_test_pki_leaf_reads_its_subject_issuer_names_and_validity() {
        let pki = pki();
        let facts = facts(pki.leaf.as_ref());
        assert_eq!(facts.subject.as_deref(), Some("CN=localhost"));
        assert_eq!(facts.issuer.as_deref(), Some("CN=Prisena FTPS test CA"));
        assert_eq!(
            facts.alternative_names,
            ["DNS:localhost", "IP:127.0.0.1", "IP:::1"]
        );
        assert_eq!(facts.unshown_alternative_names, 0);
        assert_eq!(facts.not_before.as_deref(), Some("2020-01-01T00:00:00Z"));
        assert_eq!(facts.not_after.as_deref(), Some("2049-12-31T23:59:59Z"));
        let observed = ObservedCertificate::of(pki.leaf.as_ref());
        assert_eq!(
            observed.sha256,
            super::super::tls::sha256(pki.leaf.as_ref())
        );
        // The CA itself has no alternative names.
        let ca = super::facts(pki.ca.as_ref());
        assert_eq!(ca.subject, ca.issuer);
        assert!(ca.alternative_names.is_empty());
    }

    #[test]
    fn names_render_known_and_unknown_attributes_and_escape_layout_characters() {
        let subject = sequence(&[
            &rdn(&[0x55, 0x04, 0x06], 0x13, b"US"),
            &rdn(
                &[0x55, 0x04, 0x0a],
                0x0c,
                "Ex\u{2028}ample\u{202E}".as_bytes(),
            ),
            &rdn(&[0x2a, 0x03, 0x04], 0x0c, b"x"),
            &rdn(
                &[0x55, 0x04, 0x03],
                0x1e,
                &[0x00, 0x66, 0x00, 0x74, 0x00, 0x70],
            ),
            &rdn(&[0x55, 0x04, 0x0b], 0x05, &[1, 2]),
        ]);
        let issuer = sequence(&[&rdn(&[0x55, 0x04, 0x03], 0x14, &[0x43, 0xe9])]);
        let read = facts(&certificate(
            &issuer,
            &validity(b"491231235959Z", b"20500101000000Z"),
            &subject,
            &[],
        ));
        assert_eq!(
            read.subject.as_deref(),
            Some("C=US, O=Ex\\u{2028}ample\\u{202E}, 1.2.3.4=x, CN=ftp, OU=#0102")
        );
        assert_eq!(read.issuer.as_deref(), Some("CN=Cé"));
        assert_eq!(read.not_before.as_deref(), Some("2049-12-31T23:59:59Z"));
        assert_eq!(read.not_after.as_deref(), Some("2050-01-01T00:00:00Z"));
        assert!(read.alternative_names.is_empty());
    }

    #[test]
    fn alternative_names_are_capped_counted_and_never_silently_dropped() {
        let mut names: Vec<Vec<u8>> = (0..20)
            .map(|index| der(0x82, format!("host{index}.example.test").as_bytes()))
            .collect();
        names.insert(0, der(0xa4, &[0x30, 0x00]));
        names.insert(1, der(0x87, &[192, 0, 2, 1]));
        names.insert(2, der(0x87, &[1, 2, 3]));
        names.insert(3, der(0x82, "bad\u{e9}".as_bytes()));
        names.insert(4, der(0x82, b"line\nbreak.test"));
        let empty = sequence(&[]);
        let read = facts(&certificate(
            &empty,
            &validity(b"260101000000Z", b"20270101000000Z"),
            &empty,
            &san(&names),
        ));
        assert_eq!(read.subject, None, "an empty name is absent, not empty");
        assert_eq!(read.alternative_names.len(), MAX_ALTERNATIVE_NAMES);
        assert_eq!(read.alternative_names[0], "IP:192.0.2.1");
        assert_eq!(read.alternative_names[1], "DNS:line\\u{000A}break.test");
        // Directory name, 3-byte address, non-ASCII DNS name, and 20 + 2 - 16.
        assert_eq!(read.unshown_alternative_names, 3 + 6);
    }

    #[test]
    fn malformed_oversized_or_unusual_input_yields_absent_facts_without_panicking() {
        assert_eq!(facts(&[]), CertificateFacts::default());
        assert_eq!(
            facts(&[0x30, 0x84, 0xff, 0xff, 0xff, 0xff]),
            CertificateFacts::default()
        );
        assert_eq!(
            facts(&[0x30, 0x80, 0x00, 0x00]),
            CertificateFacts::default()
        );
        assert_eq!(facts(&[0x3f, 0x01, 0x00]), CertificateFacts::default());
        assert_eq!(
            facts(&[0x30; MAX_CERTIFICATE_DER_BYTES + 1]),
            CertificateFacts::default()
        );
        let leaf = pki().leaf;
        let original = leaf.as_ref().to_vec();
        for cut in 0..original.len() {
            let _ = facts(&original[..cut]);
        }
        for (index, byte) in original.iter().enumerate() {
            let mut flipped = original.clone();
            flipped[index] = !byte;
            let _ = facts(&flipped);
        }
        // Times with offsets, fractions or impossible fields are absent.
        for bad in [
            &b"2601010000Z"[..],
            b"261301000000Z",
            b"260101000000+0100",
            b"260132000000Z",
        ] {
            assert_eq!(utc_time(bad), None, "{bad:?}");
        }
        assert_eq!(generalized_time(b"20260101000000.5Z"), None);
        assert_eq!(
            utc_time(b"500101000000Z").as_deref(),
            Some("1950-01-01T00:00:00Z")
        );
        // A huge name is cut and marked, at a character boundary.
        let long = "é".repeat(MAX_NAME_TEXT_BYTES);
        let subject = sequence(&[&rdn(&[0x55, 0x04, 0x03], 0x0c, long.as_bytes())]);
        let read = facts(&certificate(
            &subject,
            &validity(b"260101000000Z", b"20270101000000Z"),
            &subject,
            &[],
        ));
        let shown = read.subject.unwrap();
        assert!(shown.ends_with(TRUNCATED));
        assert!(shown.len() <= MAX_NAME_TEXT_BYTES + TRUNCATED.len());
        assert_eq!(dotted(&[0x2a, 0x86, 0x48]).as_deref(), Some("1.2.840"));
        assert_eq!(dotted(&[0x2a, 0x86]), None, "an unfinished arc");
        assert_eq!(dotted(&[0x2a, 0x80]), None, "an unfinished zero arc");
    }

    /// review_ (WP11b review, finding: DN rendering): attribute values are
    /// joined with `, ` and `+` and `=` without escaping (RFC 4514 escapes
    /// `,`, `+`, `"`, `\`, `<`, `>`, `;`), so one CN value renders exactly
    /// like a name with more relative distinguished names.
    #[test]
    fn review_an_attribute_value_cannot_pass_for_more_relative_distinguished_names() {
        let validity = validity(b"260101000000Z", b"20270101000000Z");
        let one = sequence(&[&rdn(
            &[0x55, 0x04, 0x03],
            0x0c,
            b"ftp.example.com, O=Example Bank, C=US",
        )]);
        let three = sequence(&[
            &rdn(&[0x55, 0x04, 0x03], 0x0c, b"ftp.example.com"),
            &rdn(&[0x55, 0x04, 0x0a], 0x0c, b"Example Bank"),
            &rdn(&[0x55, 0x04, 0x06], 0x13, b"US"),
        ]);
        let one = facts(&certificate(&one, &validity, &one, &[])).subject;
        let three = facts(&certificate(&three, &validity, &three, &[])).subject;
        eprintln!("review: one attribute renders {one:?}; three RDNs render {three:?}");
        assert_ne!(
            one, three,
            "a single CN value is indistinguishable from a three-RDN subject"
        );
    }

    /// review_ (WP11b review, finding: invisible/combining characters): the
    /// shared native-display rule escapes Cc, Zl, Zp and a Cf table, but not
    /// invisible or combining characters of other categories. Server-chosen
    /// certificate text keeps them raw in the observation, the trust record
    /// and the native sheet (it also passes `FtpsCertificateFactsV1`
    /// admission, which uses the same rule).
    #[test]
    fn review_invisible_and_combining_characters_are_escaped_for_native_display() {
        let validity = validity(b"260101000000Z", b"20270101000000Z");
        let mut unescaped = Vec::new();
        for (label, character) in [
            (
                "U+034F COMBINING GRAPHEME JOINER (Mn, zero width)",
                '\u{034F}',
            ),
            ("U+FE0F VARIATION SELECTOR-16 (Mn, zero width)", '\u{FE0F}'),
            (
                "U+E0100 VARIATION SELECTOR-17 (Mn, zero width)",
                '\u{E0100}',
            ),
            ("U+0336 COMBINING LONG STROKE OVERLAY (Mn)", '\u{0336}'),
            ("U+115F HANGUL CHOSEONG FILLER (Lo, blank)", '\u{115F}'),
            ("U+3164 HANGUL FILLER (Lo, blank)", '\u{3164}'),
            ("U+2800 BRAILLE PATTERN BLANK (So, blank)", '\u{2800}'),
        ] {
            let value = format!("ftp.example.com{character}");
            let subject = sequence(&[&rdn(&[0x55, 0x04, 0x03], 0x0c, value.as_bytes())]);
            let read = facts(&certificate(&subject, &validity, &subject, &[]));
            let shown = read.subject.unwrap_or_default();
            if shown.contains(character) {
                unescaped.push(label);
            }
        }
        eprintln!("review: raw in a rendered subject: {unescaped:#?}");
        assert!(
            unescaped.is_empty(),
            "invisible or combining characters reach the native sheet unescaped: {unescaped:?}"
        );
    }

    /// review_ (WP11b review, finding: server text forges fact rows): a
    /// certificate subject may carry a long run of plain spaces and U+00A0
    /// NO-BREAK SPACEs. Neither is refused or escaped by the reader or by the
    /// trust record's admission, so the subject reaches the native sheet as
    /// is; in its wrapping 11 pt monospaced text view the spaces hang at the
    /// end of the Subject row and the rest lays out as a complete two-row
    /// "Fingerprint    SHA-256 …" block (target/wp11b-review/wrap_probe.log
    /// shows AppKit's own layout of exactly this text).
    #[test]
    fn review_a_subject_cannot_carry_a_fake_fingerprint_block_into_the_trust_record() {
        let half = |byte: &str| vec![byte; 16].join(":");
        let forged = format!(
            "ftp.example.com{}Fingerprint    SHA-256 {} {}{}",
            " ".repeat(120),
            half("11"),
            "\u{00A0}".repeat(23),
            half("11"),
        );
        let validity = validity(b"260101000000Z", b"20270101000000Z");
        let subject = sequence(&[&rdn(&[0x55, 0x04, 0x03], 0x0c, forged.as_bytes())]);
        let read = facts(&certificate(&subject, &validity, &subject, &[]));
        let stored = crate::ftps_settings::FtpsCertificateFactsV1::from_observed(&read);
        let kept = stored.subject().unwrap_or_default().to_owned();
        eprintln!(
            "review: stored subject ({} bytes) keeps the space run: {}, keeps U+00A0: {}",
            kept.len(),
            kept.contains(&" ".repeat(120)),
            kept.contains('\u{00A0}')
        );
        assert!(
            !kept.contains(&" ".repeat(16)) && !kept.contains('\u{00A0}'),
            "the trust record keeps a subject laid out as a forged fingerprint block: {kept:?}"
        );
    }
}
