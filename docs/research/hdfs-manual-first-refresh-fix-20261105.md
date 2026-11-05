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
