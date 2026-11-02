# Native HDFS NameNode metadata transport

This internal engine-free leaf implements a bounded native NameNode transport for
Connection Check and directory discovery. It uses only the exact root-controlled
pure Rust `krb5` provider, the HDFS contract, Tokio and existing rand selection.
The Core Host supplies its original in-process account; HD-12's staged Reader
adapter supplies an authenticated original predebit. Opt-in Host Check/manual
browsing and staged Reader source operations keep their separate activation and
native gates in the owning HDFS guides. Business callers receive no transport
or credential authority from this leaf.

The caller provides a validated immutable configuration, an explicitly authorized
numeric NameNode endpoint, one checked service credential, the original native
Control and an actual Funding controller. There is no DNS, ambient profile/cache,
KDC acquisition, JVM, MIT/Heimdal, system GSS, retry or detached task. A configured
DNS spelling does not authorize an arbitrary numeric endpoint. Original
Connection/Binding/Generation/Root/Access Lease authorization stays with the
native caller.

`NnClient::connect` owns the actual asynchronous connect and stream. Check
establishes a mutual 20-only checked context and RFC4752 auth-conf, then sends the
ClientProtocol connection context. It makes no application RPC. Its proof labels
the actual context/message-protection observations; connection context has no
application acknowledgement and supplies no directory, DataNode or source proof.
The actual per-message protection key must be enctype20 and 32 bytes: the
acceptor subkey when present, otherwise the initiator subkey (RFC 4121).
Any supplied acceptor subkey must also be20/32. Token AcceptorSubkey flags must
match its actual presence. An AP-REP without that optional subkey is accepted;
this preserves the ordinary JDK/Hadoop cohort without a new JVM setting.

Directory discovery uses basic `getFileInfo` to require a directory, then
`getListing(needLocation=false)`. Basic `getFileInfo` avoids the block locations
returned by Hadoop 3.5.0 `getLocatedFileInfo(false)`. The Reader's distinct
single-`getLocatedFileInfo(true)` closed-file-witness contract is unchanged.
These are the only directory metadata methods exposed here. Their application
Host admission, authority and normal interoperability remain subsequent work.

HD-10 separately adds `get_located_file_info(path, need_block_token)`. It
requires the original native mounted-root scope, emits exactly that method and
flag, checks RPC correlation, and retains the full paid logical response (at
most 8 MiB) after connection close. Host preparation passes false; Reader
fences pass true. `LocatedFileInfo` is neither a decoded witness nor source
authority: the caller must run the file-observation leaf's complete shape and
16 MiB decoded-storage admission. The browser's directory actor still exposes
only the directory methods above; adding this leaf API does not enable file
Open, a DataNode connection, or a broader caller RPC list.
Entries retain literal contained HDFS paths and actual bounded status fields.
Symlinks, foreign namespaces, EC/encrypted file hints and reserved children stay
typed unsupported; no target is followed and no directory becomes a SQL table.

## Original ownership and finite limits

The caller begins the original discovery deadline before queueing or credentials
and clamps it to 15 seconds. The leaf uses that same absolute deadline and
additionally caps connect at 5 seconds and one attempt at 15 seconds. Checked
clock, expiry, authority and level-triggered invalidation race every readiness
wait. A dropped operation future leaves its retained connection terminal; the
native owner must promptly close/drop it. There is no idle watcher or implicit
replacement connection.

A connection receives a disjoint original allowance: at most 64 RPC admissions,
64 MiB combined actual stream bytes and 64 MiB admitted logical response bytes.
`Funding.reserve_connection` prepays resources and reserves that share before
socket construction. Mandatory synchronous `Funding.record` retains every real
successful syscall, call/logical admission, copied logical byte and inspected
status outside cancellable futures. Permit Drop does not refund consumption.
Native reconciliation needs actual owner retirement. Local Progress is a
separate diagnostic, never the only ledger.

Each complete native response is preflighted before owning projections: at most
8 MiB logical bytes, 4096 statuses and a 16 MiB retained quote. Public pages borrow
at most 500 entries. One-use typed page/server cursors retain real payments,
original directory/Root scope, absolute deadline, cumulative counts and strict
last-name continuation. Original traversal ceilings remain at most 10000
inspected and 5000 visible entries, with at most 64 listing batches. New network
shares never reset those original ceilings. No eager recursive traversal exists.

