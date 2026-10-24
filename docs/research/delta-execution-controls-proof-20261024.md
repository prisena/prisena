# Delta execution handoff and metadata control source proof — 2026-10-24

## Scope and source identity

This record covers the inventoried **excluded** deltalake-core1.1.2 source and
its independent checks workspace. [ADR-0194](../decisions/0194-inventory-delta-provider-read-context-source.md),
[ADR-0195](../decisions/0195-admit-owned-checked-data-handoff.md) and
[ADR-0207](../decisions/0207-import-reconciled-delta-seed-through-official-core.md)
retain their accepted scope. This slice supplies no ADR-0209 decision or
application dependency/native-row adoption. The
[source guide](../../third_party/deltalake-core/README.prisena.md) owns the
inventory and supported proof boundaries; the
[migration ledger](../TABLE_FORMAT_PLUGIN_PLAN.md) keeps later gates explicit.

Fixed verification source is `f472433737139921c274fa07b1fdb20ac06535ad`, directly
on actual merged main `6fa21acf7f81c166a93f7419b0fa36cc1b362e0d`. All25 changed
paths stay within the excluded core; application/SDK/native source, declarations,
permissions, manifests and lockfiles remain unchanged. Import records preserve
7,406 protected paths outside that set. Only `third_party/deltalake-core/checks`
selects this source; DataFusion55.1/Arrow-Parquet59.3/object_store0.13.2 and the
published kernel0.28.1/default-engine0.28.0 identities stay fixed. The independent
core floor1.95 does not change the application floor.

The published archive remains SHA-256
`dbbe04f5de2041c60621db9c6ea1d12dcfe836f61d4c23c19c8dffc9e1d34d5c`,
4,036 regular files/18,019,405 bytes. Current exact patch
`d33aaf0dc82fa6da9bc1daadb8d6ce7b4d965853b67a3422ac9beb2398af571e`
and inventory
`abe56c874f99235a7e9518a7ef5fa841b87207250b482e53350b56544a3cd8e0`
cover16 patched and six added source files. Original archive/manifests/licenses
and unchanged source bytes remain checked; the verifier does not exempt their
contents or relax exact patch equality.

## Actual execution, rebuild and error ownership

The optional read-context hooks keep no-op defaults for existing callers. A
checked caller validates the actual TaskContext and lends its exact Arc before
any child can open a file. The actual DeltaScanStream retains the Arc through
lazy FileOpener work and child/context cleanup. A weak opener handoff cannot be
filled by a newly manufactured planning Session task/runtime. Tests distinguish
positive execution, a foreign Arc, repeated/self-join executions and failure/
cancellation cleanup.

Prior rebuild admission precedes format-owned cloning and child delegation,
including Option-returning fetch attempts. Refusal does not silently replace an
original owning error/payment with a different error. Metadata consumers preserve
original concrete failures in a narrow carrier at their three checked boundaries;
the ordinary blanket conversion remains unchanged. Required typed metadata still
registers activity before evaluator/channel construction or scheduling, and the
real producer owns it through captured iterator/engine/sender cleanup.

Source quiescence, task/runtime death, value/error last Drop and actual account
zero remain independent. These seams do not grant public Arrow aliases automatic
credit or define a production total constructor allowance.

## Pure controls and bounded transport proof

Named actual factories expose future, stream, iterator and dispatcher payload
Layouts without invoking those factories. CoreControls separately names the
metadata consumer map Box, Once/Ready refusal Box, producer Box<DataFusionError>
and Rc<RefCell<Option<DeltaTableError>>> slot. Inline controls are separate from
owning error/String/schema/Arrow payloads. The source-capturing producer payload
is counted separately from ordinary opaque scheduler/task bookkeeping.

The real metadata and empty-NoDV paths retain their original capacity-100 mpsc
channels. The narrow transport proof is limited to complete zero/one-batch seeds,
same fixed Version and NoDV: at most one metadata send and zero DV sends. Public
Result payloads can align16. Block Layout derives from header32 and32 payload
slots with alignment/padding checks, rather than assuming eight-byte payload
alignment. Known std/parking_lot lock-shape arithmetic and unknown-shape refusal
remain separate from actual selected-backend allocator observations.

