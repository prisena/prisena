import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { PrototypeHarness, useSurfaceTone } from "../harness/PrototypeHarness";

// Three structurally different reviews of the storage-semantic glyph grammar,
// switchable through ?variant=A|B|C on one throwaway route. All classification
// below is explicit typed fixture data. No visible label is regex-classified.

type VariantKey = "A" | "B" | "C";
type SemanticDomain = "data-type" | "value-encoding" | "codec";
type TypeFamily = "number" | "text" | "temporal" | "boolean" | "nested" | "binary" | "other";
type EncodingFamily = "plain" | "direct" | "dictionary" | "rle" | "delta" | "bit-packed" | "byte-stream-split" | "other";
type CodecFamily = "uncompressed" | "zstd" | "snappy" | "gzip" | "zlib" | "deflate" | "brotli" | "lzo" | "lz4-legacy" | "lz4" | "lz4-raw" | "bzip2" | "xz" | "other";
type SemanticFamily = TypeFamily | EncodingFamily | CodecFamily;
type TypeContext = "physical" | "source-schema" | "runtime" | "read-contract" | "not-applicable";
type Authority =
  | "source-declared"
  | "specification-default"
  | "adapter-derived"
  | "runtime-observed"
  | "product-contract"
  | "indeterminate-effective"
  | "retained-with-loss";
type FixtureBoundary = "rendered" | "retained-unknown" | "registry-only" | "absent" | "rejected";
type OpticalProfile = "compact-12" | "compact-16" | "presentation-24" | "presentation-32";

interface SemanticFixture {
  readonly id: string;
  readonly domain: SemanticDomain;
  readonly sourceVocabulary: string;
  readonly semanticRoot?: string;
  readonly semanticKey: string | null;
  readonly markId: string | null;
  readonly visibleLabel: string;
  readonly authority: Authority | null;
  readonly typeContext: TypeContext;
  readonly family: SemanticFamily | null;
  readonly boundary: FixtureBoundary;
  readonly note?: string;
  readonly origin?: string;
  readonly group?: "root" | "arrow-wrapper" | "known" | "boundary";
}

type TypeRoot = readonly [semanticRoot: string, visibleLabel: string, family: TypeFamily, origin?: string];

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  {
    key: "A",
    name: "Workbench",
    stance: "Exact type, encoding, and codec facts inside a real-density schema inspector",
  },
  {
    key: "B",
    name: "Typed Atlas",
    stance: "170/19/27 exhaustive fixtures, explicit optical profile candidates, and provisional codec relationships",
  },
  {
    key: "C",
    name: "Boundary Lab",
    stance: "Label-hidden collisions and honest rendered, retained, absent, and rejected boundaries",
  },
];

export const TYPE_META: Record<TypeFamily, { label: string; dark: string; light: string }> = {
  number: { label: "Number", dark: "#76b9f0", light: "#176aab" },
  text: { label: "Text", dark: "#61c7aa", light: "#197761" },
  temporal: { label: "Temporal", dark: "#d3aa5c", light: "#885e14" },
  boolean: { label: "Boolean", dark: "#c791dc", light: "#74458d" },
  nested: { label: "Nested", dark: "#ea936f", light: "#9c4d2e" },
  binary: { label: "Binary", dark: "#8799da", light: "#4a5ba2" },
  other: { label: "Other", dark: "#a7adb6", light: "#626871" },
};

export const ENCODING_META: Record<EncodingFamily, { label: string; dark: string; light: string }> = {
  plain: { label: "Plain", dark: "#8db5d4", light: "#466f91" },
  direct: { label: "Direct", dark: "#72c6b7", light: "#26796d" },
  dictionary: { label: "Dictionary", dark: "#b19cdd", light: "#6650a0" },
  rle: { label: "RLE", dark: "#d3ac65", light: "#86611e" },
  delta: { label: "Delta", dark: "#e58d78", light: "#a44735" },
  "bit-packed": { label: "Bit packed", dark: "#8fa6df", light: "#4b63a3" },
  "byte-stream-split": { label: "Byte stream split", dark: "#6cbce0", light: "#287797" },
  other: { label: "Other", dark: "#a7adb6", light: "#626871" },
};

export const CODEC_META: Record<CodecFamily, { label: string; dark: string; light: string }> = {
  uncompressed: { label: "Uncompressed", dark: "#aeb5bd", light: "#626a73" },
  zstd: { label: "Zstandard", dark: "#68b8e6", light: "#26749f" },
  snappy: { label: "Snappy", dark: "#72c0a0", light: "#327b60" },
  gzip: { label: "Gzip", dark: "#d1a661", light: "#865f1a" },
  zlib: { label: "Zlib", dark: "#d7b578", light: "#8b672a" },
  deflate: { label: "Deflate", dark: "#c99a71", light: "#80532f" },
  brotli: { label: "Brotli", dark: "#c98ed7", light: "#794786" },
  lzo: { label: "LZO", dark: "#e18383", light: "#9a4144" },
  "lz4-legacy": { label: "LZ4 legacy", dark: "#e09170", light: "#994b2c" },
  lz4: { label: "LZ4", dark: "#e49768", light: "#9a542b" },
  "lz4-raw": { label: "LZ4 raw", dark: "#e6a25f", light: "#9c5d1d" },
  bzip2: { label: "Bzip2", dark: "#9f96dc", light: "#5d51a2" },
  xz: { label: "XZ", dark: "#788dcc", light: "#435797" },
  other: { label: "Other", dark: "#a7adb6", light: "#626871" },
};

const PARQUET_PHYSICAL: readonly TypeRoot[] = [
  ["BOOLEAN", "BOOLEAN", "boolean"], ["INT32", "INT32", "number"], ["INT64", "INT64", "number"], ["INT96", "INT96", "number"],
  ["FLOAT", "FLOAT", "number"], ["DOUBLE", "DOUBLE", "number"], ["BYTE_ARRAY", "BYTE_ARRAY", "binary"],
  ["FIXED_LEN_BYTE_ARRAY", "FIXED_LEN_BYTE_ARRAY(16)", "binary"], ["GROUP", "GROUP", "nested"],
];

const PARQUET_LOGICAL: readonly TypeRoot[] = [
  ["String", "String", "text"], ["Enum", "Enum", "text"], ["Map", "Map", "nested"], ["List", "List", "nested"],
  ["Decimal", "Decimal { scale: 2, precision: 10 }", "number"],
  ["Integer", "Integer { bit_width: 32, is_signed: true }", "number"], ["Float16", "Float16", "number"],
  ["Date", "Date", "temporal"], ["Time", "Time { is_adjusted_to_u_t_c: false, unit: MILLIS }", "temporal"],
  ["Timestamp", "Timestamp { is_adjusted_to_u_t_c: true, unit: MICROS }", "temporal"], ["Unknown", "Unknown", "other"],
  ["Json", "Json", "nested"], ["Bson", "Bson", "nested"], ["Uuid", "Uuid", "other"],
  ["Variant", "Variant { specification_version: Some(1) }", "nested"], ["Geometry", "Geometry { crs: None }", "other"],
  ["Geography", "Geography { crs: None, algorithm: None }", "other"], ["_Unknown", "_Unknown { field_id: 99 }", "other"],
];

const PARQUET_CONVERTED: readonly TypeRoot[] = [
  ["converted.UTF8", "UTF8", "text", "ConvertedType::UTF8"], ["converted.MAP", "MAP", "nested", "ConvertedType::MAP"], ["converted.MAP_KEY_VALUE", "MAP_KEY_VALUE", "nested", "ConvertedType::MAP_KEY_VALUE"], ["converted.LIST", "LIST", "nested", "ConvertedType::LIST"],
  ["converted.ENUM", "ENUM", "text", "ConvertedType::ENUM"], ["converted.DECIMAL", "DECIMAL", "number", "ConvertedType::DECIMAL"], ["converted.DATE", "DATE", "temporal", "ConvertedType::DATE"], ["converted.TIME_MILLIS", "TIME_MILLIS", "temporal", "ConvertedType::TIME_MILLIS"],
  ["converted.TIME_MICROS", "TIME_MICROS", "temporal", "ConvertedType::TIME_MICROS"], ["converted.TIMESTAMP_MILLIS", "TIMESTAMP_MILLIS", "temporal", "ConvertedType::TIMESTAMP_MILLIS"], ["converted.TIMESTAMP_MICROS", "TIMESTAMP_MICROS", "temporal", "ConvertedType::TIMESTAMP_MICROS"],
  ["converted.UINT_8", "UINT_8", "number", "ConvertedType::UINT_8"], ["converted.UINT_16", "UINT_16", "number", "ConvertedType::UINT_16"], ["converted.UINT_32", "UINT_32", "number", "ConvertedType::UINT_32"], ["converted.UINT_64", "UINT_64", "number", "ConvertedType::UINT_64"],
  ["converted.INT_8", "INT_8", "number", "ConvertedType::INT_8"], ["converted.INT_16", "INT_16", "number", "ConvertedType::INT_16"], ["converted.INT_32", "INT_32", "number", "ConvertedType::INT_32"], ["converted.INT_64", "INT_64", "number", "ConvertedType::INT_64"],
  ["converted.JSON", "JSON", "nested", "ConvertedType::JSON"], ["converted.BSON", "BSON", "nested", "ConvertedType::BSON"], ["converted.INTERVAL", "INTERVAL", "temporal", "ConvertedType::INTERVAL"],
];

const PARQUET_FALLBACKS: readonly TypeRoot[] = [
  ["fallback.Struct", "Struct", "nested", "adapter fallback"], ["fallback.BOOLEAN", "BOOLEAN", "boolean", "adapter fallback"], ["fallback.INT32", "INT32", "number", "adapter fallback"], ["fallback.INT64", "INT64", "number", "adapter fallback"],
  ["fallback.INT96", "INT96", "number", "adapter fallback"], ["fallback.FLOAT", "FLOAT", "number", "adapter fallback"], ["fallback.DOUBLE", "DOUBLE", "number", "adapter fallback"], ["fallback.BYTE_ARRAY", "BYTE_ARRAY", "binary", "adapter fallback"],
  ["fallback.FIXED_LEN_BYTE_ARRAY", "FIXED_LEN_BYTE_ARRAY(16)", "binary", "adapter fallback"],
];

// Parameter pressure is displayed separately and never inflates the audited
// 158 root/source-context fixtures.
const PARQUET_PARAMETER_CASES: readonly TypeRoot[] = [
  ["Time.micros", "Time { is_adjusted_to_u_t_c: false, unit: MICROS }", "temporal"], ["Time.nanos", "Time { is_adjusted_to_u_t_c: false, unit: NANOS }", "temporal"],
  ["Timestamp.millis.local", "Timestamp { is_adjusted_to_u_t_c: false, unit: MILLIS }", "temporal"],
  ["Timestamp.micros.local", "Timestamp { is_adjusted_to_u_t_c: false, unit: MICROS }", "temporal"],
  ["Timestamp.nanos.local", "Timestamp { is_adjusted_to_u_t_c: false, unit: NANOS }", "temporal"],
  ["Timestamp.millis.utc", "Timestamp { is_adjusted_to_u_t_c: true, unit: MILLIS }", "temporal"],
  ["Timestamp.nanos.utc", "Timestamp { is_adjusted_to_u_t_c: true, unit: NANOS }", "temporal"],
  ["Integer.u64", "Integer { bit_width: 64, is_signed: false }", "number"],
];

const ORC_TYPES: readonly TypeRoot[] = [
  ["BOOLEAN", "BOOLEAN", "boolean"], ["BYTE", "BYTE", "number"], ["SHORT", "SHORT", "number"], ["INT", "INT", "number"],
  ["LONG", "LONG", "number"], ["FLOAT", "FLOAT", "number"], ["DOUBLE", "DOUBLE", "number"], ["STRING", "STRING", "text"],
  ["BINARY", "BINARY", "binary"], ["TIMESTAMP", "TIMESTAMP", "temporal"], ["LIST", "LIST", "nested"], ["MAP", "MAP", "nested"],
  ["STRUCT", "STRUCT", "nested"], ["UNION", "UNION", "nested"], ["DECIMAL", "DECIMAL", "number"], ["DATE", "DATE", "temporal"],
  ["VARCHAR", "VARCHAR", "text"], ["CHAR", "CHAR", "text"], ["TIMESTAMP_INSTANT", "TIMESTAMP_INSTANT", "temporal"],
];