| Local quote | Payment lifetime |
| --- | --- |
| Connection: 2 MiB + 16 KiB; one channel | Before TcpSocket construction through stream Drop; requested 64 KiB buffers must each report at most 1 MiB. Core keeps the existing 2 MiB selected platform portion in Job ownership and additionally charges the existing 16 KiB Rust IO-owner portion to Kerberos. No kernel/RSS bound is inferred. |
| GSS context: 2 MiB | Before checked context/token construction through final context Drop; its complete selected Rust quote is in the Kerberos dimension. |
| CryptoControl: 1 MiB per handshake/send lease; 2 MiB per NN application receive frame | Initial AP-REQ, SASL handshake/send and framed seal keep the existing quote. NN application receive prepays its fixed 1,065,032-byte frame ceiling separately. The complete claims stay in Kerberos and Job. Request body stays at most 256 KiB, handshake frame 128 KiB and handshake token 64 KiB. |
| Ordinary Control: 1 MiB per overlapping lease | RPC and getFileInfo/getListing protobuf request construction stays ordinary Job ownership; protection work has separate CryptoControl owners. |
| NN decoded protected record and unwrap scratch: 3 MiB | Before verification/decryption through final Pending/plaintext free. NN advertises and enforces 1 MiB plaintext / 1,048,648 protected-token bytes, at most 8192 private records per client. The shared default/DN mechanism remains 16 KiB / 16,456 bytes. All actual claims use the original Kerberos and Job account. |
| Logical response: exact admitted length, at most 8 MiB | Before reassembly through projection completion or the returned LocatedFileInfo owner's final Drop; admitted total never refunds on failure. |
| LocatedFileInfo wrapper: actual generic inline size | HD-10 prepays this owner before request construction. It retains the logical response's separate original permit; no extra response copy or read occurs. |
| Directory: 16 KiB plus typed state | Before Root/path/Arc ownership through last directory/page/cursor alias. |
| Retained listing: 64 KiB plus records/names/paths/header, at most 16 MiB | Before materialization through last batch/page/cursor alias. Separate 64 KiB transient path lease. |
| Cursor: typed cursor size and one cursor | Before construction through consume/Drop. |

Core also includes the dedicated mixed `NnFunding` IO controller and selected
mutex backing in Kerberos at its complete existing quote. Its generic
Operation/Root/aggregate controllers and executor infrastructure retain their
original Job ownership. Logical responses, paths/listings and their projection
scratch stay separately paid metadata; a plaintext copy is not automatically a
credential owner. HD-10 added the located-response wrapper reservation and one ordinary request
lease. ADR-0250 changes only the two NN application receive amounts above; the
handshake/send sites, total budgets and retirement rules remain unchanged.
The [purpose source record](../../docs/research/hdfs-nn-purpose-classification-source-20261029.md)
binds the exact classification and simultaneous selected-claim arithmetic.

[ADR-0250](../../docs/decisions/0250-bound-namenode-application-receive-records.md)
selects the separate NN application receive profile because Hadoop 3.5.0 wraps
an entire RPC reply in one record. The selected source's variable requested
backing is at most `F + 2P + 136` bytes, including optional rotation and retained
decrypt capacity. Measured fixed layouts and synchronous requested-allocation
cases support the selected 2/3 MiB quotes; they do not establish allocator usable
size, stack-depth, kernel or RSS bounds. The current [source/verification
record](../../docs/research/hdfs-nn-application-receive-profile-20261102.md) binds
this evidence and keeps paired native acceptance separate. Earlier 64 KiB-record
and native records remain historical. A frame-bound refusal is `Limit(Frame)`;
actual cryptographic failures remain `Protection`.

Generic permit backing, native registry/DTO copies, Tokio/runtime/allocator
infrastructure and persistent controllers need separate actual original payments.
The native caller must enforce the shared 4 NN channels, 256 directories, 20000
entries/Root, 1024 cursors and 32 MiB retained discovery limits. Local quote
callbacks do not prove allocator bounds, Job account-zero, cancellation drain,
OS retirement or cross-role aggregate funding. `close` reports actual user-space
socket/context owner release and shutdown request separately from process/reap
or kernel receipts.

## Source and checks

The public `sasl` module is the same single-owner RFC 4752 mechanism used by
the NN and now by `prisena-hdfs-dn`. It accepts only preauthorized checked
credentials and supplies no acquisition or source/transport authority. Its
`SEALED_OVERHEAD_BYTES` exposes the selected provider's existing overhead for
DN preflight; exporting it changes no mechanism behavior. The Host depends on
this NN crate and therefore can see that API, but remains metadata-only and
does not depend on the DN transport or read DN bodies (ADR-0228/ADR-0245 §17).

HD-4 added the public `LimitReason`, `Failure::Limit(LimitReason)` and distinct
NotDirectory/UnresolvedPath/InvalidChildName/UnsupportedEntry failures. Existing
ceilings are unchanged. The optional `test-support` feature exports synthetic,
paid bounded metadata/page/cursor constructors; it is off by default and grants
no source or network authority. SOURCE records these changes and the public
SASL exposure separately, rather than inheriting old `publicInterfaceChanged=false`
claims. Current production hashes include the overhead export; historical
mechanism hashes bind the earlier source at its own commit.

