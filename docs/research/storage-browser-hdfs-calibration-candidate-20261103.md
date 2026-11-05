# HD-7 HDFS calibration — isolated implementation candidate

Date: 2026-11-03. Base: HD-6 candidate
`d6ce448c6fd8487279ef8309eed0ef87c916985d` (#975).
This branch prepares ADR-0245 D-H5 after the original HD-6 implementation. It is
not merged, enabled in main or natively qualified. WP-H2/C1 owner native
acceptance remains the activation prerequisite; no new environment switch or
boolean qualification bypasses it.

## Prepared behavior

- An originally activated HDFS Root uses `BudgetedWhileActivated`. Visible
  scopes wait at least 300 s, expanded scopes 900 s. Background calibration/
  recognition classes are refused by the Driver and NativeRuntime, and the
  Core does not arm a background calibration deadline.
- Retained foreground interest is converted to VisibleDirectory for an automatic
  Reconcile/requalification. It does not acquire another native gesture or
  `NativeExplicitRetry`; automatic preparation keeps origin `None`.
- The existing Host acquisition table remains authoritative: one automatic
  acquisition per 60 s inside the same 12-total window, preserving foreground
  headroom. The Browser scheduler still does request/fairness accounting with
  `authentication=false`; NativeRuntime rechecks/reserves the same original
  Host admission before waiting for a background NN channel. No second budget,
  cache of credentials or new account is introduced.
- Permission rechecks wait at least 900 s and are acquisition-budgeted. Network
  recovery doubles from the interest's floor to 30 min. Host authentication/
  environment-policy pauses remain driven by private KDC outcomes; ordinary NN
  success or vault unlock does not clear them. A successful explicit Connection
  Check or a new Binding follows the existing Host recovery rules; a paused Root
  can then be explicitly refreshed under its original native activation.
- Vault lock hints retain rows and issued operations. New credential acquisition
  remains gated by the native vault; unlock is only a wake/recovery hint, with
  a fresh original Binding/budget check. Unauthorized/revoked pauses cannot be
  cleared by that hint. Revocation, Mount/Revision/ABA fences, Root removal,
  document continuation and actual actor retirement retain the HD-6 owners.

The Driver's standalone synthetic fallback now uses D-H5's 60 s automatic
interval instead of the generic 1 s request window. Production still uses the
Host table, not this fallback. Existing synthetic automatic scenarios now name
VisibleDirectory, the legal class, while preserving their rate, priority,
permission and payment assertions; explicit illegal-background negatives remain.

## Automated verification and preserved regression

The initial `49ae17b7` candidate passed the exact new placeholder regression (1/0), original
native-activation composition (5/0), HD-7 Driver/Core units (10/0), NativeRuntime
units (12/0), all HDFS Driver units (70/0, one existing ignored), the original
Host budget units (9/0), complete Core (1,433/0, 54 existing ignored), Core
all-target strict Clippy, workspace format and diff checks. The frontend build
passes (9 dist files, no mock recording); six focused files pass 91 tests and
651 assertions. No external fixture or native UI was used by these checks.

The first full Core run is retained: 1,429 passed, three failed, 54 ignored.
Two failures were real extra acquisitions: confirmed empty placeholders from an
unactivated Root immediately enumerated when another lease's native Gesture
activated that Root. Their original `reads == 1` assertions were preserved.
The third failure was the obsolete manual-mode expectation, updated to the
candidate's BudgetedWhileActivated enum. A new deterministic Core regression
also failed against the old predicate (reads 2 versus 1). That first behavior
repair kept an HDFS lease with no applied observation, no started Pass and no
pause out of the periodic automatic deadline. The later Spec refinement below
replaces these proxies with the original queued enumeration identity. Actual first observes still use
the original queue, while admitted failures retain their permission/backoff
recovery. The same new regression and original activation tests then pass.

The original full-failure and exact-RED logs/source manifests/test executables,
final GREEN executable and command/hash inventory remain on the verification
host under `/private/tmp/prisena-hd7-calibration-{red,green}-20261103` and the
candidate verification record. The added units compose the real HDFS Driver,
Browser Core and Scheduler over finite in-process NN/account peers. NativeRuntime units exercise original reservation/budget-kind
routing with a read-only snapshot double and perform no vault/KDC/NN operation.
They are design evidence, not native qualification or a substitute Host payer.

Use one coordinator-assigned shared-target lease (jobs=2, incremental=0) with
source mtimes refreshed, compiler source paths checked and the existing 15 GiB
command-boundary stop. Run in dependency order:

1. `cargo test -p prisena-core --lib --locked workspace_browser::driver::hdfs::tests::hd7 -- --test-threads=1`
2. `cargo test -p prisena-core --lib --locked workspace_browser::driver::hdfs::runtime::tests -- --test-threads=1`
3. `cargo test -p prisena-core --lib --locked workspace_browser::driver::hdfs::tests -- --test-threads=1`
4. `cargo test -p prisena-core --lib --locked connection_registry::hdfs_access::budget::tests -- --test-threads=1`
5. `cargo test -p prisena-core --lib --locked` (complete Core, including application and shared policy)
6. `cargo clippy -p prisena-core --all-targets --locked -- -D warnings`
7. `cargo fmt --all -- --check`; `bun run build`; the HDFS Root Check/frontend summary tests.

The whole combined verification and source-bound native workflow remain later
integration gates. Independent Spec/Standards review remains pending and must check no non-HDFS
cadence changed, no automatic origin became explicit and no quota/source grant
was inferred from a snapshot. The native B-HD10/B-HD20 session must count actual
KDC acquisitions, exercise vault lock/authentication pause/Check recovery,
permission recheck and Root/Revision retirement after WP-H2's original native
checklist passes. Do not shorten production intervals to obtain that evidence.

The Browser Mock now projects BudgetedWhileActivated for this candidate and
keeps server-reported HDFS coverage with no file Open action. It displays
“each listing operation acquires fresh Kerberos credentials”; this is
presentation-only, not evidence of an actual 300/900 s timer. Source-bound
browser visual evidence, if collected, remains separate from native acceptance.
If integrated with WP-F, retain its explicit HDFS protocol opt-in; this change
must not turn the Local/S3 default switch into HDFS activation.

## Spec follow-up — 2026-11-04

Independent review found that a delayed vault-lock hint could place
CredentialUnavailable on a never-started placeholder. Once another lease had
activated the Root, the first repair treated this pause as evidence of admitted
work and allowed an unintended first automatic acquisition. The exact combined
regression ran against unchanged `49ae17b7` production code and failed
(reads 2 versus 1); its source/log/executable remain preserved.

The final predicate now requires the existing typed
`Reconcile.enumeration: Option<PassId>`. Only the original paid queue's
`Reconcile::begin` records that identity; partial failure retains it and
capability invalidation clears it. A pause, old projection or vault hint grants
no first-pass eligibility. Actual first observes still enter the normal queue;
all current-Root, activation, Binding, budget and vault gates still apply.
No field, qualifier flag, wire, source grant, budget or credential-hint semantics
was added or changed.

The same stale-hint negative is green. A real admitted VisibleDirectory
credential-preparation refusal retains its lawful unlock recovery under its
original class and `None` retry origin. A separate state test covers
begin→partial history retention and capability-reset clearing. All original
activation/read assertions are unchanged. Final results: exact 1/0, HD-7
13/0, original activation 5/0, HDFS Driver 73/0 (one existing ignored),
NativeRuntime 12/0, original Host budget 9/0, complete Core **1,436/0 with
54 existing ignored**, Core all-target strict Clippy, format and diff pass.

The intermediate positive control's ForegroundDirect-versus-VisibleDirectory
expectation was a new test mistake, not a second product failure: deferred
original foreground work legitimately kept its original class. It was corrected
to an admitted VisibleDirectory control. The new pure-state test initially used
an integer where `NativeObservationSequence(0)` was required; that E0308 setup
failure is also retained and is not counted as runtime evidence.

All old and new RED/GREEN records and actual executables remain on the
verification host under `/private/tmp/prisena-hd7-vault-placeholder-20261104/`.
No frontend source changed in this follow-up. The prior 91-test/build result
and Root's source-bound browser presentation at `49ae17b7` retain their original
bindings and unchanged UI-module evidence; neither proves native timers, KDC
behavior, C1/WP-H2 or default activation. Independent narrow review and the
original native gates remain required; this candidate is still local only.


## Same-view Check recovery follow-up — 2026-11-05

Independent narrow Spec/Standards review identified a P2 in the retained Core
lease: native PREAUTH records Unauthorized, but a successful same-Binding
Connection Check clears only the original Host budget's pause. The first
explicit Refresh then hit the cached Core veto before rereading that budget.
Repeated arbitrary gestures could replace the issue with Cancelled, so the
finding is specifically the first explicit Refresh, not a permanent ban.

A new memory-only application composition uses the real native activation,
Core, HDFS Driver, NativeRuntime, registry and original Binding budget, with
finite KDC/NN peers. A private KDC rejection produces the retained Unauthorized
without injecting a Browser pause. The original failed browse debits once;
unlock does not acquire; an actual same-Binding Check succeeds and debits once;
Check alone does not list. The first same-view Refresh then expects exactly
one new Slice and debit, preserving the original lease/epoch. Against unchanged
production code at `51348a150b78e35d17006fe3a98eaef7f3982767` the regression
failed at the intended assertion (vault reads 2 versus 3). Root retained that
RED under `/private/tmp/prisena-storage-completion/hd7-p2-red-status-20261105.json`.
This is design evidence, not native acceptance.

The narrow fix permits only genuine foreground requalification
InitialEnumeration on HDFS with its actual attached original Host budget
matching Connection/Revision/Binding to reconsider cached Unauthorized. It
neither eagerly clears the pause nor moves the late NativeExplicitRetry
assignment. The existing queued Host snapshot, native reservation and private
acquisition still refuse AuthPaused before new vault/KDC work. Separate controls
cover repeated explicit retries while the original Host is still AuthPaused,
successful Check of an unrelated Binding, no attached native budget, and the
first explicit retry from a cached NN TrustChanged/Revoked issue. That last
control proves those cached categories do not receive this exception; it does
not assert a permanent Core pause across arbitrary repeated gestures. Existing
queue-error replacement semantics are unchanged, and original native authority
still checks every acquisition. Existing vault, placeholder, automatic-class
and original read-count controls remain unchanged.
No frozen contract, wire, renderer flag, source authority, credential constructor
or budget was added.

The coordinator ran the exact RED successfully as a failing regression (1 failed,
exit 101; vault reads 2 versus 3), then the unchanged test passed with the narrow
production fix. The complete refresh module passed **4/0** and the HD-7 suite
passed **14/0**, both locked/offline with one test thread. Their commands, frozen
diff hash and logs are recorded in
`/private/tmp/prisena-storage-completion/hd7-p2-green-20261105-status.json` and
`hd7-p2-green-20261105-{1,2}.log`; all bind to `51348a150b78e35d17006fe3a98eaef7f3982767`
plus the recorded implementation diff. This follow-up changes no prior original
read-count assertion. Root coordinates rebase/integration and the complete Core,
strict Clippy and native gates; those, independent final review and source-bound
native retest remain pending for this follow-up. No new native acceptance is
claimed from these memory-only peers.
