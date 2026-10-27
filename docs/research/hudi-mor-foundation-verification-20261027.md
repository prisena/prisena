# Hudi MOR pure foundation verification — 2026-10-27

[PR #810](https://github.com/prisena/prisena/pull/810) adds format-1 log
framing, finite embedded-Parquet and deltacommit JSON declarations, shared finite
basename parsing and a restricted legacy key-index selector. These are pure
leaf APIs with no native caller. This record qualifies the leaf implementation;
H4 snapshot, physical/schema/records, merge/deletes and native acceptance remain
tracked separately in [the Hudi plan](../HUDI_PLUGIN_PLAN.md).

## Qualified source and commands

All four actual commands ran at clean commit
`2f6cc97bdaddde4c21fcac88870ddc4d3bda2d9c`, tree
`963196b1f5b91e1129609effbdcc0045eb48dd63`. The current-source verifier bound
123 Hudi/JSON source, fixture, verifier and build inputs. The original staged
packet identities in `checks/mor_foundation/SOURCE_PROVENANCE.json` retain their
pre-execution status; they are source history rather than this qualification.

The target began empty, with no copied artifacts or local Fresh seeds. The
commands used Rust 1.98.1, locked/offline resolution, one Cargo job, incremental
compilation disabled and dev/test debug information disabled:

```sh
cargo +1.98.1 test -p prisena-hudi -p prisena-json --locked --offline \
  --message-format=json-render-diagnostics -- --nocapture --test-threads=1
# Invoke each exact tested executable by its verified artifact path:
<actual-prisena_hudi-test-executable> --list
<actual-prisena_json-test-executable> --list
cargo +1.98.1 clippy -p prisena-hudi -p prisena-json --locked --offline \
  --all-targets --message-format=json-render-diagnostics -- -D warnings
```

Hudi passed 151 and JSON passed 21 tests, with zero failures or ignored tests.
Both actual executable listings exactly matched all 172 observed passing names.
The added groups were framing 13, embedded-Parquet declarations 23, MOR JSON 19
and key selection 12; the original 84 Hudi tests also passed. Strict all-target
Clippy passed for both leaves. The tests use the existing single requested-Layout
observer, including zero-allocation and original interruption/error checks.
Direct Rust formatting, original fixture/source checks and diff checks passed.
Independent component and integration reviews reported no remaining actionable
issues before qualification.

The declaration tests intentionally distinguish a Parquet envelope from checked
physical admission. The selector refuses all deletions, repeated log keys and
cross-group identities. It admits complete validation and replay work before
callbacks, returns original indices, and lets a matching log replace its base
without comparing base ordering under the finite legacy overwrite profile.
SQL filtering and projection must follow a future correctly admitted merge.

## Actual artifacts, resources and preserved failures

Eight local compiler events and eight raw dep-info snapshots bind 78 distinct
local compiler inputs, with zero foreign origins and zero unproven Fresh reuse.
The four local test artifact events were freshly compiled. The actual compiler
cohort contained seven packages, within the conservative 18-package allowlist.
The test, Hudi-list, JSON-list and Clippy processes used PGIDs 98439, 98787, 98829
and 98888. Every group ended naturally and was observed empty twice; no signals
were required. Source remained clean throughout.

The unique resource window kept its original 4 GiB entry/3 GiB running disk,
8 GiB free-plus-inactive memory,512 MiB target-growth and 900-second limits.
Maximum observed target growth was 51,204,096 bytes. The original window and
command records are retained under
`/private/tmp/prisena-hudi-mor-foundation-2f6cc97b-window`:

| Evidence | SHA-256 |
| --- | --- |
| Immutable window | `3c270a192bbcc8927ace1a64be489da946b7e274cce13dff82207bcde9044d2b` |
| Actual results | `6ed748ef945d68419880003a0fe6abce63b790db2ed8563d0e9db31aa197f7f5` |
| Full run manifest | `02c9033ce30922a8ac8f14a78fa4725d8e4dcf5f0f65616334b84e9b21368a5c` |

Earlier source `1b48d331` failed compilation because two test counters had the
wrong integer type. Source `4353ed40` then passed 151+21 tests and both listings,
but strict Clippy failed on six lints. Both original failures remain preserved
under their own source labels. The final source changes only the counter types
and lint expressions; it relaxes no semantic limit or compiler allowance.

## Integration boundary

This qualification uses the recorded source and its original main base
`ca2114f02894a415b78155251204ad6a525d2e94`. Published main subsequently adopted
the approved Iceberg dependency cohort. Final main alignment and an exact
component/source review remain required before merging this draft; the result
above is not relabelled as a test of an unbuilt merge.

No native module, SDK, root dependency/lock selection, plugin declaration, wire
contract or row capability changes in this foundation. There is no MOR
Open capture, original C/P/W ownership, checked reader/schema, merged snapshot,
Preview/Query, Worker or App acceptance here. Those stages remain required by
[the H0–H6 plan](../HUDI_PLUGIN_PLAN.md).
