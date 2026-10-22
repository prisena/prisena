# Parquet 59.3 footer schema coverage audit

2026-10-22. Read-only source audit for P3b-1; no Cargo, decoder admission, source authority, or application integration is established by this document. This is the published **parquet 59.3.0** reader closure, not a transcription of the older polars format schema.

Locked package: crates.io `parquet 59.3.0`, Cargo.lock checksum `ff322f54b1a0f9288e614ed1f2d329b380af5476420db19f46ffb865e1163d73`.

## Conclusions

- Footer author's enumerated structure inventory matches this independently traced reader closure; no omitted known field/structure was found. This audit is a canonical reference for later field-by-field comparison once the table is written.
- Actual readers dispatch known non-boolean fields by **field ID**, generally without comparing the outer field tag to the expected tag. A generic skip based only on the advertised tag is insufficient for a known field: it could consume/count bytes differently from the later materializer. Enforce the complete known-field tag mapping recursively and the expected list-element type before allowing typed decode.
- Keep unknown-field generic parsing in an opaque schema context. A field ID inside an unknown extension struct is not a field of whichever known parent surrounded the extension.
- Main closure contains 26 named structure/union shapes (TimeType is an alias), plus the shared Empty shape; the separate FileCryptoMetaData envelope is listed for completeness. Footer field counts and list ceilings must count repeated occurrences, not only the last materialized value.
- This map does not prove schema expansion, allocation accounting, bounds over user semantic types, exact output layout, or future materializer handoff. In particular, flattened SchemaElement child counts need separate schema-tree depth/shape admission before recursive semantic construction.

## Wire notation

Compact field tags: Stop=0; Bool=true1/false2; Byte=3; I16=4; I32=5; I64=6; Double=7; Binary=8; List=9; Set=10; Map=11; Struct=12; Uuid=13. Enum values are I32 except explicit Byte fields. All listed lists require tag9 plus the shown element tag. A Binary string uses tag8 and known text must be UTF-8; statistics/key bytes are arbitrary Binary. Bool field values are carried in tags1/2, with no extra payload byte.

No known footer field here is Set, Map, Uuid, List<Bool>, or List<Byte>. Published generic skip does recognize Uuid13 and skips16 bytes. LogicalType.Uuid14 is instead an **empty Struct marker**, not wire13.

## Complete field map

### FileMetaData

Source: `parquet-59.3.0/src/file/metadata/thrift/mod.rs:745`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `version` | I32 |
| 2 | `schema` | List<Struct SchemaElement> |
| 3 | `num_rows` | I64 |
| 4 | `row_groups` | List<Struct RowGroup> |
| 5 | `key_value_metadata` | List<Struct KeyValue> |
| 6 | `created_by` | Binary (UTF-8) |
| 7 | `column_orders` | List<Struct ColumnOrder> |
| 8 | `encryption_algorithm` | Struct EncryptionAlgorithm [encryption feature] |
| 9 | `footer_signing_key_metadata` | Binary [encryption feature] |

### SchemaElement

Source: `parquet-59.3.0/src/file/metadata/thrift/mod.rs:64`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `type` | I32 enum Type |
| 2 | `type_length` | I32 |
| 3 | `repetition_type` | I32 enum Repetition |
| 4 | `name` | Binary (UTF-8) |
| 5 | `num_children` | I32 |
| 6 | `converted_type` | I32 enum ConvertedType |
| 7 | `scale` | I32 |
| 8 | `precision` | I32 |
| 9 | `field_id` | I32 |
| 10 | `logical_type` | Struct LogicalType |

### RowGroup

Source: `parquet-59.3.0/src/file/metadata/thrift/mod.rs:628`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `columns` | List<Struct ColumnChunk> |
| 2 | `total_byte_size` | I64 |
| 3 | `num_rows` | I64 |
| 4 | `sorting_columns` | List<Struct SortingColumn> |
| 5 | `file_offset` | I64 |
| 6 | `total_compressed_size` | I64 [IDL; actually generic-skipped] |
| 7 | `ordinal` | I16 |

### ColumnChunk

Source: `parquet-59.3.0/src/file/metadata/thrift/mod.rs:540`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `file_path` | Binary (UTF-8) |
| 2 | `file_offset` | I64 |
| 3 | `meta_data` | Struct ColumnMetaData |
| 4 | `offset_index_offset` | I64 |
| 5 | `offset_index_length` | I32 |
| 6 | `column_index_offset` | I64 |
| 7 | `column_index_length` | I32 |
| 8 | `crypto_metadata` | Struct ColumnCryptoMetaData [encryption feature] |
| 9 | `encrypted_column_metadata` | Binary [encryption feature] |

