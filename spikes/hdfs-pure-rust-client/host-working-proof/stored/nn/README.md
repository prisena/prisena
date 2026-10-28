# Native HDFS NameNode metadata candidate — V2

This TMP-only source draft implements a focused, engine-free metadata leaf for
Host Connection Check and directory discovery. It derives from immutable V1 and
addresses both independent static P2 review findings. It is not installed in the
application. Compilation is not authentication, Hadoop interoperability, native
acceptance, source authority or a payment/allocator proof.

The caller supplies an immutable validated connection, an already authorized
numeric NN endpoint, one opaque checked service credential, an original native
Control and a real Funding controller. The selected path performs no DNS,
profile/cache/defaultFS lookup, KDC acquisition, process launch or client-side
Java/MIT/Heimdal/system-GSS call. Configuration DNS-to-IP authorization and all
Connection/Binding/Generation/Root/Access-Lease correlations remain native caller
obligations. A numeric configured endpoint is compared exactly; a configured DNS
name is not evidence authorizing an arbitrary numeric endpoint.

## Interface and owner lifetime

`checks/src/lib.rs` contains compile-only, nonexecuted API examples, including
Send checks with a Send+Sync concrete permit type. `NnClient::connect` owns the
actual Tokio TcpSocket connect future and resulting stream. The native owner
must directly drive or drop that future; no task, thread or blocking call is
launched by this leaf. Subsequent operations borrow an externally retained
client owner. Dropping an unfinished operation future leaves its busy flag set;
the caller promptly closes/drops that owner before admitting replacement work.

Control.checkpoint supplies an explicitly selected CheckedTime and original
cancellation, revocation and authority state. Control.changed must remain pending
while valid and become level-triggered ready on invalidity, including registration
races. Every IO readiness wait races that gate and the frozen absolute deadline;
actual nonblocking reads/writes are counted after each syscall. Biased select
avoids a hidden randomized-polling/TLS-RNG path and gives invalidity/deadline
precedence. Selected entropy uses fallible OsRng. There is no detached expiry
watcher: native scheduling must close idle operation owners promptly too.

At operation creation the native caller clamps the original discovery deadline
to15s, before queueing/KDC/authentication, and passes that same absolute value to
every connection. The leaf separately clamps connect to5s and one connection/NN
attempt to15s and that original deadline. An attempt clamp does not establish a
15s overall traversal if the caller originally passed a longer deadline. Queueing,
authentication and metadata calls do not extend the supplied original deadline. Wall clock microseconds are
checked against backwards movement, and service expiry is checked before
operations/publication. Close synchronously requests shutdown and drops actual
user-space socket/context owners; CloseReport distinguishes this from a kernel,
process-reap or Job account-zero receipt.

Check uses a mutual20-only checked context and the RFC4752 auth-conf exchange,
then sends the ClientProtocol connection context. It makes no directory/listing,
DN or file body call. CheckProof labels requested GSS flags and actual message
key/context/auth-conf observations. It does not prove ClientProtocol permission,
DN protection, Root list permission or whole-cluster readiness; the connection
context itself has no application acknowledgement.

Directory discovery first calls basic getFileInfo(src), which requests no block
locations/tokens, and requires an actual directory status. It then calls
getListing with needLocation=false. Only these two application RPC methods exist on the public
path. A directory observation is metadata only and is never a closed-file
witness. Entries retain literal contained HDFS paths and actual bounded fields;
symlinks, foreign namespaces, EC/encrypted file hints and reserved children stay
typed unsupported. Reserved children have no fabricated path. No target is
followed. No directory becomes a Query table.

This V2 host-metadata choice replaces V1 getLocatedFileInfo(false): pinned primary
NameNode code passes needLocation=true even when needBlockToken=false; ordinary
files therefore include locations that V1 refused before classifying NotDirectory.
Basic getFileInfo uses the same resolveLink=true/DirOp.READ refusal path but
needLocation=false, preserving symlink refusal and avoiding that block vector.
The selected Host method pair is getFileInfo/getListing; application metadata
whitelist/docs must adopt that precise Host-only pair before installation. The
Reader's separate getLocatedFileInfo closed-file-witness contract is unchanged.
Pinned primary declarations/implementation references are in source-provenance.json.

Each native batch is completely preflighted before owning projections. A batch
has at most4096 statuses, an8MiB logical response including the RPC header and a
16MiB maximum retained quote. Public pages expose at most500 borrowed entries.
One-use opaque page/server cursors retain the real remainder/directory payments;
there is no raw startAfter setter or eager recursive traversal. The same original
scope-bound funder must create those cursor permits. Limit refusal is not a
successful truncated/complete listing; the native UI reports prior partial
coverage explicitly.

## Finite quotes and native integration obligations

| Resource | Prepaid local quote and lifetime |
| --- | --- |
| Connection | 2MiB+16KiB, channels=1, before TcpSocket construction through stream owner Drop. Both requested OS buffers are64KiB and queried returned values must each be at most1MiB. This does not measure every kernel object or retransmission allocation. |
| GSS context | 2MiB before checked context/AP-REQ/derivation through mechanism Drop; no claim of complete secret-copy erasure. |
| Control work | 1MiB per overlapping control/request/raw-SASL lease. Request body cap256KiB, raw SASL frame cap128KiB and handshake token cap64KiB. All simultaneously live leases remain independent. |
| Decoded protected record | 64KiB before verification/decryption, retained through last pending plaintext owner. The normal mechanism intentionally narrows plaintext to16KiB and protected token to16456B, below the contract's1MiB ceiling. At most8192 received private records/client. |
| Logical response | Exact admitted length, maximum8MiB, before allocation/reassembly through projection completion. A separate admitted total never refunds on failure. |
| Directory | 16KiB+DirectoryState header before cloned Root/path/Arc, directories=1, through final directory/page/server-cursor alias. |
| Retained listing | 64KiB slack+entry records+owned names+literal path bytes+Retained header, full quote at most16MiB, entries=count; before materialization through final batch/page/cursor alias. A separate64KiB transient projection lease covers one bounded path-construction temporary. |
| Native cursor | size_of typed cursor and cursors=1 before construction, retained until consumed/dropped. Local page moves allocate no new retained vector. |

