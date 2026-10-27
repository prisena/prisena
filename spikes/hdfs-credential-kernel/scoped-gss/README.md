# Offline scoped GSS owner slice

2026-10-27. Excluded from the Cargo workspace and application. This is the first
finite implementation for [Qualify scoped service-only GSS owners and
cleanup](https://github.com/prisena/prisena/issues/804), under the accepted
[service-only GSSAPI decision](../../../docs/decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md).
It implements create, exact frozen service-slot open, **one initial GSS call**,
channel close and owner close. It does not complete that task or the proposed
[full native interface](../../../docs/research/hdfs-scoped-gss-interface-20261027.md).

The offline fixture contains a deliberately non-authentic encrypted Ticket body.
MIT can construct an AP-REQ from its outer ASN.1 Ticket and supplied session key,
without decrypting that body. The observed result is exactly
`GSS_S_CONTINUE_NEEDED`. No AP-REP, authenticated peer, SASL protection selection,
privacy success, HDFS read or application acceptance follows from it.

## Interface and finite bounds

[scoped_gss.h](scoped_gss.h) is the only caller interface. It exposes opaque
owners and value channel IDs, not raw GSS names, credentials or contexts.

| Input or retained resource | Finite limit in this experiment |
| --- | --- |
| Frozen services | 1–2 distinct exact realm-qualified principals |
| Concurrent channels per owner | 4; a reused slot changes generation |
| Client/service text | 1–1024 UTF-8 bytes, no NUL, canonical exact MIT spelling |
| Session key | Exactly 32 bytes, fixed enctype 20 |
| Ticket input | 1–65,536 bytes; outer service and encrypted-part enctype checked |
| Caller output | At least 65,536 writable bytes; at most 65,536 delivered |
| Profile | The existing immutable-profile constructor's explicit bounds |
| Error output | Fixed numeric primary and cleanup GSS major/minor values |

The caller supplies valid readable input spans stable during create; it may free
or mutate them after create returns. The supplied outer ticket is not issuer
verification. MIT's internal allocations, including an AP-REQ allocated before
the delivered-length check, are **not** bounded or funded by this output cap.
These are excluded experiment bounds, not Source/Job budgets or production
credential-admission policy. No general serialized ccache is imported.

An owner has one exclusive close lease. Callers must quiesce all users before
transferring it to `pg_owner_close`; arbitrary stale C pointers, concurrent owner
destruction and reentrant callbacks are excluded. Live operations serialize on
that owner's mutex. Separate owners can run concurrently. A channel contains a
random owner identifier, slot and generation; mixed-owner, closed and stale IDs
refuse before native GSS use. This does not implement application alias drainage.
The initial step checks the frozen end time before native use, rejects
`now >= endtime` and retires that channel. Close consumes the owner pointer, attempts all known releases and reports the
first numeric cleanup failure. It does not assert hidden library account zero.

## Owned native implementation

[scoped_gss.c](scoped_gss.c) compiles inside the controlled MIT library. Eager
principal parsing and `kg_init_name` create actual mechanism names before any
credential exists. Each published outer name and credential retains its own
construction/release context and explicit owner identity. Contexts retain their
own native `k5_context`. Internal context names remain governed by that context;
no raw alias escapes the module.

Each service gets a fresh explicit MEMORY cache containing exactly its admitted
service credential, with exact client identity, no TGT, keytab, password,
impersonator or cache configuration records. The selected initiation route uses
only the standard Kerberos mechanism and fixed mutual/replay/sequence/conf/integ
request flags. `KRB5_GC_CACHED` is mandatory. Delegation, IAKERB, S4U and unresolved
or default credentials refuse. No `kg_sync_ccache_name` runs in that route.
This is source routing and offline coverage, not a syscall-level no-KDC proof.

The controlled generic `krb5_gss_init_context` factory returns `EACCES`. Selected
name and credential release uses retained contexts instead of initializing a
fresh one; it continues cleanup after a cache-close error. The selected path
suppresses GSS thread-global formatted error retention. Profile copies are real
independent immutable snapshots, not a process-global profile or ambient TLS
owner. Test input mutations, two concurrent owners and cross-thread sequential
close exercise those choices through the caller interface.

## Exact source, licenses and builds

MIT 1.22.2 official commit
`8570e77819563e036027e1da789d08ec9333ed4d`, archive
`krb5-1.22.2.tar.gz`, SHA-256
`3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13`.
[The original inventory](upstream-inventory.json) records every original file and
directory mode, all file hashes and byte lengths: 4595 files and 270 directories (including the archive root).
The original [NOTICE](upstream-NOTICE) and [README](upstream-README) are retained
verbatim. Original per-file notices remain in the archive/reconstructed tree.

[The exact 12-file patch](scoped-source.patch) and
[before/after identities](source-changes.json) include four added files (this
module and the unchanged existing immutable-profile adapter). They replace no
historical proof patch and select no root Cargo dependency. The actual normal
and ASan/UBSan library artifacts are bound in [verification.json](verification.json).
[verify_source.py](verify_source.py) compares every reconstructed source entry,
mode, original inventory, changed-file identity and patch byte against the
actual tree. Neither `prepare_source.py` nor the build script downloads code.

From the repository root, supply an already obtained exact archive and a new
private output path:

```sh
python3 spikes/hdfs-credential-kernel/scoped-gss/build_and_check.py \
  /private/tmp/krb5-1.22.2.tar.gz /private/tmp/prisena-scoped-gss-normal
python3 spikes/hdfs-credential-kernel/scoped-gss/build_and_check.py \
  /private/tmp/krb5-1.22.2.tar.gz /private/tmp/prisena-scoped-gss-asan --sanitize
python3 spikes/hdfs-credential-kernel/scoped-gss/verify_source.py \
  /private/tmp/krb5-1.22.2.tar.gz /private/tmp/prisena-scoped-gss-normal/source
```

The scripts refuse an existing build destination. Outputs, binaries and raw logs
stay outside the repository. [TESTING.md](TESTING.md) records actual red/green
steps, strict-warning scope and sanitizer limits.

## Still unqualified

No acceptor exchange, application records, SASL layer negotiation or full channel
state machine; no actual imported issuer credentials or enctype20-only live
HDFS replay. No complete mechanism/plugin/locator/KDC/export closure: raw GSS
exports and unrelated upstream routes remain in this experiment artifact. It
must not be delivered as a confined production library. The actual macOS
`libkrb5` in both recorded builds also links Apple's
`/System/Library/Frameworks/Kerberos.framework`; selected MEMORY-path tests do
not establish a self-contained MIT runtime or exclude unrelated framework/cache
routes. That linkage is recorded, not qualified for application delivery. No bounded downstream
MIT allocation model, injected allocation/release-failure matrix, complete
zeroization/hidden-state audit, source/account payment, real alias drain,
Generation retirement integration, post-native-call expiry publication fence
or native application acceptance. Host KDC
acquisition, four Worker lanes and genuine issuer expiry remain later work.
