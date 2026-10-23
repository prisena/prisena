# Funded table-member reads: scoped acceptance — 2026-10-23

[PR #709](https://github.com/prisena/prisena/pull/709) begins from verified
#708 `0e9cc836ce05c0b8a00ad4b9bfeaebf1c96fd898`.
[ADR-0200](../decisions/0200-fund-classified-held-member-reads-from-original-query-owners.md)
records the optional SDK original-P/W-funded read primitive. This completes
P4d-2a, not native funded table-provider adoption, Delta/Iceberg rows or
[the full migration](../TABLE_FORMAT_PLUGIN_PLAN.md).

## Source and ownership

Implementation/docs `2a43308a7b09ccb26c9f32b03538ce731b55486f` extract a private
policy around the same held-ID/range/witness/64 KiB positional read loop. The
existing Open CaptureRuntime wrapper retains its reservation and source-byte
protocol, checks and error precedence. Query views use the original P/W
subdivision and one shared Metadata/Data/total delivery account. Clones mint
neither memory nor I/O capacity. Execution views require W from the exact
original P; resources alone do not prove Session/current Job/source binding.

Scope construction and each read borrow the original covered input. The scope
stores identity, not a bare strong input reference: FrozenTableInput itself
has no original Session/Open retained-admission owner. A pre-freeze draft's
strong Arc could have extended naked metadata/FD storage; it was corrected
before the tested source. The actual caller must retain its covered Session/
NativeCapture through each scheduled read. Outputs/errors retain their original
leases, without a read-capable scope/store/runtime back-reference.

P prepays the exact source-state Arc and eagerly initialized native 64-byte
Mutex. Each concurrent read separately admits the closed source/Job error
owner plus at most two 96-byte Strings, and separately pays the actual Vec plus
bytes 1.12.1 Owned<T> layout (one atomic header). Scratch covers their overlap.
Original source/OS errors and their leases move together; aliases clone the
owner rather than Strings. Real Bytes/Arrow backing retains original P+W
through last aliases after actual funded producer EOF/drain/context/source
Drop. There is no parallel batch/owner registry. Constructor/source derivations
and independent requested-Layout probes cover these source controls, not RSS,
allocator usable-size or arbitrary external diagnostic payloads.

One ticket reserves class/total delivered+in-flight+request before each syscall
and settles returned n before later gates. Partial delivery survives later
failure; an abandoned/impossible ticket conservatively faults accounting. A
pre-freeze combination bug masked original errno 5 with later cancellation or
revocation. Two regressions actually fail (exit 101) on frozen RED source;
the shared completion policy then preserves Query's original error while still
running post-read gates. Default completion preserves legacy order. Final new
cases rerun both combinations; no read loop was duplicated.

## Independent review and overflow repair

Initial independent Standards review reports 0 documented breaches/actionable
smells. Spec reports one acceptance gap: class/total u64 overflow was specified
but only usize buffer-layout overflow was tested. Test-only
`c961ec823d1a193a419a97c1191bb25a5796d4d7` adds two cases, 123 lines, without
changing production code or deleting old assertions. They cover Metadata/Data
delivered/in-flight and combined overflow, unchanged counters/zero allocation
on refusal, successful last-u64-byte settlement and conservative fault/unknown
in-flight retention after deliberately corrupted completion state. These are
explicit synthetic arithmetic states, not claims of actual MAX-byte I/O.
Focused 2/2, complete SDK 101/101 and strict/fmt/diff pass on that exact source.
Independent incremental Spec confirms the gap resolved with 0 new findings.

The original final-source 17-new/99-total evidence stays distinct from the
19-new/101-total follow-up. RED/first GREEN snapshots are historical, never
called final-source full-suite passes. Root's initial rustfmt check of the
new additions failed on layout; ordinary rustfmt corrected it before all
09–13 validation. No compiler flags/profile/cache-key workaround or new Clippy
suppression was added.

## Automated verification

Pinned Rust 1.98.1, jobs 1, normal profiles, locked/offline. The application uses
its existing shared target. All actual gate records retain pre/post hashes.

- SDK 101 standalone and 103 with workspace-unified features, including both
  named u64 additions. Full workspace: 1,467 passed, 24 ignored, 0 failed.
  Existing actual Worker P/W local+cohort composition test also passes.
- Workspace/SDK all-target strict Clippy, Host graph, source/cohort, workspace
  format and diff checks pass. No frontend/wire/dependency/composition change
  was made; native build still reruns frontend typecheck/build/import and
  no-recordings checks successfully.
- Official Delta provider checked-data 60/60, baseline 31/31 and both strict modes
  pass. Its normal 13 GiB target was reused in an otherwise clean worktree
  detached at the exact c961ec82 source; SDK/manifest/lock bytes match the PR
  worktree before compiling. No cold duplicate harness target or target override.

Existing macOS linker unwind, untouched upstream provider warnings/future-
incompatibility and frontend chunk-size advisories remain disclosed. They
were not suppressed or converted into claimed source warnings. No wire, root
lock/pin, Tauri permission, feature selection or product capability changed.
Local evidence: `/tmp/prisena-funded-table-reads-final/`,
`/tmp/prisena-funded-members-u64-followup/` and
`/tmp/prisena-funded-members-workspace-gates/`. The source/storage audit is
`/tmp/prisena-funded-read-storage-audit.md`; independent initial reports and
Spec recheck are `/tmp/prisena-funded-members-{standards,spec}-review.md` and
`/tmp/prisena-funded-members-overflow-spec-recheck.md`.

## Fresh native regression

Exactly clean `c961ec82`, four-plugin Parquet/ORC/Avro/Delta selection, Query,
Parquet Generate and Query test controls; only Delta and Parquet Workers start.
`bun run app:build --debug --bundles app` uses the existing release-Worker/
debug-Host build policy and ordinary shared target; elapsed 201.6 s. Performance
status line is off. No app/Worker bundle is replaced during the UI run.

| Binary | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 101447304 | 676c2d1888e4de64a2cbb25e868667d04707bb2d3681eaf446588f50324abfc8 |
| Worker | 167053632 | c2c95453de68b92c4bf00d99f952040aba956fe4fc0a6bec9a198cdb2f3d2641 |

Native format-specific pickers open fresh unchanged fixture copies. Delta is
Version 9, active files 2, checkpoint 8, checkpoint records 8 and members 2. Sidecar
is 2 rows/1 batch/1 Row Group/12 Column Chunks/22 Pages. Bytes show PAR1, and
at 16384 `6b 70 6f 69 6e 74`, independently compared with its actual source.
Parquet Preview is 0–49 of 6,000; actual COUNT returns 6,000. Its actual Run
`job-handle-1367107dbbe151cb8624602f76965382c80d` has four plan phases with
DataSourceExec and 255 observations on 6 operators. Closing both File Tabs leaves
that succeeded 6,000/Profile readable.

Same Host 55797 / Delta 55868 / Parquet 56020 source-FD counts are `[0,4,1]`, then
`[0,0,1]` with only the Run retained, then all 0 after its close. Native Quit
reports “App quit”; independent inventory then shows no app/Worker process.
No shell exit code is inferred. All eight source-file hashes and both binary
hashes remain unchanged. The accepted pair is preserved under
`/tmp/prisena-funded-members-accepted-binaries/`; exact build/input/process/final
records are `/tmp/prisena-funded-members-native-*.json`.

This is the affected existing-caller regression for the shared loop. The new
public Query-funded Job/source route has actual unit/pool/alias mechanisms and
explicitly scripted Job/partial-read tests; valid Job/source/expiry end-to-end
and funded native provider adoption remain later gates. No new appearance
behavior or unrun theme/minimum-window acceptance is claimed.

## Remaining required integration

Query-funded Required namespace verification, temporary-listing FD concurrency,
planning/DV activity registration and queued-task quiescence, final-success
source fences, one actual native Session/P timing, held data/DV closure, complete
metadata/DV constructor admission, production P/read ceilings, native Delta
Preview/SQL, Iceberg and migration P7/P8 remain. This mechanism supplies none
of those authorities by itself and does not complete the user's full goal.
