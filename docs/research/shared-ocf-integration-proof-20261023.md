# Shared bounded OCF extraction: integration proof — 2026-10-23

[PR #705](https://github.com/prisena/prisena/pull/705) builds on merged #704
`7f45130f7abb462f8587614829f797c2ef10d5af`. Tested implementation is clean
`b26b9dab773286b156bef7a702271af12e88deec`; later acceptance changes are
Markdown only. ADR-0196 accepts shared implementation ownership and preserved
Avro compatibility. This is a prerequisite for subsequent Iceberg work, not
its parser, plugin, complete-record capability or row acceptance.

## Exact ownership move

The three modules match their old Avro bytes at the merged base:

| Module | SHA-256 |
| --- | --- |
| `capture.rs` | `7a20bc539cbee54cd496a714acdf9efcf0788c64505ccd0fbb4052084adaedfb` |
| `schema.rs` | `1cfbae358adabdf67266749beeb89b941c364e951429306c4c77c5c6a8cc9df2` |
| `reader.rs` | `86dbcf8cc371d2ee6dcde7944a44a732c9bde9268ec76cb87c80f9735bf48e26` |

`OcfOpenBudget`'s concrete declaration and the allocation helper are exact
original slices too. Avro's original public functions/types are identity
reexports of the same declarations. Concrete Avro names preserve derived Debug
text, field types, traits, diagnostics and behavior. Canonical Rust type_name
paths now name the shared owner; they are not wire/serialization contracts.
The existing Avro generator, compatibility tests, native adapter, tracked
fixture, third-party inventories/patches and toolchain remain unchanged.

The light crate reaches only JSON/framing dependencies; checked records and
five codec passthrough features select the same inventoried synchronous Arrow
Avro reader. Feature unification is not caller codec permission. The application
lock adds local prisena-ocf0.1.0 and replaces Avro's JSON edge with OCF; all 661
external package records (660 registry packages and one pinned Git source),
checksums, sources and dependency edges compare equal.
No dependency-version, source-pin, Rust-floor, permission, plugin declaration
or default-product change is selected.

## Actual automated gates

All successful results below bind b26b9dab. Focused/matrix suites overlap
workspace/selection counts and are not added together. Full logs and exact
commands/results are `/tmp/prisena-ocf-integration-gates/results.json` and its
named `.log` files.

| Gate | Actual result |
| --- | --- |
| Workspace | 1396 passed, 0 failed, 24 explicit opt-ins ignored; 61 unit/doc suites. Strict all-target Clippy and format exit 0. |
| Neutral features | Light, checked records, each of deflate/snappy/zstd/bzip2/xz and all features: all eight modes pass tests and strict all-target Clippy. Each neutral mode runs three tests: two moved schema cases and one real lazy-framing case. |
| Avro compatibility | Existing 20-test suite passes. The two original schema tests moved with the byte-identical schema module; total workspace coverage gains the new lazy case. |
| Checked source | ORC and Arrow Avro inventory verifiers pass; Arrow Avro remains all 30 published files and its exact seven-file patch. Its independent locked 26-case harness and strict Clippy pass in the harness's own normal target/profile. |
| Frontend/contracts | 2395 Bun tests/37522 expectations pass; build contains no Mock recordings; wire/plugin/mark/import/engine-free Host and all 13 selected frontend gates pass. |
| Worker/cohort | Full plugin feature, isolated leaf, selected test/strict-Clippy, catalog fixture and graph gate exits 0. The excluded Delta cohort verifier still passes. |
| Diff | Tracked worktree remains clean after native build; whitespace and owning-document links are checked before publication. |

The unchanged example creates a disposable 64203-byte rich Deflate source
(1025 records/205 Blocks/15 fields). The preserved API's actual full read yields
two batches, sequential IDs1–1025 and SUM(id)525825 at pre-rebase f4ee9e4a.
Its moved modules/budgets/manifests are unchanged at b26b9dab. This earlier CLI
proof is not SQL or native evidence; [the separate native record](shared-ocf-native-acceptance-20261023.md)
accepts the new bundle's real rich-source Preview/full SQL and retained-Run
resource release. The source is unchanged after these reads.

Initial failures are retained. The fresh worktree first lacked the ignored
Tauri PNG, so workspace compilation stopped before tests at generate_context.
The existing `bun run icon` generated it. The first Bun run had 0 passes/208
import errors because node_modules/happy-dom was absent; the existing
`bun install --frozen-lockfile` repaired setup without changing the lock.
`workspace-tests-attempt1.log`, `bun-tests-attempt1.log` and setup logs retain
those failures. Previously successful gates are not relabeled as failed.

An initial independent-harness run used the shared app target. Although it
passed, the recorded acceptance uses the separately rerun own-target commands
(`avro-independent-own-target-{tests,clippy}.log`), with CARGO_TARGET_DIR unset.
Both preserve the same independent lock and normal profiles. No source,
allowance or test assertion changed for these environment corrections.
Unchanged macOS large __eh_frame notices and the existing frontend chunk-size
advisory are separate from successful strict Clippy gates.

## Review and remaining gates

Independent implementation Standards and Spec reviews each report zero
remaining findings at b26b9dab. They independently compare source moves,
public aliases and registry/dependency-edge equality. The acceptance-document
increment receives a separate two-axis review before exact-head merge.

The existing `inspect` still seeks past stored payloads and counts declarations.
Prefix reads remain partial; only a fully drained scan checks actual totals.
Public mutable capture evidence is no CompleteOcf token. Caller permits must
still cover source/schema/decoder/flush/error and retained aliases; the move
supplies no new constructor or aggregate table resource proof. Private research
prototypes under /tmp are not selected by this PR.

Bounded complete manifest/list validation, raw metric/semantic checks, exact
parser admission and actual Iceberg P5/P6 remain required. Production Delta
range/metadata/DV admission, Preview/SQL and P7/P8 reconciliation/combined
acceptance also remain required. The overall migration is incomplete.
