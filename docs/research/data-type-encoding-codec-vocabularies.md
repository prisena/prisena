# Data Type, Encoding, and Codec vocabularies for the Prisena mark system

- **Status:** research answer for the semantic-mark Wayfinder map; non-normative
- **Research date:** 2026-08-27
- **Ticket:** [Research the admitted Data Type, Encoding, and Codec vocabularies](https://github.com/prisena/prisena/issues/204)
- **Scope:** the tokens Prisena can currently retain or render for Parquet,
  ORC, Avro OCF, `csv-standard-v1`, Paimon, and Arrow-backed Preview/Query
  evidence
- **Source policy:** current Prisena code, exact pinned dependency source, and
  format-owner specifications only
- **Implementation scope:** research only; no application code, registry, or
  assets changed

## Executive answer

The icon system must not classify an arbitrary string in isolation. It needs a
typed input containing at least the **semantic domain**, **source vocabulary**,
**canonical typed identity**, **visible evidence text and its authority state**,
and, for data types, the **type context**. The authority state must be allowed
to say that the current payload cannot distinguish two valid origins. The same
word can name different things:
Parquet `RLE_DICTIONARY` is a Page value encoding; Arrow
`Dictionary(Int8, Utf8)` is a runtime array type/layout; ORC
`DICTIONARY_DATA` is a Stream kind; CSV `UTF-8` is a character encoding; and a
Paimon raw-value projection's `base64` is an IPC/presentation representation.
They must not share one `encoding` lookup table merely because English uses the
same noun.

The currently agreed seven Data Type color families remain sound:
`number`, `text`, `temporal`, `boolean`, `nested`, `binary`, and `other`.
They should be assigned from typed format values, not regular expressions. An
exact type such as `INT64`, `TIMESTAMP(6)`, or `Decimal { scale: 2, precision:
10 }` stays visible text; the family supplies only a redundant glyph/color cue.
Physical, source-schema, Arrow-runtime, and product read-contract types also
need distinguishable typed context even when their family color is the same.
How that context appears visually remains a prototype question.

The stable Value Encoding candidates supported by the retained vocabularies are
`plain`, `direct`, `dictionary`, `rle`, `delta`, `bit-packed`,
`byte-stream-split`, and `other`. ORC `DIRECT` and `DIRECT_V2` need the distinct
`direct` candidate: `DIRECT_V2` uses ORC RLEv2 and may select short-repeat,
direct, patched-base, or delta integer encodings, so calling it `plain` would
misstate the format. No Avro, CSV, or table-level Paimon value-encoding token is
currently exposed by Prisena. The later glyph prototype decides final family
colors and silhouettes; this research only bounds the admitted semantics.

Codec evidence identity and any later codec color family must be separate. In particular,
Parquet `GZIP`, ORC `ZLIB`, and Avro `deflate` have related DEFLATE ancestry but
different wrappers/contracts; the Parquet specification explicitly says GZIP
is not zlib or deflate. A later prototype may test related hues, but research
must not collapse them into one exact codec identity or preselect a color
family. Likewise `LZO`, Parquet's deprecated `LZ4`, ORC `LZ4`, and `LZ4_RAW`
have related ancestry while retaining distinct exact labels and contracts.

A retained unknown input needs the domain's neutral fallback mark plus whatever
visible text the Adapter actually retained. It never silently becomes Parquet,
plain, binary, or a known codec. When a native reader or Adapter rejects an
unknown enum before Session publication, the product shows that typed Open
failure; the icon layer must not fabricate an `unknown` evidence item that the
Session never retained. Preserving a currently discarded raw numeric value is a
future native contract, not existing evidence.

## 1. What Prisena does today

[`StorageSemantics.tsx`](../../src/components/primitives/StorageSemantics.tsx#L121-L197)
currently receives only strings. It uppercases and regex-matches them into the
seven type families, five named codec families plus `plain`/`other`, and four
encoding families plus `other`. A second regex guesses whether each mixed
footer-summary item is a codec or an encoding. Native `codecSummary` currently
contains codecs only
([native construction](../../crates/prisena-parquet/src/lib.rs#L1324-L1340)),
while the illustrative browser fixture also places encodings in that array
([fixture values](../../src/mockData.ts#L250-L291)). Exact text and tooltips are
preserved, which is good; source ownership is not.

That string-only seam has confirmed holes:

| Current source token | Current result | Correct semantic result |
| --- | --- | --- |
| ORC `BYTE`, `SHORT`, `LONG` | `other` | `number` |
| Avro `long`, `bytes`, `record`, `array`, `fixed` | mostly `other` | `number`, `binary`, or `nested` |
| Arrow `Duration`, `RunEndEncoded` | `other` | `temporal`, or recurse into the encoded value type |
| ORC `DIRECT`, `DIRECT_V2` | encoding `other` | encoding family candidate `direct` |
| Parquet `BIT_PACKED`, `BYTE_STREAM_SPLIT` | correctly guessed as “encoding”, but family `other` | `bit-packed`, `byte-stream-split` |
| ORC `NONE`, `ZLIB`, `LZO`; Avro `null`, `deflate`, `zstandard`, `bzip2`, `xz` | codec `other` | known exact codec; visual grouping remains a prototype decision |

There are also two layer errors. ORC `Type.Kind` and Avro writer-schema kinds
are both rendered through `StorageTypeTag` as `physical`
([ORC](../../src/components/orc/OrcStructureViews.tsx#L380-L384),
[Avro](../../src/components/avro/AvroStructureViews.tsx#L329-L334)), but they
are source schema types, not Parquet-style physical types. Conversely, an
Arrow Preview type is a runtime Arrow type: the Arrow specification says Arrow
does not have Parquet's separate physical/logical type notions
([Arrow Columnar Format, Data Types](https://arrow.apache.org/docs/format/Columnar.html#data-types)).

The browser mock is not a token authority. For example it supplies Arrow-like
Parquet logical strings such as `Decimal128(12, 2)` and
`Dictionary(Int8, Utf8)`, while native Parquet structure serializes the
Parquet annotation's Rust `Debug` form
([native projection](../../crates/prisena-parquet/src/lib.rs#L1434-L1457)).
A typed registry must make browser/native adapters select the same semantic
family explicitly rather than relying on coincidentally similar strings.

## 2. Data Type vocabularies

### 2.1 Required layer/source identity

The later registry-facing contract needs enough typed context to distinguish
these sources; the names below are research handoff identifiers, not a locked
Registry schema:

| Source ID | Type context | Evidence authority | Meaning |
| --- | --- | --- |
| `parquet.physical` | physical | source-declared | On-disk Parquet primitive or `GROUP`. |
| `parquet.logical` | source-schema | `source-declared` or `adapter-derived` | `LogicalType`, legacy `ConvertedType`, or the adapter's unannotated physical fallback. |
| `orc.type` | source-schema | source-declared | ORC's flattened logical type tree. Prisena exposes no separate ORC physical-type token. |
| `avro.schema` | source-schema | `source-declared` or `adapter-derived` | Writer-schema primitive, complex kind, named reference, or the adapter-synthesized `union`/`complex` root. |
| `paimon.data-type` | source-schema | `adapter-derived` visible label; separate `source-declared` raw Schema evidence | Pinned Paimon `DataType`; nullability is a separate property. Do not merge the Debug projection and raw Schema into one authority. |
| `arrow.data-type` | runtime | runtime-observed | Arrow array type used in Preview/Query evidence; neither Parquet physical nor Parquet logical. |
| `csv-standard-v1` | read-contract | product-contract | Fixed Arrow `Utf8`; CSV itself declares no column types. |

Whether these contexts become border, shape, or another visual modifier is a
later prototype decision. They are not another Data Type color family: `INT32`
as a Parquet physical value and `Int32` as an Arrow runtime value may share a
`number` family while still retaining different context and authority. Current
presentation supports only `physical | logical`; it has no dedicated runtime or
read-contract treatment, which is a confirmed design gap rather than an
existing capability.

### 2.2 Parquet

Prisena builds each Schema field as an exact pair. Physical output is
`BOOLEAN`, `INT32`, `INT64`, `INT96`, `FLOAT`, `DOUBLE`, `BYTE_ARRAY`,
`FIXED_LEN_BYTE_ARRAY(n)`, or `GROUP`. Logical output prefers the Parquet
`LogicalType` debug spelling, then legacy `ConvertedType`, then `Struct` for an
unannotated group or the physical token for an unannotated primitive
([implementation](../../crates/prisena-parquet/src/lib.rs#L1401-L1458)). The
format deliberately has a small physical type set, with logical annotations
providing value semantics
([Parquet format types](https://github.com/apache/parquet-format#types)).

Admitted logical roots at the workspace's `parquet` 58.4.0 dependency are:

- `String`, `Enum`;
- `Map`, `List`;
- `Decimal { scale, precision }`, `Integer { bit_width, is_signed }`,
  `Float16`;
- `Date`, `Time { is_adjusted_to_u_t_c, unit }`,
  `Timestamp { is_adjusted_to_u_t_c, unit }`;
- `Unknown`, `Json`, `Bson`, `Uuid`,
  `Variant { specification_version }`, `Geometry { crs }`, and
  `Geography { crs, algorithm }`;
- a forward-compatibility `_Unknown { field_id }` union case in the pinned
  reader.

That list is pinned-library behavior, verified in
[`parquet` 58.4.0 `LogicalType`](https://github.com/apache/arrow-rs/blob/58.4.0/parquet/src/basic.rs).
The current format specification additionally documents the semantic/storage
constraints for strings, embedded types, nested types, and `UNKNOWN`
([Logical Types](https://github.com/apache/parquet-format/blob/master/LogicalTypes.md)).
An upstream type appearing after the pin is not admitted merely because the
current upstream document names it.

Legacy converted roots remain source evidence and must keep their spelling:
`UTF8`, `MAP`, `MAP_KEY_VALUE`, `LIST`, `ENUM`, `DECIMAL`, `DATE`,
`TIME_MILLIS`, `TIME_MICROS`, `TIMESTAMP_MILLIS`, `TIMESTAMP_MICROS`,
`UINT_8/16/32/64`, `INT_8/16/32/64`, `JSON`, `BSON`, and `INTERVAL`.
The icon registry maps old and new spellings to a family; it does not rewrite
the evidence token.

Family mapping:

| Family | Parquet physical/logical roots |
| --- | --- |
| `boolean` | `BOOLEAN` |
| `number` | integer and floating physical roots including legacy `INT96`; `Decimal`, `Integer`, `Float16`, signed/unsigned converted integers |
| `text` | `String`/`UTF8`, `Enum` |
| `temporal` | `Date`, `Time`, `Timestamp`, converted date/time/timestamp and `INTERVAL` |
| `nested` | `GROUP`/`Struct`, `Map`, `List`, `Json`, `Bson`, `Variant` |
| `binary` | unannotated `BYTE_ARRAY` and `FIXED_LEN_BYTE_ARRAY` |
| `other` | `Unknown`, `_Unknown`, `Uuid`, `Geometry`, `Geography`, and any future root until deliberately classified |

The logical annotation wins for a logical-family mark. For example a
`BYTE_ARRAY` physical token remains `binary`, while its `String` annotation is
`text`; both can be shown in one physical-to-logical pair without color lying.

### 2.3 ORC

The exact ORC type tokens are `BOOLEAN`, `BYTE`, `SHORT`, `INT`, `LONG`,
`FLOAT`, `DOUBLE`, `STRING`, `BINARY`, `TIMESTAMP`, `LIST`, `MAP`, `STRUCT`,
`UNION`, `DECIMAL`, `DATE`, `VARCHAR`, `CHAR`, and `TIMESTAMP_INSTANT`
([ORC specification, Type Information](https://orc.apache.org/specification/ORCv1/#type-information)).
Prisena converts the pinned protobuf enum to exactly those `as_str_name()`
spellings; missing or unknown numeric enum values reject Open
([current adapter](../../crates/prisena-orc/src/lib.rs#L431-L451)).

| Family | ORC roots |
| --- | --- |
| `boolean` | `BOOLEAN` |
| `number` | `BYTE`, `SHORT`, `INT`, `LONG`, `FLOAT`, `DOUBLE`, `DECIMAL` |
| `text` | `STRING`, `VARCHAR`, `CHAR` |
| `temporal` | `TIMESTAMP`, `TIMESTAMP_INSTANT`, `DATE` |
| `nested` | `LIST`, `MAP`, `STRUCT`, `UNION` |
| `binary` | `BINARY` |
| `other` | no current retained ORC token; a future enum root would require an adapter decision because unknown numeric values currently reject Open |

`maximumLength`, `precision`, and `scale` are parameters shown with text or a
small modifier, not separate families or glyphs.

### 2.4 Avro OCF

The Avro source vocabulary has primitive names `null`, `boolean`, `int`,
`long`, `float`, `double`, `bytes`, and `string`, plus complex roots `record`,
`enum`, `array`, `map`, `union`, and `fixed`
([Avro 1.12 specification](https://avro.apache.org/docs/1.12.0/specification/#schema-declaration)).
Named-type references are also valid schema strings, so this is intentionally
not a closed enum.

Prisena retains a node's raw string root, synthesizes `union` for a JSON array,
and uses `complex` only when an object lacks a string `type`
([collector](../../crates/prisena-avro/src/lib.rs#L465-L522)). It does **not**
currently retain the `logicalType` attribute as a separate node property.
Therefore the admitted presentation token for a decimal logical type is still
its underlying `bytes` or `fixed` root; presenting it with a decimal/number
glyph today would invent evidence. If a later adapter retains logical types,
the source list includes `decimal`, `big-decimal`, `uuid`, `date`,
`time-millis`, `time-micros`, timestamp/local-timestamp millis/micros/nanos,
and `duration`. Unknown or invalid logical types must be ignored in favor of
their underlying type by the Avro specification
([logical-type rule](https://avro.apache.org/docs/1.12.0/specification/#logical-types)).

| Family | Currently retained Avro root |
| --- | --- |
| `boolean` | `boolean` |
| `number` | `int`, `long`, `float`, `double` |
| `text` | `string`, `enum` |
| `nested` | `record`, `array`, `map`, `union` |
| `binary` | `bytes`, `fixed` |
| `other` | `null`, `complex`, and any named-type reference until the schema resolver supplies its resolved kind |

### 2.5 CSV standard v1

CSV itself has no intrinsic data-type vocabulary, and RFC 4180 allows a
`charset` parameter rather than assigning column types
([RFC 4180](https://www.rfc-editor.org/rfc/rfc4180)). Prisena's stronger local
contract fixes character encoding to `UTF-8` and every field to Arrow `Utf8`
([implementation](../../crates/prisena-csv/src/lib.rs#L203-L225)). Thus:

- Data Type family: `text`, exact token `Utf8`.
- Character Encoding: exact token `UTF-8`, in a separate
  `character-encoding` domain.
- Value Encoding and Compression Codec: absent, not “plain” or
  “uncompressed”. Absence is not a token.

### 2.6 Paimon

Prisena pins `paimon` to
`403a2b2e9bfc4ea66cd7e633619f1460efd18bc8`
([workspace pin](../../Cargo.toml#L29-L33)). At that exact revision the typed
variants are `Boolean`, `TinyInt`, `SmallInt`, `Int`, `BigInt`, `Decimal`,
`Double`, `Float`, `Binary`, `VarBinary`, `Variant`, `Blob`, `Char`, `VarChar`,
`Date`, `LocalZonedTimestamp`, `Time`, `Timestamp`, `Array`, `Map`, `Multiset`,
`Row`, and `Vector`
([pinned enum](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/types.rs#L56-L109)).
Current upstream Paimon documentation may list newer types; those are research
inputs for a dependency upgrade, not current admitted tokens.

The retained Schema JSON uses SQL-like strings such as `INT`, `INT NOT NULL`,
`VARCHAR(n)`, or `TIMESTAMP(p) WITH LOCAL TIME ZONE`. Current Prisena instead
projects `format!("{:?}", field.data_type())`, producing implementation-shaped
strings such as `Int(IntType { nullable: true })`
([projection](../../crates/prisena-paimon/src/lib.rs#L3407-L3418)). The mark
registry must not parse either spelling. The Paimon adapter already has the
typed enum and should emit a stable family before stringification; exact raw
Schema JSON remains separately retained evidence.

| Family | Pinned Paimon variants |
| --- | --- |
| `boolean` | `Boolean` |
| `number` | `TinyInt`, `SmallInt`, `Int`, `BigInt`, `Decimal`, `Float`, `Double` |
| `text` | `Char`, `VarChar` |
| `temporal` | `Date`, `Time`, `Timestamp`, `LocalZonedTimestamp` |
| `nested` | `Array`, `Map`, `Multiset`, `Row`, `Vector`, `Variant` |
| `binary` | `Binary`, `VarBinary`, `Blob` |
| `other` | future variants only |

Nullability, length, precision, scale, element type, vector length, and field
shape remain exact text/modifiers. They do not create new family glyphs.

### 2.7 Arrow runtime types

Preview and Query columns publish `field.data_type().to_string()`, so the
workspace's Arrow 58.4.0 `Display` spellings are part of current UI evidence.
The closed roots are `Null`, `Boolean`, signed/unsigned `Int8` through `Int64`,
`Float16/32/64`, `Timestamp`, `Date32/64`, `Time32/64`, `Duration`, `Interval`,
`Binary`, `FixedSizeBinary`, `LargeBinary`, `BinaryView`, `Utf8`, `LargeUtf8`,
`Utf8View`, the List/ListView/Fixed/Large variants, `Struct`, `Union`,
`Dictionary`, Decimal32/64/128/256, `Map`, and `RunEndEncoded`
([pinned enum](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-schema/src/datatype.rs),
[exact display grammar](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-schema/src/datatype_display.rs)).

Use Arrow's typed predicates for number and temporal families, then map Boolean,
Utf8 variants, Binary variants, and nested roots directly. `Dictionary(k, v)`
and `RunEndEncoded(run_ends, v)` inherit the **value type's Data Type family**.
Their layout remains in the exact text; neither automatically creates a
Parquet/ORC Value Encoding badge. The Arrow specification explicitly models
Dictionary and Run-End Encoded as data types/layouts
([Arrow type table](https://arrow.apache.org/docs/format/Columnar.html#data-types)).
`Null` maps to `other` in the agreed seven-family v1.

## 3. Value Encoding vocabulary

### 3.1 Boundary

A **Value Encoding** converts typed values, levels, or a format-native stream
into bytes. A **Compression Codec** subsequently compresses a byte payload.
The distinction is observable in all three binary formats:

- Parquet `ColumnMetaData` separately stores a set of `Encoding` values and a
  `CompressionCodec`; Page V2 keeps repetition/definition levels outside the
  optionally compressed values section
  ([format enum and metadata](https://github.com/apache/parquet-format/blob/master/src/main/thrift/parquet.thrift)).
- ORC stores a `ColumnEncoding` per Stripe and then applies generic compression
  to independently framed stream chunks
  ([Column Encoding](https://orc.apache.org/specification/ORCv1/#column-encodings),
  [Compression](https://orc.apache.org/specification/ORCv1/#compression)).
- Avro OCF values use schema-driven binary encoding; only after that does the
  OCF codec compress the entire data block
  ([binary encoding](https://avro.apache.org/docs/1.12.0/specification/#binary-encoding),
  [Object Container Files](https://avro.apache.org/docs/1.12.0/specification/#object-container-files)).

### 3.2 Exact admitted tokens and candidate families

| Source | Exact token | Family candidate | Notes |
| --- | --- | --- | --- |
| Parquet | `PLAIN` | `plain` | Default value encoding; also dictionary Page entries. |
| Parquet | `PLAIN_DICTIONARY`, `RLE_DICTIONARY` | `dictionary` | First token is deprecated but remains evidence. |
| Parquet | `RLE` | `rle` | Also used for levels; RLE/bit-pack hybrid semantics stay in text/help. |
| Parquet | `BIT_PACKED` | `bit-packed` | Deprecated but readable source evidence. |
| Parquet | `DELTA_BINARY_PACKED`, `DELTA_LENGTH_BYTE_ARRAY`, `DELTA_BYTE_ARRAY` | `delta` | Exact subtype remains text. |
| Parquet | `BYTE_STREAM_SPLIT` | `byte-stream-split` | Must no longer fall into `other`. |
| ORC | `DIRECT`, `DIRECT_V2` | `direct` | Non-dictionary ColumnEncoding identity; `_V2` remains visible and invokes RLEv2 rather than plain storage. |
| ORC | `DICTIONARY`, `DICTIONARY_V2` | `dictionary` | `_V2` identifies the RLE generation, not a new family. |

Parquet's complete enum and deprecations are authoritative in
[`parquet.thrift`](https://github.com/apache/parquet-format/blob/master/src/main/thrift/parquet.thrift)
and [Encodings.md](https://github.com/apache/parquet-format/blob/master/Encodings.md).
Prisena's Page-header projection enumerates exactly those nine numeric values,
but currently collapses every future value to bare `UNKNOWN`
([mapping](../../crates/prisena-parquet/src/inspection.rs#L3185-L3197)). This
path has already lost the raw integer before presentation. Whether a later
native contract should retain that integer is a decision for the registry and
prototype work; this research only records that the current UI cannot show it.

ORC's four exact tokens and their direct/dictionary plus RLE-v1/v2 meaning are
defined by the specification. In particular, RLEv2 has Short Repeat, Direct,
Patched Base, and Delta modes, so `DIRECT_V2` cannot truthfully be classified
as Parquet-like `plain`
([Stripe Footer and ColumnEncoding](https://orc.apache.org/specification/ORCv1/#stripe-footer)).
Prisena emits them with `as_str_name()` and rejects unknown numeric values
([adapter](../../crates/prisena-orc/src/lib.rs#L485-L499)). The lower-level
Boolean/Byte/Integer RLE and delta/bit-packing choices described by ORC are not
separate retained enum tokens in the current command payload. Do not infer and
display a more specific encoding mark than the retained `ColumnEncoding` says.

Avro's words “binary encoding” and “JSON encoding” name serialization
grammars, not an OCF field comparable to Parquet's per-Page `Encoding` enum.
OCF uses binary encoding and stores no per-field encoding choice. CSV has only
the fixed character/syntax contract. Paimon delegates current child data-file
encoding evidence to Parquet/ORC/Avro. Therefore none of these three creates an
additional current Value Encoding glyph.

## 4. Compression Codec vocabulary

### 4.1 Exact tokens admitted by current adapters

| Format | Exact source tokens current Prisena admits | Current displayed spelling |
| --- | --- | --- |
| Parquet | `UNCOMPRESSED`, `SNAPPY`, `GZIP`, `LZO`, `BROTLI`, deprecated `LZ4`, `ZSTD`, `LZ4_RAW` | Rust `Debug`; parameterized variants appear as `GZIP(GzipLevel(n))`, `BROTLI(BrotliLevel(n))`, and `ZSTD(ZstdLevel(n))` |
| ORC | `NONE`, `ZLIB`, `SNAPPY`, `LZO`, `LZ4`, `ZSTD` | The exact uppercase protobuf name |
| Avro OCF | lowercase `null`, `deflate`, `snappy`, `zstandard`, `bzip2`, `xz` | Explicit metadata string when present; otherwise Prisena emits the specification-default effective value `null` without retaining presence |
| CSV | no codec token | Absent |
| Paimon | no table-wide codec token; use the nested data file's adapter evidence | Absent at table scope |

Parquet uses the pinned library's `Debug` spelling, which includes a default
level object for three variants, not just the Thrift enum name
([current projection](../../crates/prisena-parquet/src/lib.rs#L1529-L1555),
[pinned codec type](https://github.com/apache/arrow-rs/blob/58.4.0/parquet/src/basic.rs#L818-L859)).
The Parquet footer stores only the codec enum, not the compressor level; the
pinned reader constructs those level objects with `Default` while decoding.
Therefore `GzipLevel(n)`, `BrotliLevel(n)`, and `ZstdLevel(n)` are **not source
evidence** and must not influence a mark, tooltip claim, or future exact-token
contract. The canonical registry token is the enum root.
The format's exact eight identities and the deprecated/non-interoperable legacy
LZ4 distinction are specified in
[Parquet Compression](https://github.com/apache/parquet-format/blob/master/Compression.md).

The pinned Parquet footer reader rejects unknown Compression and Encoding enum
integers while decoding metadata
([compression reader](https://github.com/apache/arrow-rs/blob/58.4.0/parquet/src/basic.rs#L838-L851),
[enum reader](https://github.com/apache/arrow-rs/blob/58.4.0/parquet/src/parquet_macros.rs#L42-L65)).
That is a different boundary from Prisena's lower-level Page-header helper,
which maps a future Page encoding integer to bare `UNKNOWN`. Consequently an
unknown footer codec or footer encoding normally prevents Session publication,
while an unknown encoding observed only by the Page helper may become retained
text with no recoverable raw integer.

ORC's six tokens come from its Postscript enum
([specification](https://orc.apache.org/specification/ORCv1/#postscript));
Prisena's pinned fork implements all six and rejects an unknown numeric value
before publication
([adapter](../../crates/prisena-orc/src/lib.rs#L617-L624)). Avro requires
`null` and `deflate` and defines `bzip2`, `snappy`, `xz`, and `zstandard` as
optional OCF codecs
([Avro codec list](https://avro.apache.org/docs/1.12.0/specification/#required-codecs));
Prisena explicitly admits those same six and rejects anything else
([adapter](../../crates/prisena-avro/src/lib.rs#L248-L260)).

Avro also specifies `null` when `avro.codec` is absent. Prisena implements that
default by synthesizing the string `null`, but its current `codec: String`
projection does not retain whether the Header explicitly declared the token.
The semantic identity is therefore the effective codec `null`; its authority
state is `indeterminate-effective` in the current payload because it cannot
choose truthfully between source-declared and specification-default. A future
adapter may retain presence and narrow that state.

### 4.2 Exact identity constraints and candidate relationships

Exact codec identity remains `(format vocabulary, canonical token/root)`.
Several identities have algorithmic or operational relationships that the
later prototype may test as related hues or shapes, but this research does not
turn those relationships into final visual families:

| Candidate relationship | Exact codec roots | Constraint on later design |
| --- | --- | --- |
| no compression | Parquet `UNCOMPRESSED`, ORC `NONE`, Avro `null` | They have the same effective no-op role, but retain format-owned labels and Avro's source/default authority distinction. |
| Zstandard | Parquet/ORC `ZSTD`, Avro `zstandard` | They name the same algorithm lineage; Parquet does not retain a writer level. |
| Snappy | Parquet/ORC `SNAPPY`, Avro `snappy` | Related algorithm identity; wrapper/checksum contracts remain format-owned. |
| DEFLATE ancestry | Parquet `GZIP`, ORC `ZLIB`, Avro `deflate` | Do not merge exact identities: GZIP, zlib, and raw deflate have different wrappers/contracts. |
| Lempel-Ziv lineage | `LZO`, deprecated Parquet `LZ4`, ORC `LZ4`, Parquet `LZ4_RAW` | Preserve algorithm plus legacy/raw distinctions; broad ancestry alone does not justify one final color. |
| distinct admitted algorithms | Parquet `BROTLI`; Avro `bzip2`, `xz` | They are known identities, not unknown/invalid values. Whether each receives a family treatment is unresolved. |

Whether codecs share one compression silhouette, use algorithm-specific
geometry, or receive identity colors is intentionally deferred to
[the codec glyph prototype](https://github.com/prisena/prisena/issues/210).
`compressionRatio`, compressed byte count, and whether one ORC chunk was stored
original are indicators/evidence, not codec identities.

## 5. Unknown and open-enum policy

The registry contract should be total even though native readers differ:

1. **Known typed value:** adapter supplies a canonical semantic key, visible
   label with authority, and any admitted family candidate. No UI regex is
   needed.
2. **Format permits an open name:** preserve it. Avro named-type references map
   to Data Type `other` until resolved; the visible fullname is authoritative.
3. **Known container with an unknown logical annotation:** follow the format.
   Avro ignores the unknown logical type and uses the underlying type; a
   secondary “unrecognized annotation” diagnostic may be shown only if the
   adapter retained it.
4. **Unknown numeric enum retained by an adapter:** show the domain-neutral
   fallback plus only the text actually retained. Prisena's Page helper can
   currently supply bare `UNKNOWN`; `UNKNOWN(10)` would require a future native
   contract. Do not map either spelling to a known family from a substring.
5. **Unknown value rejected during Open:** show the typed Open failure. ORC's
   type, Column Encoding, Stream kind, and Compression enums take this path;
   the pinned Parquet footer reader also rejects unknown Encoding and
   Compression integers. The registry never sees a semantic item.
6. **Unknown frontend payload:** strict decoding still rejects malformed native
   payloads. A visual fallback is not a schema-validation bypass.

The fallback mark must be domain-specific (`data-type.other`,
`value-encoding.other`, or `codec.other`), monochrome-safe, and accompanied by
the exact text. It must never reuse the default Parquet document, `PLAIN`, or
`UNCOMPRESSED` mark.

## 6. What must not become its own glyph

- Every exact primitive width or spelling: `INT8`, `INT16`, `INT32`, `INT64`,
  `UInt64`, and aliases share the `number` glyph; text carries precision.
- Type parameters and qualifiers: nullability, repetition, signedness, byte
  width, string length, decimal precision/scale, timestamp unit/timezone,
  vector length, child field names, and sorted-map state.
- Legacy/new spelling pairs: Parquet `UTF8` versus `String`, or
  `PLAIN_DICTIONARY` versus `RLE_DICTIONARY`, keep exact labels but share a
  family glyph.
- Codec levels, ORC `_V2`, Parquet `LZ4_RAW`, and Avro lowercase spelling. These
  are parameters or exact-identity distinctions, not additional semantic
  domains. A Parquet decoder's
  default `*Level(n)` debug value is not file evidence at all.
- Avro user-defined fullnames. Use the `other`/named-reference mark and show the
  exact name.
- ORC Stream kinds (`PRESENT`, `DATA`, `ROW_INDEX`, `DICTIONARY_DATA`, and so
  on), Parquet Page kinds, and Avro Block/Header kinds. They belong to the
  Structure/Native Kind domain even when a name contains “dictionary”.
- ORC `bloomEncoding`, dictionary size, Page/Block byte counts, compression
  ratio, coverage, and statistics availability. These are numbers or status
  indicators.
- CSV `UTF-8`, Paimon raw-value `utf8`/`base64`, retained byte-sample Base64,
  and HTTP `Content-Encoding`. They belong respectively to character encoding,
  presentation/IPC representation, or transport; none is a Value Encoding or
  storage Codec glyph.
- Arrow `Dictionary` and `RunEndEncoded` as automatic file-encoding marks.
  Preserve them in Arrow runtime type text and classify the value's Data Type
  family.
- Continuous quantities or boolean state. Compression ratio stays a bar/value;
  nullable, compressed, selected, muted, failed, and unavailable stay in their
  existing modifier/status namespaces.

## 7. Registry-facing contract recommended to later tickets

The eventual registry does not need to expose Rust/TypeScript implementation
types in this exact shape, but it needs equivalent information:

```text
DataTypeSemanticFact {
  sourceVocabulary: parquet.physical | parquet.logical | orc.type |
                    avro.schema | paimon.data-type | arrow.data-type |
                    csv-standard-v1
  typeContext: physical | source-schema | runtime | read-contract
  visibleLabelAuthority: source-declared | specification-default |
                         product-contract | runtime-observed |
                         adapter-derived | indeterminate-effective
  semanticKey: string
  visibleLabel: string
  familyCandidate: number | text | temporal | boolean |
                   nested | binary | other
}

ValueEncodingSemanticFact {
  sourceVocabulary: parquet.encoding | orc.column-encoding
  visibleLabelAuthority: source-declared | adapter-derived |
                         indeterminate-effective
  semanticKey: string
  visibleLabel: string
  familyCandidate: plain | direct | dictionary | rle | delta |
                   bit-packed | byte-stream-split | other
}

CodecSemanticFact {
  sourceVocabulary: parquet.codec | orc.compression | avro.codec
  visibleLabelAuthority: source-declared | specification-default |
                         adapter-derived | indeterminate-effective
  semanticKey: string
  visibleLabel: string
  candidateRelationships: string[]
}
```

`semanticKey` is a canonical typed identity selected by the Adapter for
registry lookup; it is not automatically source evidence or user-facing text.
`visibleLabel` is the exact presentation string with its authority state
retained. `indeterminate-effective` means that the payload proves the effective
semantic value but erased which of two valid origins produced it; it is not a
generic unknown-value fallback.
That separation is necessary because Paimon currently publishes a Rust Debug
projection beside raw Schema JSON, Arrow publishes runtime Display text,
Parquet codec Debug text contains non-source default levels, and Avro can
synthesize its effective `null` codec. The presentation layer owns glyph,
color, optical size, tooltip, and fallback; it never reverse-engineers a family
from `visibleLabel`. Visible authoritative text remains accessible, so a mark
is an orientation cue rather than an evidence replacement.

## Resolution

This research identifies the exact vocabularies and authority distinctions the
semantic layer must represent; current payloads admit only some of those
distinctions and must use an honest indeterminate state where provenance was
erased. A compiled registry must keep Data Type context, Value Encoding,
Compression Codec, Character Encoding, presentation representation,
Structure/Native Kind, and status as separate semantic domains; it must also
separate canonical typed identity from visible evidence text. The seven Data
Type families and the listed Value Encoding candidates are supported by the
format facts, including a distinct ORC `direct` candidate. Codec ancestry is
only a prototype input: issue #210 decides final color families, glyph
geometry, context treatment, and whether any codec identities share a visual
family. Unknown fallback exists only for retained unknown evidence; rejected
enums remain typed Open failures.