const AVRO_SOURCE_TYPES: readonly TypeRoot[] = [
  ["null", "null", "other"], ["boolean", "boolean", "boolean"], ["int", "int", "number"], ["long", "long", "number"],
  ["float", "float", "number"], ["double", "double", "number"], ["bytes", "bytes", "binary"], ["string", "string", "text"],
  ["record", "record", "nested"], ["enum", "enum", "text"], ["array", "array", "nested"], ["map", "map", "nested"],
  ["fixed", "fixed", "binary"], ["named-fullname", "com.example.NamedType", "other", "source-declared fullname"],
];

const AVRO_DERIVED_TYPES: readonly TypeRoot[] = [
  ["union", "union", "nested", "adapter-synthesized array root"], ["complex", "complex", "other", "adapter fallback"],
];

const PAIMON_TYPES: readonly TypeRoot[] = [
  ["Boolean", "Boolean(BooleanType { nullable: true })", "boolean"], ["TinyInt", "TinyInt(TinyIntType { nullable: true })", "number"], ["SmallInt", "SmallInt(SmallIntType { nullable: true })", "number"], ["Int", "Int(IntType { nullable: true })", "number"],
  ["BigInt", "BigInt(BigIntType { nullable: true })", "number"], ["Decimal", "Decimal(DecimalType { nullable: true, precision: 10, scale: 2 })", "number"], ["Double", "Double(DoubleType { nullable: true })", "number"], ["Float", "Float(FloatType { nullable: true })", "number"],
  ["Binary", "Binary(BinaryType { nullable: true, length: 16 })", "binary"], ["VarBinary", "VarBinary(VarBinaryType { nullable: true, length: 64 })", "binary"], ["Variant", "Variant(VariantType { nullable: true })", "nested"], ["Blob", "Blob(BlobType { nullable: true })", "binary"],
  ["Char", "Char(CharType { nullable: true, length: 16 })", "text"], ["VarChar", "VarChar(VarCharType { nullable: true, length: 64 })", "text"], ["Date", "Date(DateType { nullable: true })", "temporal"], ["LocalZonedTimestamp", "LocalZonedTimestamp(LocalZonedTimestampType { nullable: true, precision: 6 })", "temporal"],
  ["Time", "Time(TimeType { nullable: true, precision: 0 })", "temporal"], ["Timestamp", "Timestamp(TimestampType { nullable: true, precision: 6 })", "temporal"], ["Array", "Array(ArrayType { nullable: true, element_type: Int(IntType { nullable: true }) })", "nested"], ["Map", "Map(MapType { nullable: true, key_type: VarChar(VarCharType { nullable: false, length: 64 }), value_type: Int(IntType { nullable: true }) })", "nested"],
  ["Multiset", "Multiset(MultisetType { nullable: true, element_type: Int(IntType { nullable: true }) })", "nested"], ["Row", "Row(RowType { nullable: true, fields: [] })", "nested"], ["Vector", "Vector(VectorType { nullable: true, element_type: Float(FloatType { nullable: true }), length: 4 })", "nested"],
];

const ARROW_ROOT_TYPES: readonly TypeRoot[] = [
  ["Null", "Null", "other"], ["Boolean", "Boolean", "boolean"],
  ["Int8", "Int8", "number"], ["Int16", "Int16", "number"], ["Int32", "Int32", "number"], ["Int64", "Int64", "number"],
  ["UInt8", "UInt8", "number"], ["UInt16", "UInt16", "number"], ["UInt32", "UInt32", "number"], ["UInt64", "UInt64", "number"],
  ["Float16", "Float16", "number"], ["Float32", "Float32", "number"], ["Float64", "Float64", "number"],
  ["Timestamp", "Timestamp(µs, \"UTC\")", "temporal"], ["Date32", "Date32", "temporal"], ["Date64", "Date64", "temporal"],
  ["Time32", "Time32(ms)", "temporal"], ["Time64", "Time64(ns)", "temporal"],
  ["Duration", "Duration(µs)", "temporal"], ["Interval", "Interval(MonthDayNano)", "temporal"],
  ["Binary", "Binary", "binary"], ["FixedSizeBinary", "FixedSizeBinary(16)", "binary"], ["LargeBinary", "LargeBinary", "binary"], ["BinaryView", "BinaryView", "binary"],
  ["Utf8", "Utf8", "text"], ["LargeUtf8", "LargeUtf8", "text"], ["Utf8View", "Utf8View", "text"],
  ["List", "List(Int32)", "nested"], ["ListView", "ListView(Int32)", "nested"], ["FixedSizeList", "FixedSizeList(4 x Int32)", "nested"],
  ["LargeList", "LargeList(Int32)", "nested"], ["LargeListView", "LargeListView(Int32)", "nested"], ["Struct", "Struct(\"a\": non-null Int32, \"b\": Utf8)", "nested"],
  ["Union", "Union(Sparse, 0: (\"a\": non-null Int32), 1: (\"b\": Utf8))", "nested"], ["Dictionary", "Dictionary(Int8, Utf8)", "text"],
  ["Decimal32", "Decimal32(9, 2)", "number"], ["Decimal64", "Decimal64(18, 2)", "number"],
  ["Decimal128", "Decimal128(38, 4)", "number"], ["Decimal256", "Decimal256(76, 8)", "number"],
  ["Map", "Map(\"entries\": non-null Struct(\"key\": non-null Utf8, \"value\": Int32), sorted)", "nested"], ["RunEndEncoded", "RunEndEncoded(\"run_ends\": non-null Int32, \"values\": Utf8)", "text"],
];

function makeTypeFixtures(sourceVocabulary: string, context: Exclude<TypeContext, "not-applicable">, authority: Authority, values: readonly TypeRoot[], group: "root" | "arrow-wrapper" = "root", defaultOrigin?: string): SemanticFixture[] {
  return values.map(([semanticRoot, visibleLabel, family, origin]) => ({
    id: `type::${sourceVocabulary}::${group}::${semanticRoot}`,
    domain: "data-type",
    sourceVocabulary,
    semanticRoot,
    semanticKey: `${sourceVocabulary}::${semanticRoot}`,
    markId: `data-type.${family}`,
    visibleLabel,
    authority,
    typeContext: context,
    family,
    boundary: "rendered",
    origin: origin ?? defaultOrigin,
    group,
  }));
}

const ROOT_TYPE_FIXTURES: readonly SemanticFixture[] = [
  ...makeTypeFixtures("parquet.physical", "physical", "source-declared", PARQUET_PHYSICAL),
  ...makeTypeFixtures("parquet.logical", "source-schema", "source-declared", PARQUET_LOGICAL, "root", "LogicalType"),
  ...makeTypeFixtures("parquet.logical", "source-schema", "source-declared", PARQUET_CONVERTED),
  ...makeTypeFixtures("parquet.logical", "source-schema", "adapter-derived", PARQUET_FALLBACKS),
  ...makeTypeFixtures("orc.type", "source-schema", "source-declared", ORC_TYPES),
  ...makeTypeFixtures("avro.schema", "source-schema", "source-declared", AVRO_SOURCE_TYPES),
  ...makeTypeFixtures("avro.schema", "source-schema", "adapter-derived", AVRO_DERIVED_TYPES),
  ...makeTypeFixtures("paimon.data-type", "source-schema", "adapter-derived", PAIMON_TYPES),
  ...makeTypeFixtures("arrow.data-type", "runtime", "runtime-observed", ARROW_ROOT_TYPES),
  ...makeTypeFixtures("csv-standard-v1", "read-contract", "product-contract", [["Utf8", "Utf8", "text"]]),
];

const ARROW_WRAPPERS: readonly TypeRoot[] = [
  ["Dictionary.binary", "Dictionary(Int16, Binary)", "binary"],
  ["Dictionary.number", "Dictionary(Int32, Decimal128(10, 2))", "number"], ["Dictionary.temporal", "Dictionary(Int64, Timestamp(µs))", "temporal"],
  ["Dictionary.boolean", "Dictionary(UInt8, Boolean)", "boolean"], ["Dictionary.nested", "Dictionary(UInt16, Struct(\"a\": non-null Int32, \"b\": Utf8))", "nested"], ["Dictionary.other", "Dictionary(Int8, Null)", "other"],
  ["RunEndEncoded.binary", "RunEndEncoded(\"run_ends\": non-null Int32, \"values\": Binary)", "binary"],
  ["RunEndEncoded.number", "RunEndEncoded(\"run_ends\": non-null Int64, \"values\": Int64)", "number"], ["RunEndEncoded.temporal", "RunEndEncoded(\"run_ends\": non-null Int32, \"values\": Date32)", "temporal"],
  ["RunEndEncoded.boolean", "RunEndEncoded(\"run_ends\": non-null Int16, \"values\": Boolean)", "boolean"], ["RunEndEncoded.nested", "RunEndEncoded(\"run_ends\": non-null Int32, \"values\": List(Int32))", "nested"], ["RunEndEncoded.other", "RunEndEncoded(\"run_ends\": non-null Int32, \"values\": Null)", "other"],
];

const TYPE_FIXTURES: readonly SemanticFixture[] = [
  ...ROOT_TYPE_FIXTURES,
  ...makeTypeFixtures("arrow.data-type", "runtime", "runtime-observed", ARROW_WRAPPERS, "arrow-wrapper"),
];

const PARAMETER_PRESSURE_FIXTURES: readonly SemanticFixture[] = makeTypeFixtures(
  "parquet.logical",
  "source-schema",
  "source-declared",
  PARQUET_PARAMETER_CASES,
);

function renderedFixture(id: string, domain: "value-encoding" | "codec", sourceVocabulary: string, semanticRoot: string, visibleLabel: string, family: EncodingFamily | CodecFamily, authority: Authority = "source-declared", note?: string): SemanticFixture {
  return {
    id,
    domain,
    sourceVocabulary,
    semanticRoot,
    semanticKey: `${sourceVocabulary}::${semanticRoot}`,
    markId: `${domain}.${family}`,
    visibleLabel,
    authority,
    typeContext: "not-applicable",
    family,
    boundary: "rendered",
    note,
    group: "known",
  };
}

function boundaryFixture(id: string, domain: "value-encoding" | "codec", sourceVocabulary: string, semanticRoot: string | null, visibleLabel: string, authority: Authority | null, boundary: Exclude<FixtureBoundary, "rendered">, family: EncodingFamily | CodecFamily | null, note: string): SemanticFixture {
  return {
    id,
    domain,
    sourceVocabulary,
    semanticRoot: semanticRoot ?? undefined,
    semanticKey: semanticRoot === null ? null : `${sourceVocabulary}::${semanticRoot}`,
    markId: family ? `${domain}.${family}` : null,
    visibleLabel,
    authority,
    typeContext: "not-applicable",
    family,
    boundary,
    note,
    group: "boundary",
  };
}

const ENCODING_FIXTURES: readonly SemanticFixture[] = [
  renderedFixture("enc-parquet-plain", "value-encoding", "parquet.encoding", "PLAIN", "PLAIN", "plain"),
  renderedFixture("enc-parquet-plain-dict", "value-encoding", "parquet.encoding", "PLAIN_DICTIONARY", "PLAIN_DICTIONARY", "dictionary"),
  renderedFixture("enc-parquet-rle-dict", "value-encoding", "parquet.encoding", "RLE_DICTIONARY", "RLE_DICTIONARY", "dictionary"),
  renderedFixture("enc-parquet-rle", "value-encoding", "parquet.encoding", "RLE", "RLE", "rle"),
  renderedFixture("enc-parquet-bit-packed", "value-encoding", "parquet.encoding", "BIT_PACKED", "BIT_PACKED", "bit-packed"),
  renderedFixture("enc-parquet-delta-binary", "value-encoding", "parquet.encoding", "DELTA_BINARY_PACKED", "DELTA_BINARY_PACKED", "delta"),
  renderedFixture("enc-parquet-delta-length", "value-encoding", "parquet.encoding", "DELTA_LENGTH_BYTE_ARRAY", "DELTA_LENGTH_BYTE_ARRAY", "delta"),
  renderedFixture("enc-parquet-delta-byte", "value-encoding", "parquet.encoding", "DELTA_BYTE_ARRAY", "DELTA_BYTE_ARRAY", "delta"),
  renderedFixture("enc-parquet-bss", "value-encoding", "parquet.encoding", "BYTE_STREAM_SPLIT", "BYTE_STREAM_SPLIT", "byte-stream-split"),
  renderedFixture("enc-orc-direct", "value-encoding", "orc.column-encoding", "DIRECT", "DIRECT", "direct"),
  renderedFixture("enc-orc-direct-v2", "value-encoding", "orc.column-encoding", "DIRECT_V2", "DIRECT_V2", "direct", "source-declared", "DIRECT_V2 remains direct; its RLEv2 internals do not become a Parquet RLE or delta mark."),
  renderedFixture("enc-orc-dict", "value-encoding", "orc.column-encoding", "DICTIONARY", "DICTIONARY", "dictionary"),
  renderedFixture("enc-orc-dict-v2", "value-encoding", "orc.column-encoding", "DICTIONARY_V2", "DICTIONARY_V2", "dictionary"),
  boundaryFixture("enc-page-unknown", "value-encoding", "parquet.page-header", "UNKNOWN", "UNKNOWN", "retained-with-loss", "retained-unknown", "other", "The Page helper retained bare UNKNOWN after losing the raw integer."),
  boundaryFixture("enc-avro-absent", "value-encoding", "avro.ocf", null, "No Value Encoding token", null, "absent", null, "Avro binary grammar is not a per-field OCF encoding token."),
  boundaryFixture("enc-csv-absent", "value-encoding", "csv-standard-v1", null, "No Value Encoding token", null, "absent", null, "CSV supplies a read/character contract, not this storage domain."),
  boundaryFixture("enc-paimon-absent", "value-encoding", "paimon.table", null, "No table-level Value Encoding token", null, "absent", null, "Use an admitted nested data-file Adapter instead."),
  boundaryFixture("enc-parquet-footer-reject", "value-encoding", "parquet.footer", null, "Unknown encoding enum", null, "rejected", null, "Pinned footer decoding rejects the unknown enum; zero mark is published."),
  boundaryFixture("enc-orc-reject", "value-encoding", "orc.column-encoding", null, "Unknown column encoding enum", null, "rejected", null, "ORC rejects Open; zero mark is published."),
];