The four focused controls tests run inside the82-test main-based checked suite.
The pure getter asserts zero allocations; real constructor/provider cases assert
requested layouts, seed/send/EOF premises and original owning-error last Drop.
Passing those tests does not relax `public_layout_supported`: Scalar's full enum
has alignment16, while the broader unfinished formulas require at most8. That
global native gate remains false. This record supplies no actual std-backend
allocator witness, complete foreign/kernel error/bootstrap bound, total native
P/W reservation or native row admission.

## Historical private failures and corrections

Private source `f584a7cec8cefcf6f260b1a1e2dbc277e7595a3d` and its dirty freezes
precede the main-based run. The first focused attempt had two E0405 compiler
errors for a missing DeltaReadContext import; no tests ran (exit101,3.587s).
After that import, the next attempt executed four tests and all four failed
(exit101,63.886s): the assumed <=8-byte payload alignment/global native gate
caused Platform refusals, and actual requests revealed the empty JoinSet in the
NoDV constructor window. The repair derived the narrow block Layout for the
actual16-aligned Result payloads. Independently isolating JoinSet's real control
corrected the mistaken three-request window to four identified allocations;
it was not absorbed into a margin or a weakened count assertion.

The private successful focused run passes4 tests (14.720s,77 filtered) and exports
**15 private traces/709 allocator requests**. Its default42/checked81 suites and
default strict passed on freeze03. Freeze04 differs only by two equivalent test
style repairs (`expect_err` and a let-chain); checked strict/source/cohort/format
pass there, with no broad repeat of the earlier full tests claimed. The private
raw trace export is `/tmp/prisena-delta-four-core-controls-gates/actual-traces-attempt03.json`.
These counts/requests are historical private evidence, not a newly exported
main-based trace set. Current43/82 below are separate complete executed suites.

The preserved historical allocator observations also distinguish matching request
sizes from attribution: the normal metadata phase includes an opaque Tokio task
cell and evaluator work. An isolated real channel constructor establishes the
payload-block/control layout; actual provider tests establish route and count.
Arithmetic tests for both known lock branches do not become a compiled std-lock
allocator observation. The broader Scalar gate was not relaxed in that repair.
Existing vendor warnings, the large macOS unwind linker advisory and
proc-macro-error2 future notice remain visible, without warning suppression.

## Public multipart regression retained verbatim

The main-based slice preserves the complete existing213-line genuine multipart
checkpoint/Version11 Remove-tail/missing-part test exactly once. Its SHA-256 is
`2b5f37c14c754e47a74f1e3ce907f036522c052d4cab193c8698e6ced503f40c`.
Stock/leaf selected recipe and literal physical-row assertions remain. The
[typed-seed record](delta-typed-seed-proof-20261024.md) retains that earlier
Spec finding, absolute-oracle correction and B1 identities. An older private
42/81 module was not substituted for public main's additional test.

## Fresh main-based verification at f4724337

All nine commands below pass on the same fixed source. Each records7,431
pre/post source-input hashes and equal active #719 application-pair hashes.
Those pair checks protect an unrelated running acceptance cohort; they are not
Delta or Iceberg native acceptance. #719's separate minimum-window native gate
is not accepted by this source proof.

| Gate | Result | Exit | Seconds |
| --- | --- | ---: | ---: |
| 01-source | Complete archive/inventory/exact patch |0|2.382|
| 02-cohort | Locked engine/cohort identity |0|2.397|
| 03-default | Default tests:43 passed/0 ignored |0|86.691|
| 04-checked-data | Checked-data tests:82 passed/0 ignored |0|94.727|
| 05-default-strict | Default strict all targets |0|28.519|
| 06-checked-strict | Checked-data strict all targets |0|28.525|
| 07-harness-format | Independent harness format |0|2.400|
| 08-source-format | All22 inventoried changed-source format |0|2.396|
| 09-diff | Main-to-head diff whitespace |0|2.399|

Both complete suites have0 failures,0 ignored and0 filtered. The source gate
checks4,036 original files/16 patched/six added. The cohort gate preserves433
original registry identities,28 exact root proof identities,47 application-
shared packages/three helpers and the same three fixed feature-edge additions.
No compiler job overlapped this authorized window. Commands use pinned1.98.1,
locked/offline jobs1 and the worktree's ordinary independent target/profile;
no compiler/profile/feature/cache workaround or new dependency resolution was
introduced. Disk guard never stops these nine gates; minimum recorded free
space is27,128,635,392 bytes.

