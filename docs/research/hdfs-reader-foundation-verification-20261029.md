# HDFS Reader startup/range foundation — 2026-10-29

This staged branch adds internal production source, without an application
caller or native acceptance. Its base is the merged directory/account correction
`b28515961e751d4f4bf19dd4e93713347762d91f`. It adds no dependency, second executable,
Format Plugin, Tauri permission, WebView type or UI action.

## Source and reviewed behavior

The startup patch is `b16659386793e709edc7bdc13b1f7d7891e0c0995dd0263cfebdb3a5dfe5457d`.
The corrected Host source is `1784e5f754bd62cb0a98285a8d143172a65fc29bbd51a4b027bf34f202990657`.
It preserves the final native caller correlation and requires an independently
owning Send+'static original permit. Last process ownership includes actual
wait/reap and group absence; observed ECHILD latches lost ownership, prevents
later signals and retains unresolved payment. A reaped numeric PGID never
authorizes another signal. Process-wide sole-waiter qualification remains open.

The same selected Worker branches before plugin/Query assembly. Non-secret
bootstrap is at most 64 KiB and 65 numeric tuples (current encoded maximum 4,016
bytes). Host/child use only the three connected private descriptors 204–206,
empty environment, cwd /, /dev/null stdio and an independent process group. The
profile is deny-default with exact numeric TCP rules and no imported base profile,
DNS/KDC/auth-file/scratch permission. Actual sandbox_init precedes Hello. This
current startup exchanges only Stop/Stopped and exits; no secret/private/range
lane is read. Source code for a profile is not successful native confinement.

The range patch is `da6426abdf079059350a5a38d5e9aae5a018851e36b143118803add59c18f707`.
It adds a 468-byte complete fixed header with original full correlation, build,
request/attempt, exact offset/length and monotonic deadline. Data is 1..=8 MiB,
controls at most 64 KiB; only one request is in flight. Every positive syscall
is counted. Prefix/header/body validation precedes successful output. The SDK
uses mandatory original-paid quarantine and repeats the original completed
Header/deadline/current-authority fence after potentially blocking sealing.
Late/failed output closes the lane. ReaderDone yields AwaitHostCompletion only;
there is no Reader-writable Host receipt or result-publication conversion.

Independent source review closed the startup permit/correlation/reap issues and
the range post-seal late-result gap. The exact corrected startup three-library
compile/strict-Clippy and four positive nonsecret contract tests passed in the
previous TMP snapshot; the range modules passed their production-only harness
and strict Clippy. Those records are earlier source-specific component facts,
not checks of this installed branch or its native executable.

## Actual installed-branch checks

Rust 1.98.1 on aarch64-apple-darwin now passes the following locked/offline
production checks against the actual staged source:

| Actual check | Result |
| --- | --- |
| Contract, Host, runtime, SDK and default lifecycle Worker production `--lib check` | Exit 0; 192,470 ms |
| Contract, Host, runtime and SDK production `--lib clippy -D warnings` | Exit 0 |
| Default selected Parquet/Query/Generate Worker `--lib --bin` Clippy, defaults disabled | Exit 0 |
| `hdfs_reader::tests::` only | Four positive nonsecret tests pass; 50 unrelated contract tests filtered out |
| Workspace rustfmt and diff check | Exit 0 after correcting only two module export orderings |

The complete first check uses the default lifecycle-test adapter; it is not
mislabelled as a shipping feature cohort. The separate actual Worker check uses
`--no-default-features --features plugin-parquet,query,generate`, matching the
default build selection, and checks both the library and binary entry without
running it. Provider tests/examples/all-targets, auth and native roles are never
invoked by these commands.

The production check compiler-log SHA256 is
`d78feb7431989fb5b17b3cba1a2a7151997e5454b255569522fadd2a9bed8068`;
strict four-library Clippy log is
`7952b5431da8b474d0b5b503a9b7e85fbf0be1fee3c5014d6f1b12c7f4454cb2`;
selected Worker Clippy log is
`f785d3264bc5259f3fc23b781ddb8d7f9078adcd192a1abdcd4380c541fe17d2`.
The check's 20 GiB resource guard did not trigger. Rebuilding source-library
caches is separate from retaining actual App/Worker bundles and source evidence.
None of these checks creates a qualified startup payer or runs a native Reader.

## Required remaining work

The enumerated startup payload subtotal is 163,893 bytes, not a complete quote.
No successful startup payer is supplied from that partial invoice. Complete Host/
child/runtime/native/platform source-bound ownership, the actual original Core
singleton adapter, source-free probe purpose or real native source admission,
continuous native supervision and the actual paired binary workflow remain open.

The range bridge deliberately supplies no fake SourceGrant, local-file authority,
AWS field, Host receipt, no-op funding or ParquetRandomAccess implementation.
Required next composition includes the one-use typed SCM_RIGHTS grant, actual
Host-controlled cross-role debits, HDFS Reader producer with post-range/final NN
witness fences, actual Host reap/completion, full Bytes/Arrow alias payment and
an original registered async/blocking producer drain before publication.
Bytes::from_owner alone does not cover its hidden Box deallocation order.

No authentication, Docker/native Reader, process/profile test, stopped abnormal/
auth-fault/replay/tamper/stress/sanitizer path or application Parquet/Preview/SQL
is executed by this source installation. Native keytab PR877 remains Draft and
its declined positive vault setup is not bypassed. This change remains Draft
until its own relevant native/funding gates can pass; component compilation alone
does not adopt or activate the complete role.
