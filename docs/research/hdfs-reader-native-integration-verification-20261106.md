# HDFS Reader native source integration — verification in progress

This record distinguishes implemented source components from the unfinished
application Reader. It does not accept an HDFS Source, Some profile, complete
native account-zero, distribution or default product activation. PR #986 remains
a draft. P2 #988 and the sole Browser path #987 are separately merged and retain
their own verification records.

The source checkpoint is `0b66706f6e2f29e20df729f9d575e6b927e0400e`.
It selects the already accepted Bytes 1.12.1, HTTP 1.4.2, h2 0.4.15,
Hyper 1.11.0 and Tonic 0.14.6 source patches at unchanged versions. All five
complete archive/file/mode/exact-patch verifiers pass. The h2 published archive
omits its HPACK fixtures; the 418 added fixture files are bound to exact upstream
commit `21211d065f8acd96827414020b5f53b63653f406` and Git tree
`a015651742269d2749a97d52499797c434c20abe`, with every blob and mode checked.
The provenance is retained beside the independent source tests.

## Completed component checks

| Component | Actual result and scope |
| --- | --- |
| HTTP | 132 library, 7 native, 7 tagged-header, 35 HeaderMap, 1 fuzz, 8 status and 228 documentation tests pass; primary implementation strict check passes at the existing API floor. Real fresh compiled before-payment and early-credit mutants fail. The original std-only no-default compile error is preserved, not reported as a supported no-std mode. |
| h2 | 437 source tests pass, one original test remains ignored. Native HPACK/never-index/original-table isolation checks and primary strict check pass. All missing upstream fixtures were installed and retested; their earlier missing-file failures were not suppressed. |
| Connection origin | Four h2 public checks and three actual Tonic forwarding checks pass. Tokens refer to the existing actual h2 connection; equal epoch/stream numbers on another connection fail. Channel capture adds no HTTP request. |
| Tonic | 79 library and 125 documentation tests pass; seven original documentation tests remain ignored. Primary strict check passes. Native raw unary uses the existing RPC and retains its exact paid encoded bytes. |
| Current/control components | Original current, pending-node, ledger and Host/Core physical-free tests pass in their recorded cohorts. These do not qualify the still-disconnected production base importer. |
| Native cancellation candidate | Four actual allocator/lifecycle/wakeup checks pass; ordinary and native primary checks/strict checks pass. Two fresh-source compiled mutants fail for premature credit and missed wakeup. The ordinary token/child tree is unchanged. The original cancelled-preparation negative case still passes without weakening its assertion. |
| Version-2 pregrant candidate | Five codec/ordinal tests pass, including more than 64 sequential ordinal admissions, gaps, stale/zero values and exhaustion. Four actual Host preparation tests pass for full-tuple 144/512-byte demultiplexing, replay/refusal, cancellation and real Arc/loan-Box free ordering. Production Worker registry/Submit integration remains pending. |

The Tokio 1.53.1/native Notify, tokio-util 0.7.19 and four native UI source
candidates are tested in isolated source/build cohorts. At this checkpoint they
are **not selected by the application's root dependency patches**. The temporary
validation source combines current candidates for real cross-module compilation;
it is not the application's native acceptance source.

## Public native UI boundary

The owner explicitly accepted [ADR-0267](../decisions/0267-bound-development-native-ui-through-public-apis.md).
The original strict CFAllocator test remains failed evidence: internal CFURL
strings and runtime metadata bypassed its allocator. An initial implementation
also caused a real NSHTTPURLResponse crash when a later Foundation copy received
NULL from a finite custom allocator outside its construction phase. That failure
is preserved; it was not classified as an allowed framework residual.

The repaired source uses public copying metadata APIs with the system allocator,
while actual response bytes remain paid, immutable and NoCopy. A deallocate-only
byte context holds their original owner through native aliases. A fresh native
probe passes the actual NSData pointer/length, delayed native retain, controlled
physical-free ordering and last-owner checks. The two actual callback adoption/
refusal tests pass separately.

An allocation observer records every observed request. In the separate clean
measurement window, only test autorelease-pool bookkeeping and the observer's
own TLS are initialized before observation; no Foundation classes or CF values
are warmed. Pool drain stays inside observation and the C observer is unchanged.
The run records 127 requests: all 13 controlled requests physically retire;
114 first allocation paths are system metadata/runtime internals (CF 25,
Objective-C 56, C++ ABI 2, CFNetwork 1, Swift 5 and ICU 25). No outside Rust
allocator path remains in that window. This is controlled-subset evidence only,
not a framework heap/RSS or complete account-zero assertion. The original larger
window, original strict failure and crash evidence are also preserved.

## Remaining application gates

The one admitted original pre-Job must flow through the actual Worker registry,
144-byte ordinal pre-read, typed 512-byte base binding and authenticated Submit
without another import/account/token. The base requires a real aggregate
predebit and independent compiled structural profile, with physical outside
keepers. Current error/early native registration and the single existing paid
blocking runner must be connected and tested. Missing production gates remain
closed; no received amounts, response echoes or codec results create payment.

After source/caller closure, the exact selected application source must pass
all affected Rust/frontend/generated/source checks, fresh paired Reader native
qualification, isolation, the 15 mutation/barrier cases and required measurements,
then independent review. The owner's actual Sleep/Wake test is skipped. The
owner declined a fresh vault-lock test; its separate HD-7 gate is not passed or
waived by the Reader work.

Detailed local compile/artifact/binary/source hashes and logs are retained in
`/private/tmp/prisena-storage-completion/`. They are supporting run evidence;
passing component records do not authorize the still-unfinished application
Reader or a merge.

## Runtime build-integration follow-up

[ADR-0273](../decisions/0273-select-inventoried-runtime-cancellation-sources.md)
subsequently selects the two existing-version runtime sources in the actual root
workspace. Locked metadata proves exactly two source/checksum removals, with
all versions, dependency edges and package count unchanged relative to the
pre-pin working graph. The existing raw sender/current bridge also adds the
already-resolved direct Host tonic-prost and Runtime Bytes dependencies. Root
Contract 117 tests, Host/Core/Runtime all-target checks and formatting pass.
The actual repository-path independent Tokio 5 and native cancellation 4 tests
pass, together with ordinary/native primary strict checks for both libraries.
Check-only same-package aliases were canonicalized with matching source paths;
normalization preserves unrelated registry identities. All seven source
archive/patch/mode/inventory verifiers pass. These build/component results do
not qualify the still-unconnected persistent mixed slots, caller profiles or
paired native Reader workflow.