const CODEC_KNOWN: readonly SemanticFixture[] = [
  renderedFixture("codec-pq-none", "codec", "parquet.codec", "UNCOMPRESSED", "UNCOMPRESSED", "uncompressed"),
  renderedFixture("codec-pq-snappy", "codec", "parquet.codec", "SNAPPY", "SNAPPY", "snappy"),
  renderedFixture("codec-pq-gzip", "codec", "parquet.codec", "GZIP", "GZIP", "gzip"),
  renderedFixture("codec-pq-lzo", "codec", "parquet.codec", "LZO", "LZO", "lzo"),
  renderedFixture("codec-pq-brotli", "codec", "parquet.codec", "BROTLI", "BROTLI", "brotli"),
  renderedFixture("codec-pq-lz4", "codec", "parquet.codec", "LZ4", "LZ4", "lz4-legacy", "source-declared", "Deprecated Parquet LZ4 framing; not LZ4_RAW."),
  renderedFixture("codec-pq-zstd", "codec", "parquet.codec", "ZSTD", "ZSTD", "zstd"),
  renderedFixture("codec-pq-lz4raw", "codec", "parquet.codec", "LZ4_RAW", "LZ4_RAW", "lz4-raw"),
  renderedFixture("codec-orc-none", "codec", "orc.compression", "NONE", "NONE", "uncompressed"),
  renderedFixture("codec-orc-zlib", "codec", "orc.compression", "ZLIB", "ZLIB", "zlib"),
  renderedFixture("codec-orc-snappy", "codec", "orc.compression", "SNAPPY", "SNAPPY", "snappy"),
  renderedFixture("codec-orc-lzo", "codec", "orc.compression", "LZO", "LZO", "lzo"),
  renderedFixture("codec-orc-lz4", "codec", "orc.compression", "LZ4", "LZ4", "lz4", "source-declared", "Exact ORC LZ4 is not deprecated Parquet LZ4 framing and not LZ4_RAW."),
  renderedFixture("codec-orc-zstd", "codec", "orc.compression", "ZSTD", "ZSTD", "zstd"),
  renderedFixture("codec-avro-null-explicit", "codec", "avro.codec", "null", "null", "uncompressed", "source-declared", "Explicit avro.codec metadata."),
  renderedFixture("codec-avro-deflate", "codec", "avro.codec", "deflate", "deflate", "deflate"),
  renderedFixture("codec-avro-snappy", "codec", "avro.codec", "snappy", "snappy", "snappy"),
  renderedFixture("codec-avro-zstandard", "codec", "avro.codec", "zstandard", "zstandard", "zstd"),
  renderedFixture("codec-avro-bzip2", "codec", "avro.codec", "bzip2", "bzip2", "bzip2"),
  renderedFixture("codec-avro-xz", "codec", "avro.codec", "xz", "xz", "xz"),
];

const CODEC_FIXTURES: readonly SemanticFixture[] = [
  ...CODEC_KNOWN,
  renderedFixture("codec-avro-null-effective", "codec", "avro.codec", "null", "null", "uncompressed", "indeterminate-effective", "Current payload proves effective null but erased explicit-versus-default presence."),
  boundaryFixture("codec-registry-other", "codec", "codec.registry", "other", "retained future codec", null, "registry-only", "other", "Total-registry fallback only; no current Adapter specimen."),
  boundaryFixture("codec-csv-absent", "codec", "csv-standard-v1", null, "No Compression Codec token", null, "absent", null, "CSV is not silently uncompressed."),
  boundaryFixture("codec-paimon-absent", "codec", "paimon.table", null, "No table-level Compression Codec token", null, "absent", null, "Use the nested data-file codec evidence."),
  boundaryFixture("codec-parquet-reject", "codec", "parquet.footer", null, "Unknown compression enum", null, "rejected", null, "Footer Open fails; zero mark."),
  boundaryFixture("codec-orc-reject", "codec", "orc.compression", null, "Unknown compression enum", null, "rejected", null, "ORC Open fails; zero mark."),
  boundaryFixture("codec-avro-reject", "codec", "avro.codec", null, "unknown codec name", null, "rejected", null, "Avro Open fails; zero mark."),
];

// Contract-only comparison: deliberately excluded from the 27 current Adapter
// boundaries until a presence-preserving Avro Adapter can prove this authority.
const CODEC_AVRO_NULL_SPECIFICATION_DEFAULT = renderedFixture(
  "codec-avro-null-specification-default-contract",
  "codec",
  "avro.codec",
  "null",
  "null",
  "uncompressed",
  "specification-default",
  "Future contract specimen only; not current Session evidence and not counted in 27.",
);

// Runtime-only lanes are non-applicable controls, not aliases for CSV and not
// part of the audited storage-format boundary inventories.
const ARROW_ENCODING_NOT_APPLICABLE = boundaryFixture(
  "enc-arrow-runtime-not-applicable",
  "value-encoding",
  "arrow.runtime",
  null,
  "No storage Value Encoding token",
  null,
  "absent",
  null,
  "Arrow Dictionary and RunEndEncoded are runtime layouts, not file Encoding evidence.",
);
const ARROW_CODEC_NOT_APPLICABLE = boundaryFixture(
  "codec-arrow-runtime-not-applicable",
  "codec",
  "arrow.runtime",
  null,
  "No storage Compression Codec token",
  null,
  "absent",
  null,
  "An Arrow batch has no storage Codec fact without its source Adapter evidence.",
);

const ENCODING_KNOWN_COUNT = ENCODING_FIXTURES.filter((item) => item.boundary === "rendered").length;
const CODEC_RENDERED_COUNT = CODEC_FIXTURES.filter((item) => item.boundary === "rendered").length;
const UNIQUE_TYPE_IDS = new Set(TYPE_FIXTURES.map((item) => item.id)).size;
const UNIQUE_CODEC_EXACT_KEYS = new Set(CODEC_KNOWN.map((item) => item.semanticKey)).size;
const CURRENT_SEMANTIC_FACTS = [...TYPE_FIXTURES, ...ENCODING_FIXTURES, ...CODEC_FIXTURES].filter((item) => item.boundary !== "absent" && item.boundary !== "rejected");
const INVALID_EXPLICIT_KEYS = CURRENT_SEMANTIC_FACTS.filter((item) => !item.semanticRoot || item.semanticKey !== `${item.sourceVocabulary}::${item.semanticRoot}`);

if (ROOT_TYPE_FIXTURES.length !== 158 || TYPE_FIXTURES.length !== 170 || UNIQUE_TYPE_IDS !== 170 || ENCODING_FIXTURES.length !== 19 || ENCODING_KNOWN_COUNT !== 13 || CODEC_KNOWN.length !== 20 || UNIQUE_CODEC_EXACT_KEYS !== 20 || CODEC_RENDERED_COUNT !== 21 || CODEC_FIXTURES.length !== 27 || INVALID_EXPLICIT_KEYS.length !== 0) {
  throw new Error(`Fixture contract drift: roots=${ROOT_TYPE_FIXTURES.length}, types=${TYPE_FIXTURES.length}, encodings=${ENCODING_FIXTURES.length}, codecKnown=${CODEC_KNOWN.length}, codecs=${CODEC_FIXTURES.length}, invalidExplicitKeys=${INVALID_EXPLICIT_KEYS.length}`);
}

const PROFILE_META: Record<OpticalProfile, { size: number; geometry: string }> = {
  "compact-12": { size: 12, geometry: "simplified core · open counters" },
  "compact-16": { size: 16, geometry: "wider apertures · one-pixel frame" },
  "presentation-24": { size: 24, geometry: "full family motif · balanced terminals" },
  "presentation-32": { size: 32, geometry: "full family motif · presentation detail" },
};

const PROFILES: readonly OpticalProfile[] = ["compact-12", "compact-16", "presentation-24", "presentation-32"];

function familyMeta(fixture: SemanticFixture): { label: string; dark: string; light: string } {
  if (!fixture.family) return { label: "Zero mark", dark: "#9299a3", light: "#666d76" };
  if (fixture.domain === "data-type") return TYPE_META[fixture.family as TypeFamily];
  if (fixture.domain === "value-encoding") return ENCODING_META[fixture.family as EncodingFamily];
  return CODEC_META[fixture.family as CodecFamily];
}

// Every profile-relative measure below is hand-tuned per profile rather than
// derived from one motif: compact-12 drops a stroke, compact-16 opens the
// counters, presentation-24 balances the terminals, presentation-32 adds the
// detail its caption claims. A single clamped constant made all four sizes the
// same drawing, which answered the optical-profile question by caption only.
export function TypeCore({ family, size }: { family: TypeFamily; size: number }): ReactNode {
  const center = size / 2;
  const inset = size <= 12 ? 3 : size <= 16 ? 4 : size <= 24 ? 6 : 8;
  const far = size - inset;
  const row = size <= 12 ? 2 : size <= 16 ? 3 : size <= 24 ? 4 : 5;
  const node = size <= 12 ? 1 : size <= 16 ? 1.4 : size <= 24 ? 2 : 2.6;
  const cell = center - inset - node * .5;
  if (family === "number") return <><circle cx={center} cy={center} r={center - inset} /><path d={`M${center - row} ${center + row * .5} L${center} ${center - row * .55} L${center + row} ${center + row * .6}`} /></>;
  if (family === "text") return <><path d={`M${inset} ${center - row} H${far}`} />{size > 12 && <path d={`M${inset} ${center} H${far - row * .7}`} />}<path d={size >= 32 ? `M${inset} ${center + row} H${center - node * .6} M${center + node * .6} ${center + row} H${far}` : `M${inset} ${center + row} H${far}`} /></>;
  if (family === "temporal") return <><circle cx={center} cy={center} r={center - inset} /><path d={`M${center} ${inset + 1} V${center} L${far - 1} ${center + 1}`} />{size >= 24 && <circle cx={center} cy={center} r={node * .35} />}</>;
  if (family === "boolean") return <><circle cx={center - row} cy={center} r={node} /><circle cx={center + row} cy={center} r={node} />{size >= 32 && <path d={`M${center - row} ${center + node * 2.2} H${center + row}`} />}</>;
  if (family === "nested") return <><circle cx={center} cy={inset + node} r={node} /><circle cx={inset + node} cy={far - node} r={node} /><circle cx={far - node} cy={far - node} r={node} /><path d={`M${center} ${inset + node * 2} V${center - node * .2} M${center} ${center - node * .2} L${inset + node} ${far - node * 2} M${center} ${center - node * .2} L${far - node} ${far - node * 2}`} />{size >= 32 && <><path d={`M${center} ${center - node * .2} V${far - node * 2}`} /><circle cx={center} cy={far - node} r={node * .6} /></>}</>;
  if (family === "binary") return <><rect x={inset} y={inset} width={cell} height={cell} /><rect x={center + node * .5} y={inset} width={cell} height={cell} /><rect x={inset} y={center + node * .5} width={cell} height={cell} /><rect x={center + node * .5} y={center + node * .5} width={cell} height={cell} /></>;
  return <><path d={`M${center} ${inset} L${far} ${center} L${center} ${far} L${inset} ${center} Z`} /><circle cx={center} cy={center} r={node * .6} /></>;
}