### ColumnMetaData

Source: `parquet-59.3.0/src/file/metadata/thrift/mod.rs:409`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `type` | I32 enum Type |
| 2 | `encodings` | List<I32 enum Encoding> |
| 3 | `path_in_schema` | List<Binary (UTF-8)> [IDL; actually generic-skipped] |
| 4 | `codec` | I32 enum CompressionCodec |
| 5 | `num_values` | I64 |
| 6 | `total_uncompressed_size` | I64 |
| 7 | `total_compressed_size` | I64 |
| 8 | `key_value_metadata` | List<Struct KeyValue> [IDL; actually generic-skipped] |
| 9 | `data_page_offset` | I64 |
| 10 | `index_page_offset` | I64 |
| 11 | `dictionary_page_offset` | I64 |
| 12 | `statistics` | Struct Statistics [may be skipped by options] |
| 13 | `encoding_stats` | List<Struct PageEncodingStats> [may be skipped or converted to mask] |
| 14 | `bloom_filter_offset` | I64 |
| 15 | `bloom_filter_length` | I32 |
| 16 | `size_statistics` | Struct SizeStatistics [may be skipped by options] |
| 17 | `geospatial_statistics` | Struct GeospatialStatistics |

### Statistics

Source: `parquet-59.3.0/src/file/metadata/thrift/mod.rs:107`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `max` | Binary |
| 2 | `min` | Binary |
| 3 | `null_count` | I64 |
| 4 | `distinct_count` | I64 |
| 5 | `max_value` | Binary |
| 6 | `min_value` | Binary |
| 7 | `is_max_value_exact` | Bool |
| 8 | `is_min_value_exact` | Bool |

### SizeStatistics

Source: `parquet-59.3.0/src/file/metadata/thrift/mod.rs:140`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `unencoded_byte_array_data_bytes` | I64 |
| 2 | `repetition_level_histogram` | List<I64> |
| 3 | `definition_level_histogram` | List<I64> |

### GeospatialStatistics

Source: `parquet-59.3.0/src/file/metadata/thrift/mod.rs:133`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `bbox` | Struct BoundingBox |
| 2 | `geospatial_types` | List<I32> |

### BoundingBox

Source: `parquet-59.3.0/src/file/metadata/thrift/mod.rs:120`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `xmin` | Double |
| 2 | `xmax` | Double |
| 3 | `ymin` | Double |
| 4 | `ymax` | Double |
| 5 | `zmin` | Double |
| 6 | `zmax` | Double |
| 7 | `mmin` | Double |
| 8 | `mmax` | Double |

### KeyValue

Source: `parquet-59.3.0/src/file/metadata/mod.rs:440`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `key` | Binary (UTF-8) |
| 2 | `value` | Binary (UTF-8) |

### PageEncodingStats

Source: `parquet-59.3.0/src/file/metadata/mod.rs:461`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `page_type` | I32 enum PageType |
| 2 | `encoding` | I32 enum Encoding |
| 3 | `count` | I32 |

### SortingColumn

Source: `parquet-59.3.0/src/file/metadata/mod.rs:607`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `column_idx` | I32 |
| 2 | `descending` | Bool |
| 3 | `nulls_first` | Bool |

### ColumnOrder

Source: `parquet-59.3.0/src/basic.rs:1132`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `TYPE_DEFINED_ORDER` | Struct Empty |

### LogicalType

Source: `parquet-59.3.0/src/basic.rs:253`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `String` | Struct Empty |
| 2 | `Map` | Struct Empty |
| 3 | `List` | Struct Empty |
| 4 | `Enum` | Struct Empty |
| 5 | `Decimal` | Struct DecimalType |
| 6 | `Date` | Struct Empty |
| 7 | `Time` | Struct TimeType (= TimestampType) |
| 8 | `Timestamp` | Struct TimestampType |
| 10 | `Integer` | Struct IntType |
| 11 | `Unknown` | Struct Empty |
| 12 | `Json` | Struct Empty |
| 13 | `Bson` | Struct Empty |
| 14 | `Uuid` | Struct Empty |
| 15 | `Float16` | Struct Empty |
| 16 | `Variant` | Struct VariantType |
| 17 | `Geometry` | Struct GeometryType |
| 18 | `Geography` | Struct GeographyType |

### DecimalType

