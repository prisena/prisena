# Java-free Generator writer options

> Historical research for a parity-preserving replacement. ADR-0147 instead
> removes ORC/Hudi generation from the supported application. Links to the
> former helper sources below use the pre-removal commit so their evidence
> remains readable.

Research checked on 2026-09-04. This note evaluates replacement candidates;
it does not change the accepted Generator profiles, dependency policy or
verification status.

The remaining Rust-writer gaps are tracked in
[ORC #228](https://github.com/prisena/prisena/issues/228) and
[Hudi #229](https://github.com/prisena/prisena/issues/229).

Implementation follow-up: [ADR-0093](../decisions-archive/0093-use-a-bundled-native-orc-generator-writer.md)
now replaces ORC generation with a bundled Apache C++ writer. The Rust gaps
below remain open; current implementation and verification belong in
[DATA_GENERATOR.md](../DATA_GENERATOR.md).

## ORC: a current Rust writer exists, with material gaps

`orc-rust` **0.9.0 is published**, and is a useful native Rust implementation
to extend. It cannot replace Prisena's Java ORC writer while preserving the
current output contract. Its remaining gaps include exact decimal output,
Row Index streams, Bloom Filter streams and file/Stripe statistics.
The crates.io index records publication at **2026-09-02T07:41:58Z**;
the published archive's `.cargo_vcs_info.json` identifies
`d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307`, the inspected upstream commit.
[Registry record](https://index.crates.io/or/c-/orc-rust),
[published archive](https://static.crates.io/crates/orc-rust/orc-rust-0.9.0.crate),
[source commit](https://github.com/datafusion-contrib/orc-rust/commit/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307).

The checked project contract preserves TPC-H int/long/string/date and exact
`decimal(15,2)` values, four codecs, a target Stripe size, compression buffer
size, optional Row Index with configurable stride, and no/key/all-column
Bloom Filters with configurable FPP. These are implemented controls with
physical-output checks, rather than prospective features.
[Generator contract](../DATA_GENERATOR.md#format-specific-controls),
[former Java writer](https://github.com/prisena/prisena/blob/16ba4714342aa59e762ff7a00149083972ca1fcf/tools/generator-runtime/src/main/java/app/prisena/generator/GeneratorWriters.java),
[historical physical-output checks](https://github.com/prisena/prisena/blob/16ba4714342aa59e762ff7a00149083972ca1fcf/tools/generator-runtime/src/test/java/app/prisena/generator/AdvancedWriterSmoke.java).

| Current requirement | Published `orc-rust` 0.9.0 writer | Evidence |
| --- | --- | --- |
| int / long / UTF-8 string | Implemented | Schema and encoder dispatch in [Arrow writer](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/src/arrow_writer.rs) and [Stripe writer](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/src/writer/stripe.rs) |
| Calendar date | Implemented through Arrow `Date32` | Both dispatches above include Date32; [date interoperability test](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/tests/writer_date/main.rs) uses an independent pyorc reader |
| Exact `decimal(15,2)` | Missing | Neither dispatch supports an Arrow decimal type; unsupported types enter `unimplemented!`, including at writer construction |
| none / zlib / snappy / zstd | Implemented; also LZ4 | [Compressor implementations](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/src/compression.rs) and [codec interoperability test](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/tests/writer_compression/main.rs) |
| Target Stripe size | Implemented as an approximate memory threshold, checked between encoding batches | `with_stripe_byte_size` and `write` in the Arrow writer |
| Compression buffer size | Implemented through `with_compression_block_size`; default 256 KiB | Arrow writer and compressor validation/framing |
| Row Index stride; 0 disables | No Row Index writer | File footer sets `row_index_stride: None`; every Stripe reports `index_length: 0` |
| Bloom columns and FPP | No Bloom writer | Stripe writer emits only its column data streams and no index section; no writer option constructs or selects Bloom streams |
| File and Stripe statistics present in reference output | Not emitted | Footer sets `statistics: vec![]`; `close` serializes default empty `Metadata` |

The Date/compression interoperability tests are marked ignored because they
require a separately prepared pyorc environment. Their existence establishes
the intended upstream checks, not a fresh Prisena acceptance pass. No candidate
was built or executed for this research. Reader-side predicate filtering,
Bloom evaluation and Row Index support do not establish writer support.
[Compression test](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/tests/writer_compression/main.rs),
[writer stream model](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/src/writer/mod.rs).

Prisena currently pins the older `hhhizzz/orc-rust` revision
`72e0363b74e1cba85d0368163ff72827d0c0cf7b`. That writer lacks Date32 and
compression too, so existing use of this crate for inspection cannot be
treated as an existing complete generator. The new 0.9.0 manifest uses
**Arrow 59**, whereas Prisena's current kernel uses Arrow 58.4 and DataFusion
54.1.0. Adopting it directly therefore also needs an explicit compatibility
decision or a reviewed backport of the writer work onto the accepted cohort.
[Workspace manifest](../../Cargo.toml),
[pinned writer](https://github.com/hhhizzz/orc-rust/blob/72e0363b74e1cba85d0368163ff72827d0c0cf7b/src/arrow_writer.rs),
[0.9.0 manifest](https://github.com/datafusion-contrib/orc-rust/blob/d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307/Cargo.toml).

Replacing dates or decimals with strings/floats, or silently dropping the
index/Bloom controls, would change this project's contract. A behavior-preserving
Rust implementation is feasible engineering work: extend the native writer's
decimal encoding, statistics, Row Index positions/streams and Bloom generation,
then rerun the existing exact-value and physical-output gates through an
independent reader and normal Prisena Open/Query. This is an assessment of the
identified implementation gaps, not an estimate or a completed migration.
[Current acceptance requirements](../DATA_GENERATOR.md#verification-and-limits),
[format options decision](../decisions/0089-expose-format-native-generation-options.md).

### Other ORC options

The alternatives checked do not provide a second complete pure-Rust writer:
`DataEngineeringLabs/orc-format` describes a read/decode toolkit;
`datafusion-orc` is a reader adapter over `orc-rust`; and `orcxx` 0.5.0 is a
C++ wrapper whose documented interface only reads files. This is a bounded
survey, not a claim that no other implementation can exist.
[orc-format](https://github.com/DataEngineeringLabs/orc-format),
[datafusion-orc](https://github.com/datafusion-contrib/datafusion-orc),
[orcxx 0.5.0](https://docs.rs/orcxx/0.5.0/orcxx/index.html).

If the requirement is **no JVM**, Apache's official **C++ ORC writer** is a
concrete alternative. In released ORC 2.3.1, its writer API exposes Stripe size,
compression/block size, Row Index stride including zero, selected Bloom columns
and FPP. Its column writer dispatch implements dates and decimals up to precision
38, including the required precision 15. Rust would need a narrow FFI adapter,
native build/link integration and the same compatibility checks. This replaces
the Java dependency with a C++ dependency; it is not a pure-Rust implementation
or an already integrated replacement.
[Apache release](https://orc.apache.org/releases/),
[C++ writer API](https://github.com/apache/orc/blob/rel/release-2.3.1/c%2B%2B/include/orc/Writer.hh),
[C++ column writers](https://github.com/apache/orc/blob/rel/release-2.3.1/c%2B%2B/src/ColumnWriter.cc).
## Hudi: native Rust candidates and compatibility gaps

The present generator writes only a new, nonpartitioned COW table, version 6 /
timeline layout 1, with metadata-table services disabled and a single completed
commit. Its configuration retains SIMPLE/BLOOM record-key indexing, exact dates
and decimals, all TPC-H primary keys, codec selection, and Parquet Row Group,
Page and maximum-file targets. It streams bounded batches and preserves input
duplicates. This is the scope to replace, not the entire Hudi write engine.
See [the former writer](https://github.com/prisena/prisena/blob/16ba4714342aa59e762ff7a00149083972ca1fcf/tools/generator-runtime/src/main/java/app/prisena/generator/GeneratorWriters.java)
and [the generator contract](../DATA_GENERATOR.md).

### Released/mainline API and proposed writers

The official [Python/Rust quick start](https://hudi.apache.org/docs/python-rust-quick-start-guide/)
assumes an existing table and documents read APIs. The inspected mainline
[`hudi-core` module list at `75b188e`](https://github.com/apache/hudi-rs/blob/75b188ef2fbf7e3622c4424ff0d061c89be803b1/crates/core/src/lib.rs)
does not expose the proposed write module. The repository's vendored source is
also the existing read-side dependency, not a ready generator writer.
Its exact identity remains governed by
[ADR-0085](../decisions-archive/0085-use-an-audited-vendored-hudi-rust-snapshot.md).

Two actual upstream proposals are relevant:

- [PR #588](https://github.com/apache/hudi-rs/pull/588) adds a small bulk-insert
  path for existing unpartitioned append-only tables: a Parquet base file and
  matching commit metadata. A live GitHub API check on 2026-09-04 returned
  `state=open`, `merged=false`, head
  `183d31526c2914deee32b42c21de65b153d16b25`. It is a reference implementation
  for a narrow path, not an accepted complete replacement.
- [PR #666](https://github.com/apache/hudi-rs/pull/666) proposes a much broader
  Arrow-based native write API, including table creation, COW/MOR and several
  write operations. The same live check returned `state=open`,
  `merged=false`, head `4f7e9316b277dab9bd296d8bbfb2d4b9abb8cc94`,
  last updated 2026-09-03. The contributor reports Spark interoperability
  testing; this research did not independently execute that suite.

### PR #666 against Prisena's current contract

| Requirement | Source-verified finding |
| --- | --- |
| Table version 6 / timeline layout 1 | The creation interface rejects versions outside 8–9 and requires timeline layout 2. [Creation source](https://github.com/vinothchandar/hudi-rs/blob/4f7e9316b277dab9bd296d8bbfb2d4b9abb8cc94/crates/core/src/write/create.rs#L239) |
| TPC-H integer and composite business keys | Explicit key generation accepts exactly one Utf8 field; multiple fields and non-Utf8 key columns are rejected. Automatically generated keys are a different output contract. [Key generation source](https://github.com/vinothchandar/hudi-rs/blob/4f7e9316b277dab9bd296d8bbfb2d4b9abb8cc94/crates/core/src/write/keygen.rs#L116) |
| SIMPLE/BLOOM selector with Hudi record-key footer metadata | The PR explicitly defers Bloom and min/max record-key Parquet footer metadata. Record-level indexing or ordinary Parquet column Bloom filters do not establish parity with this option. [PR scope](https://github.com/apache/hudi-rs/pull/666) |
| Bounded generation and one final commit | The proposed interface accepts Arrow batches, but its batching, task ownership and write lifecycle need a dedicated adaptation and cancellation/resource test against Prisena's current generator. No equivalence was established in this research. [Writer design](https://github.com/vinothchandar/hudi-rs/blob/4f7e9316b277dab9bd296d8bbfb2d4b9abb8cc94/docs/writer-design.md) |
| Existing dependency cohort | This PR head selects Arrow/Parquet 57 and DataFusion 52; Prisena retains Arrow/Parquet 58.4 and DataFusion 54.1. Adoption therefore needs an explicit compatibility strategy. [PR Cargo manifest](https://github.com/vinothchandar/hudi-rs/blob/4f7e9316b277dab9bd296d8bbfb2d4b9abb8cc94/Cargo.toml#L39), [workspace manifest](../../Cargo.toml) |

The table-version difference is an output-profile change, not proof that Prisena
cannot read the proposed output: its current reader already has v8/v9 coverage
([tests](../../crates/prisena-hudi/src/tests.rs)). Choosing v8/v9 would still
leave the key and Bloom gaps. Keeping the published schema and business keys
requires more than adding an unrelated synthetic key column.

A Rust-only implementation is technically possible for the current bounded
generator. Hudi publishes an
[engine-neutral storage and writer specification](https://hudi.apache.org/learn/tech-specs/),
and the proposals provide concrete native implementations to study.
The project already has a Rust Parquet writer. Engineering work would still
own the selected version's table properties, Hudi metadata columns and record
keys, file naming, commit metadata, record-key Bloom encoding, and the accepted
publication/cancellation behavior. This is an engineering assessment, not a
claim that such a writer has been implemented or validated in Prisena.

## Combined assessment

There is no identified off-the-shelf Rust dependency combination that preserves
all current ORC and Hudi generation behavior. Java is an implementation choice
for these two writers, rather than a requirement imposed by either file/table
format. Removing it while retaining the current controls is a writer
implementation and compatibility project.

For a fully Rust implementation, the focused route to evaluate is:

1. Extend a reviewed `orc-rust` writer with Decimal, format-native statistics,
   Row Index and Bloom generation, preserving the supported compression and
   layout controls.
2. Implement or adapt a Hudi writer for the already admitted new-table-only COW
   scope. Explicitly choose whether to retain v6/layout 1 or change the output
   profile; retain the accepted business-key and Bloom behavior.
3. Reuse `prisena-generator`'s output authority, bounded input, cancellation and
   publication seam. Existing Session providers and SQL stay read-only.
4. Verify exact typed rows and physical structures through the current normal
   Open/Query matrix, plus an independent Apache ORC/Hudi reference reader.
   Java can remain test-only for that independent oracle while being absent from
   the application bundle and ordinary native build.
5. Remove the bundled JVM, helper JAR and preparation/bundle hooks only after
   the two writer replacements and their integration checks pass.

This is a proposed direction. It does not supersede
[ADR-0091](../decisions/0091-add-an-offline-test-data-generator.md) or
[ADR-0089](../decisions/0089-expose-format-native-generation-options.md);
no dependency pin, generator behavior or release claim changes as part of
this research.