Before any socket construction Funding.reserve_connection requires real resources
and a disjoint ConnectionAllowance from the original remaining NN-call, actual
stream-byte and admitted-logical-byte ledger. This is separate from memory
payment. Every successful syscall synchronously calls the mandatory external
Funding.record sink before the next authority/deadline check. RPC admission,
logical-response admission and actual copied logical bytes are distinct events;
each inspected status is also recorded before status parsing. The account is
retained by the native original owner outside the connect/operation future, so
handshake errors and future Drop cannot erase its already committed actuals.
record has no default and must commit without yield/allocation/panic/refund;
its prior allowance guarantees headroom rather than asking permission after IO.
Permit Drop never refunds recorded consumption. Reconciliation of an unused
preassigned allowance requires actual socket/operation retirement; it is not
automatically inferred from future or task destruction. Local Progress remains
a diagnostic copy and is not the sole ledger, with admitted logical bytes shown
separately from delivered/copied logical bytes.

Generic permit internals, native outer object/registry/DTO copies and the
Tokio/runtime/allocator infrastructure have separate caller ownership. Callback
success is not proof that these payments exist. The native controller must
charge original Job/local/aggregate headroom, enforce4NN channels,256 cached
directories,20000 entries/root,1024 cursors and32MiB retained Host discovery, and
hold permits through all aliases and failure owners. Actual account-zero,
cleanup grace, runtime/channel/process ownership and OS resource qualification
remain separate application gates.

Limits.connection contains only the connection's disjoint remaining share,
clamped to at most64 admitted RPC calls,64MiB combined actual stream bytes and
64MiB admitted logical responses. Limits.traversal_entries contains the unchanged
original TraversalEntryCeilings (at most10000 inspected and5000 visible), never
remaining entry counts. A directory freezes those original entry ceilings; a
replacement must pass identical original values or continuation refuses. Cursor
cumulative entries compare with the originals, so network-budget replacement
cannot double-subtract a4096-entry first batch from the5000-visible ceiling. One client opens at most one directory. A ServerCursor carries cumulative
inspected/visible counts, exact directory/Root scope, strict real last-name
continuation, cumulative listing-batch admissions (at most64), and the original
absolute traversal deadline across a new checked connection. Continuation clamps
the new client's deadline to that original deadline; it cannot extend it. These
local cursor checks are separate from the original traversal's shared total
NN-call/stream/logical-byte ledger. The native traversal controller must retain
that external mandatory ledger and give replacements only remaining
ConnectionAllowance, unchanged original TraversalEntryCeilings and original
deadline/authority, without reset or refund. Actual shared payment remains an
explicit integration obligation. No
automatic retry/reconnect exists here.

## Source selection and verification

source-provenance.json records exact V5 controlled krb5 inventory/patch, bounded
contract production source, existing root-locked Tokio/rand versions, exact
normal mechanism/NN references and cached official Hadoop3.5.0 schemas.
mechanism-source.json describes the two local mechanism adaptations (unchanged
from V1). history/v1 preserves its frozen source inventory, compile record,
provenance and guide; parent-v1.json binds both review reports. v1-to-v2.patch
is the exact four changed production/interface-source diff; documentation and
source inventories remain separately complete in the V2 inventory. The normal
reference and provider's separate Docker results do not validate this new async
transport or getListing implementation. No new protocol artifact is claimed to
have passed a native check.

Production libraries and a separate external API harness are checked with
explicit Rust1.98.1, offline and locked. No tests, fixture, crypto, entropy,
authentication, network, Docker, negative/fault/replay/tamper/stress/sanitizer or
stopped SASL workload was executed. VERIFICATION.json records exact commands,
real results and earlier compile/cache corrections. No minimum-version claim is
inferred from compiling1.98.1.

```sh
CARGO_HOME=/private/tmp/prisena-hdfs-pure-rust-cargo-home-20261028 CARGO_TARGET_DIR=/private/tmp/prisena-hdfs-nn-application-v2-target-20261028 cargo +1.98.1 check --manifest-path /private/tmp/prisena-hdfs-nn-application-v2-draft-20261028/Cargo.toml --lib --offline --locked
CARGO_HOME=/private/tmp/prisena-hdfs-pure-rust-cargo-home-20261028 CARGO_TARGET_DIR=/private/tmp/prisena-hdfs-nn-application-v2-target-20261028 cargo +1.98.1 clippy --manifest-path /private/tmp/prisena-hdfs-nn-application-v2-draft-20261028/checks/Cargo.toml --lib --offline --locked -- -D warnings
python3 verify-source.py
```

Further adoption requires source review, an actually paid original native
controller, owned cancellation/cleanup and normal Hadoop Check/listing evidence.
Vault sheets, WebView DTOs, application installation, Reader/file-witness/DN
ranges, Parquet Preview/Query, macOS/native and distribution gates are untouched.