export function ContextFrame({ context, size }: { context: TypeContext; size: number }): ReactNode {
  const i = size <= 12 ? 1.1 : size <= 16 ? 1.4 : size <= 24 ? 2 : 2.5;
  const f = size - i;
  const arm = size <= 12 ? 2.4 : size <= 16 ? 3.2 : size <= 24 ? 4.8 : 6.4;
  if (context === "physical") return <path d={`M${i + arm} ${i} H${i} V${i + arm} M${f - arm} ${i} H${f} V${i + arm} M${i} ${f - arm} V${f} H${i + arm} M${f} ${f - arm} V${f} H${f - arm}`} />;
  if (context === "source-schema") return <path d={`M${i + arm} ${i} H${i} V${f} H${i + arm} M${f - arm} ${i} H${f} V${f} H${f - arm}`} />;
  if (context === "runtime") return <path d={`M${i + 1} ${i} V${f} M${f - 1} ${i} V${f} M${i + arm} ${f} H${f - arm}`} />;
  if (context === "read-contract") return <path d={`M${i} ${i + arm} V${i} H${f} V${i + arm} M${i + arm * .6} ${f} H${f - arm * .6}`} />;
  return null;
}

export function EncodingCore({ family, size }: { family: EncodingFamily; size: number }): ReactNode {
  const c = size / 2;
  const i = size <= 12 ? 2 : size <= 16 ? 2.5 : size <= 24 ? 4 : 5;
  const f = size - i;
  const span = f - i;
  const unit = span / 6;
  const half = size <= 12 ? 1.8 : size <= 16 ? 2.8 : size <= 24 ? 4.4 : 6;
  if (family === "plain") return <path d={`M${i} ${c} H${f}`} />;
  if (family === "direct") return <><path d={`M${i} ${c} H${f - unit}`} /><path d={`M${f - unit * 1.8} ${c - half} L${f} ${c} L${f - unit * 1.8} ${c + half}`} /></>;
  if (family === "dictionary") return <><rect x={i} y={c - half} width={unit * 2} height={half * 2} /><path d={`M${i + unit * 2.7} ${size <= 12 ? c : c - half * .62} H${f}`} />{size > 12 && <path d={`M${i + unit * 2.7} ${c + half * .62} H${f - unit}`} />}{size >= 24 && <path d={`M${i + unit * 2.7} ${c} H${f - unit * 2}`} />}</>;
  if (family === "rle") return <><path d={`M${i} ${c} H${i + unit} M${i + unit * 2} ${c} H${i + unit * 3.5} M${i + unit * 4.5} ${c} H${f}`} /><path d={`M${i + unit} ${c - half} V${c + half} M${i + unit * 3.5} ${c - half} V${c + half}`} /></>;
  if (family === "delta") return <path d={`M${i} ${c + half} L${c - unit} ${c} L${c + unit} ${c + unit * .55} L${f} ${c - half}`} />;
  if (family === "bit-packed") return <path d={`M${i} ${c - half} H${i + unit * 1.5} V${c + half} H${i + unit * 3} V${c - half} H${i + unit * 4.5} V${c + half} H${f}`} />;
  if (family === "byte-stream-split") return <><path d={`M${i} ${c - half * .6} H${c - unit} L${f} ${c - half}`} /><path d={`M${i} ${c + half * .6} H${c - unit} L${f} ${c + half}`} /></>;
  return <><path d={`M${i} ${c} H${f}`} strokeDasharray="2 2" /><circle cx={c} cy={c} r="1" /></>;
}

export function CodecCore({ family, size }: { family: CodecFamily; size: number }): ReactNode {
  const c = size / 2;
  const i = size <= 12 ? 1.5 : size <= 16 ? 2 : size <= 24 ? 3 : 4;
  const f = size - i;
  const x1 = i + Math.max(1.2, size * .1);
  const x2 = f - Math.max(1.2, size * .1);
  const span = x2 - x1;
  const half = size <= 12 ? 1.7 : size <= 16 ? 2.8 : size <= 24 ? 4.6 : 6.4;
  // The clamp lip is the namespace silhouette, so it is authored per profile
  // too. A literal 1px lip made the 32px clamp read as two bare uprights.
  const lip = size <= 12 ? 1 : size <= 16 ? 1.5 : size <= 24 ? 2.4 : 3.2;
  let motif: ReactNode;
  if (family === "uncompressed") {
    motif = <path d={`M${x1} ${c} H${x2}`} />;
  } else if (family === "zstd") {
    motif = <><path d={`M${x1} ${c + half * .7} L${x1 + span * .22} ${c - half * .7} L${c} ${c + half * .35} L${x1 + span * .78} ${c - half * .7} L${x2} ${c + half * .35}`} /><path d={`M${x1} ${c + half} H${x2}`} /></>;
  } else if (family === "snappy") {
    motif = <path d={`M${x1} ${c - half * .7} H${c} V${c + half * .7} H${x2} M${x1} ${c + half * .7} H${c - span * .06} V${c - half * .7} H${x2}`} />;
  } else if (family === "gzip") {
    motif = <><rect x={x1} y={c - half} width={span} height={half * 2} rx={Math.min(2, half)} />{size > 12 && <circle cx={x1 + span * .2} cy={c - half * .45} r={Math.max(.45, size * .035)} />}<path d={`M${c - span * .1} ${c} H${x2 - span * .12}`} />{size >= 24 && <path d={`M${x1 + span * .14} ${c + half * .5} H${x2 - span * .14}`} />}</>;
  } else if (family === "zlib") {
    motif = <><rect x={x1} y={c - half} width={span} height={half * 2} /><circle cx={c} cy={c} r={Math.max(1, half * .55)} /></>;
  } else if (family === "deflate") {
    motif = <><path d={`M${x1} ${c - half} L${c - span * .1} ${c} L${x1} ${c + half}`} /><path d={`M${x2} ${c - half} L${c + span * .1} ${c} L${x2} ${c + half}`} /></>;
  } else if (family === "brotli") {
    motif = <><circle cx={c} cy={c} r={half * .68} /><path d={`M${c} ${c - half * 1.35} V${c - half * .68} M${c + half * 1.35} ${c} H${c + half * .68} M${c} ${c + half * 1.35} V${c + half * .68} M${c - half * 1.35} ${c} H${c - half * .68}`} /></>;
  } else if (family === "lzo") {
    motif = <><circle cx={c - span * .2} cy={c} r={Math.max(1, span * .22)} /><circle cx={c + span * .2} cy={c} r={Math.max(1, span * .22)} /></>;
  } else if (family === "lz4-legacy") {
    motif = <><rect x={x1} y={c - half} width={span} height={half * 2} /><path d={`M${x1 + span * .12} ${c - half * .45} H${x2 - span * .12} M${x1 + span * .12} ${c + half * .45} H${x2 - span * .12} M${c} ${c - half} V${c + half}`} /></>;
  } else if (family === "lz4") {
    motif = <><path d={`M${x1} ${c + half * .7} L${x1 + span * .18} ${c - half * .7} M${c - span * .09} ${c + half * .7} L${c + span * .09} ${c - half * .7} M${x2 - span * .18} ${c + half * .7} L${x2} ${c - half * .7}`} /><path d={`M${x1} ${c + half} H${x2}`} /></>;
  } else if (family === "lz4-raw") {
    motif = <><rect x={x1} y={c - half} width={Math.max(.8, span * .22)} height={Math.max(.8, half * .65)} /><rect x={c - span * .11} y={c - half * .25} width={Math.max(.8, span * .22)} height={Math.max(.8, half * .65)} /><rect x={x2 - span * .22} y={c + half * .5} width={Math.max(.8, span * .22)} height={Math.max(.8, half * .65)} /><path d={`M${x1} ${c + half} H${x2}`} strokeDasharray="1 1" /></>;
  } else if (family === "bzip2") {
    motif = <><path d={`M${x1} ${c - half} H${c} V${c} H${x1} Z`} /><path d={`M${c} ${c} H${x2} V${c + half} H${c} Z`} /></>;
  } else if (family === "xz") {
    motif = <><path d={`M${x1} ${c - half} L${x2} ${c + half} M${x2} ${c - half} L${x1} ${c + half}`} /><path d={`M${x1} ${c} H${x2}`} /></>;
  } else {
    motif = <><path d={`M${c} ${c - half * 1.25} L${c + half} ${c} L${c} ${c + half * 1.25} L${c - half} ${c} Z`} strokeDasharray="2 1" /><circle cx={c} cy={c} r=".8" /></>;
  }
  return <>
    <path d={`M${i + lip} ${i} H${i - 1} V${f} H${i + lip} M${f - lip} ${i} H${f + 1} V${f} H${f - lip}`} />
    {motif}
    {size >= 32 && <circle cx={c} cy={c} r={half * .25} />}
  </>;
}

function SemanticGlyph({ fixture, profile = "compact-16" }: { fixture: SemanticFixture; profile?: OpticalProfile }): ReactNode {
  if (fixture.boundary === "absent" || fixture.boundary === "rejected") return null;
  const meta = familyMeta(fixture);
  const { size } = PROFILE_META[profile];
  const viewBox = `0 0 ${size} ${size}`;
  return (
    <svg
      className={`stg-glyph is-${fixture.domain} is-${profile}`}
      style={{ "--stg-glyph-dark": meta.dark, "--stg-glyph-light": meta.light } as CSSProperties}
      width={size}
      height={size}
      viewBox={viewBox}
      aria-hidden="true"
      focusable="false"
    >
      <g className="stg-family-core">
        {fixture.domain === "data-type" && <TypeCore family={fixture.family as TypeFamily} size={size} />}
        {fixture.domain === "value-encoding" && <EncodingCore family={fixture.family as EncodingFamily} size={size} />}
        {fixture.domain === "codec" && <CodecCore family={fixture.family as CodecFamily} size={size} />}
      </g>
      {fixture.domain === "data-type" && <g className="stg-context-frame"><ContextFrame context={fixture.typeContext} size={size} /></g>}
    </svg>
  );
}

function AuthorityBadge({ authority }: { authority: Authority }): ReactNode {
  const icon = authority === "source-declared" ? "codicon-file-binary"
    : authority === "specification-default" ? "codicon-book"
    : authority === "runtime-observed" ? "codicon-eye"
      : authority === "product-contract" ? "codicon-law"
        : authority === "adapter-derived" ? "codicon-symbol-method"
          : authority === "indeterminate-effective" ? "codicon-question"
            : "codicon-warning";
  return <span className={`stg-authority is-${authority}`} aria-label={`Authority ${authority}`}><i className={`codicon ${icon}`} aria-hidden="true" /><span>{authority}</span></span>;
}

function ContextBadge({ context }: { context: TypeContext }): ReactNode {
  return <span className={`stg-context-badge is-${context}`} aria-label={`Type context ${context}`}><i aria-hidden="true" /><span>{context}</span></span>;
}

function FixtureMark({ fixture, profile = "compact-16", labels = true }: { fixture: SemanticFixture; profile?: OpticalProfile; labels?: boolean }): ReactNode {
  const zero = fixture.boundary === "absent" || fixture.boundary === "rejected";
  return (
    <div className={`stg-fixture-mark is-${fixture.boundary}`} role="group" aria-label={labels ? `${fixture.visibleLabel}; ${fixture.semanticKey ?? "no semantic fact"}; ${fixture.markId ?? "zero semantic mark"}; ${fixture.sourceVocabulary}; ${fixture.typeContext}; ${fixture.authority ?? "no evidence authority"}; ${fixture.boundary}` : "Semantic mark; exact text, source, and namespace hidden"}>
      <span className="stg-glyph-cell">{zero ? <span className="stg-zero-output" aria-label="Zero semantic mark emitted">0 marks</span> : <SemanticGlyph fixture={fixture} profile={profile} />}</span>
      <span className={`stg-exact-copy ${labels ? "" : "is-hidden"}`}>
        <strong title={labels ? fixture.visibleLabel : undefined}>{labels ? fixture.visibleLabel : <span className="stg-hidden-bar" aria-hidden="true" />}</strong>
        <small>{labels ? fixture.markId ?? "zero semantic mark" : "text hidden"}</small>
      </span>
    </div>
  );
}

function TypedReadout({ title, value }: { title: string; value: unknown }): ReactNode {
  return <section className="stg-readout"><header><i className="codicon codicon-json" aria-hidden="true" /><strong>{title}</strong><span>explicit fixture · no string classifier</span></header><pre>{JSON.stringify(value, null, 2)}</pre></section>;
}

function VariantIntro({ eyebrow, title, children }: { eyebrow: string; title: string; children: ReactNode }): ReactNode {
  return <div className="stg-variant-intro"><div><span>{eyebrow}</span><h2>{title}</h2></div><p>{children}</p></div>;
}

