# Local Avro OCF adapter

This development plugin uses the generic SDK and Inspection Document path.
`LocalSource` holds the Host-delivered descriptor; operations never reopen a
path. A `SessionStore` retains the source reference, immutable bounded
`AvroInspection` and either an admitted Arrow schema or a row-unavailable reason.
There is no frontend module, private executor, remote source or Generate path.

Open validates the Header and every captured Block's count/size/sync framing
while seeking past stored payloads. Record totals remain **declared** evidence.
Retained Header, Writer Schema, original JSON and Block directory/page requests
perform no source I/O. The tree preserves named references without expansion;
original JSON uses canonical UTF-8 windows with distinct deferred page IDs.
Overview, Header and Data Block subjects use the fresh `avroFile`, `avroHeader`
and `avroBlock` marks; the Block directory declares the `recordBlock` level.

Block detail, Bytes and Preview are live reads. Each required read and bounded
CPU checkpoint checks Job admission/cancellation, with source Revision fences
before completion. Replacing a path leaves its delivered descriptor unchanged;
mutating that object fails live reads while retained evidence remains available.
Block detail returns the same completed page without another detail operation.
Its stored view includes real count/size framing, payload and sync extents;
compressed payloads add a separately bounded decompressed view. Decompression
failure adds a reason without fabricating a decoded length or record positions.
A Bytes response carries at most 16 KiB; later decompressed windows repeat the
same bounded decode under a fresh live admission.

Preview scans the explicit prefix ending at offset plus the frozen row
allowance and incrementally supplies batches to the shared bounded IPC encoder.
The encoder can stop before another source batch once its output allowance is
full; full-source/Block/batch limits remain separate from result retention.
Only the first shared maximum column count is projected into the frame.
Query supplies a fresh checked source producer for every physical scan to
`blocking_source_table`; its guard closes and waits for `SourceDrain` before
the final source Revision check. SQL validation, results, plans, metrics and
Run lifetime remain owned by the shared Query runtime.

The fixed leaf ceilings are documented in
[`crates/prisena-avro/README.md`](../../../../crates/prisena-avro/README.md):
64 MiB delivered Open framing, 4 MiB Header, 64 MiB capture retention, 16,384
Blocks, 1,000,000 records per Block and 100,000,000 declared records total.
Open capture also narrows retention to available Session/process headroom.
The adapter rejects source extents beyond the exact shared wire-integer range.
Row schema expansion admits at most 4,096 nodes/depth 32 and 4 MiB logical
metadata before dependency construction; recursive/unsupported mappings stay
inspectable and refuse row operations with a reason.

Rows admit at most 1,000,000 scanned records and 64 MiB delivered source bytes,
64 MiB stored/decoded per Block, 64 MiB accounted batch storage, 1 MiB per
value, 1,000,000 collection items and 2,000,000 value operations per Block.
The checked reader also narrows work by decoded bytes, accounts null padding,
bounds codec workspaces and terminates once after an error. An explicit Preview
prefix stops record parsing at its requested count; it still validates framing
and decompresses the complete required bounded Block. Boolean, decimal and
unsigned-duration representation checks are described in the checked-source
README. No broader logical-type/schema-resolution validation is claimed.

Query memory admission includes schema/builders, codec workspace, stored and
decoded buffers and four accounted batch allowances for queued/in-progress
capacity. Simple uncompressed scalar sources narrow this loan to observed
extents and shape; complex sources retain the conservative limits. A small
Query memory pool can refuse a nested source before reading it. These are
component accounts, not RSS measurements. Live Block decode is separately
bounded by stored/decoded ceilings and the selected codec workspace (at most
64 MiB XZ memory admission); the Query pool and Session retained quota do not
reserve this transient live-read storage. LiveRead concurrency remains shared.

Closed private requests:

- `avro.open`: `{tableMember?: null}`.
- `avro.schema`: `{section?:"writerSchema"|"writerJson"|"header",offset?:u32,jsonOffset?:u32}`.
  Header/type paging uses `offset`; JSON-only pages use `jsonOffset`.
- `avro.blocks`: `{offset?:u32,block?:u32,outline?:boolean}`.
- `avro.preview`: shared Rows request `{request:{},offset,limit}`.
- `avro.block-bytes`: shared Bytes request
  `{request:{block,view:"stored"|"decoded"},window}`, or `{block,detail:true}`.
- `avro.query`: the shared Query table request and source guard.

After normal declaration/mark generation, focused checks are:

```sh
bun run avro-source:check
CARGO_TARGET_DIR="$PWD/target" cargo test -p prisena-avro --features test-support --locked
CARGO_TARGET_DIR="$PWD/target" cargo test -p prisena-plugin-avro --locked
CARGO_TARGET_DIR="$PWD/target" cargo clippy -p prisena-avro -p prisena-plugin-avro --all-targets --locked -- -D warnings
```

The deterministic `test-data/avro-demo-v1.avro` is generated from
`rich_avro_bytes(3,2,"deflate")`: three rows, two Blocks and 15 fields including
nullable values, logical types, array/map/record, named references and a dense
Union. `COUNT(*)=3`, `SUM(id)=6`. The generator refuses overwrite; use a fresh
path for native smoke:

```sh
cargo run -p prisena-avro --features test-support --locked --example generate_demo_avro -- /tmp/prisena-rich.avro --rich --rows 1025 --rows-per-block 5 --codec deflate
```

That larger source has 205 Blocks and `SUM(id)=525825`. Unit/source/Host tests
are separate from native acceptance. Native Open, schema/JSON paging, Block
Bytes/detail, Preview, Query, source mutation, cancellation, Session retirement,
appearances and minimum-window checks remain required for the tested commit.
