Current MOR integration shares the private core with a new typed-delete entry.
That refactored source and its new/differential tests are UNCOMPILED/UNRUN here;
the original qualification below remains bound to `2f6cc97b`.

# Bounded legacy MOR key selection

All twelve cases pass within the Hudi151 / JSON21 run and strict all-target
Clippy at `2f6cc97b`; see [the source-bound qualification](../../docs/research/hudi-mor-foundation-verification-20261027.md).

This is a source-neutral index selector, with no application/native caller. It
does not read Arrow, Parquet, Avro, sources, logs, properties or commit metadata.
Ordinary borrowed input fields are not schema/record/payment admission tokens.
This pure module adds no dependency, SDK/native capability or generated output.

The first profile assumes an independently admitted exact legacy
`OverwriteWithLatestAvroPayload`, non-null stored key/partition and one Int64
ordering field. Before calling, the source/decoder must admit **all** relevant
base/log records and delete/operation controls. Both base and log duplicates
refuse; deletion/tombstone and different payload modes refuse. This does not
cover log preCombine, event-time, deletes or the full H4 snapshot requirements.

For that finite profile, the pinned Java0.14.1 implementation returns the incoming
log row from `combineAndGetUpdateValue` irrespective of base ordering. This is
separate from log-vs-log preCombine; this draft refuses repeated log keys. See
the exact original methods at
[OverwriteWithLatestAvroPayload.java51–76](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/model/OverwriteWithLatestAvroPayload.java#L51-L76)
and the existing research record. No Java or upstream row oracle has been run
for this draft. Tests are twelve uncompiled semantic/limits/error cases.

Selection is by original key+partition; a matching log/base identity must retain
one file-group identity. Base order is preserved with replacements represented
by their original log indices, then new log keys follow original log order.
There is no synthesized row, schema, count, Row or sorted-key promise. SQL value
filters and projection must follow selection so an obsolete matching base row
cannot survive a nonmatching replacement.

The module constructs no heap collection or owned string. It bounds aggregate
rows4096, key256B, partition1024B, text2MiB and work64Mi; limits only narrow,
including zero. Duplicate validation and key association are bounded O(n²), so
work refusal can occur below the row ceiling. A complete validation and complete
selection measurement precede callbacks. Complete replay work is preadmitted
before the first callback; original checkpoint/visitor errors are moved without
conversion and stop immediately. Caller input backing, callback/error allocation,
source/decoder/Arrow buffers and original P/W remain separate and unpaid here.

Pure compile/test/strict, source reviews and requested-Layout cases are recorded
above. Before native adoption, independent typed row oracles and actual
physical/schema/source/merge/PW/aliases/Worker/native gates remain required.
This draft grants no native rows and does not complete Hudi read-only support.

## Typed dedicated-delete entry

`visit_changes(base, logs, limits, checkpoint, visitor)` takes original
RowIdentity bases and `LogChange::{Data, DedicatedDelete}`. DeleteIdentity
retains key/partition/group plus the exact
[Delete V3 ordering enum](DELETE_V3.md). Complete identity/duplicate/group
validation and a metered typed-order scan precede selection. Null refuses;
Integer0 and every Long value remain distinct declarations. With one LOG change
per key, a dedicated delete suppresses a matching BASE irrespective of BASE
ordering; an unknown-key delete emits no row. Data+Delete, Delete+Data, repeated
Delete and every other repeated LOG key refuse before output. Multi-LOG
precombine and row markers are unsupported.

Only surviving original Data row indices escape. Log ordinals index the original
LogChange array, including delete gaps; they always identify Data. Input-row
stats count BASE identities and all LOG changes, not decoded output rows. SQL
filters/projections must follow selection. TypedError wraps the existing Error
or an explicit NullDeleteOrdering; original E remains unchanged. The same
narrow-only count/text/work limits cover the complete input. No source, payment
or Arrow row is constructed.

The original12 tests and public legacy API are unchanged. Sixteen new tests and
a fixed2f source/original12-test differential oracle remain UNRUN, including the
independent original8-input/3-delete/5-survivor SQL declaration control. Those
declarations are not actual Parquet-decoded records or a native merge result.