Source: `parquet-59.3.0/src/basic.rs:189`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `scale` | I32 |
| 2 | `precision` | I32 |

### TimestampType / TimeType

Source: `parquet-59.3.0/src/basic.rs:198`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `is_adjusted_to_u_t_c` | Bool |
| 2 | `unit` | Struct TimeUnit |

### TimeUnit

Source: `parquet-59.3.0/src/basic.rs:175`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `MILLIS` | Struct Empty |
| 2 | `MICROS` | Struct Empty |
| 3 | `NANOS` | Struct Empty |

### IntType

Source: `parquet-59.3.0/src/basic.rs:210`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `bit_width` | Byte (i8) |
| 2 | `is_signed` | Bool |

### VariantType

Source: `parquet-59.3.0/src/basic.rs:219`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `specification_version` | Byte (i8) |

### GeometryType

Source: `parquet-59.3.0/src/basic.rs:227`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `crs` | Binary (UTF-8) |

### GeographyType

Source: `parquet-59.3.0/src/basic.rs:235`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `crs` | Binary (UTF-8) |
| 2 | `algorithm` | I32 enum EdgeInterpolationAlgorithm |

### EncryptionAlgorithm

Source: `parquet-59.3.0/src/file/metadata/thrift/encryption.rs:83`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `AES_GCM_V1` | Struct AesGcmV1 |
| 2 | `AES_GCM_CTR_V1` | Struct AesGcmCtrV1 |

### AesGcmV1

Source: `parquet-59.3.0/src/file/metadata/thrift/encryption.rs:39`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `aad_prefix` | Binary |
| 2 | `aad_file_unique` | Binary |
| 3 | `supply_aad_prefix` | Bool |

### AesGcmCtrV1

Source: `parquet-59.3.0/src/file/metadata/thrift/encryption.rs:61`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `aad_prefix` | Binary |
| 2 | `aad_file_unique` | Binary |
| 3 | `supply_aad_prefix` | Bool |

### ColumnCryptoMetaData

Source: `parquet-59.3.0/src/file/column_crypto_metadata.rs:50`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `ENCRYPTION_WITH_FOOTER_KEY` | Struct Empty |
| 2 | `ENCRYPTION_WITH_COLUMN_KEY` | Struct EncryptionWithColumnKey |

### EncryptionWithColumnKey

Source: `parquet-59.3.0/src/file/column_crypto_metadata.rs:33`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `path_in_schema` | List<Binary (UTF-8)> |
| 2 | `key_metadata` | Binary |

### FileCryptoMetaData (separate encrypted footer envelope)

Source: `parquet-59.3.0/src/file/metadata/thrift/encryption.rs:99`.

| Field ID | Name | Required expected wire / nested shape |
| --- | --- | --- |
| 1 | `encryption_algorithm` | Struct EncryptionAlgorithm |
| 2 | `key_metadata` | Binary |

### Empty markers

Empty has no fields: a single Stop byte terminates it. The published known-marker path calls `skip_empty_struct` and refuses a non-Stop byte. This applies to ColumnOrder1; LogicalType1,2,3,4,6,11,12,13,14,15; TimeUnit1,2,3; ColumnCryptoMetaData1.

## Decoder evidence and caveats

