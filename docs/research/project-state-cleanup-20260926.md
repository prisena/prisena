# Current-state and intermediate-code cleanup, 2026-09-26

This cleanup follows the completed Parquet SDK work at the owner's request.
It preserves the pre-existing uncommitted implementation, fixtures and exact
acceptance records. No commit, push or external tracker mutation was performed.

## Findings and changes

The project contained real intermediate residue as well as intentional legacy
scope. The cleanup distinguished them through current call sites and contracts.

- Removed `OPERATION_CONTRACT_VERSION_V1`, a source alias whose value was already
  the V2 operation contract. Consumers now name V2 directly. The operation
  digest and Protobuf descriptor remain unchanged.
- Removed the author's one-time `frontend.parquet.v1` → V2 upgrade path.
  All complete plugin manifests already declare V2; the writer now rejects
  a retired profile without rewriting its source. The separate V1 build
  selection mapping and development-format V1 source manifests remain supported.
- Replaced stale migration/eight-module/legacy-ownership comments and moved an
  orphaned validation comment onto its actual validator. The permanent internal
  SDK mounting/type-erasure adapter remains.
- Fixed `read_engine_options`: it formerly returned successful `[]` although
  there is no complete native Settings inventory source. It now returns explicit
  unavailable, selecting the existing UI failure presentation. The five working
  Query settings and Run-specific observations are unaffected. No Query is
  launched to fabricate an inventory.
- Reconciled the glossary and Generator lifecycle descriptions. Generation is
  limited per owner Window with per-Worker admission, not globally one batch.
  The UI follows its current request; the native Published Generation Binding
  changes only when a newer successful result is validated and attached.

The following code was verified as necessary and retained: complete-plugin
mounting, synthetic test mounting, development-format Session I/O, table-owned
Parquet hydration, producer-less Browser Mock/Run paths and the legacy-default
mapping. Their presence does not mean that complete Parquet SDK migration is
unfinished. Migrating the other formats remains separate work.

## Documentation organization

Current entry points now describe one coherent implementation instead of
requiring readers to apply layers of supersession notices to old statements.

| Current entry | Before / after lines | Role |
| --- | ---: | --- |
| `AGENTS.md` | 1,314 / 506 | Current scope, source policies, development and verification instructions |
| `docs/ARCHITECTURE.md` | 3,249 / 276 | Current module/ownership/authority map |
| `docs/PRODUCT_MAP.md` | 1,736 / 219 | Supported, development, accepted-next and deferred product scope |
| `docs/LOCAL_ACCEPTANCE.md` | 1,402 / 275 | Receipt-bound evidence index and current retest workflow |
| Three Parquet execution plans | 1,239 / 110 combined | Completion records with explicit P08/S06 deferrals and links to original plans |

Detailed current inspection, evidence, containment and Workbench rules moved to
[the scoped agent guide](../agents/inspection-contracts.md); they were not
discarded. Source/native/startup/frontend/build/Settings/remote/security
contracts were reconciled with the current implementation. README and
Contributing link those current entry points. Old archive notices now point to
the current per-plugin composition instead of claiming one all-capability
Worker or retired ORC/Hudi helpers.

Original plan bodies and accumulated architecture/product/acceptance histories
are preserved under `docs/research/`, with dated archive notices and rebased
links. Existing ADR decision bodies and original SDK/P09/vault/Silo receipts
were not rewritten. Retired Keychain/environment/profile checks no longer appear
as requirements for the current vault implementation. Old remote/cache/budget
measurements are not reclassified as proof of the current vault/Worker path.

The documentation review checked 36 current/archive files, 595 local links and
26 anchors with zero remaining findings. The cleanup report and its new evidence
links were checked separately. A retired source-file link now points to a
locally verified immutable Git revision rather than a deleted current path.

## Verification

- TypeScript and frontend production build passed.
- 81 focused plugin/lifetime/frontend tests and 45 Settings tests passed.
- 24 operation-contract tests, 9 generator tests and the new native Settings
  regression test passed.
- Relevant contract/host/Tauri all-target Clippy passed with warnings denied;
  rustfmt, import boundaries and diff whitespace checks passed.
- Generated output was refreshed after all source-comment cleanup. An initial
  build correctly rejected a stale generated startup file; regeneration resolved
  it without bypassing admission. The ordinary default release build and
  `prisena:verify` then passed.

The complete Parquet public identity remains
`frontend.parquet.v2 / f07939c2f27481a692f1215554ee1c371049e273dbb586ab0f33d42cef6d3b4e`.
The native operation identity remains V2 with digest
`ee96f20d69b897fcffb098af331bbd2c8e44648e1800d0dcadc581e99304a7aa`.
Exact source/artifact receipts changed as expected; old receipts still name
their own prior candidates, not this cleanup source.

The rebuilt default application receipt is
`3afe7f43a5bc2a032867003b2bb5de65c379c6b637f6673dc0e762a8aa947a37`,
source-manifest digest
`c4a28d8626c4142693c8290c848fe5f1058081c89776594ba4c237cb489241a0`.
All nine archived application files were rechecked for digest, length and mode.
The build used the selected Xcode MacOSX26.4 SDK with conflicting ambient compiler
overrides removed only from the build subprocess, as in the SDK acceptance.

Focused native WKWebView smoke on that exact candidate passed:

1. Query Engine settings visibly reported that the full inventory could not
   be read; the false “0 options reported by the query engine” result was absent.
2. All five existing Query settings remained visible. Reading Settings left
   the Worker unstarted; no setting value was modified.
3. The native picker opened `test-data/prisena-demo.parquet`; executing
   `SELECT COUNT(*) AS total FROM data` returned `6000` and a successful Run
   `job-handle-c242a20dce447cff06b436a8ae4ae6d69099`.
4. Normal Quit reaped the task Host and Worker.

[Application receipt](project-state-cleanup-20260926/application-receipt.json),
[smoke result](project-state-cleanup-20260926/native-smoke-result.json) and
[validation/log provenance](project-state-cleanup-20260926/validation.json)
are stored beside this report. This was a default Settings/Open/Query/Quit smoke;
the prior four-variant SDK/performance matrix was not repeated or relabelled.

## Explicit remaining scope

The full native Settings engine inventory is unavailable until a
producer-qualified evidence source and freshness contract are implemented.
Development-format/private-child completion and unknown-format extension remain
deferred. Native delivered-result snapshots remain owner-lived; no eviction,
constant-footprint guarantee or release performance budget was added. Remote
current-candidate, signing, notarization, x86_64 UI and full visual-matrix claims
retain their own unmeasured gates. These are stated limitations, not hidden
compatibility fallbacks or claims that this cleanup implements those features.
