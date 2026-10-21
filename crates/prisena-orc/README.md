# Bounded ORC metadata

This shell-free crate inspects an ORC 0.11/0.12 file through a caller-owned
`Read + Seek` source. The caller provides source identity, revision fences,
blocking execution, cancellation/deadline checks and Session admission. A
failed capture returns no inspection. Schema metadata does not assert
nullability, decoded row values, index statistics or compression ratios.

The production path uses only `orc-rust =0.9.0` public protobuf definitions,
decoded with its exact Prost 0.13 cohort. It never invokes the published
reader, schema converter or decompressor. This is a metadata implementation,
not row-decoder admission for Preview or Query.

`inspect` reads the header, trailer length, PostScript, file Footer, optional
Metadata and every Stripe Footer. Stripe index/data payload is skipped. All
extent arithmetic, non-overlap, stream regions and coverage, row-count sums,
encoding columns and schema references/tree order are checked. Its source
counter includes every actual byte read, including magic and trailer. Short
reads preserve the account. Unknown protobuf fields are skipped without
allocating; malformed wire, duplicate singular fields, oversized repeated or
packed fields, invalid UTF-8 and known encryption are refused before Prost
materialization.

Default frozen Open bounds:

| Resource | Limit |
| --- | --- |
| Cumulative metadata source reads | 64 MiB |
| Cumulative decoded metadata bytes | 64 MiB |
| Cumulative conservative protobuf materialization estimate | 64 MiB, sharing the decoded allocation setting |
| Retained inspection capacity | 64 MiB |
| Stripes | 16,384 |
| Types | 4,096 |
| Streams across all stripes | 262,144 |
| Schema depth including root | 32 |
| A metadata string/blob or a derived schema path | 64 KiB |
| A compressed or decoded chunk | Declared block size, at most 8 MiB |
| ZSTD frame window | At most 8 MiB |
| Protobuf nesting / visited fields per section | 16 / 2,000,000 |

The budget validates hard ceilings before source I/O: 512 MiB for each byte
allowance, 100,000 stripes, 65,536 types, 1,000,000 streams, schema depth 64 and
1 MiB strings. Retained accounting includes owned struct and collection
capacities, excludes allocator overhead and is not a process RSS claim.
Working storage additionally holds bounded stored/decoded sections, bounded
materialized protobuf messages and codec workspaces. Session adapters freeze
these separate allowances and bound concurrent Opens; Session retained-byte
admission does not reserve all transient parser working storage.

NONE, raw DEFLATE (ORC ZLIB), raw SNAPPY, raw LZ4 and ZSTD metadata chunks have
bounded output. ZLIB requires its terminal marker and exact compressed input;
output checks detect a one-byte overflow without growing the destination.
LZO, encryption and ORC v2 stripe-statistics streams are explicit unsupported
outcomes. Checkpoints run before source reads (64 KiB quanta), during streaming
codec output (16 KiB quanta), between compression chunks, during protobuf
preflight and during schema/stripe/stream work. SNAPPY/LZ4 have one bounded
block call between checkpoints.

`test-support` exposes the deterministic four-row/two-stripe LONG fixture and
the `generate_demo_orc` example. Neither is a production Generator capability:

```bash
cargo run -p prisena-orc --locked --features test-support --example generate_demo_orc -- /tmp/prisena-demo.orc
cargo test -p prisena-orc --locked
cargo clippy -p prisena-orc --all-targets --features test-support --locked -- -D warnings
```

Tests cover deterministic independent-reader fixture decoding, all metadata
codecs, exact and one-smaller allowances, malformed/truncated framing,
protobuf allocation floods, nested schema structure, cancellation at every
checkpoint and short source reads. The only upstream row-reader invocation
is a unit test over the self-produced fixed fixture.