Exact executed argv, rendered as shell commands from the repository root:

```sh
# 01-source
python3 third_party/deltalake-core/verify-source.py

# 02-cohort
python3 third_party/deltalake-core/checks/verify-cohort.py

# 03-default
cargo +1.98.1 test --manifest-path third_party/deltalake-core/checks/Cargo.toml --lib --locked --offline -j 1

# 04-checked-data
cargo +1.98.1 test --manifest-path third_party/deltalake-core/checks/Cargo.toml --features checked-data --lib --locked --offline -j 1

# 05-default-strict
cargo +1.98.1 clippy --manifest-path third_party/deltalake-core/checks/Cargo.toml --all-targets --locked --offline -j 1 -- -D warnings

# 06-checked-strict
cargo +1.98.1 clippy --manifest-path third_party/deltalake-core/checks/Cargo.toml --features checked-data --all-targets --locked --offline -j 1 -- -D warnings

# 07-harness-format
cargo +1.98.1 fmt --manifest-path third_party/deltalake-core/checks/Cargo.toml -- --check

# 08-source-format
rustfmt +1.98.1 --edition 2024 --check --config skip_children=true \
  third_party/deltalake-core/src/delta_datafusion/mod.rs \
  third_party/deltalake-core/src/delta_datafusion/native_layout.rs \
  third_party/deltalake-core/src/delta_datafusion/native_layout_datafusion.rs \
  third_party/deltalake-core/src/delta_datafusion/native_layout_foreign.rs \
  third_party/deltalake-core/src/delta_datafusion/native_layout_transport.rs \
  third_party/deltalake-core/src/delta_datafusion/read_context.rs \
  third_party/deltalake-core/src/delta_datafusion/table_provider.rs \
  third_party/deltalake-core/src/delta_datafusion/table_provider/next/mod.rs \
  third_party/deltalake-core/src/delta_datafusion/table_provider/next/scan/exec.rs \
  third_party/deltalake-core/src/delta_datafusion/table_provider/next/scan/mod.rs \
  third_party/deltalake-core/src/delta_datafusion/table_provider/next/scan/plan.rs \
  third_party/deltalake-core/src/delta_datafusion/table_provider/next/scan/replay.rs \
  third_party/deltalake-core/src/delta_datafusion/table_provider/next/scan/runtime_filter.rs \
  third_party/deltalake-core/src/kernel/mod.rs \
  third_party/deltalake-core/src/kernel/models/actions.rs \
  third_party/deltalake-core/src/kernel/snapshot/iterators.rs \
  third_party/deltalake-core/src/kernel/snapshot/iterators/scan_row.rs \
  third_party/deltalake-core/src/kernel/snapshot/mod.rs \
  third_party/deltalake-core/src/kernel/snapshot/reconciled.rs \
  third_party/deltalake-core/src/kernel/snapshot/scan.rs \
  third_party/deltalake-core/src/kernel/snapshot/serde.rs \
  third_party/deltalake-core/src/kernel/snapshot/stream.rs

# 09-diff
git diff 6fa21acf7f81c166a93f7419b0fa36cc1b362e0d --check
```

Results are `/tmp/prisena-delta-core-controls-main/gates-01/RESULTS.json`, SHA-256
`e5e186f475bb8b551f261134ac7cd0b4ee665318d7ad9e4942f2294ebe6aaa9d`;
each named log and `source-before.json` are beside it. Import protection is
`/tmp/prisena-delta-core-controls-main/application.json`. Independent Standards
and Spec reviews (`standards-f472.md`, `spec-f472.md`) each report0 actionable
findings at f472; their fixed comparison/diff/source identities remain recorded.
Final documentation publication and its subsequent independent review are
separate from those source reviews; editing this record does not rerun gates.

## Remaining application and native gates

This source-only slice changes no application bridge/backend and requires no new
app native smoke. It supplies none: native Delta retains metadata-only
capabilities, and the independent checks workspace remains the only selector.
Root dependency/Rust-floor policy, SDK/native caller composition, original P/W
constructor/error/bootstrap admission, actual checked physical/partition/source
bounds and full last-alias/account-zero proof remain separate. A later adopted
application behavior must run its relevant paired build and native workflow.
No ADR-0209 approval, native rows/Preview/SQL, complete table migration or
Iceberg/#719 acceptance follows from this excluded source record.
