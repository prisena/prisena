//! Complete bounded metadata-member scan without an Arrow materializer.
//!
//! Neutral OCF capture owns framing/sync/schema admission. This module then
//! consumes every stored block and every field of the admitted binary-record
//! family. Callbacks borrow ephemeral decoded values and cannot retain aliases.
//! Their owned domain copies, framing and this scratch require the caller's
//! original prior working payment; this protocol is not a native source token.

use crate::avro::{self, AvroError, AvroSchema, Datum, DecodeBudget};
use prisena_ocf::{OcfInspection, OcfOpenBudget};
use std::io::Cursor;

pub const MAX_SOURCE_BYTES: usize = 1024 * 1024;
pub const MAX_DECODED_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_BLOCKS: usize = 256;

#[derive(Debug)]
pub enum MetadataError<E> {
    Interrupted(E),
    Callback(E),
    Framing,
    Records(AvroError<E>),
    Limit(&'static str),
    UnsupportedCodec,
    #[cfg(feature = "metadata-zstd")]
    Zstd(crate::zstd::ZstdError<E>),
    Allocation,
}

impl<E: std::fmt::Display> std::fmt::Display for MetadataError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Interrupted(error) => write!(f, "Paimon metadata interrupted: {error}"),
            Self::Callback(error) => error.fmt(f),
            Self::Records(error) => error.fmt(f),
            #[cfg(feature = "metadata-zstd")]
            Self::Zstd(error) => error.fmt(f),
            Self::Framing => f.write_str("Invalid bounded Paimon OCF framing or record count"),
            Self::Limit(axis) => write!(f, "Paimon metadata exceeds {axis}"),
            Self::UnsupportedCodec => {
                f.write_str("Paimon metadata requires an admitted null or Zstandard codec")
            }
            Self::Allocation => f.write_str("Cannot reserve Paimon metadata scratch"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for MetadataError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(error) | Self::Callback(error) => Some(error),
            Self::Records(error) => Some(error),
            #[cfg(feature = "metadata-zstd")]
            Self::Zstd(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct MetadataObservation {
    pub framing: OcfInspection,
    pub decoded_bytes: usize,
    pub decoded_records: usize,
}

fn budget() -> OcfOpenBudget {
    OcfOpenBudget {
        max_source_bytes: MAX_SOURCE_BYTES as u64,
        max_header_bytes: avro::MAX_SCHEMA_BYTES,
        max_retained_bytes: 8 * 1024 * 1024,
        max_metadata_entries: 64,
        max_schema_nodes: avro::MAX_SCHEMA_NODES,
        max_schema_depth: avro::MAX_DEPTH,
        max_string_bytes: avro::MAX_SCHEMA_BYTES,
        max_blocks: MAX_BLOCKS,
        max_stored_block_bytes: avro::MAX_BLOCK_BYTES as u64,
        max_records_per_block: avro::MAX_RECORDS as u64,
        max_total_records: avro::MAX_RECORDS as u64,
    }
}

/// The header callback runs exactly once, even for an empty member. Domain
/// readers must check their exact manifest/list/index schema there.
/// No prefix/column projection or early-success result is supported.
pub fn visit_records<E>(
    bytes: &[u8],
    mut checkpoint: impl FnMut() -> Result<(), E>,
    mut header: impl FnMut(&AvroSchema) -> Result<(), E>,
    mut visitor: impl FnMut(&AvroSchema, &Datum<'_>) -> Result<(), E>,
) -> Result<MetadataObservation, MetadataError<E>> {
    checkpoint().map_err(MetadataError::Interrupted)?;
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(MetadataError::Limit("metadata source bytes"));
    }
    let mut first = None;
    let captured = prisena_ocf::inspect(
        &mut Cursor::new(bytes),
        bytes.len() as u64,
        &budget(),
        &mut || {
            if first.is_some() {
                return Err("Paimon metadata interrupted".into());
            }
            checkpoint().map_err(|error| {
                first = Some(error);
                "Paimon metadata interrupted".into()
            })
        },
    );
    if let Some(error) = first {
        return Err(MetadataError::Interrupted(error));
    }
    let framing = captured.map_err(|_| MetadataError::Framing)?;
    match framing.compression.as_str() {
        "null" => (),
        #[cfg(feature = "metadata-zstd")]
        "zstandard" => (),
        _ => return Err(MetadataError::UnsupportedCodec),
    }
    let schema = avro::parse_schema(framing.writer_schema.as_bytes(), &mut checkpoint)
        .map_err(MetadataError::Records)?;
    header(&schema).map_err(MetadataError::Callback)?;

    // A codec is admitted per member, independent of features another plugin
    // unifies. The static decoder has no allocation of its own. These exact
    // scratch buffers remain with the current scan, never with a visitor alias.
    #[cfg(feature = "metadata-zstd")]
    let (mut output, mut workspace) = if framing.compression == "zstandard" {
        let bytes = crate::zstd::workspace_bytes()
            .map_err(|error| MetadataError::Zstd(crate::zstd::ZstdError::Invalid(error)))?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(avro::MAX_BLOCK_BYTES)
            .map_err(|_| MetadataError::Allocation)?;
        output.resize(avro::MAX_BLOCK_BYTES, 0_u8);
        let mut workspace = Vec::new();
        workspace
            .try_reserve_exact(bytes.div_ceil(8))
            .map_err(|_| MetadataError::Allocation)?;
        workspace.resize(bytes.div_ceil(8), 0_u64);
        (output, workspace)
    } else {
        (Vec::new(), Vec::new())
    };
    let mut decoded_bytes = 0_usize;
    let mut decoded_records = 0_usize;
    let mut records_budget = DecodeBudget::default();
    for block in &framing.blocks {
        checkpoint().map_err(MetadataError::Interrupted)?;
        let start = usize::try_from(block.payload_offset).map_err(|_| MetadataError::Framing)?;
        let length = usize::try_from(block.stored_bytes).map_err(|_| MetadataError::Framing)?;
        let stored = start
            .checked_add(length)
            .and_then(|end| bytes.get(start..end))
            .ok_or(MetadataError::Framing)?;
        let payload = match framing.compression.as_str() {
            "null" => stored,
            #[cfg(feature = "metadata-zstd")]
            "zstandard" => {
                let count =
                    crate::zstd::decode(stored, &mut output, &mut workspace, &mut checkpoint)
                        .map_err(MetadataError::Zstd)?;
                &output[..count]
            }
            _ => return Err(MetadataError::UnsupportedCodec),
        };
        decoded_bytes = decoded_bytes
            .checked_add(payload.len())
            .ok_or(MetadataError::Limit("decoded metadata bytes"))?;
        if decoded_bytes > MAX_DECODED_BYTES {
            return Err(MetadataError::Limit("decoded metadata bytes"));
        }
        let count = usize::try_from(block.record_count).map_err(|_| MetadataError::Framing)?;
        let records = avro::decode_block_with_budget(
            &schema,
            payload,
            count,
            &mut records_budget,
            &mut checkpoint,
        )
        .map_err(MetadataError::Records)?;
        for record in &records {
            checkpoint().map_err(MetadataError::Interrupted)?;
            visitor(&schema, record).map_err(MetadataError::Callback)?;
        }
        decoded_records += records.len();
    }
    if decoded_records as u64 != framing.total_rows {
        return Err(MetadataError::Framing);
    }
    checkpoint().map_err(MetadataError::Interrupted)?;
    Ok(MetadataObservation {
        framing,
        decoded_bytes,
        decoded_records,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(n: i64, out: &mut Vec<u8>) {
        let mut encoded = ((n as u64) << 1) ^ ((n >> 63) as u64);
        while encoded > 127 {
            out.push((encoded as u8 & 127) | 128);
            encoded >>= 7;
        }
        out.push(encoded as u8);
    }
    fn binary(bytes: &[u8], out: &mut Vec<u8>) {
        long(bytes.len() as i64, out);
        out.extend_from_slice(bytes);
    }
    fn ocf(payload: Option<&[u8]>) -> Vec<u8> {
        ocf_codec(payload, b"null")
    }
    fn ocf_codec(payload: Option<&[u8]>, codec: &[u8]) -> Vec<u8> {
        let mut out = b"Obj\x01".to_vec();
        long(2, &mut out);
        binary(b"avro.schema", &mut out);
        binary(
            br#"{"type":"record","name":"record","fields":[{"name":"_VERSION","type":"int"}]}"#,
            &mut out,
        );
        binary(b"avro.codec", &mut out);
        binary(codec, &mut out);
        long(0, &mut out);
        out.extend_from_slice(&[3; 16]);
        if let Some(payload) = payload {
            long(1, &mut out);
            binary(payload, &mut out);
            out.extend_from_slice(&[3; 16]);
        }
        out
    }

    #[test]
    fn complete_scan_observes_every_datum_and_header_even_for_empty_members() {
        for payload in [None, Some(&[4][..])] {
            let mut headers = 0;
            let mut rows = 0;
            let result = visit_records(
                &ocf(payload),
                || Ok::<_, ()>(()),
                |_| {
                    headers += 1;
                    Ok(())
                },
                |schema, datum| {
                    assert!(matches!(
                        schema.root().field(datum, "_VERSION"),
                        Some((_, Datum::Int(2)))
                    ));
                    rows += 1;
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(headers, 1);
            assert_eq!(rows, usize::from(payload.is_some()));
            assert_eq!(rows, result.decoded_records);
        }
    }

    #[test]
    fn malformed_payload_bad_sync_and_callback_failures_do_not_publish_success() {
        assert!(matches!(
            visit_records(
                &ocf(Some(&[4, 0])),
                || Ok::<_, ()>(()),
                |_| Ok(()),
                |_, _| Ok(())
            ),
            Err(MetadataError::Records(_))
        ));
        let mut bad = ocf(Some(&[4]));
        *bad.last_mut().unwrap() = 9;
        assert!(matches!(
            visit_records(&bad, || Ok::<_, ()>(()), |_| Ok(()), |_, _| Ok(())),
            Err(MetadataError::Framing)
        ));
        assert!(matches!(
            visit_records(&ocf(None), || Ok(()), |_| Err(7), |_, _| Ok(())),
            Err(MetadataError::Callback(7))
        ));
        assert!(matches!(
            visit_records(&ocf(Some(&[4])), || Ok(()), |_| Ok(()), |_, _| Err(11)),
            Err(MetadataError::Callback(11))
        ));
        assert!(matches!(
            visit_records(&ocf(None), || Err(13), |_| Ok(()), |_, _| Ok(())),
            Err(MetadataError::Interrupted(13))
        ));
    }

    #[test]
    fn unsupported_codecs_refuse_even_when_no_block_exists() {
        for codec in [b"deflate".as_slice(), b"snappy", b"bzip2", b"xz"] {
            assert!(matches!(
                visit_records(
                    &ocf_codec(None, codec),
                    || Ok::<_, ()>(()),
                    |_| panic!("unsupported codec reached schema callback"),
                    |_, _| panic!("unsupported codec reached visitor")
                ),
                Err(MetadataError::UnsupportedCodec)
            ));
        }
        #[cfg(not(feature = "metadata-zstd"))]
        assert!(matches!(
            visit_records(
                &ocf_codec(None, b"zstandard"),
                || Ok::<_, ()>(()),
                |_| panic!("unselected codec reached schema callback"),
                |_, _| panic!("unselected codec reached visitor")
            ),
            Err(MetadataError::UnsupportedCodec)
        ));
    }
}