function findType(sourceVocabulary: string, semanticRoot: string): SemanticFixture {
  const found = TYPE_FIXTURES.find((item) => item.sourceVocabulary === sourceVocabulary && item.semanticRoot === semanticRoot);
  if (!found) throw new Error(`Missing type fixture ${sourceVocabulary}:${semanticRoot}`);
  return found;
}

function findFixture(fixtures: readonly SemanticFixture[], id: string): SemanticFixture {
  const found = fixtures.find((item) => item.id === id);
  if (!found) throw new Error(`Missing fixture ${id}`);
  return found;
}

interface WorkbenchSource {
  readonly id: "parquet" | "parquet-wide" | "orc" | "avro" | "paimon" | "arrow" | "csv";
  readonly label: string;
  readonly file: string;
  readonly icon: string;
  readonly rows: readonly {
    readonly field: string;
    readonly primary?: SemanticFixture;
    readonly paired?: SemanticFixture;
    readonly rawEvidence?: {
      readonly visibleLabel: string;
      readonly sourceVocabulary: string;
      readonly authority: Authority;
    };
    readonly qualifier: string;
  }[];
  readonly encoding: SemanticFixture;
  readonly codec: SemanticFixture;
  readonly note: string;
}

// Forty fields of one real Parquet schema, reusing admitted parquet.physical
// and parquet.logical fixtures only. Five roomy demo rows could never answer
// the density half of the question: whether a seven-family palette still reads
// as orientation, or turns into noise, once it repeats down a scrolling schema
// at the 32px row height the status bar claims.
const WIDE_PARQUET_FIELDS: ReadonlyArray<readonly [field: string, physical: string, logical: string | null, qualifier: string]> = [
  ["ingest_id", "INT64", "Integer", "required · primary key"], ["ingest_seq", "INT32", "Integer", "required"],
  ["device_id", "BYTE_ARRAY", "String", "required"], ["device_class", "BYTE_ARRAY", "Enum", "dictionary column"],
  ["firmware", "BYTE_ARRAY", "String", "optional"], ["session_uuid", "FIXED_LEN_BYTE_ARRAY", "Uuid", "16-byte fixed"],
  ["trace_hash", "FIXED_LEN_BYTE_ARRAY", null, "physical only"], ["is_active", "BOOLEAN", null, "physical only"],
  ["is_synthetic", "BOOLEAN", null, "physical only"], ["captured_at", "INT64", "Timestamp", "UTC micros"],
  ["received_at", "INT64", "converted.TIMESTAMP_MILLIS", "converted annotation"], ["local_day", "INT32", "Date", "days since epoch"],
  ["wall_clock", "INT96", null, "legacy · no annotation"], ["shift_start", "INT32", "Time", "millis of day"],
  ["duration_ms", "INT32", "converted.INT_32", "converted annotation"], ["lat", "DOUBLE", null, "physical only"],
  ["lon", "DOUBLE", null, "physical only"], ["altitude_m", "FLOAT", null, "physical only"],
  ["temperature_c", "FIXED_LEN_BYTE_ARRAY", "Float16", "2-byte half float"], ["pressure_kpa", "DOUBLE", null, "physical only"],
  ["price", "FIXED_LEN_BYTE_ARRAY", "Decimal", "precision 10 · scale 2"], ["tax_rate", "INT32", "converted.DECIMAL", "converted decimal"],
  ["quantity", "INT32", "converted.UINT_32", "unsigned annotation"], ["retry_count", "INT32", "converted.UINT_8", "unsigned annotation"],
  ["checksum", "INT64", "converted.UINT_64", "unsigned annotation"], ["payload", "BYTE_ARRAY", null, "opaque bytes · no inference"],
  ["thumbnail", "BYTE_ARRAY", null, "opaque bytes"], ["notes", "BYTE_ARRAY", "converted.UTF8", "converted UTF8"],
  ["locale", "BYTE_ARRAY", "String", "source-schema"], ["tags", "GROUP", "List", "three-level list"],
  ["attributes", "GROUP", "Map", "key/value group"], ["address", "GROUP", "converted.MAP_KEY_VALUE", "legacy map group"],
  ["geo_point", "BYTE_ARRAY", "Geometry", "crs unset"], ["geo_area", "BYTE_ARRAY", "Geography", "crs and algorithm unset"],
  ["raw_json", "BYTE_ARRAY", "Json", "nested family"], ["raw_bson", "BYTE_ARRAY", "Bson", "nested family"],
  ["variant_col", "GROUP", "Variant", "specification version 1"], ["legacy_flag", "INT32", "_Unknown", "unknown annotation · field 99"],
  ["reserved", "BYTE_ARRAY", "Unknown", "known-other mark"], ["interval_col", "FIXED_LEN_BYTE_ARRAY", "converted.INTERVAL", "12-byte interval"],
];

const WIDE_PARQUET_ROWS: WorkbenchSource["rows"] = WIDE_PARQUET_FIELDS.map(([field, physical, logical, qualifier]) => ({
  field,
  primary: findType("parquet.physical", physical),
  paired: logical ? findType("parquet.logical", logical) : undefined,
  qualifier,
}));

const WORKBENCH_SOURCES: readonly WorkbenchSource[] = [
  {
    id: "parquet",
    label: "Parquet",
    file: "sales_2026.parquet",
    icon: "codicon-symbol-file",
    rows: [
      { field: "order_id", primary: findType("parquet.physical", "INT32"), paired: findType("parquet.logical", "Integer"), qualifier: "required · valid INT32 + Integer(32) pair" },
      { field: "customer", primary: findType("parquet.physical", "BYTE_ARRAY"), paired: findType("parquet.logical", "String"), qualifier: "optional · valid bytes + String pair" },
      { field: "created_at", primary: findType("parquet.physical", "INT64"), paired: findType("parquet.logical", "Timestamp"), qualifier: "valid INT64 + Timestamp(MICROS) pair" },
      { field: "legacy_clock", primary: findType("parquet.physical", "INT96"), qualifier: "legacy physical only · no automatic annotation" },
      { field: "trace_id", primary: findType("parquet.physical", "FIXED_LEN_BYTE_ARRAY"), paired: findType("parquet.logical", "Uuid"), qualifier: "valid fixed binary + UUID pair" },
    ],
    encoding: findFixture(ENCODING_FIXTURES, "enc-parquet-rle-dict"),
    codec: findFixture(CODEC_FIXTURES, "codec-pq-zstd"),
    note: "Physical and logical are simultaneous typed facts; the logical family does not repaint the physical mark.",
  },
  {
    id: "parquet-wide",
    label: "Parquet · 40 fields",
    file: "telemetry_wide.parquet",
    icon: "codicon-symbol-file",
    rows: WIDE_PARQUET_ROWS,
    encoding: findFixture(ENCODING_FIXTURES, "enc-parquet-delta-binary"),
    codec: findFixture(CODEC_FIXTURES, "codec-pq-snappy"),
    note: "Density case: forty fields at the claimed 32px row height, so the repeated seven-family palette can be judged as signal or as noise.",
  },
  {
    id: "orc",
    label: "ORC",
    file: "events.orc",
    icon: "codicon-symbol-file",
    rows: [
      { field: "event_code", primary: findType("orc.type", "BYTE"), qualifier: "source-schema · column 1" },
      { field: "message", primary: findType("orc.type", "STRING"), qualifier: "source-schema · column 2" },
      { field: "occurred_at", primary: findType("orc.type", "TIMESTAMP_INSTANT"), qualifier: "source-schema · UTC instant" },
      { field: "attributes", primary: findType("orc.type", "MAP"), qualifier: "source-schema · child 4" },
      { field: "payload", primary: findType("orc.type", "BINARY"), qualifier: "source-schema · column 9" },
    ],
    encoding: findFixture(ENCODING_FIXTURES, "enc-orc-direct-v2"),
    codec: findFixture(CODEC_FIXTURES, "codec-orc-zlib"),
    note: "DIRECT_V2 is the direct family. Its RLEv2 modes do not become a file-level RLE or delta glyph.",
  },
  {
    id: "avro",
    label: "Avro",
    file: "clicks.avro",
    icon: "codicon-symbol-file",
    rows: [
      { field: "session_id", primary: findType("avro.schema", "fixed"), qualifier: "source-schema · no retained logicalType" },
      { field: "payload", primary: findType("avro.schema", "bytes"), qualifier: "source-schema · no decimal inference" },
      { field: "referer", primary: findType("avro.schema", "string"), qualifier: "source-schema" },
      { field: "choice", primary: findType("avro.schema", "union"), qualifier: "adapter-derived array root" },
      { field: "ref", primary: findType("avro.schema", "named-fullname"), qualifier: "source-declared open fullname" },
    ],
    encoding: findFixture(ENCODING_FIXTURES, "enc-avro-absent"),
    codec: findFixture(CODEC_FIXTURES, "codec-avro-null-effective"),
    note: "Effective null is known, but the current payload erased whether avro.codec was explicit or specification-defaulted.",
  },
  {
    id: "paimon",
    label: "Paimon",
    file: "orders · snapshot 42",
    icon: "codicon-table",
    rows: [
      { field: "order_id · Debug projection", primary: findType("paimon.data-type", "Int"), qualifier: "adapter-derived typed projection" },
      { field: "order_id · raw Schema", rawEvidence: { visibleLabel: "INT", sourceVocabulary: "paimon.schema-json", authority: "source-declared" }, qualifier: "separate raw Evidence · zero family lookup" },
      { field: "tags", primary: findType("paimon.data-type", "Multiset"), qualifier: "adapter-derived" },
      { field: "embedding", primary: findType("paimon.data-type", "Vector"), qualifier: "adapter-derived · length stays text" },
      { field: "payload", primary: findType("paimon.data-type", "Blob"), qualifier: "adapter-derived" },
    ],
    encoding: findFixture(ENCODING_FIXTURES, "enc-paimon-absent"),
    codec: findFixture(CODEC_FIXTURES, "codec-paimon-absent"),
    note: "Table-level absence does not erase nested Parquet/ORC/Avro evidence; it emits no table-level mark.",
  },
  {
    id: "arrow",
    label: "Arrow runtime",
    file: "Preview · batch 0",
    icon: "codicon-preview",
    rows: [
      { field: "city", primary: findType("arrow.data-type", "Dictionary"), qualifier: "Dictionary wrapper inherits Utf8 family" },
      { field: "payload", primary: TYPE_FIXTURES[158], qualifier: "Dictionary wrapper inherits Binary family" },
      { field: "price", primary: TYPE_FIXTURES[159], qualifier: "Dictionary wrapper inherits Decimal family" },
      { field: "state", primary: TYPE_FIXTURES[167], qualifier: "RunEndEncoded wrapper inherits Boolean family" },
      { field: "events", primary: TYPE_FIXTURES[168], qualifier: "RunEndEncoded wrapper inherits List family" },
    ],
    encoding: ARROW_ENCODING_NOT_APPLICABLE,
    codec: ARROW_CODEC_NOT_APPLICABLE,
    note: "Dictionary and RunEndEncoded are Arrow runtime layouts, not automatic Parquet/ORC Value Encoding marks.",
  },
  {
    id: "csv",
    label: "CSV contract",
    file: "inventory.csv",
    icon: "codicon-symbol-file",
    rows: [
      { field: "sku", primary: findType("csv-standard-v1", "Utf8"), qualifier: "product read contract" },
      { field: "description", primary: findType("csv-standard-v1", "Utf8"), qualifier: "product read contract" },
      { field: "quantity", primary: findType("csv-standard-v1", "Utf8"), qualifier: "still text; no inference" },
      { field: "updated_at", primary: findType("csv-standard-v1", "Utf8"), qualifier: "still text; no inference" },
      { field: "notes", primary: findType("csv-standard-v1", "Utf8"), qualifier: "UTF-8 character contract separate" },
    ],
    encoding: findFixture(ENCODING_FIXTURES, "enc-csv-absent"),
    codec: findFixture(CODEC_FIXTURES, "codec-csv-absent"),
    note: "CSV absence is honest: no Value Encoding mark and no Codec mark. It never defaults to PLAIN or UNCOMPRESSED.",
  },
];

