# Delta dependency and SDK adoption verification

## Scope and current status

This intermediate slice implements the owner-approved ADR-0209/0211 dependency,
Rust-floor and SDK policies on merged main `bdb306d2` (#723). It selects the exact
inventoried deltalake-core 1.1.2, defaults disabled, datafusion/rustls, through the
root patch. The current metadata adapter does not invoke that provider. Delta
remains Open+MetadataPreview; all six production local profiles remain None.
Local table Preview/SQL and the wider migration are still required work.

The tested toolchain stays 1.98.1; ten affected engine-dependent manifests now
declare 1.95. Original core manifests/licenses/inventory/patch and the public
multipart regression retain their bytes. Both accepted ADR files retain their
approved bytes. Historical native acceptance remains at its original sources.

## Controlled resolution and independent audit

The actual controlled Cargo resolution starts with the 693-package root lock
`a42be15b35ed40cf1578a81906c35c58f9a55a38daaca8ba5e6425d06a04f6b0`.
The new lock is
`2773662fe18c27a290b39abe7ff818d8778d4ba5333048079c39e6cb7ce7c3e1`:
751 packages, 717 registry, 33 local and one Git. Only the approved
alloc-stdlib 0.2.4→0.2.2 replaces an old registry identity; the other 659,
all 32 old local identities and the vault Git identity survive exactly.
There are 58 added registry identities (including that replacement), plus local
core. The independent audit resolves exact identities before comparing all
293 added/three removed edges; 15 other parents only change dependency-string
disambiguation. New registry checksums match cached official index records.
TLS/platform/cloud build edges grant no source or network authority.

## Initial actual checks

Four sequential locked/offline 1.98.1 commands pass at the frozen formatted
17-path manifest/SDK candidate plus the two approved ADRs and new lock:

| Command scope | Result | Seconds |
| --- | --- | ---: |
| Native Delta check | pass; 466 compiler-artifact events | 224.584 |
| Worker Delta+Query check | pass; 468 events | 1.022 |
| Existing SDK backend tests | 128 passed, zero failed/ignored; 356 events | 202.453 |
| SDK+Delta backend tests | SDK 128 and Delta 30 passed, zero failed/ignored; 454 events | 457.337 |

The actual SDK units select Tokio without parking_lot and with parking_lot,
respectively. Table-read controls request/peak 424/424 bytes in the former and
280/280 in the latter; their native-lock contributions are 192 and 64 bytes.
Both retain exact/one-less refusal, zero-allocation quote and last-owner tests.
This is a selected-source control-layout witness, not a whole-provider or RSS
budget. Unknown layouts still refuse before constructors.

Both actual serde_json units select default/indexmap/preserve_order/std, with
raw_value, unbounded_depth and arbitrary_precision off. Both DF-common units
have backtrace off. Compiler messages, executed test-artifact paths and copied
artifact hashes are preserved separately for each round. Broader workspace,
Complete and native units require their own checks.

Eight warnings in untouched upstream core, the proc-macro-error2 future-
incompatibility note and SDK test linker __eh_frame warnings are retained.
Passing these commands is not a claim that all dependencies are warning-free
or that the separate strict gates have run.

The unchanged source inventory verifier passes. The old P1 cohort verifier
actually refuses because it requires the three protobuf helpers to be absent
from the application lock. The narrow adaptation requires all three helpers
in the proof and preserves exact versions/sources/checksums whether shared or
proof-only. Its six stdlib unit tests and canonical core/source/cohort checks
pass. Offline full metadata first refuses missing jni 0.22.4; a normal locked
cache fetch completes, then the same offline command passes. No lock/source
change is assigned to that cache operation.

Initial compile input bytes are retained in a hash inventory. Subsequent
pre-publication changes affect only ten owning documents and the Python
cohort verifier; all compiled Rust, manifest, lock and ADR bytes remain equal.
Each actual command preserves all tracked/untracked source bytes and six
historical native-pair locations. No flags, profile or target-directory
workaround is used.

## Remaining publication gates

Full workspace/strict and 26-selection Worker checks, generated/frontend gates,
fresh source/core/reader checks, supported actual Complete root/consumer
cohorts, source-bound paired app/confinement and native existing-caller
Preview/SQL/metadata/lifecycle regression remain pending. Independent final
Standards and Spec review is also required before merge. No prior artifact or
native result qualifies the new graph merely because its capabilities match.

Raw execution records are under
`/tmp/prisena-delta-provider-adoption-main723/`: compile-01, prerequisite-01/02,
cache-fetch-01, independent-lock-audit, actual-cohort artifact copies and exact
source inventories. These machine-local diagnostics are not shipped assets.
