# HDFS manual first-Refresh recovery fix

Date: 2026-11-05. Base: main
`4671f7e157893caea2ba7e879b6092d8d5e0fd39`.

The manual HDFS path retained Unauthorized on its Core lease after a private
KDC rejection. A successful same-Binding Connection Check cleared the original
Host acquisition pause, but the first same-view explicit Refresh still hit the
cached Core veto before rereading that budget. Repeated arbitrary gestures
could replace the issue with Cancelled, so the finding is specifically the
first Refresh, not a permanent ban across repeated gestures.

The fix permits only foreground requalification InitialEnumeration on HDFS
with its actual attached original Host budget matching Connection, Revision
and Binding to reconsider cached Unauthorized. It does not eagerly clear the
pause or move the existing late NativeExplicitRetry assignment. The original
queued Host snapshot, NativeRuntime reservation and private acquisition gates
remain authoritative; Host AuthPaused refuses before vault/KDC work. A Check
alone starts no listing. Revoked/TrustChanged and other protocols receive no
exception. Contract/wire, source authority, funding and native ceilings remain
unchanged.

The regression composes the real application Scene, Browser Core, HDFS Driver,
NativeRuntime, registry and original Binding budget with finite memory-only
KDC/NN peers. A private KDC rejection produces Unauthorized without injecting a
Browser pause; unlock causes no acquisition; a real same-Binding Check debits
once and succeeds; Check alone causes no listing; the first same-view explicit
Refresh expects one new original-Binding Slice. Independent controls cover
repeated explicit retries during Host AuthPaused, an unrelated Binding Check,
first cached trust/revocation vetoes, and a synthetic Driver without an attached
native budget. The latter uses main's actual preparation-account/acquisition
counters and verifies that no new Core Pass is queued. Original manual-mode,
read-count, limited-traversal and payment assertions are preserved.

Root's first attempt failed to compile because the new negative referred to an
HD-7-only request-tracking fixture field. It is setup evidence, not behavioral
RED. After replacing that reference with the original main fixture counters,
the actual test ran against unchanged main production code and failed at the
intended first-Refresh assertion: vault reads **2 versus 3**. The exact command
was:

```sh
cargo test -p prisena-core --lib --locked --offline \
  native_hdfs_same_view_refresh_recovers_only_after_original_binding_check \
  -- --test-threads=1
```

The coordinator retains the source/diff binding and exit 101 in
`/private/tmp/prisena-storage-completion/p2-manual-red-r2-20261105-status.json`,
with the runtime failure in `p2-manual-red-r2-20261105-1.log`. The unchanged
regression then passed with the narrow production fix: the refresh module
passed 4/0, the no-native-budget control 1/0, complete Core 1,433/0 with55ignored,
workspace format and Core all-target strict Clippy. Commands, frozen diff hash
and logs bind those results in `p2-manual-green-20261105-status.json`. Independent
Sol Standards/Spec review found no concrete defect in this narrow diff.
These peers prove design composition, not external native acceptance; the new
manual artifact still requires its own source-bound native smoke. The earlier
integrated `3ba39c65` native replay retains its separate source binding.

HDFS stays ExplicitAndManualOnly. This isolated fix carries no HD-7 cadence,
automatic-pass eligibility, policy or mock-summary change. The separate HD-7
candidate and its unclosed fresh vault/automatic-recovery gate remain tracked;
the owner's deferred vault-lock action is neither acceptance nor a waiver.


## Source-bound manual native smoke

The coordinator ran the paired macOS Apple Silicon debug/all-formats artifact
from `813cb9c8601c2376a3de2dac2904531135f29cba`, with the ordinary checked
frontend, explicit `PRISENA_STORAGE_BROWSER=1`, no legacy marker and no Browser
selector in Info.plist. The local outer ad-hoc bundle seal passed strict/deep
verification and left Worker bytes/entitlements unchanged; it is not a release
or distribution qualification. Final Host SHA-256 is `8d60325d5d70e68152102609e6b785e918b4286e86895d3db725c3e41bca2bd2`, Worker SHA-256 `69ab771c5c36237c8a3a07b006f0395bb864e57090c1364a1b9805d44bf539f4`.

An isolated master-password vault restored the same5Connections/11Mounts.
The owner unlocked this new process through the native sheet; no password or
keytab was re-entered by automation. The original Root
`/acceptance/alice/timing1000-20261103` displayed50rows and the explicit manual
refresh disclosure. After rotating only the owned fixture Alice key, one native
Refresh produced exactly one external PREAUTH_FAILED after its challenge, with
no external NameNode RPC or DataNode read. Original rows stayed present.
Fixture Alice/Bob keys were restored to1 without replacing the App's saved
Binding. No intermediate Refresh, Root reopen or replacement changed the view.

A genuine same-Binding native Check verified enctype20, AP-REP and auth-conf.
Its one AS/TGS and NameNode handshake caused no listing; a subsequent28,062ms
Check-only/return-to-Explorer window had zero external acquisition/RPC. The
FIRST Refresh on that same retained view then produced one fresh AS/TGS,
`getFileInfo`1 and `getListing`1. The50rows and manual-only disclosure remained,
and source-reported coverage returned. No DataNode access or namespace/atime
mutation occurred. The pinned read fixture and its reachable controlled DN are
recorded as read, never mislabelled browse-only.

Raw marks/diffs, exact artifact/process hashes and the result are retained in
`/private/tmp/prisena-storage-completion/native/manual-p2-*.json`. The first
startup met another owned test process's settings lock; after both old processes
were normally quit and exact PIDs checked, the clean manual process restored
settings. That setup limitation is not counted as a failed native acquisition.
The owner-declined vault-lock test was never invoked, and no automatic/Reader
activation or outstanding HD-7 gate is inferred from this manual smoke.
