# ORC reintroduction dependency probe

Status: isolated compatibility evidence, 2026-10-21. This is not an active
plugin, product-format admission, Generator implementation or native acceptance.
The application dependency graph and root lockfile are unchanged.

## Candidate and reproduction

The candidate is **published `orc-rust = "=0.9.0"`**, with default features
turned off for this synchronous probe. Its Arrow `59.0` requirement accepts the
application's Arrow `59.3.0`. The crate's published source records upstream
commit `d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307` in `.cargo_vcs_info.json`;
Cargo.lock records the registry checksum. No Git or local-path reader override
is used.

Run from the repository root with its pinned Rust 1.98.1 toolchain:

```bash
cargo test --manifest-path spikes/orc-reintroduction/Cargo.toml --locked
cargo test --manifest-path spikes/orc-reintroduction/Cargo.toml --locked --features query
cargo fmt --manifest-path spikes/orc-reintroduction/Cargo.toml -- --check
cargo clippy --manifest-path spikes/orc-reintroduction/Cargo.toml --locked --all-targets --features query -- -D warnings
```

This crate declares its own workspace and lockfile; it does not join the
application workspace. Its lockfile was resolved using the application's
existing lock as the initial version selection, preserving Arrow `59.3.0` and
DataFusion **and its component crates** at `55.1.0`. Do not refresh that graph
as an incidental part of a reader experiment.

The fixture is always generated in memory from four fixed rows, split into two
stripes. It contains nullable UTF-8, a non-ASCII value and an empty string.
Tests check deterministic encoding, stripe/row counts, decoding in batches of
at most two rows, values/nulls, and a SQL count/sum over those decoded Arrow
batches. The fixed fixture must stay below 16 KiB; no fixture binary is tracked.
Two tiny malformed-input tests cover empty bytes and a three-byte truncated
fixture. They are not an adversarial-input safety matrix. The Query test uses
DataFusion's `MemTable` after decoding; it proves Arrow type interoperability
and SQL execution, not an ORC scan provider, pushdown or streaming Query.

## Reader admission is blocked by concrete source gaps

The published crate is a compatible baseline, **not yet an admissible reader
for user-supplied Prisena sources**. Source review of the registry 0.9.0 copy
found these gaps:

| Published source | Required follow-up |
| --- | --- |
| `reader/metadata.rs`: `read_metadata` / async equivalent add footer and metadata lengths, subtract them from file length, and slice using source-controlled declarations without the checked extent path previously used by Prisena. | Validate framing, checked arithmetic, all extents and compression declarations before allocation or read. |
| `reader/metadata.rs`: `deserialize_footer` / `deserialize_footer_metadata` call `Decompressor::read_to_end` into a growing `Vec`. `stripe.rs` does the same for Stripe Footer. | Hard decoded-output bounds and reservation before dependency allocation; bounded protobuf preflight before materialization. A stored-source bound alone is insufficient. |
| `reader/mod.rs`: default `ChunkReader::get_bytes` allocates `vec![0; length as usize]`. | The source adapter must check ranges/conversions, admit and account the read before allocating, and retain the reservation through drain. |
| `compression.rs` and reader APIs expose no `CodecResourceLimiter`, checked metadata handoff or caller cancellation checkpoint contract. | Review bounded codec workspaces/output and cancellation within decoding quanta; a cancellation check between record batches alone is insufficient. |
| `array_decoder/string.rs` allocates decoded string bytes from encoded lengths and dictionary sizes; list/map decoders expand child batches from encoded lengths. | Bound decoded variable-width and nested allocations before allocation. A maximum output row count and metadata/codec checks alone are insufficient. |

The archived implementation's `CheckedMetadata`, `CheckedMetadataLimits` and
`CodecResourceLimiter` were fork-only API additions on the old Arrow 58 cohort.
They are absent from published 0.9.0. Their old acceptance and Git pin do not
prove the new cohort safe. Reusing the old adapter would also restore the
retired integration path, contrary to the generic-plugin architecture.

Recommended next dependency step: use the published 0.9.0 source as the baseline
for a narrowly reviewed hardening change, prefer an upstream published fix, and
require an explicit source-policy decision if an immutable maintained patch is
necessary. Do not add the unmodified reader to a selected application plugin
before the bounds/cancellation tests pass. The native inspector and provider
must use the current plugin SDK and shared Query runtime. The fixture writer
here is test scaffolding; ORC Generate remains separately deferred.

`datafusion-orc` is not selected: the current upstream manifest declares
DataFusion `54.0.0` and `orc-rust` `0.8`, which would introduce the wrong engine
and Arrow cohorts. Implementing a small SDK-facing provider avoids that extra
adapter dependency and retains Prisena's authority/revision rules.

## Safe metadata-only seam for the next phase

The published crate exposes `pub mod proto`. Its `PostScript`, `Footer`,
`Metadata`, `StripeFooter`, `Type`, `StripeInformation`, `Stream`,
`ColumnEncoding`, `ColumnStatistics` and `UserMetadataItem` messages are public
and implement **Prost 0.13** `Message`. The corresponding public enums include
`CompressionKind`, `r#type::Kind`, `stream::Kind` and `column_encoding::Kind`.
These definitions can be used without constructing an upstream reader, schema
converter or decompressor.

A small initial plugin can inspect unencrypted ORC v0.12 with compression
`NONE`: read only checked metadata extents through the SDK source authority,
preflight all known nested/repeated/packed protobuf fields and string lengths
before Prost decode, bound schema references/cycles/depth, and publish owned,
accounted file/schema/stripe/stream evidence through generic Document blocks.
Unknown codecs/encryption require explicit unsupported outcomes. A later
bounded codec layer can expand that scope. `read_metadata`,
`ArrowReaderBuilder`, `RootDataType::from_proto` and `Decompressor` must stay
outside that production path until separately hardened. No Preview or Query
capability should be declared by a metadata-only plugin.

## Primary sources

- [Published ORC reader](https://crates.io/crates/orc-rust/0.9.0)
- [ORC reader manifest at the published source commit](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/Cargo.toml)
- [Published metadata reader source](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/src/reader/metadata.rs)
- [Published compression source](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/src/compression.rs)
- [String allocation and dictionary decoding](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/src/array_decoder/string.rs#L58-L143)
- [Nested list child-batch expansion](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/src/array_decoder/list.rs#L71-L80)
- [Nested map child-batch expansion](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/src/array_decoder/map.rs#L82-L97)
- [DataFusion ORC adapter manifest](https://github.com/datafusion-contrib/datafusion-orc/blob/main/Cargo.toml)
- [ORC v1 specification](https://orc.apache.org/specification/ORCv1/)

The upstream `main` manifest is a dated observation, not a reproducible adopted
source pin. The independent lockfile and published crate checksum identify the
source actually exercised by this probe.
