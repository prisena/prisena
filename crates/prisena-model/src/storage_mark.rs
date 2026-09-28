//! Storage source identities as Semantic Mark IDs (ADR-0098, ADR-0104).
//!
//! ADR-0098 puts classification on the Adapter's side of the bridge: "Format
//! Adapters classify typed native facts into Semantic Mark IDs before
//! presentation". A Value Encoding and a Compression Codec are closed
//! vocabularies — the Parquet `Encoding` enum and its `CompressionCodec`, plus
//! ORC's `DIRECT` — so an Adapter classifies the exact source token and
//! publishes the mark beside the untouched label, as the Inspection
//! Document's marked text values do. A Data Type family names its own mark
//! ([`crate::DataTypeFamily::mark_id`]).
//!
//! These tables state `design/icon-system/bindings/storage.json` on this side
//! of the bridge, and the tests hold the two equal row for row. Several tokens
//! share a drawing (ADR-0104 collapses fourteen codecs to five families), but
//! a token is never rewritten: the label beside the mark keeps it. A token the
//! vocabulary does not name lands on its sub-namespace's `other`, a real mark
//! with a real drawing, never a guess.

/// The Semantic Mark ID of one Value Encoding token, such as `RLE_DICTIONARY`;
/// a token the vocabulary does not name draws `storage.value-encoding.other`.
pub fn value_encoding_mark(token: &str) -> &'static str {
    match token {
        "BIT_PACKED" => "storage.value-encoding.bit-packed",
        "BYTE_STREAM_SPLIT" => "storage.value-encoding.byte-stream-split",
        "DELTA_BINARY_PACKED" | "DELTA_BYTE_ARRAY" | "DELTA_LENGTH_BYTE_ARRAY" => {
            "storage.value-encoding.delta"
        }
        "DIRECT" => "storage.value-encoding.direct",
        "PLAIN" => "storage.value-encoding.plain",
        "PLAIN_DICTIONARY" | "RLE_DICTIONARY" => "storage.value-encoding.dictionary",
        "RLE" => "storage.value-encoding.rle",
        _ => "storage.value-encoding.other",
    }
}

/// The Semantic Mark ID of one Compression Codec token, such as `ZSTD`, with
/// both `UNCOMPRESSED` and `NONE`; a token the vocabulary does not name draws
/// `storage.compression-codec.other`.
///
/// The token is the codec's name alone: a label that also states a level,
/// such as Parquet's `ZSTD(ZstdLevel(1))`, is classified by the name before
/// its parameters ([`codec_token`]).
pub fn compression_codec_mark(token: &str) -> &'static str {
    match token {
        "BROTLI" | "DEFLATE" | "GZIP" | "XZ" | "ZLIB" | "ZSTD" => {
            "storage.compression-codec.lz-entropy"
        }
        "BZIP2" => "storage.compression-codec.block-sort",
        "LZ4" | "LZ4_RAW" | "LZO" | "SNAPPY" => "storage.compression-codec.lz77",
        "NONE" | "UNCOMPRESSED" => "storage.compression-codec.uncompressed",
        _ => "storage.compression-codec.other",
    }
}

/// The codec name of a codec label that may state its parameters after it:
/// `ZSTD(ZstdLevel(1))` is the `ZSTD` codec, `SNAPPY` is itself.
pub fn codec_token(label: &str) -> &str {
    label.split('(').next().unwrap_or(label).trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bindings(namespace: &str) -> Vec<(String, String)> {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../design/icon-system/bindings/storage.json"
        ))
        .expect("the storage bindings are tracked beside this crate");
        let value: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
        value["bindings"]
            .as_array()
            .expect("bindings array")
            .iter()
            .filter(|binding| binding["namespace"] == namespace)
            .map(|binding| {
                (
                    binding["sourceIdentity"]
                        .as_str()
                        .expect("identity")
                        .to_owned(),
                    binding["mark"].as_str().expect("mark").to_owned(),
                )
            })
            .collect()
    }

    /// Every identity the registry binds classifies to the mark it binds,
    /// including the registry's own `other` row, so neither side can rebind a
    /// token without the other noticing.
    #[test]
    fn value_encodings_match_the_registry_bindings() {
        let bound = bindings("value-encoding");
        assert_eq!(bound.len(), 11);
        for (identity, mark) in bound {
            assert_eq!(value_encoding_mark(&identity), mark, "{identity}");
        }
        assert_eq!(
            value_encoding_mark("SOMETHING_NEW"),
            "storage.value-encoding.other"
        );
    }

    #[test]
    fn compression_codecs_match_the_registry_bindings() {
        let bound = bindings("compression-codec");
        assert_eq!(bound.len(), 14);
        for (identity, mark) in bound {
            assert_eq!(compression_codec_mark(&identity), mark, "{identity}");
        }
        assert_eq!(
            compression_codec_mark("zstd"),
            "storage.compression-codec.other",
            "a token is matched exactly, never normalised"
        );
    }

    #[test]
    fn a_codec_label_is_classified_by_its_name_before_its_parameters() {
        assert_eq!(codec_token("ZSTD(ZstdLevel(1))"), "ZSTD");
        assert_eq!(codec_token("GZIP(GzipLevel(6))"), "GZIP");
        assert_eq!(codec_token("SNAPPY"), "SNAPPY");
        assert_eq!(
            compression_codec_mark(codec_token("BROTLI(BrotliLevel(1))")),
            "storage.compression-codec.lz-entropy"
        );
    }
}
