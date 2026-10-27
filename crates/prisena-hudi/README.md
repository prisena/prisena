# prisena-hudi: bounded metadata prerequisites

This source-neutral leaf parses Java `Properties.load(InputStream)` evidence,
[active-timeline filename declarations](TIMELINE.md), and bounded
[v6 commit/replacecommit JSON declarations](COMMIT.md), plus
[bounded v6 COW selection over caller declarations](COW_SELECTION.md), and
[bounded latest-schema declarations](COW_SCHEMA.md).
It has no filesystem, SDK, Host, Worker, Hudi provider or engine dependency.
The COW module reduces the supplied completed write declarations to ordinary owned
locators. It does not validate a captured Hudi table, discover source files,
establish an authoritative snapshot or admit Preview/Query. No application
plugin is supplied here.

The separate [native adapter](../../plugins/formats/hudi/native/README.md)
owns filesystem capture and its separately recorded native acceptance. The
timeline module preserves original names, states and textual instant identifiers;
the commit module preserves original JSON ranges and ordered typed declarations.
These pure modules read no files or prove capture closure. The linked guides own
their bounds, fixture binds and remaining semantic/source gates.
The only production dependency is the local neutral `prisena-json` leaf.

The current MOR assembly additionally imports borrowed inner writer-schema
admission, metadata-only range framing, [dedicated Delete V3 declarations](DELETE_V3.md)
and typed dedicated-delete selection. It now also adds the distinct
[metadata-only mixed Parquet/Delete declaration view](MOR_PARQUET_DECLARATIONS.md#metadata-only-mixed-declarations-current-uncompiled-candidate)
over actual captured range metadata, using one private Whole/Meta semantic core.
That view has no body accessor and defers all payload/version/row admission to W.
These combined modules are compiled and exercised by the later Hudi282/0
component result; prior `2f6cc97b` results retain their original source.
[The import record](checks/mor_integration/SOURCE_IMPORTS.json) binds the immutable
prepared inputs. The native MOR planner/scan now consumes these APIs under
its separate actual held-source/P/W/schema/record gates; the leaf grants none
of those rights by itself.

The main-based H4 foundation candidate also adds pure
[format-1 log framing](LOG_FRAMING.md),
[finite MOR embedded-Parquet declarations](MOR_PARQUET_DECLARATIONS.md),
[bounded deltacommit JSON projections](MOR_COMMIT_DECLARATIONS.md), and
[finite legacy key selection](MOR_KEY_SELECTION.md). The filename getter reuses
the finite basename grammar for ordinary declarations. The finite native
`mor_plan` now decodes actual captured completed JSON and visits its original
metadata; `mor_scan` visits complete original-W Delete V3 and typed selection
before row output. Framing/envelopes, JSON declarations and key indices alone
grant no physical/schema/record/source/payment authority. Source213 has scoped
closed/native update/delete/lifecycle results; current94 focused212/70/strict/
frontend checks pass, and its matched native delta is complete. All34 source94
test selections pass; strict/latest-main integration remain pending.
See [the integration record](../../docs/research/hudi-cow-mor-integration-verification-20261028.md). The 67 added cases are included in the actual Hudi151 / JSON21 passing
units and strict all-target Clippy at `2f6cc97b`; see [the source-bound qualification](../../docs/research/hudi-mor-foundation-verification-20261027.md).
This pure-leaf result does not qualify a native MOR caller.

Current source and original fixture checks (no Cargo):

```sh
python3 -B crates/prisena-hudi/checks/cow_selection/verify_sources.py
python3 -B crates/prisena-hudi/checks/log_framing/fixtures.py verify
python3 -B crates/prisena-hudi/checks/mor_parquet/fixture.py verify --archive /path/to/v6_nonpartitioned.zip
python3 -B crates/prisena-hudi/checks/mor_commit/verify_fixtures.py --original-root /path/to/original
```

The last command requires the exact original archive from the recorded official
source. Unit tests use the tracked bounded member copies. See
`checks/mor_foundation/SOURCE_PROVENANCE.json` for the candidate source identity.

The grammar follows [Oracle Java SE 26 Properties documentation](https://docs.oracle.com/en/java/javase/26/docs/api/java.base/java/util/Properties.html#load(java.io.InputStream)):
ISO-8859-1 bytes, Java whitespace/comments/separators, odd-backslash natural-line
continuations, standard properties escapes and exactly four Unicode hex digits.
Unknown escapes drop their backslash; decoded Unicode is not reparsed as syntax.
All duplicate occurrences survive in source order; lookup uses the last decoded
key. Each occurrence records its original source byte interval. Original bytes
remain caller-owned. Malformed Unicode fails with an original source offset.
An explicit restriction rejects unpaired UTF-16 surrogates; valid pairs become
Unicode scalars. NUL and other valid control characters remain evidence.
Malformed Unicode-escape syntax in either field of the same occurrence takes
precedence over the scalar-only refusal; a prior completed unpaired occurrence
refuses before a later occurrence can overwrite it or fail.

| Axis | Fixed ceiling |
| --- | --- |
| Source bytes / occurrences | 64 KiB / 256 |
| Decoded UTF-8 key / value | 512 bytes / 8 KiB |
| Aggregate decoded UTF-8, including duplicates | 64 KiB |
| Metered parser steps | 2 Mi steps |

Limits may only narrow, including to zero. Input/count/decoded/work checks precede
their corresponding output growth. Decode measures both fields and aggregate
allowance before reserving either String. Scratch requests at most one
source-offset slot per input byte; the output Vec requests at most
`min(input bytes, occurrence limit)` slots. Strings request their measured UTF-8
length. Reservations are fallible.

`properties_storage_quote(input_bytes, limits)` validates allocation-free and
returns separate logical-scratch, occurrence-slot, decoded-string and inspection
shell requests plus their checked sum as `peak_requested_bytes`. Slot sizes come
from the actual private Rust types. The string family is at most
`min(max_decoded_bytes, 2 * input_bytes)`: a Latin-1 byte needs at most two UTF-8
bytes, a six-byte Unicode escape at most three, and a twelve-byte surrogate pair
four; other escapes/continuations cannot increase that bound. Source bytes are
not reused between decoded occurrences. Each Vec and each String reserves once;
guarded writes prevent growth, so no old/new growth-buffer overlap is required.
Failure prefixes remain within the same quote. Requested-Layout tests observe
real allocator requests, error prefixes and deterministic mutations, and require
zero reallocations. This is a prior parser component a caller can pay, not an RSS,
allocator-overhead or application Complete/C guarantee. Caller source and
checkpoint/error storage are separate.
`retained_storage_bytes` audits surviving Rust capacities separately, excluding
caller source and allocator overhead. The pure parser creates no payment or
publication authority. Checkpoints run before allocation, every 256 metered
steps and before success; caller failures return without conversion.

```sh
cargo test -p prisena-hudi --locked
cargo clippy -p prisena-hudi --all-targets --locked -- -D warnings
```

The optional differential check requires Python 3, a JDK 17+ and the selected
Rust compiler only for this check. It compiles the actual leaf and its local
neutral JSON dependency directly with
`rustc` and the Java oracle with `javac` into an automatically removed temporary
directory; no Java dependency, integration-test target or generated fixture
enters the application. From the repository root, with the intended JDK on PATH:

```sh
python3 crates/prisena-hudi/checks/compare_properties.py \
  --java "$(command -v java)" --javac "$(command -v javac)" \
  --rustc "$(rustup which rustc)"
```

The source-coded corpus uses seed `0x48554449`: all length-one through
length-four combinations of nine structural bytes, 6,000 random Latin-1/escape
sources, 1,000 UTF-16 escape sources and fourteen explicit edge/mixed/duplicate
cases. The Java oracle uses actual `Properties.load(InputStream)`, observing
every `put` before an overwrite. It signals scalar refusal only when a decoded
key/value really contains an unpaired surrogate; no Rust refusal is ignored.
Malformed mixed escapes remain syntax errors. OpenJDK 21.0.10 and Rust 1.98.1
passed all 14,394 cases with zero differences and 151 matching explicit
surrogate refusals on 2026-10-26. This is grammar/requested-Layout evidence only,
not Hudi source, provider or native acceptance.