`SOURCE.prisena.json` binds the current five production hashes while preserving
frozen V2 origin, original hashes, exact Hadoop 3.5.0 declarations and initial
provider/root-lock fields as historical installation evidence. The unchanged
`v2-owner-retirement.patch` remains the private shared listing-owner correction:
the final strong alias frees Arc backing before dropping Directory/Retained and
its original payment; no raw Arc or Weak escapes. Its zero-context apply option
remains `git apply --unidiff-zero`.

The appended `purposeClassificationCorrection` binds the exact
`purpose-classification.patch` over NN lib/transport and Core's account, with a
separate current source-cohort byte-hash record. It leaves the provider, protocol,
mechanism/proto, old retirement patch, caps, quote amounts and release rules
unchanged. These opaque provider hashes are correlation, not fresh provider
allocation or native qualification. The appended metadata records source
preparation; the owning source record separately appends actual installed
production and ledger-test checks. Historical V2/installation and normal/caller
results are not relabelled as new verification. The original [NN installation record](../../docs/research/hdfs-nn-install-verification-20261029.md)
remains historical. No external source test tail is imported into this leaf.

The appended `signedNameOrderCorrection` binds the listing preflight's batch
order and continuation progress to Hadoop's Java signed-byte name order
(`DFSUtilClient.compareBytes`) instead of Rust's unsigned byte order. Its
in-crate unit tests use synthetic responses only; RPC methods, caps, quotes and
funding are unchanged.

The appended `defensiveConformanceCoverage` records the HD-2 changes relative
to `980368ca`: a test-only mechanism hook, and extraction of the unchanged
SASL selection parser into a private function for memory-only transport tests.
The new in-crate tests cover both message-key roles, subkey/flag consistency,
bounded negotiation/application records, identity binding and local retirement.
These tests were added in HD-2; they were not present in that baseline. Their
evidence category is design correctness, not native interoperability or complete
account/FD retirement. Formatting fixed error enums checks only those surfaces;
it is not independent evidence of secret exclusion from all diagnostics.

The two earlier normal NameNode cohorts observed `acceptorSubkeyObserved=false`
([normal record](../../docs/research/hdfs-nn-directory-normal-verification-20261029.md),
[caller record](../../docs/research/hdfs-nn-directory-caller-b-normal-verification-20261029.md)).
That is consistent with the restored optional-subkey policy. Their source,
target, feature and artifact bindings remain historical: neither normal run
covers this changed source, its new tests or the current caller. No layout or
native acceptance is inherited. D-H9's new in-process tests do not resume the
separately stopped validation.

```sh
cargo +1.98.1 check -p prisena-hdfs-nn --lib --offline --locked
cargo +1.98.1 clippy -p prisena-hdfs-nn --lib --offline --locked -- -D warnings
cargo +1.98.1 test -p prisena-hdfs-nn --offline --locked
rustfmt +1.98.1 --edition 2024 --check crates/prisena-hdfs-nn/src/*.rs
```

Production-library compile/lint gates do not execute this transport or establish
Hadoop Check/listing compatibility. A paid original Host controller, bounded
resolver, Generation/Root lifecycle, normal async transport evidence, native
credential flow, Reader/source/Parquet Preview/SQL and distribution qualification
remain required. Stopped authentication/fault/replay/tamper/stress/sanitizer gates
remain stopped.

HD-12 narrows `NameNodeBinding.config` to the sealed `HdfsServiceConfig` view
shared by the unchanged valid Host configuration and the distinct KDC-free
Reader configuration. It adds no RPC or endpoint authority. The pure
`located_file_info_reservation_quote<P>` sums the actual selected reservation
sites for one located-file attempt (including its eight-MiB logical maximum and
inline result owner); the Reader separately reserves complete observation
storage, caller payment/control layouts and runtime ownership. This conservative
upper is reserved before payload and never increases original ledger ceilings.
The additive source adaptation is recorded in `SOURCE.prisena.json` and
`hd12-reader-service-config.patch`; earlier patches retain their original bases.

## Fixed NN application receive source

`applicationReceiveProfile` in SOURCE preserves HD-12's inventory/patch at its
immutable successor base, records the new exact patch and current complete NN
source inventory, and leaves the provider inventory/pin untouched. The Host and
Reader recompute the same selected NN quote; contract BUILD_ID already includes
NN sources. Run `python3 -I -B crates/prisena-hdfs-file-observation/verify-source.py`
from the repository root, both NN/DN feature modes and strict gates, Core's
original-account checks, the Reader final-reservation checks, and the documented
owned-fixture large-directory loop. A component fixture run is not native UI or
Reader activation acceptance.