// One line, 32px, six columns. The context chip is deliberately gone from the
// row: the colorless frame is drawn on the 16px mark itself, and the legend
// under the table decodes it. Authority keeps its exact words but moves to its
// own column, because wrapping mark + context chip + authority chip inside the
// evidence cell was what forced the row to 76px.
function WorkbenchSchemaRow({ row }: { row: WorkbenchSource["rows"][number] }): ReactNode {
  const primaryAuthority = row.primary?.authority ?? row.rawEvidence?.authority ?? null;
  return <div className="stg-schema-row">
    <div className="stg-field-name"><i className="codicon codicon-symbol-field" aria-hidden="true" /><strong>{row.field}</strong><small>{row.qualifier}</small></div>
    <div className="stg-type-cell">{row.primary ? <FixtureMark fixture={row.primary} /> : row.rawEvidence ? <div className="stg-raw-evidence" role="group" aria-label={`${row.rawEvidence.visibleLabel}; raw ${row.rawEvidence.sourceVocabulary}; ${row.rawEvidence.authority}; zero semantic family lookup`}><span>RAW</span><strong>{row.rawEvidence.visibleLabel}</strong><small>{row.rawEvidence.sourceVocabulary} · 0 glyph lookups</small></div> : null}</div>
    <div className="stg-authority-cell">{primaryAuthority && <AuthorityBadge authority={primaryAuthority} />}</div>
    <div className="stg-pair-arrow">{row.paired ? <><i className="codicon codicon-arrow-right" aria-hidden="true" /><span>logical</span></> : <span>single fact</span>}</div>
    <div className="stg-type-cell is-paired">{row.paired ? <FixtureMark fixture={row.paired} /> : <span className="stg-no-pair">No second type fact</span>}</div>
    <div className="stg-authority-cell">{row.paired?.authority && <AuthorityBadge authority={row.paired.authority} />}</div>
  </div>;
}

function WorkbenchVariant(): ReactNode {
  const [sourceId, setSourceId] = useState<WorkbenchSource["id"]>("parquet");
  // Tone is the page's, not this panel's — a light specimen has to be judged on
  // a light page, not as a bright island inside a dark shell.
  const { tone, setTone } = useSurfaceTone();
  const source = WORKBENCH_SOURCES.find((item) => item.id === sourceId) ?? WORKBENCH_SOURCES[0];

  return <section className="stg-variant stg-variant-a">
    <VariantIntro eyebrow="A · recommended in context" title="Typed storage semantics at Workbench density">
      Family color is orientation only. Exact token, source vocabulary, context, and authority remain visible in the schema table; Encoding and Codec keep distinct silhouettes.
    </VariantIntro>
    <div className="stg-source-toolbar">
      <div role="group" aria-label="Source fixtures">{WORKBENCH_SOURCES.map((item) => <button key={item.id} type="button" aria-pressed={item.id === sourceId} className={item.id === sourceId ? "is-active" : ""} onClick={() => setSourceId(item.id)}><i className={`codicon ${item.icon}`} aria-hidden="true" />{item.label}</button>)}</div>
      <div role="group" aria-label="Surface tone"><button type="button" aria-pressed={tone === "light"} className={tone === "light" ? "is-active" : ""} onClick={() => setTone("light")}>Light</button><button type="button" aria-pressed={tone === "dark"} className={tone === "dark" ? "is-active" : ""} onClick={() => setTone("dark")}>Dark</button></div>
    </div>
    <div className={`stg-workbench is-${tone}`}>
      <div className="stg-titlebar"><span>Prisena</span><strong>{source.file}</strong><div><i className="codicon codicon-layout" aria-hidden="true" /><i className="codicon codicon-settings-gear" aria-hidden="true" /></div></div>
      <div className="stg-workbench-body">
        <aside className="stg-explorer" aria-label="Open targets"><header>EXPLORER <i className="codicon codicon-ellipsis" aria-hidden="true" /></header><div className="stg-explorer-group"><i className="codicon codicon-chevron-down" aria-hidden="true" />OPEN TARGETS</div>{WORKBENCH_SOURCES.map((item) => <button type="button" key={item.id} aria-pressed={item.id === sourceId} className={item.id === sourceId ? "is-active" : ""} onClick={() => setSourceId(item.id)}><i className={`codicon ${item.icon}`} aria-hidden="true" /><span><strong>{item.file}</strong><small>{item.label}</small></span></button>)}</aside>
        <section className="stg-editor" aria-label="Schema inspector">
          <header className="stg-editor-tab"><i className={`codicon ${source.icon}`} aria-hidden="true" />{source.file}<i className="codicon codicon-close" aria-hidden="true" /></header>
          <div className="stg-breadcrumb"><span>Structure</span><i className="codicon codicon-chevron-right" aria-hidden="true" /><span>Schema</span><i className="codicon codicon-chevron-right" aria-hidden="true" /><strong>Fields</strong></div>
          <section className="stg-schema-table">
            <header><div>FIELD</div><div>PRIMARY EVIDENCE</div><div>AUTHORITY</div><div>PAIR</div><div>PAIRED TYPE FACT</div><div>AUTHORITY</div></header>
            {source.rows.map((row) => <WorkbenchSchemaRow key={row.field} row={row} />)}
          </section>
          <div className="stg-context-legend"><strong>Colorless context frames</strong>{(["physical", "source-schema", "runtime", "read-contract"] as const).map((context) => <ContextBadge key={context} context={context} />)}<span>In-row the frame is read off the mark; context never changes family color.</span></div>
        </section>
        <aside className="stg-storage-rail" aria-label="Storage semantics">
          <header>STORAGE SEMANTICS</header>
          <section><span>VALUE ENCODING</span><FixtureMark fixture={source.encoding} profile="presentation-24" />{source.encoding.authority ? <AuthorityBadge authority={source.encoding.authority} /> : <span className="stg-boundary-badge">{source.encoding.boundary}</span>}<p>{source.encoding.note ?? "Exact source token retained."}</p></section>
          <section><span>COMPRESSION CODEC</span><FixtureMark fixture={source.codec} profile="presentation-24" />{source.codec.authority ? <AuthorityBadge authority={source.codec.authority} /> : <span className="stg-boundary-badge">{source.codec.boundary}</span>}<p>{source.codec.note ?? "Exact source identity retained."}</p></section>
          <section className="stg-source-note"><span>SOURCE CONTRACT</span><p>{source.note}</p></section>
        </aside>
      </div>
      <footer><span><i className="codicon codicon-git-branch" aria-hidden="true" /> ticket/210</span><span>Exact text stays authoritative</span><span>{source.rows.length} schema rows · 32px · headers 28px</span></footer>
    </div>
    <TypedReadout title="Workbench fixture state" value={{ source: source.id, tone, rows: source.rows, valueEncoding: source.encoding, compressionCodec: source.codec }} />
  </section>;
}

function domainFixtures(domain: SemanticDomain): readonly SemanticFixture[] {
  if (domain === "data-type") return TYPE_FIXTURES;
  if (domain === "value-encoding") return ENCODING_FIXTURES;
  return CODEC_FIXTURES;
}

function AtlasRow({ fixture }: { fixture: SemanticFixture }): ReactNode {
  const meta = familyMeta(fixture);
  return <div className={`stg-atlas-row is-${fixture.boundary}`} role="group" aria-label={`${fixture.visibleLabel}; ${fixture.semanticKey ?? "no semantic fact"}; ${fixture.sourceVocabulary}; ${fixture.authority ?? "no evidence authority"}; ${fixture.markId ?? "zero semantic mark"}`}>
    <span className="stg-atlas-glyph">{fixture.boundary === "absent" || fixture.boundary === "rejected" ? <span className="stg-zero-output">0 marks</span> : <SemanticGlyph fixture={fixture} profile="compact-16" />}</span>
    <span className="stg-atlas-exact"><strong title={fixture.visibleLabel}>{fixture.visibleLabel}</strong><small>{fixture.semanticKey ?? "no semantic fact"}</small><small>{fixture.markId ?? "zero semantic mark"}</small></span>
    <span className="stg-atlas-source"><strong>{fixture.sourceVocabulary}</strong>{fixture.origin && <small>{fixture.origin}</small>}</span>
    <ContextBadge context={fixture.typeContext} />
    {fixture.authority ? <AuthorityBadge authority={fixture.authority} /> : <span className="stg-boundary-badge">no Evidence authority</span>}
    <span className="stg-atlas-family">{meta.label}</span>
    <span className="stg-atlas-boundary">{fixture.boundary}</span>
  </div>;
}

function domainFamilies(domain: SemanticDomain): readonly string[] {
  if (domain === "data-type") return Object.keys(TYPE_META);
  if (domain === "value-encoding") return Object.keys(ENCODING_META);
  return Object.keys(CODEC_META);
}

function OpticalProfileMatrix({ domain }: { domain: SemanticDomain }): ReactNode {
  const fixtures = domainFixtures(domain);
  const specimens = domainFamilies(domain).map((family) => {
    const fixture = fixtures.find((item) => item.family === family && item.boundary !== "absent" && item.boundary !== "rejected");
    if (!fixture) throw new Error(`Missing ${domain} optical specimen for ${family}`);
    return fixture;
  });
  return <section className="stg-optical-matrix"><header><div><strong>{specimens.length} families × four explicit profiles</strong><span>Every admitted markId is reachable; exact text remains adjacent.</span></div><div className="stg-matrix-profile-head">{PROFILES.map((profile) => <span key={profile}>{profile}<small>{PROFILE_META[profile].size}px</small></span>)}</div></header><div>{specimens.map((fixture) => <div className="stg-matrix-row" key={fixture.markId} role="group" aria-label={`${fixture.visibleLabel}; ${fixture.markId}; four optical profiles`}><span className="stg-matrix-identity"><strong title={fixture.visibleLabel}>{fixture.visibleLabel}</strong><small>{fixture.markId}</small><small>{fixture.semanticKey}</small></span>{PROFILES.map((profile) => <span className="stg-matrix-cell" key={profile}><SemanticGlyph fixture={fixture} profile={profile} /><small>{PROFILE_META[profile].geometry}</small></span>)}</div>)}</div><p>These are profile-specific parametric candidates. Production still requires independently authored, tracked SVG masters for every admitted ID/profile.</p></section>;
}

function ParameterPressureStrip(): ReactNode {
  return <section className="stg-parameter-strip"><header><strong>Parameter pressure · outside 158 roots</strong><span>exact qualifiers do not create families</span></header><div>{PARAMETER_PRESSURE_FIXTURES.map((fixture) => <div key={fixture.semanticKey} role="group" aria-label={`${fixture.visibleLabel}; ${fixture.markId}`}><SemanticGlyph fixture={fixture} profile="compact-12" /><code>{fixture.visibleLabel}</code><span>{fixture.markId}</span></div>)}</div></section>;
}

function CodecRelationshipGraph(): ReactNode {
  return <section className="stg-codec-graph"><header><strong>Candidate ancestry only</strong><span>#213 locks global color</span></header><div className="stg-graph-lanes">
    <div><span>no compression · 3 exact</span><b>Parquet · UNCOMPRESSED</b><b>ORC · NONE</b><b>Avro · null</b></div>
    <div><span>Snappy · 3 exact</span><b>Parquet · SNAPPY</b><b>ORC · SNAPPY</b><b>Avro · snappy</b></div>
    <div><span>DEFLATE ancestry · 3 exact</span><b className="is-gzip">Parquet · GZIP</b><b className="is-zlib">ORC · ZLIB</b><b className="is-deflate">Avro · deflate</b></div>
    <div><span>Zstandard · 3 exact</span><b>Parquet · ZSTD</b><b>ORC · ZSTD</b><b>Avro · zstandard</b></div>
    <div><span>LZO · 2 exact</span><b className="is-lzo">Parquet · LZO</b><b className="is-lzo">ORC · LZO</b></div>
    <div><span>LZ4 lineage · 3 exact</span><b className="is-lz4">Parquet · LZ4 legacy</b><b className="is-lz4">ORC · LZ4</b><b className="is-lz4raw">Parquet · LZ4_RAW</b></div>
    <div><span>independent motifs · 3 exact</span><b>Parquet · BROTLI</b><b>Avro · bzip2</b><b>Avro · xz</b></div>
  </div><p>All 20 exact codec identities remain source-scoped. Relationship is test material, never an identity merge or source-dependent mark geometry.</p></section>;
}

