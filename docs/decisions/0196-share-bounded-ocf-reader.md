# ADR-0196: Share the bounded OCF reader

- **Date:** 2026-10-22
- **Status:** Accepted on 2026-10-23; integration and affected native regression
  verified at `b26b9dab`.
- **Scope:** Shared source-neutral OCF ownership and Avro compatibility.
- **Related:** Refines ADR-0187's caller boundary while preserving its source
  selection and accepted body. ADR-0188's Iceberg stages remain required.

## Context

Iceberg manifests use Avro Object Container Files. Reusing a format leaf from
another format would cross the declared-format isolation boundary; copying its
framing/schema/reader code would create competing implementations. The existing
Avro leaf already has a source-neutral Read + Seek interface. Its authority,
Document, Preview/Query scheduling and source fences belong to its native plugin.

## Decision

Move the existing framing capture, schema graph, open limits, allocation helper
and complete checked synchronous reader to one shell-free prisena-ocf crate.
Keep capture.rs, schema.rs and reader.rs byte-identical at extraction. Preserve
limit/default definitions and the allocation helper as exact original slices.

Expose Ocf-prefixed aliases from the neutral crate. Preserve every existing
prisena-avro public type/function through identity reexports; concrete moved
Avro-prefixed declarations retain their Debug names, fields and derived traits.
The Rust type_name module path changes naturally and is not a serialized/wire
contract. Avro keeps its public test-support generator, old unit suite and native
plugin. Its errors, accepted codecs, row behavior and Header replay remain.

The default OCF surface has only framing/schema and JSON dependencies. The
checked-records feature enables exact Arrow/Arrow Avro 59.3.0; five passthrough
codec features preserve existing checked paths. Avro explicitly selects them
all, including the implicit uncompressed case. A light build recognizes the
same framing codec names without promising compiled row decoders. Feature
unification does not grant a future caller permission to use a codec.

Keep the existing expanded-schema validation private to the shared reader;
add public interfaces when a real caller needs them. This extraction creates
no complete-record proof, typed-error bridge, allocator policy, full-scan visitor
or Iceberg semantic/parser authority.

The shared module opens no paths, retains no Job/Session, schedules no tasks,
and depends on no SDK, Host, Worker, Document or DataFusion package. Caller
source/working admission, retained-buffer ownership, blocking scheduling and
source Revision fences remain explicit. Avro Open continues seeking across
stored payloads; its declared row count is not decoded-record evidence. Prefix
and fully drained scans retain their existing distinct meanings.

## Source, dependencies and adoption

Preserve the exact root arrow-avro patch, all 30 published files and seven-file
checked patch, manifests/licenses/inventory and independent harness. No upstream
source or feature-policy change is selected. Application Rust 1.94 and tested
1.98.1 toolchain remain. The application lock adds only prisena-ocf0.1.0 and
replaces the Avro-to-JSON edge with Avro-to-OCF; every registry package, checksum,
source and dependency edge stays fixed.

This authorizes the existing Avro adapter through the shared module. Iceberg
still needs an internally constructed complete OCF proof over exact immutable
bytes, strict Header/schema policy, constructor/base/flush admission, raw-record
semantic checks and official parser admission. Reusing this module alone supplies
none of those gates. A plugin declaration or row capability is not added here.

## Acceptance and revisit

Verify exact source moves, all old public names and lazy framing semantics,
light/checked/individual-codec/all-codec builds, Avro native/plugin/Worker rows,
source inventory, independent locked harness, strict Clippy and dependency
isolation. Generate a disposable rich fixture and preserve the tracked fixture.
Record exact source revisions and actual native observations in the migration
ledger; old Avro acceptance is not a substitute for the moved handoff's checks.

A later full-record interface must account schema/default/reference expansion,
1024-slot decoder bases and old/new buffers at flush before constructors, under
one current ledger; a per-batch cap alone is insufficient. Its proof must drain
all records with exact counts/EOF and preserve original interruption errors.
That is a separate acceptance and policy decision. Source/profile/decoder or
application authority widening requires fresh evidence and the relevant decision.
