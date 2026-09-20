# ADR-0089: Expose format-native generation options

> [!WARNING]
> **ORC/Hudi option scope superseded by
> [ADR-0147](0147-retire-non-rust-orc-and-hudi-generation.md).**
> Their Generate Functions and writer controls are removed. The six retained
> Rust writers keep their format-native options; the body below preserves
> historical profile evidence.

> [!WARNING]
> **Worker ownership follow-up accepted in
> [ADR-0146](0146-own-generation-publication-and-helpers-in-the-worker.md).**
> Every typed option/default/dependency and single-format Activity interaction
> remains, but the accepted request freezes into a Generate Worker Job and the
> Worker applies it. The host owns no writer or helper adapter. Implementation
> remains pending; the body below preserves the existing option evidence.

- **Status:** Option-application ownership partially superseded by ADR-0146 on
  2026-09-16; accepted and implemented profile semantics otherwise
- **Supersedes:** ADR-0091's fixed-basic-profile-only product boundary and, from 2026-09-04, its Activity format multi-selection
- **Relates to:** ADR-0069, ADR-0091, ADR-0088, ADR-0090
- **Worker migration:** ADR-0138 preserves every typed option and validation
  rule while moving each writer into its owning selected format cohort.

## Context

After the first generator was implemented, the owner requested configurable
indexes, Row Group settings and other parameters appropriate to each format.
The previous decision to defer advanced controls therefore no longer governs
the admitted settings below.

Different formats expose different physical structures and index semantics.
Some tempting Paimon properties are ignored by the pinned native writer;
Hudi's write index is not a Parquet column Bloom Filter; and CSV's admitted
reader contract does not accept arbitrary delimiter/header variants.

## Decision

Add one closed `formatOptions` value to a Generation specification and its
retained snapshot. Each format has its own typed configuration. Resolve missing
request options to explicit defaults, reject unknown fields/enums and invalid
ranges/combinations, and freeze the resolved value when an attempt is accepted.
The sidebar exposes supported settings for the selected format, retains
other formats' drafts, offers per-format reset, and displays the completed
attempt's frozen configuration. It never exposes an arbitrary writer-property map.

Admit these controls through the existing writer interfaces:

| Format | Controls |
| --- | --- |
| Parquet | Row Group rows, target Page KiB/rows, compression, dictionary encoding, statistics/Column Index, Offset Index, Bloom Filter column selection and false-positive probability |
| ORC | Stripe MiB, compression buffer KiB, codec, Row Index stride, Bloom columns and false-positive probability |
| Avro OCF | Block KiB and the enabled null/deflate/snappy/zstandard codecs |
| CSV | LF/CRLF and necessary/always quoting, retaining `csv-standard-v1` UTF-8/comma/header rules |
| Paimon | Target file MiB, actual native Parquet buffer MiB, unaware/fixed buckets, codec and Manifest column-statistics mode |
| Iceberg / Delta | Independent data-file row limits and nested Parquet controls |
| Hudi | SIMPLE/BLOOM write index, codec, Parquet Row Group MiB, Page KiB and maximum file MiB |

Paimon uses the actual `write.parquet-buffer-size` setting. Its fixed buckets
hash the existing TPC-H key columns without deduplication. No ignored Paimon
embedded/Page/Bloom index setting is exposed. Hudi remains COW v6 with metadata
table disabled; SIMPLE explicitly omits Hudi record-key footer Bloom metadata,
while BLOOM enables it. Existing read-only inspection, catalog and remote
authority boundaries are unchanged.

Enforce API dependencies: Parquet Page statistics require Offset Index; ORC
Bloom requires a nonzero Row Index stride; Hudi Page ≤ Row Group ≤ file sizes.
Use a conservative structural envelope to prevent tiny Parquet groups/pages
or table files at large scales from creating unbounded metadata/file counts.
These are admission bounds rather than exact output estimates or an override
of normal Open budgets. Target byte sizes remain targets where upstream writers
check them at batch boundaries.

The Java private protocol becomes version 2 with a required `--protocol=2`
argument and exact `{schema, primaryKey, options}` header. An old helper rejects
the argument count rather than silently ignoring newly requested settings.
Dependency versions remain unchanged; existing Avro codec features are made
explicit at the generator dependency.

Verification removed transitive ORC 1.6 classes that shadowed the intended
Java ORC 2.2 writer/reader, paired the matching ORC-format protobuf classifier,
and added class-provenance checks plus clean Maven builds. ADR-0090 repairs
the existing checked Avro reader's fragmented sync handling and terminal-error
consumer behavior exposed by the small compressed-Block matrix.

### 2026-09-04 interaction refinement

The owner requested selecting only one output format at a time and seeing that
format's configuration immediately. Keep table multi-selection, make output
format a single choice with Parquet as the default, and show the selected
format's settings directly below the selector without an Advanced reveal step.
Switching formats preserves each format's draft; reset affects only that
format. A new Activity request submits one format to the existing native batch
API. This changes neither the writer options nor output authority and lifecycle.

The previous 64-output native interaction and 88-output core matrix remain
dated evidence for the earlier multi-format UI and internal batch API. They
do not establish acceptance of the refined single-format interaction, and the
remaining native steps interrupted by macOS locking stay pending.

## Consequences

The owner can create useful physical variations without editing code or adding
general SQL writes. Profiles retain format-specific meanings and units; one
shared Parquet configuration implementation serves three real consumers.
The new parameters require physical-output and native acceptance checks.
[The Generator contract](../DATA_GENERATOR.md#verification-and-limits) records
the current evidence separately from the earlier fixed-profile baseline;
Browser Mock evidence does not establish native Window interaction acceptance.