function AtlasVariant(): ReactNode {
  const [domain, setDomain] = useState<SemanticDomain>("data-type");
  const { tone, setTone } = useSurfaceTone();
  const [query, setQuery] = useState("");
  const [family, setFamily] = useState("all");
  const fixtures = domainFixtures(domain);
  const families = domain === "data-type" ? Object.keys(TYPE_META) : domain === "value-encoding" ? Object.keys(ENCODING_META) : Object.keys(CODEC_META);
  const filtered = useMemo(() => fixtures.filter((item) => {
    const queryMatch = !query || `${item.visibleLabel} ${item.sourceVocabulary} ${item.semanticKey} ${item.authority}`.toLowerCase().includes(query.toLowerCase());
    return queryMatch && (family === "all" || item.family === family);
  }), [family, fixtures, query]);
  useEffect(() => setFamily("all"), [domain]);

  return <section className="stg-variant stg-variant-b">
    <VariantIntro eyebrow="B · typed atlas" title="Every admitted fixture stays reachable and countable">
      Namespace tabs change the data contract, not just the palette. All 170 Type, 19 Encoding, and 27 Codec boundaries mount in their selected lane and remain filterable.
    </VariantIntro>
    <div className={`stg-atlas is-${tone}`}>
      <header className="stg-atlas-topbar">
        <div role="group" aria-label="Semantic namespaces">
          <button type="button" aria-pressed={domain === "data-type"} className={domain === "data-type" ? "is-active" : ""} onClick={() => setDomain("data-type")}><i className="codicon codicon-symbol-value" aria-hidden="true" />Data Type <b>170</b></button>
          <button type="button" aria-pressed={domain === "value-encoding"} className={domain === "value-encoding" ? "is-active" : ""} onClick={() => setDomain("value-encoding")}><i className="codicon codicon-git-compare" aria-hidden="true" />Value Encoding <b>19</b></button>
          <button type="button" aria-pressed={domain === "codec"} className={domain === "codec" ? "is-active" : ""} onClick={() => setDomain("codec")}><i className="codicon codicon-compress" aria-hidden="true" />Codec <b>27</b></button>
        </div>
        <div role="group" aria-label="Atlas tone"><button type="button" aria-pressed={tone === "light"} className={tone === "light" ? "is-active" : ""} onClick={() => setTone("light")}>Light</button><button type="button" aria-pressed={tone === "dark"} className={tone === "dark" ? "is-active" : ""} onClick={() => setTone("dark")}>Dark</button></div>
      </header>
      <div className="stg-atlas-body">
        <aside className="stg-atlas-filter" aria-label="Typed fixture filters"><header><i className="codicon codicon-filter" aria-hidden="true" /><strong>Typed filter</strong></header><label><span>Exact / source / authority</span><input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Filter fixtures" /></label><label><span>Family candidate</span><select value={family} onChange={(event) => setFamily(event.target.value)}><option value="all">All families</option>{families.map((item) => <option key={item} value={item}>{item}</option>)}</select></label><dl><dt>Selected namespace</dt><dd>{domain}</dd><dt>Mounted fixtures</dt><dd>{fixtures.length}</dd><dt>Visible after filter</dt><dd>{filtered.length}</dd><dt>Classifier</dt><dd>typed Adapter key</dd></dl><div className="stg-count-proof"><strong>{domain === "data-type" ? "158 + 12" : domain === "value-encoding" ? "13 + 1 + 3 + 2" : "20 + 1 + 1 + 2 + 3"}</strong><span>{domain === "data-type" ? "roots + Arrow wrappers" : domain === "value-encoding" ? "known + retained + absent + reject" : "known + Avro null authority + registry + absent + reject"}</span></div></aside>
        <section className="stg-atlas-lane" aria-label="Semantic fixture atlas">
          <OpticalProfileMatrix domain={domain} />
          {domain === "data-type" && <ParameterPressureStrip />}
          <div className="stg-atlas-table"><header><span>MARK</span><span>EXACT TOKEN / KEY</span><span>SOURCE VOCABULARY</span><span>TYPE CONTEXT</span><span>AUTHORITY</span><span>FAMILY</span><span>BOUNDARY</span></header><div className="stg-atlas-scroll">{filtered.map((fixture) => <AtlasRow key={fixture.id} fixture={fixture} />)}{filtered.length === 0 && <p className="stg-empty-filter">No typed fixture matches this filter.</p>}</div></div>
        </section>
        <aside className="stg-atlas-relationships" aria-label="Codec relationships and registry rules"><CodecRelationshipGraph /><section className="stg-atlas-rule"><i className="codicon codicon-lock" aria-hidden="true" /><strong>Identity never collapses</strong><p>GZIP ≠ ZLIB ≠ deflate. Parquet legacy LZ4 ≠ ORC LZ4 ≠ LZ4_RAW. ZSTD and zstandard remain source-owned exact identities.</p></section><section className="stg-atlas-rule"><i className="codicon codicon-symbol-namespace" aria-hidden="true" /><strong>Three silhouettes first</strong><p>Type is a value core; Encoding is a flow frame; Codec is a compression clamp. Exact text remains beside every SVG.</p></section><section className="stg-atlas-rule"><i className="codicon codicon-type-hierarchy" aria-hidden="true" /><strong>Arrow wrapper net +12</strong><p>The root inventory already includes one text Dictionary and one text RunEndEncoded. Twelve additional cases cover the other six families for each wrapper: 14 total, seven families twice.</p></section><section className="stg-atlas-rule"><i className="codicon codicon-book" aria-hidden="true" /><strong>Authority vocabulary</strong><p><code>specification-default</code> is admitted for a future presence-preserving Adapter. Current Avro effective null stays <code>indeterminate-effective</code>.</p></section></aside>
      </div>
    </div>
    <TypedReadout title="Atlas fixture state" value={{ domain, tone, query, family, coverage: { dataType: { roots: ROOT_TYPE_FIXTURES.length, arrowWrapperRootsAlreadyCounted: 2, arrowWrapperNetAdditional: ARROW_WRAPPERS.length, arrowWrapperAllFamiliesTotal: 14, total: TYPE_FIXTURES.length, parameterPressureOutsideCount: PARAMETER_PRESSURE_FIXTURES.length }, valueEncoding: { total: ENCODING_FIXTURES.length }, codec: { knownExact: CODEC_KNOWN.length, renderedWithAvroAuthorityPair: 21, visualCandidates: Object.keys(CODEC_META).length, totalBoundary: CODEC_FIXTURES.length } }, visibleFixtureIds: filtered.map((item) => item.id) }} />
  </section>;
}

interface CollisionEntry {
  readonly label: string;
  readonly fixture?: SemanticFixture;
  readonly zeroReason?: string;
}

interface CollisionCase {
  readonly id: string;
  readonly title: string;
  readonly risk: string;
  readonly entries: readonly CollisionEntry[];
}

function entry(fixture: SemanticFixture, label?: string): CollisionEntry {
  return { label: label ?? fixture.visibleLabel, fixture };
}

function zero(label: string, zeroReason: string): CollisionEntry {
  return { label, zeroReason };
}

const COLLISIONS: readonly CollisionCase[] = [
  { id: "int96-timestamp", title: "Legacy physical vs temporal meaning", risk: "INT96 stays number/physical; Timestamp is temporal/source-schema. This is a conceptual collision, not a claimed legal pair.", entries: [entry(findType("parquet.physical", "INT96")), entry(findType("parquet.logical", "Timestamp"))] },
  { id: "bytes-string", title: "Container bytes vs String", risk: "BYTE_ARRAY is binary; String annotation is text. Both may appear as a pair.", entries: [entry(findType("parquet.physical", "BYTE_ARRAY")), entry(findType("parquet.logical", "String"))] },
  { id: "fixed-decimal-uuid", title: "Fixed binary, Decimal, Uuid", risk: "The same physical container can carry different logical semantics.", entries: [entry(findType("parquet.physical", "FIXED_LEN_BYTE_ARRAY")), entry(findType("parquet.logical", "Decimal")), entry(findType("parquet.logical", "Uuid"))] },
  { id: "orc-byte", title: "ORC BYTE vs Parquet BYTE_ARRAY", risk: "ORC BYTE is numeric; Parquet BYTE_ARRAY is binary.", entries: [entry(findType("orc.type", "BYTE")), entry(findType("parquet.physical", "BYTE_ARRAY"))] },
  { id: "avro-bytes-fixed", title: "Avro bytes / fixed without decimal", risk: "Prisena does not retain logicalType, so both remain binary.", entries: [entry(findType("avro.schema", "bytes")), entry(findType("avro.schema", "fixed")), zero("decimal glyph", "Not emitted: logicalType is not retained in the current node contract.")] },
  { id: "arrow-wrappers", title: "Arrow wrappers vs file encoding", risk: "Dictionary and RunEndEncoded inherit value Type family; neither emits file Encoding.", entries: [entry(findType("arrow.data-type", "Dictionary")), entry(findType("arrow.data-type", "RunEndEncoded")), entry(findFixture(ENCODING_FIXTURES, "enc-parquet-rle-dict"))] },
  { id: "type-family-sentinels", title: "Boolean and nested Type families", risk: "Boolean and nested retain distinct value-core motifs at every profile.", entries: [entry(findType("orc.type", "BOOLEAN")), entry(findType("orc.type", "STRUCT")), entry(findType("paimon.data-type", "Vector"))] },
  { id: "type-context-frames", title: "Four Data Type context frames", risk: "Physical, source-schema, runtime, and read-contract remain colorless context frames around stable family cores.", entries: [entry(findType("parquet.physical", "INT32")), entry(findType("parquet.logical", "Integer")), entry(findType("arrow.data-type", "Int32")), entry(findType("csv-standard-v1", "Utf8"))] },
  { id: "dictionary-rle", title: "Dictionary identities vs RLE", risk: "PLAIN_DICTIONARY and RLE_DICTIONARY share dictionary; RLE remains RLE.", entries: [entry(findFixture(ENCODING_FIXTURES, "enc-parquet-plain-dict")), entry(findFixture(ENCODING_FIXTURES, "enc-parquet-rle-dict")), entry(findFixture(ENCODING_FIXTURES, "enc-parquet-rle"))] },
  { id: "direct-v2", title: "DIRECT_V2 vs RLE / delta", risk: "RLEv2 internals do not change the retained ORC ColumnEncoding family.", entries: [entry(findFixture(ENCODING_FIXTURES, "enc-orc-direct-v2")), entry(findFixture(ENCODING_FIXTURES, "enc-parquet-rle")), entry(findFixture(ENCODING_FIXTURES, "enc-parquet-delta-binary"))] },
  { id: "encoding-family-sentinels", title: "Plain / bit packed / byte split", risk: "The three remaining Encoding candidates keep independent flow motifs.", entries: [entry(findFixture(ENCODING_FIXTURES, "enc-parquet-plain")), entry(findFixture(ENCODING_FIXTURES, "enc-parquet-bit-packed")), entry(findFixture(ENCODING_FIXTURES, "enc-parquet-bss"))] },
  { id: "stream-exclusion", title: "DICTIONARY_DATA Stream exclusion", risk: "An ORC Stream kind belongs to Structure/Native Kind, not Value Encoding.", entries: [zero("DICTIONARY_DATA", "Excluded: Structure/Native Kind domain; zero Value Encoding mark."), entry(findFixture(ENCODING_FIXTURES, "enc-orc-dict-v2"))] },
  { id: "deflate", title: "GZIP / ZLIB / deflate", risk: "Related ancestry, different wrappers and exact source identities.", entries: [entry(findFixture(CODEC_FIXTURES, "codec-pq-gzip")), entry(findFixture(CODEC_FIXTURES, "codec-orc-zlib")), entry(findFixture(CODEC_FIXTURES, "codec-avro-deflate"))] },
  { id: "zstandard", title: "ZSTD / zstandard", risk: "Same algorithm lineage, distinct source vocabulary and exact spelling.", entries: [entry(findFixture(CODEC_FIXTURES, "codec-pq-zstd")), entry(findFixture(CODEC_FIXTURES, "codec-avro-zstandard"))] },
  { id: "lz", title: "LZO / legacy LZ4 / ORC LZ4 / LZ4_RAW", risk: "Related lineage does not erase algorithm, legacy/raw, or source-contract distinctions.", entries: [entry(findFixture(CODEC_FIXTURES, "codec-pq-lzo")), entry(findFixture(CODEC_FIXTURES, "codec-pq-lz4")), entry(findFixture(CODEC_FIXTURES, "codec-orc-lz4")), entry(findFixture(CODEC_FIXTURES, "codec-pq-lz4raw"))] },
  { id: "codec-independent-motifs", title: "Snappy / Brotli / bzip2 / xz / other", risk: "Independent codec motifs and the total-registry fallback remain visibly reachable.", entries: [entry(findFixture(CODEC_FIXTURES, "codec-pq-snappy")), entry(findFixture(CODEC_FIXTURES, "codec-pq-brotli")), entry(findFixture(CODEC_FIXTURES, "codec-avro-bzip2")), entry(findFixture(CODEC_FIXTURES, "codec-avro-xz")), entry(findFixture(CODEC_FIXTURES, "codec-registry-other"))] },
  { id: "no-compression", title: "UNCOMPRESSED / NONE / null / absence", risk: "Three exact no-op identities are rendered; absence emits zero mark.", entries: [entry(findFixture(CODEC_FIXTURES, "codec-pq-none")), entry(findFixture(CODEC_FIXTURES, "codec-orc-none")), entry(findFixture(CODEC_FIXTURES, "codec-avro-null-effective")), entry(findFixture(CODEC_FIXTURES, "codec-csv-absent"))] },
  { id: "avro-null", title: "Avro type null vs codec null", risk: "Same visible word, different semantic domains and silhouettes.", entries: [entry(findType("avro.schema", "null")), entry(findFixture(CODEC_FIXTURES, "codec-avro-null-effective"))] },
  { id: "unknown-boundary", title: "Known-other / retained-unknown / rejected", risk: "Uuid is a known Type-other mark; Page UNKNOWN is retained Encoding-other; rejected is zero mark.", entries: [entry(findType("parquet.logical", "Uuid")), entry(findFixture(ENCODING_FIXTURES, "enc-page-unknown")), entry(findFixture(ENCODING_FIXTURES, "enc-parquet-footer-reject"))] },
  { id: "frontend-malformed", title: "Malformed frontend payload", risk: "Strict decoding fails. A fallback mark cannot bypass payload validation.", entries: [zero("malformed semantic payload", "Frontend decode failure; zero semantic mark.")] },
  { id: "debug-level", title: "Parquet Debug Level is not evidence", risk: "GzipLevel/BrotliLevel/ZstdLevel are decoder defaults, not footer tokens.", entries: [entry(findFixture(CODEC_FIXTURES, "codec-pq-gzip"), "GZIP"), zero("GzipLevel(6)", "Excluded non-source Debug detail; zero additional mark.")] },
];

