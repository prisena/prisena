# ADR-0068: Add standalone Avro OCF through a checked format leaf

- **Status:** Accepted and implemented for local and contained-S3 prototype sources on 2026-08-24
- **Relates to:** ADR-0050 through ADR-0052 and ADR-0066
- **Remote status:** guarded range/sequential adapter implemented; release acceptance remains pending
- **Source update:** ADR-0090 retains this exact base in an audited source snapshot with fragmented-sync corrections

## Decision

Add `prisena-avro` as an explicit leaf Module. Open validates exact OCF magic,
ordered Header metadata, one writer Schema, codec, every Data Block framing
extent, and every repeated sync marker while skipping complete block payloads.
The retained arena exposes Header, Writer Schema, and Data Blocks without
inventing Parquet or ORC terminology.

Pin `hhhizzz/arrow-rs` at `279ffecee`. Its Arrow Avro reader checks stored Block
limits before reservation, caps decompression, rejects short Snappy checksums,
and validates every Block sync marker. The fork consumes published Arrow 58.4
types so RecordBatches cross directly into DataFusion 54.1.0. Async and
`object_store` features remain disabled.

[ADR-0090](0090-fix-fragmented-avro-sync-markers.md) subsequently moves this exact
checked source into `third_party/arrow-avro`, corrects Header/Block sync-marker
assembly across input fragments, and makes core stop a reader after its first
error. It preserves the original allocation and validation policy.

The shell exposes seven Avro commands. Block Open evidence retains framing but
not one payload sample per Block; explicit Block Introspect performs that
bounded Live read. A private one-partition streaming
provider creates a fresh checked reader for every scan. Local and frozen-closure
remote Paimon Avro File References project the native Header/Schema/Block arena
and may open an independent Avro Target. ADR-0071 separates implemented
prototype exposure from ADR-0066's still-pending release matrix.

## Evidence

The real `test-data/paimon/avro_append` data child passes Header, Writer Schema,
Block directory, bounded Preview, and DataFusion Query tests. Fork-focused
exact/one-smaller decompression and pre-reservation stored-size tests pass;
the broader fork suite has separate missing `arrow-testing` fixture failures.
The rebuilt native WKWebView opened the real checked-in 287-byte ZSTD child,
showed one Block and one object, loaded a 14-byte sample only after explicit
Block Introspect, previewed row `(4,d)`, and completed `SELECT * FROM data` as
one row and one batch. This smoke also exposed and fixed macOS's disabled
custom-extension picker behavior by keeping post-selection native validation
authoritative instead of relying on a custom UTType filter.

The 2026-08-24 presentation refinement aligns Avro with the shared Parquet
grammar while retaining OCF-native terms: Target Header, four Overview metrics,
grouped Header/Writer-Schema/Block evidence, paged VirtualTable collections,
one shared Preview/Introspect Route frame, an explicit request lifecycle, and a
direct `Block > Stored payload` child. Avro still has no Physical entries
variant because the first Block Detail owns no bounded record-position table.
