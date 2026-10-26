# Hudi properties-only Open preparation

Observed 2026-10-26 in the isolated Hudi worktree, based on the parser source
`f5a9990c` ([#742](https://github.com/prisena/prisena/pull/742)).
The [Hudi plan](../HUDI_PLUGIN_PLAN.md) owns the full read-only goal. This
record describes the properties-only intermediate source; it does not accept
a Hudi table, snapshot, row source, complete native C, confinement or native GUI.
The [check/source/log hashes](hudi-properties-open-checks-20261026.json) bind the
final shorter-scope source and distinguish the preserved earlier checkpoints.

## Implemented scope

The generic `hudi` declaration has Open/recognize only, with no frontend module,
deferred projection, live read, Query or Generate. `hudi-development.json`
selects it beside ordinary Parquet. Generated registration comes from the usual
generator; no Host/Tauri permissions, wire types or engine pins change.

Open captures only `.hoodie/hoodie.properties` under the delivered local
TableRoot, through the existing no-follow descriptor-relative SDK. A property
value never selects another input. Revision identifies this exact member's
bytes/witness and root display label; it is not a table/snapshot Revision.
SDK final source verification and covered Session publication retain the
original source/admission ownership. All pages arrive inline and remain
source-free after publication.

The leaf admits at most 64 KiB source, 256 ordered occurrences, 512 UTF-8 bytes
per decoded key, 8 KiB per decoded value, 64 KiB aggregate decoded text and
2 Mi metered work steps. The native retained ceiling is 2 MiB within
the user's existing Session/process headroom. Properties pages contain at most
16 occurrences; original Code/Bytes windows contain at most 8 KiB source each.
Long/control decoded values keep full labelled Code or decoded UTF-8 hex.
Original raw hex/Bytes retains SourceArtifact provenance; counts, declarations,
navigation and coverage retain DecoderNative provenance.

Original Open working admission covers the leaf's prior requested-storage
quote, named source-error families and Document construction/validation/encoding.
Real requested-Layout tests cover success/error prefixes, cached error clones
and the full inline producer. These are finite component accounts, excluding
allocator overhead/RSS and a total native-C guarantee. The final encoded Vec
is boxed/trimmed under Document admission and fits the framework result
allowance reserved before dispatch. No old Open Job/control enters the Session.

## Recorded automated and review evidence

- Parser: 21 units, strict Clippy, format and the tracked 14,394-case Java
  oracle are recorded in the [parser qualification](hudi-properties-verification-20261026.md).
- Native adapter: 14 units and strict all-target Clippy pass. These include
  error/Document requested-Layout observers, exact windows, no phantom row
  evidence, safe text/hex, provenance and actual Properties Tool routing.
- The final actual Host/conformance source passes eight tests: generated
  factory, exact decoded/raw/Bytes evidence, multi-window bounds, grant/request
  refusal, missing/symlink/FIFO/directory/intermediate-symlink refusal and
  same-Host recovery, failed-input limits, claim/discard/Window retirement and
  actual exact-inode source/root FD release. Seven explicitly ignored recorder/
  spawned gates are not relabelled as acceptance. Final reruns after routing,
  captions and the shorter warning-scope heading retain their own hashes.
- Frontend build and the final full 2,403-test suite pass. Hudi-specific
  selection tests and Hudi-only/development bundle inclusion/exclusion pass;
  Parquet's default selection stays unchanged. The source-import gate passes.
- Wire check: 98 existing schemas and two generated outputs match. The Host
  and schema-export dependency graphs remain engine-free on both macOS targets.
- The real ignored Worker/Host recorder writes only Hudi `index.json` and
  `open.json`; the original 223 recording files remain hash-identical.
  Generated validators and icon checks admit the Hudi payload. Browser smoke
  is presentation evidence only.

Browser smoke used the real final Hudi recording on a dedicated development
server: System and explicit Light/Dark, routed subject Properties, ordered
duplicate values, continuation and Unicode, raw hex and the full Bytes page.
At a 400×270 CSS viewport with the sidebars hidden, vertical scrolling reaches
the final Unicode row. The viewport and System appearance were restored.
The captured final byte at offset 558 is `0A`/unsigned 10, matching the 559-byte
fixture. A too-long warning scope heading that forced horizontal overflow in
the Properties Tool was shortened; its disclaimer/evidence stayed unchanged.
These are Browser Mock observations and do not qualify the native app.

Independent native review found and resolved incorrect SourceArtifact labels
on derived facts. Browser inspection additionally found that ordinary facts
had not been routed into the Properties Tool. The corrected producer keeps
real metrics/navigation central and routes subject facts/coverage to the Tool;
its routing regression and original storage quote pass. These findings are
fixed in source, not hidden by frontend special cases.

The initial Host RED was an incorrect test expectation: checked missing-member
opening preserves `sourceTreeNotFound`, while unsafe/special members refuse
`sourceChanged`. A separate owned hex-helper Clippy RED was fixed with the
selected compiler's `as_chunks`. Initial logs/source and later green snapshots
are preserved separately. Existing Delta dependency warnings, macOS linker
warning and proc-macro future-incompatibility note retain their upstream scope;
no vendored source was changed to suppress them.

## Remaining acceptance

The later source `c64fb874` adds the real spawned test and
passes the full workspace/30-selection Worker matrix, actual post-Seatbelt
Worker, paired macOS Open/retirement, System/Light/Dark and native 400×270 checks.
The [scoped native record](hudi-properties-native-verification-20261026.md)
binds that new evidence to its actual source/artifacts and preserves this
earlier preparation history. The [native checklist](../LOCAL_ACCEPTANCE.md#hudi-properties-only-native-workflow)
itself performs no checks. H2 is still incomplete: timeline/file-slice capture,
COW Preview/SQL and MOR merging/deletes remain later stages of the active goal.