const ADMITTED_MARK_IDS = new Set([
  ...Object.keys(TYPE_META).map((family) => `data-type.${family}`),
  ...Object.keys(ENCODING_META).map((family) => `value-encoding.${family}`),
  ...Object.keys(CODEC_META).map((family) => `codec.${family}`),
]);
const COLLISION_MARK_IDS = new Set(COLLISIONS.flatMap((collision) => collision.entries.flatMap((item) => item.fixture?.markId ? [item.fixture.markId] : [])));
const MISSING_COLLISION_MARK_IDS = [...ADMITTED_MARK_IDS].filter((markId) => !COLLISION_MARK_IDS.has(markId));
const REQUIRED_TYPE_CONTEXTS: readonly TypeContext[] = ["physical", "source-schema", "runtime", "read-contract"];
const COLLISION_TYPE_CONTEXTS = new Set(COLLISIONS.flatMap((collision) => collision.entries.flatMap((item) => item.fixture?.domain === "data-type" ? [item.fixture.typeContext] : [])));
const MISSING_COLLISION_TYPE_CONTEXTS = REQUIRED_TYPE_CONTEXTS.filter((context) => !COLLISION_TYPE_CONTEXTS.has(context));
if (MISSING_COLLISION_MARK_IDS.length > 0 || MISSING_COLLISION_TYPE_CONTEXTS.length > 0) throw new Error(`Collision coverage drift: marks=${MISSING_COLLISION_MARK_IDS.join(",")}; contexts=${MISSING_COLLISION_TYPE_CONTEXTS.join(",")}`);

// Each of Variant C's four segmented sets is single-select, so it gets one tab
// stop and arrow traversal instead of one stop per segment. Switching surface,
// container state or optical profile IS the review act here; it used to cost
// four Tab presses per segment and fifteen stops before the first specimen.
function SegmentedSet<Item extends string>({ label, options, value, onChange, format }: { label: string; options: readonly Item[]; value: Item; onChange(next: NoInfer<Item>): void; format?(item: NoInfer<Item>): ReactNode }): ReactNode {
  const ref = useRef<HTMLDivElement>(null);
  const index = options.indexOf(value);
  const go = (next: number): void => {
    const target = options[(next + options.length) % options.length];
    onChange(target);
    ref.current?.querySelectorAll("button")[options.indexOf(target)]?.focus();
  };
  return <div ref={ref} role="radiogroup" aria-label={label} onKeyDown={(event) => {
    if (event.key === "ArrowRight" || event.key === "ArrowDown") go(index + 1);
    else if (event.key === "ArrowLeft" || event.key === "ArrowUp") go(index - 1);
    else if (event.key === "Home") go(0);
    else if (event.key === "End") go(options.length - 1);
    else return;
    event.preventDefault();
  }}>{options.map((item) => <button type="button" key={item} role="radio" aria-checked={item === value} tabIndex={item === value ? 0 : -1} className={item === value ? "is-active" : ""} onClick={() => onChange(item)}>{format ? format(item) : item}</button>)}</div>;
}

function CollisionCard({ collision, index, labels, state, profile }: { collision: CollisionCase; index: number; labels: boolean; state: "idle" | "selected" | "muted" | "disabled"; profile: OpticalProfile }): ReactNode {
  const headingId = `collision-heading-${collision.id}`;
  return <article className={`stg-collision-card is-${state}`} aria-labelledby={headingId}><header><span>collision {String(index + 1).padStart(2, "0")}</span><strong id={headingId}>{labels ? collision.title : "Identity comparison · text hidden"}</strong></header><div className="stg-collision-marks">{collision.entries.map((item, entryIndex) => <div key={`${item.label}-${entryIndex}`}>{item.fixture ? <FixtureMark fixture={item.fixture} profile={profile} labels={labels} /> : <div className="stg-excluded-entry" role="group" aria-label={labels ? `${item.label}; zero semantic mark; ${item.zeroReason}` : "Zero semantic mark; exact text and reason hidden"}><span className="stg-zero-output">0 marks</span><strong>{labels ? item.label : <span className="stg-hidden-bar" aria-hidden="true" />}</strong></div>}<small>{labels ? item.fixture ? `${item.fixture.domain} · ${item.fixture.sourceVocabulary}` : item.zeroReason : "source and namespace hidden"}</small></div>)}</div><p>{labels ? collision.risk : "Reveal exact text after judging silhouette collisions."}</p></article>;
}

function BoundaryLabVariant(): ReactNode {
  const [labels, setLabels] = useState(false);
  const [surface, setSurface] = useState<"light" | "dark" | "monochrome" | "forced">("dark");
  const [state, setState] = useState<"idle" | "selected" | "muted" | "disabled">("idle");
  const [profile, setProfile] = useState<OpticalProfile>("compact-12");
  const [query, setQuery] = useState("");
  const filtered = COLLISIONS.filter((item) => !query || `${item.title} ${item.id} ${item.risk}`.toLowerCase().includes(query.toLowerCase()));
  // A light specimen has to be judged on a light page. The perceptual surface
  // therefore drives the document tone as well; monochrome and forced are dark
  // neutrals, so they take the dark page.
  const { setTone } = useSurfaceTone();
  useEffect(() => {
    setTone(surface === "light" ? "light" : "dark");
  }, [setTone, surface]);

  return <section className="stg-variant stg-variant-c">
    <VariantIntro eyebrow="C · collision and boundary lab" title="Hide labels first; reveal exact evidence second">
      Namespace silhouette must survive Light/Dark, monochrome, forced-color, and container-state pressure. Honest zero-mark boundaries sit beside retained unknowns.
    </VariantIntro>
    <div className="stg-lab-toolbar">
      <label><i className="codicon codicon-search" aria-hidden="true" /><input aria-label="Filter collision cases" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Filter collision cases" /></label>
      <SegmentedSet label="Exact labels" options={["hidden", "revealed"] as const} value={labels ? "revealed" : "hidden"} onChange={(item) => setLabels(item === "revealed")} format={(item) => <><i className={`codicon ${item === "hidden" ? "codicon-eye-closed" : "codicon-eye"}`} aria-hidden="true" />{item === "hidden" ? "Hide labels" : "Reveal labels"}</>} />
      <SegmentedSet label="Perceptual surface" options={["light", "dark", "monochrome", "forced"] as const} value={surface} onChange={setSurface} />
      <SegmentedSet label="Container state" options={["idle", "selected", "muted", "disabled"] as const} value={state} onChange={setState} />
      <SegmentedSet label="Optical profile" options={PROFILES} value={profile} onChange={setProfile} format={(item) => item.replace("compact-", "").replace("presentation-", "")} />
      <span className="stg-profile-readout">{profile} · {PROFILE_META[profile].geometry}</span>
    </div>
    <div className={`stg-boundary-lab is-${surface}`}>
      <aside className="stg-lab-index" aria-label="High-risk collision index"><header><strong>High-risk set</strong><span>{filtered.length}/{COLLISIONS.length}</span></header>{filtered.map((item, index) => <a key={item.id} href={`#collision-${item.id}`} aria-label={labels ? item.title : undefined}><b>{String(index + 1).padStart(2, "0")}</b><span>{labels ? item.title : "comparison · text hidden"}</span></a>)}<section><strong>State contract</strong><p>Selection, mute, and disabled style only the container. Family color ownership remains unchanged.</p></section></aside>
      <section className="stg-collision-grid" aria-label="Collision specimens">{filtered.map((item, index) => <div id={`collision-${item.id}`} key={item.id}><CollisionCard collision={item} index={index} labels={labels} state={state} profile={profile} /></div>)}</section>
      <aside className="stg-boundary-rail" aria-label="Boundary ledger">
        <header><i className="codicon codicon-debug-disconnect" aria-hidden="true" /><strong>Boundary ledger</strong></header>
        <section className="is-retained"><span>RETAINED UNKNOWN</span><FixtureMark fixture={findFixture(ENCODING_FIXTURES, "enc-page-unknown")} /><p>Maps to <code>value-encoding.other</code>. Bare UNKNOWN is all that remains; raw integer is lost.</p></section>
        <section className="is-absent"><span>ABSENCE</span><FixtureMark fixture={findFixture(CODEC_FIXTURES, "codec-csv-absent")} /><p>Zero mark. CSV is not PLAIN and not UNCOMPRESSED.</p></section>
        <section className="is-rejected"><span>OPEN REJECTION</span><FixtureMark fixture={findFixture(CODEC_FIXTURES, "codec-orc-reject")} /><p>Zero mark because no Session evidence is published.</p></section>
        <section className="is-registry"><span>REGISTRY-ONLY OTHER</span><FixtureMark fixture={findFixture(CODEC_FIXTURES, "codec-registry-other")} /><p>Total fallback exists, but there is no current specimen.</p></section>
        <section className="stg-authority-boundary"><span>AVRO NULL AUTHORITY · SAME EXACT ID</span><div className="stg-authority-triptych"><div><FixtureMark fixture={findFixture(CODEC_FIXTURES, "codec-avro-null-explicit")} /><AuthorityBadge authority="source-declared" /><small>current explicit specimen</small></div><div><FixtureMark fixture={findFixture(CODEC_FIXTURES, "codec-avro-null-effective")} /><AuthorityBadge authority="indeterminate-effective" /><small>current erased-presence payload</small></div><div><FixtureMark fixture={CODEC_AVRO_NULL_SPECIFICATION_DEFAULT} /><AuthorityBadge authority="specification-default" /><small>contract-only · excluded from 27</small></div></div><p>Authority differs; semantic key and mark remain stable. The future default specimen is not claimed as current evidence.</p></section>
      </aside>
    </div>
    <TypedReadout title="Collision lab state" value={{ labels, surface, containerState: state, profile, profileGeometry: PROFILE_META[profile].geometry, visibleCollisions: labels ? filtered.map((item) => item.id) : filtered.map((_, index) => `collision-${index + 1}-text-hidden`), invariants: { regexClassifier: false, baseRecolorFromState: false, absenceOutputMarks: 0, rejectedOutputMarks: 0, retainedUnknownSemanticKey: "parquet.page-header::UNKNOWN", retainedUnknownMarkId: "value-encoding.other", parquetDebugLevelIsEvidence: false } }} />
  </section>;
}

export function StorageSemanticGlyphsPrototype(): ReactNode {
  return <PrototypeHarness variants={VARIANTS} defaultTone="dark" switcherClassName="stg-prototype-switcher">
    {(variant) => <div className={`stg-prototype is-variant-${variant.toLowerCase()}`}>
      <header className="stg-prototype-header"><div><span>THROWAWAY · TICKET 210 · STATIC TYPED FIXTURES</span><h1>Storage Semantic Glyphs</h1><p>Data Type · Value Encoding · Compression Codec</p></div><div className="stg-contract-summary"><strong>Recommended grammar</strong><span><i className="codicon codicon-symbol-value" aria-hidden="true" />Type value core + context frame</span><span><i className="codicon codicon-git-compare" aria-hidden="true" />Encoding flow frame</span><span><i className="codicon codicon-compress" aria-hidden="true" />Codec clamp + algorithm core</span></div></header>
      <main>{variant === "B" ? <AtlasVariant /> : variant === "C" ? <BoundaryLabVariant /> : <WorkbenchVariant />}</main>
    </div>}
  </PrototypeHarness>;
}
