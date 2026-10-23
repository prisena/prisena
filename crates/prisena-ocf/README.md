# Bounded shared OCF reader

This module owns the existing bounded OCF framing/schema capture and checked
synchronous row implementation shared by format adapters. The mechanical
extraction preserves the Avro reader's behavior and source pins. Its
[integration record](../../docs/research/shared-ocf-integration-proof-20261023.md)
and [native regression](../../docs/research/shared-ocf-native-acceptance-20261023.md)
bind the accepted handoff to tested b26b9dab under ADR-0196. No complete-record or Iceberg capability is added here.

The module accepts delivered `Read + Seek` values. It does not open a path,
retain a Session/Job, select a format, own source authority, schedule blocking
work or depend on an SDK/Host/Worker/Document/DataFusion package.

## Interface

Without features: `inspect`, `OcfOpenBudget`, `OcfInspection`, `OcfBlock`,
`OcfMetadata` and `OcfSchemaNode`. Open validates complete Header metadata,
bounded JSON/schema graph, every Block's count/size/extents and repeated sync.
It seeks across stored payloads. `source_bytes` records actual framing/Header
reads; `total_rows` is declared framing, never actual decoded records.

`checked-records` additionally exposes `arrow_schema`, `read_batches`,
`decode_block_payload`, `OcfReadBudget` and `OcfBatchReader`. It uses the
existing inventoried synchronous
`arrow-avro =59.3.0` through the unchanged root source patch, with dependency
default features disabled. Passthrough `deflate` / `snappy` / `zstd` / `bzip2` /
`xz` enable that same selected checked codec; uncompressed OCF needs none.
The capture whitelist remains the existing six codecs even in a light build;
recognition is not codec availability or payload validation.

The existing private expanded-schema walk caps recursive/reference/name/
attribute/Fixed expansion before Arrow. It stays inside the reader module;
this mechanical extraction adds no public admission wrapper without a caller.
`arrow_schema` still builds a Header-only checked Reader after the original
validation. Caller working admission must precede any constructor; this
extraction supplies no new allocator or complete-record proof.

`read_batches(..., None, ...)` preserves full-scan row-total checks when actually
drained; `Some(n)` remains explicit prefix-only. Header replay, exact decoder
errors, cancellation, codec policies and first-error termination are unchanged.
The private retained Header moves with the reader; no raw Header constructor or
mutable unchecked decoder metadata escape is added. Public capture structs
remain mutable source evidence, not trusted complete-record capabilities.

The concrete moved Rust declarations retain their existing `Avro*` names to
preserve derived Debug labels. Shared callers use `Ocf*` public reexports;
`prisena-avro` aliases the same types back to every old public name. Canonical
`type_name` module paths naturally reflect the new owner and are not serialized
contracts. Struct field types, derived traits, Debug text, String diagnostics and function
behavior retain the old implementations.

## Limits and authority

Open/reader defaults and every refusal/error remain the existing Avro policy;
this first extraction does not adopt Iceberg's smaller metadata profile or
change accepted payloads. Moving the modules does not make a standalone 64 MiB
OCF limit a table-wide resource account. All source, schema/decoder temporaries,
returned Arrow storage and retained aliases still need covering caller permits.

OCF codec feature unification is compilation, not per-source permission. A
future Iceberg null-only caller must enforce its Header policy before either
reader even when Avro enables all codecs in the same Worker. This extraction
adds no such Iceberg caller, `CompleteOcf`, `preflight_all`, typed-error bridge,
all-column full-record validation, global aggregate budget, new semantic parser
or new reader-schema/default-resolution route.

## Verification on real integration

Keep the Avro test suite, test-support generator and native adapter unchanged.
Run the feature modes below, plus the existing Avro/source/Host/Worker/locked/
native gates. Light-mode tests demonstrate framing laziness; they do not validate
the deliberately malformed stored payload or claim a complete-preflight proof.

The neutral feature modes are independent gates; Avro selecting every codec in
another workspace build does not prove a feature-light build:

    cargo test -p prisena-ocf --locked --no-default-features
    cargo test -p prisena-ocf --locked --no-default-features --features checked-records
    cargo test -p prisena-ocf --locked --no-default-features --features deflate
    cargo test -p prisena-ocf --locked --no-default-features --features snappy
    cargo test -p prisena-ocf --locked --no-default-features --features zstd
    cargo test -p prisena-ocf --locked --no-default-features --features bzip2
    cargo test -p prisena-ocf --locked --no-default-features --features xz
    cargo test -p prisena-ocf --locked --all-features

Run warnings-denied all-target Clippy in each mode too. Preserve the unchanged
Avro public/native regressions, both source inventories and the independent
checked Arrow Avro harness. These commands are required checks, not a claim
that they have run at an unrecorded source revision.
