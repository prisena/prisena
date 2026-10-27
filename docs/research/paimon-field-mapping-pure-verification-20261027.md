# Paimon borrowed field mapping: pure source verification, 2026-10-27

This record qualifies only the finite pure `field_mapping` helper's logical
Schema compatibility and unit executions. It grants no native physical binding,
PK activation, measured rows, source association, original P/W, DV application,
evolution/sequence Query or P4–P6 acceptance. No native PK evidence is included.
The [leaf guide](../../crates/prisena-paimon/README.md#borrowed-per-file-field-id-mapping)
owns the public interface, finite refusals, original-Schema duties and limits.

## Exact source and executed units

The tested base is `61c61e04298dd1b6c5329ef069b7bfcffa6c54f8`, with exactly these
three uncommitted Rust source inputs. Documentation added after validation does
not change their bytes or the recorded compiler dependency inputs.

| Rust source | SHA-256 |
| --- | --- |
| `crates/prisena-paimon/src/lib.rs` | `00ce800d35e85776cc1082199b0fd1e96e738d164d68b2ea0abcc02e9ed5301e` |
| `crates/prisena-paimon/src/field_mapping.rs` | `b7ecc45ea828a04ed339ec2a25a790d1560a8112e5609408b83cc2cdff78d742` |
| `crates/prisena-paimon/src/field_mapping_tests.rs` | `ce470b9ff704f75770d7fcb98ee2ed9000507c94e9c9ed2d0f278f9299cdcb89` |

The source-specific validation summary is
`/private/tmp/prisena-paimon-field-map-first-tupw99m5/summary.json`, SHA-256
`d51ea906c76e4e40c3b53f5e580856451382c0ddd6a406bbdef09a7bf3a774fc`.
It retains actual argv, compiler JSON, stdout/stderr, source stamps and protections.
The first two-mode/strict run was green; no runtime RED is claimed for this slice.

| Actual command scope | Passed / failed / ignored |
| --- | --- |
| `prisena-paimon --lib --no-default-features` | 125 / 0 / 0 |
| `prisena-paimon --lib --no-default-features --features metadata-zstd` | 143 / 0 / 0 |
| All-target Clippy, no-default, `-D warnings` | Pass |
| All-target Clippy, metadata-zstd, `-D warnings` | Pass |

Both test totals include exactly 13 new `field_mapping::tests` successes. These
are `--lib` commands, not doctest, workspace, Worker/native or selection-matrix
qualification. Commands used locked/offline resolution, jobs 1, incremental 0
and serial tests. The actual graph contains no DataFusion, Arrow, SDK or Worker
compiler artifact. The metadata-zstd unit retains its own existing leaf wrapper
features; that does not select or qualify the application's native C cohort.

The independent source/artifact bindings are:

- `/private/tmp/prisena-paimon-field-map-first-tupw99m5/002-no-default-tests-source-artifact-binding.json`,
  SHA-256 `9032735218e1421878e5e9b2a917391e47877b2ec681ad6891bc2a84cea71156`.
- `/private/tmp/prisena-paimon-field-map-first-tupw99m5/004-metadata-zstd-tests-source-artifact-binding.json`,
  SHA-256 `802a060acfff7b40d1db04ba6a957b824336feb62fa97ea9bc7236b3e82cbc2f`.

They bind 37/40 actual source/fixture dependency inputs respectively, not merely
expected filenames. Each binds the actual compiler artifact event and copies its
executed binary, depfile and fingerprint outside target for retention:

| Unit | Copied test executable SHA-256 |
| --- | --- |
| Features `[]` | `8a850c46acec8a20d20081663b6af95c724e73d6f690281b8866591eab97d9f1` |
| Features `[metadata-zstd]` | `df234ed52d52fa6547d0fd3f42ccd259faad04afb023a54956c6324fd9d2cefe` |

The prior source-only freeze is retained under
`/private/tmp/prisena-p5-field-mapping-source-freeze-9fbrc4mm/summary-final.json`,
SHA-256 `047c0353999fd0612ad2905c6cef378f68ca248f98d9ad8ece32c583f12556c5`.
Its “not compiled” status describes that earlier checkpoint; the later validation
summary above supplies the actual executed unit evidence for identical Rust bytes.

## Behavior covered and limits of the result

`plan_file_fields` borrows the selected and original `json::Schema`, returns
fixed target-order slots and existing `merge::Column`/`Direction` values, and
allocates no schema/cast framework, source token, names or value arrays. It
provides Identity, IntToBigInt, MissingNull and Partition descriptions; callers
still perform all physical binding, value conversion, source capture and payment.

The fixture tests parse original committed Schema bytes from the four-table
[reference corpus](../../test-data/paimon-p5-logical-v1/README.md). They visit all
13 recorded selected Snapshots and all 35 active-file original/selected Schema
pairs. They do not regenerate fixtures, execute Java, apply a plan to Arrow, or
claim the logical-row oracles as native results. Additional direct assertions
cover rename/reorder, added nullable IDs, drop/re-add `retired` ID 4→7,
INT→BIGINT with the original Schema unchanged, and large sparse field IDs.

`MissingNull` requires a nullable selected ID absent from the original declaration
and strictly above original.highest_field_id. A missing physical field declared
by that original Schema is outside this helper and must refuse in the physical
checker; it cannot be filled from this result. This sufficient rule does not
prove arbitrary evolution lineage. Key/partition shape and all option values
remain stable; equal Schema IDs cannot change their admitted field layout.
Other casts, logical nullability changes and ambiguous missing IDs refuse.

Sequence tests cover one existing BIGINT field, both explicit directions,
reordered target position and stable original identity/configuration; malformed,
missing, multiple or changed configuration refuses. Nullable BIGINT declarations
remain compatible metadata, while actual NULL sequence values must still refuse
in native/merge. This helper does not compare data, reverse an internal sequence,
apply RowKind rules or keep partition groups separate. Those caller obligations
remain mandatory before any PK row result can be admitted.

Exact/one-less tests exercise every narrowed limit and cumulative work. Widened
limits refuse. Every observed checkpoint preserves its original typed cause,
including an owning error object, and returns no partial plan. The shared
thread-local System allocator witnesses zero requests only inside synchronous
helper calls; fixture/error construction and assertion formatting are outside.
`working_storage_bytes()` quotes the fixed data Layout, tested <=4 KiB; that is
not a machine-stack, ABI/native allocator, RSS or original P/W bound.

The recorded verification keeps all 118 protected native-cache files unchanged
in bytes, modes and mtimes, all original 84 fenced standard/PK files unchanged,
and the exact root lock bytes/718 external records unchanged. This doc addition
changes no implementation, tests, manifests, dependency pins, fixtures or ADR.
The broader original corpus is separately retained by the committed fixture
provenance. Source facts and published Java observations are separate evidence;
there is no complete source-to-JAR rebuild or application authority claim.

The frozen 48-file upstream inventory and actual published-Java observations
remain separate reference evidence. This pure result does not close source gaps
for the complete upstream mapping builder, partition integration, SchemaManager
history/default handling or generated NULL comparator. Broader lineage, defaults,
NULL user ordering and native physical casts require their own source-bound work.