| Source | Evidence |
| --- | --- |
| `parquet-59.3.0/src/parquet_thrift.rs:146` | Exact compact field-tag enum, including Uuid13. |
| `parquet-59.3.0/src/parquet_thrift.rs:207` | List element tags; Boolean element1 and2 are both accepted. |
| `parquet-59.3.0/src/parquet_thrift.rs:259` | `bool_val` validates known Bool field tags. |
| `parquet-59.3.0/src/parquet_thrift.rs:326` | List header and count decode. Extended count above i32::MAX is rejected. Header0 is special-cased to size0/Byte; the known-list validation below still rejects that element type for these fields. |
| `parquet-59.3.0/src/parquet_thrift.rs:482` | Empty marker requires an immediate Stop. |
| `parquet-59.3.0/src/parquet_thrift.rs:492` | Generic skip dispatches on actual wire tag, has default depth bound, and handles Uuid13 as16bytes. Unknown binary is length-delimited, not UTF-8 text. |
| `parquet-59.3.0/src/parquet_thrift.rs:655` | Primitive ReadThrift implementations consume their expected primitive directly; String validates UTF-8 after owning bytes, borrowed text via read_string. |
| `parquet-59.3.0/src/parquet_thrift.rs:717` | `read_thrift_vec` reads list header, validates expected **element** type, then Vec::with_capacity(count) before element traversal; it does not validate the enclosing field tag. |
| `parquet-59.3.0/src/parquet_macros.rs:42` | Enum reader consumes i32 directly. |
| `parquet-59.3.0/src/parquet_macros.rs:131` | TimeUnit empty-union arms dispatch by ID, read empty structure, require one union arm. |
| `parquet-59.3.0/src/parquet_macros.rs:205` | Strict crypto unions dispatch known variants by ID; unknown IDs fail; exactly one arm. |
| `parquet-59.3.0/src/parquet_macros.rs:277` | LogicalType known variants dispatch by ID; unknown arm generic-skips its advertised tag and returns _Unknown; exactly one arm. ID9 remains reserved/unknown, not a known integer arm. |
| `parquet-59.3.0/src/parquet_macros.rs:352` | thrift_struct known-field dispatch by ID. A repeated field overwrites the previous value after consuming a new value. |
| `parquet-59.3.0/src/parquet_macros.rs:514` | Known list/text/binary/scalar field expansions; only Bool derives value from enclosing tag. |
| `parquet-59.3.0/src/parquet_macros.rs:581` | Known union variants invoke typed read; empty markers invoke skip_empty_struct. |
| `parquet-59.3.0/src/basic.rs:583` | ColumnMetaData2 EncodingMask uses List<I32 Encoding>, validates element tag, no Vec allocation. |
| `parquet-59.3.0/src/basic.rs:904` | Geography algorithm reads i32; unknown enum values are retained. |
| `parquet-59.3.0/src/basic.rs:1132` | ColumnOrder1 reads empty struct by ID, unknown arms are generic-skipped and retained as UNKNOWN. |
| `parquet-59.3.0/src/file/metadata/thrift/mod.rs:388` | ColumnMetaData13 mask path requires List<Struct PageEncodingStats>, despite not materializing the full Vec. |
| `parquet-59.3.0/src/file/metadata/thrift/mod.rs:745` | FileMetaData reader: parses schema before RowGroups unless externally supplied; field4 reserves RowGroup Vec from the declared count before per-rowgroup ordinal conversion. |

Optional configuration does not loosen the canonical mapping: ColumnMetaData12/13/16 can be skipped by options; externally supplied schema can cause FileMetaData2 to be skipped. Encryption-only fields are generic-skipped without the encryption feature but become typed reads if that feature is enabled. Preflight may conservatively enforce their declared shape in every build. No encrypted-footer materializer is enabled by this audit.

## Immutable local source fingerprints

| Registry source file | SHA-256 |
| --- | --- |
| `parquet_thrift.rs` | `efdde5da47d94685096ae9c197bc657d15269cdd53f53ea212aff2cd4122075c` |
| `parquet_macros.rs` | `a3df3e4bb35f839285ba885dddceef24652bd9af8ccf29d7eec216e0f8a374fd` |
| `basic.rs` | `dac039b8b90a6693770f62d87dae7807042742dc02343ea379d73af7703dc88f` |
| `file/metadata/thrift/mod.rs` | `bc1b818cc8174c4c5cf15ba0f7005d045b55622ac40b773db719ca6f5e09d4a0` |
| `file/metadata/thrift/encryption.rs` | `7683f56fee986071721bf0cf76da55c8bcb1c1dfb91e37648e94146b1cf9c2d0` |
| `file/metadata/mod.rs` | `34f64fe9fa851edf14745d4ebdb126d00c29ad4dccb10dec90559e6bf943b84d` |
| `file/column_crypto_metadata.rs` | `b986c78dcdceafbeac0af08ab9ccd53618aefd4192477391e807a6e9fe4cddb6` |

Canonical entries: 27 named structure/union rows; 126 explicit field mappings, plus shared Empty. This includes the separate two-field FileCryptoMetaData envelope outside the ordinary plaintext FileMetaData closure.

## Constructor compatibility still required

The published `src/parquet_thrift.rs:498–544` generic skip maps collection
boolean elements to an inline field-boolean type and consumes no element byte.
Actual Compact collection booleans carry one byte each; the preflight walks
that grammar. A valid unknown boolean collection therefore does not by itself
prove that this upstream materializer will interpret the remaining bytes at
the same positions. P3b-1 calls no untrusted materializer. P3b-2 must refuse
unadmitted interpretations or select a reviewed checked implementation before
that handoff, in addition to schema/construction/physical-reader admission.
