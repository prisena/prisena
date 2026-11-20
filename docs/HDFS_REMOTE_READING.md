# Native HDFS remote reading

## Stock SIMPLE backend

The `hdfs` feature of `prisena-storage-access` implements list, stat and range
reads for the HDFS V2 SIMPLE single-NameNode profile. An operation keeps its
NameNode connection from its first RPC until it finishes. A clean operation
may return that connection to the session's idle slot. A failed or canceled
operation closes its connection. Draining closes the idle slot and keeps an
admitted operation's connection until its final observation. Losing that
connection while draining requires a new admitted session.

The caller provides an authorized namespace path and an operation envelope.
Listing resumes from a literal child name in the same directory and
operation. The operation inspects at most 10,000 entries and returns at most
5,000. Entries received beyond the requested page count toward inspection.
A file witness contains the File ID, length, modification time
and full ordered block identities. The reading operation holds its first
file observation and server defaults. Explicit later stat calls observe the
current file and can detect an append or rewrite. Range calls use the
original block locations, apply Connection endpoint rules and verify checksums
across each block. The public witness holds no block tokens or endpoints.

The backend uses the original Storage Access counters for RPCs, block
segments, attempts, source bytes and wire bytes. Range admission reserves the
output and fixed DataNode framing and packet headroom in the same buffer
pool. After a successful NameNode reply it reports SIMPLE and the plaintext
NameNode link. A verified DataNode read also reports plaintext for that link.
[Storage Access Layer](ARCHITECTURE.md#storage-access-layer)

Scripted local tests cover listing, stat, cross-block reads, partial transfer
accounting, NameNode connection reuse and rebuilding after a decode failure.
Tests also cover cancellation, draining, cumulative directory limits and the
range transfer headroom. The ignored stock-cluster test reads both Parquet
magic values when the H6 fixture supplies `PRISENA_HDFS_FIXTURE_HOST`, `PRISENA_HDFS_FIXTURE_PORT`,
`PRISENA_HDFS_FIXTURE_USER` and `PRISENA_HDFS_FIXTURE_PATH`.
[Stock SIMPLE fixture](../spikes/hdfs-app-acceptance/README.md)

```sh
cargo test --locked -p prisena-storage-access --features hdfs
cargo test --locked -p prisena-storage-access --features hdfs \
  stock_fixture_hdfs_backend_reads_parquet_magic -- --ignored
```

## Open an observed HDFS file

On the [remote development selection](BUILD.md), connect a mounted HDFS
directory in Explorer. **Open** uses selected plugin extension hints.
For a regular file with any name, use **Open As** and choose a file plugin
that declares Range Channel support. The Host revalidates the native Root,
Connection Revision, entry and selected Open. Parquet verifies the bytes
through the same Range Channel used for Preview, Page detail, Page bytes and
read-only SQL.

Explorer Open binds the literal native path under the observed directory.
When the Worker takes its class slot, the Host obtains the current file's
full witness before supplying any bytes. An intent for the same observed
object also checks the listed File ID, extent and modification time. Open
requires the entire encoded display URI to fit the Document text bound.
The complete witness adds the ordered block IDs,
generation stamps, offsets and lengths. At success the Host drains the same
range service and compares a fresh witness before making the result claimable.
Later live reads and SQL check the Session's full witness at both ends of
their Jobs. Confirmed drift or loss closes the old Session's live-read
authority. An under-construction refusal keeps the original witness for a
later check. The Session's retained evidence stays available. **Open Latest**
creates a new Session from a new observation using the original source
authority.

The Session presents an `hdfs://` location and the authentication and link
protection actually observed during Open. The Host keeps these facts. After
draining and validating the complete witness it attaches the safe projection
to the Session. The Worker receives display facts and a per-Job Range Channel.

Run the local scripted fixture with a disposable Parquet copy or execute the
Browser-to-Storage Access regression.

```sh
python3 scripts/fixtures/hdfs-simple-namenode.py --parquet /tmp/events.parquet
cargo test --locked -p prisena-core --features hdfs \
  hdfs_open_binds_the_browser_file -- --ignored
```

## Paused implementation

The rest of this page records the paused implementation. ADR-0297 keeps the
closed-file witness and its Job-start and Job-end comparisons. ADR-0298
moves reads to the Host Storage Access Layer, and ADR-0299 governs the
operation envelopes and process limits.
[ADR-0297](decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md) · [ADR-0298](decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md) · [ADR-0299](decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)

NN application responses use [ADR-0250](decisions/0250-bound-namenode-application-receive-records.md)'s fixed 1 MiB receive profile, advertised before use and prepaid from the original account. DN and handshake/send bounds and all total budgets remain unchanged; the [NN source record](research/hdfs-nn-application-receive-profile-20261102.md) separates component evidence from paired native qualification.

**Selected contract; application implementation and native qualification pending.** This guide owns the first HDFS source/validation/budget contract under [ADR-0226](decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md). [ADR-0224](decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md) owns service credentials/controlled DN, [ADR-0225](decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md) owns protection, and the [implementation plan](HDFS_IMPLEMENTATION_PLAN.md) owns execution status. Current remote code remains S3; these numerical ceilings are selected acceptance requirements, not measured supported capacity or implemented enforcement.

The isolated [source kernel](../spikes/hdfs-source-kernel/README.md) implements
allocation-free borrowed response framing/schema/count checks, an exact-cohort
closed-file semantic shape over caller scratch, and a detached non-secret
content copy into exclusive caller-provided storage. Its component unit,
lifetime and pinned official-protobuf checks qualify these finite interfaces
only. The unchanged4096 wire-block-occurrence cap includes the separate tail,
so this slice permits at most4095 main blocks plus that copy. The detached
content retains every selected content field independently of token-bearing
wire and scratch. Its16MiB component quote covers the compiled wrapper, used
typed-slot extents and copied pool bytes; complete backing allocations, joint
decoded observations and all other simultaneous owners still require actual
caller payment. It supplies no bound source authority, owning access decoder,
Job funding, transport, revision/drain or native application acceptance.

The workspace now also contains the owning
[`prisena-hdfs-file-observation`](../crates/prisena-hdfs-file-observation/README.md)
leaf and its concrete
[`prisena-hdfs-mapped-storage`](../crates/prisena-hdfs-mapped-storage/README.md)
adapter. They retain complete content/private access in prepaid storage; the
mapping adapter has actual normal memory-unit evidence. Neither supplies a live
NN transport, original source authority, application aggregate controller,
Reader/fence or native HDFS acceptance. Their [verification record](research/hdfs-file-observation-storage-verification-20261029.md)
retains those boundaries. [ADR-0245](decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)
decision 17 keeps the mapping adapter, which contains `unsafe` mmap code, out
of the Host graph: Host witnesses stay in bounded, paid Host memory, and HD-10
may add at most the edge `prisena-core` → `prisena-hdfs-file-observation`, and
only if that crate stays engine-free and metadata-only. HD-10 adds exactly that
metadata-leaf edge, with a distinct borrowed Host API and original
requested-layout witness storage under
[ADR-0248](decisions/0248-borrow-token-free-host-observations-under-requested-layout-funding.md).
The Host still depends on neither mapped-storage nor the DataNode transport.
The [HD-10 verification record](research/hdfs-host-file-observation-verification-20261102.md)
separates passing source/component/graph checks and the scoped owned-fixture
protocol observation from later application gates.

HD-11 adds the source-only
[`prisena-hdfs-dn`](../crates/prisena-hdfs-dn/README.md) transport: a single
mapped GSS-port READ_BLOCK, the NN's shared RFC 4752 mechanism, bounded
CRC32/CRC32C packet verification, CHECKSUM_OK and EOF, with original caller
payment and no internal retry/token refresh. T-N5/B-HD32 has deterministic
memory-peer coverage; B-HD31 remains an ignored cross-block oracle check on
HD-8's `read` fixture. There is no Host edge, Reader/application activation,
source/fence authority or native acceptance from this leaf (ADR-0245 D-H1,
D-H14 and decision 17).

[HDFS Connections](HDFS_CONNECTIONS.md) and [ADR-0227](decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md) own the selected non-secret configuration, native credential input, Check/recognition/activation and recovery contract. Those flows remain unimplemented and natively unaccepted. [ADR-0228](decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md) and [HDFS Reader](HDFS_READER.md) refine reading ownership, private handoff and shared aggregate funding; all Reader enforcement/native gates remain unimplemented.

[ADR-0245](decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md), decided under the owner's 2026-10-31 delegation, refines this contract without changing its ceilings: basic `getFileInfo` for Host discovery only (D-H3), Host observations without block tokens (D-H12) and one directory per browsing slice (D-H4). HD-10 implements the internal token-free Host observation described below; application activation and Reader integration remain separate.

## Source and validation basis

Support one ordinary, closed, regular, replicated live file through an explicit native `hdfs://` authority. Directories are Host discovery scopes. First acceptance is macOS Apple Silicon, exact Hadoop 3.5.0 and one NN. HA/federation/observer/viewfs/defaultFS, EC, encryption zones/KMS, snapshots, symlink traversal and data mutation are excluded. No full-file staging or raw DataFusion HDFS store substitutes for the checked random reader.

The guarantee is **observed-witness validation**: successful operations passed their required fresh observations; payload requests remained bound to captured blocks, original source and Job; an observed revision mismatch cannot produce success. It is not an atomic conditional read, snapshot, read lease, content digest or promise to detect every intermediate mutation. Retained source provenance must label this basis and its limitation. Stronger coherent-version assertions remain unqualified.

Each bounded `getLocatedFileInfo` observation, the Reader's with `needBlockToken=true` and the Host's without a block token (below), must retain raw field presence and actual type before projection. Require a nonzero File ID, regular live type, construction=false, supported replication and no EC/encryption declaration. For nonempty files require complete-last-block evidence. Empty files require explicit zero length/empty vector; Hadoop's empty last-complete=false is not an invented incomplete block, and the Parquet adapter may then reject the empty file normally.

Freeze Connection Revision, namespace/NN service association, contained path, File ID, visible length, modification time and the complete ordered content vector: block-pool ID, block ID, GS, offset and declared length. Preserve opaque block-ID bit patterns; reject missing identity, zero IDs/GS and invalid signed lengths/offsets or totals. Require exact contiguous coverage, no duplicate blocks/gaps/overlaps, checked arithmetic and coherent separate lastBlock evidence. Length/offset/mtime must fit the selected nonnegative signed64 native representation. Access time, replica locations/storage IDs and tokens do not become content identity. Freeze each Job's access vector separately; its tokens stay private and are never retained evidence.

The Host owns Explorer/check/preparation observations and KDC acquisition. Each reading Job's separate Reader role owns its initial, post-range and final NN observations using its supplied exact NN service credential; no Host metadata broker is selected. The Reader compares its initial content observation to Host-prepared source authority and, for a retained Session, that Session's original witness before any DN read. Retain that complete non-secret original witness independently of the ephemeral Reader; process exit never substitutes a new baseline. The Format Worker receives only bounded source-neutral ranges, safe provenance and correlated completion, without HDFS service credentials or block tokens. Only frozen authorized service bindings may be used; changed preparation or missing service fails rather than enlarging the set. Host preparation has a disjoint preassigned share of the same operation's counters/deadline; the private handoff preserves consumed counts and remaining ceilings without reset/refund or duplicated spending. All roles pay retained copies and aliases under their local controllers and one shared application aggregate. This required transport/controller is not implemented by the current wire.

**Host observations take no block token — HD-10 internal API; application activation remains HD-15.** The bounded NameNode transport now exposes `get_located_file_info(path, need_block_token)`, retaining the complete correlated logical response under the original payment and 8 MiB ceiling. Host preparation always passes false, freshly acquires its NN service credential and sends no DN request. The separate leaf `HostObservationRequest`/`observe_host` validates the same complete closed-file content and mapped locations using caller-paid slices, requires an explicitly empty token shape and exposes no token access. Reader `ObservationRequest`/`observe` still requires true and valid tokens; no Host exception weakens its owning Storage contract. Host retained content compares File ID, length, mtime and every ordered pool/block/generation/offset/length member. Configured main/tail DN mappings freeze to numeric service tuples; configured DNS endpoints remain `DnsNotImplemented` until HD-9. The existing fixed-slot process driver owns parsing, cancellation and actual vault drain; current Connection/Binding/Window and expiry are revalidated before delivery. HD-15 must still add exact Root/source authority and Open activation. The Host-only 16 MiB decoded requested-layout boundary and D-H2 residual are explicit in ADR-0248; this API is no Reader, source-read or native application qualification.

Fresh Jobs compare new content observations to the retained witness before reads; equal content permits fresh authorized locations/tokens and a new exact service set, with a new fixed Generation. Within a Job there is no location/token refresh or cross-Job socket/data cache. Every range uses captured tuples, exact checked coverage and CRC32/CRC32C plus authenticated GSS. Buffer it privately until a fresh complete post-range NN fence passes; deliver nothing on failure. Delivered ranges remain provisional until final operation success.

After plan/payload quiescence, execute pre-reserved final NN validation in the Reader, close/join its actual control work, compare the original witness and retire native owners. The Host must observe actual Reader exit/reap, clean delivery copies and revalidate authority before issuing the correlated final receipt that permits Format Worker publication. Distinguish payload quiescence, final control quiescence, last-value release and account-zero. Final validation cannot dispatch new payload or reacquire credentials. No timer, dropped future, Arc count or wrapper handle count proves actual stop. On failure never publish a successful partial Session/row result or substitute a latest witness.

## Paths and endpoint authority

The native Host constructs an absolute path from a validated Mount root plus retained relative components, comparing containment by components. Ceiling 4096 UTF-8 bytes, depth 128 and 255 bytes/component. Reject NUL/control characters, dot/dotdot, repeated slashes, unqualified/foreign authorities, viewfs/defaultFS, `.snapshot` and reserved namespace components. Treat the typed path literally; no double URI decoding or symlink-target interpretation. Source paths are not translated. First-cohort getLocatedFileInfo/getListing throws UnresolvedPath on symlink traversal; preserve the exception as refusal. Listed child symlinks remain typed unsupported entries rather than ordinary files.

One explicit NN endpoint and principal are immutable Connection access configuration. NN-returned DN locations must match a configured finite endpoint/service allowlist; no arbitrary address or `_HOST`/implicit reverse-DNS principal derivation. Host-only bounded resolution freezes concrete endpoint/service bindings for a Generation, with no Reader ambient DNS/canonicalization. Each Job may use at most 64 unique DN bindings plus its NN. Endpoint tuples are at most1024 bytes, host spelling 255 bytes and exact canonical principal 1024 bytes. Returned UUID/storage/location metadata is bounded and validated, not automatically trusted authority. Binding, Job, source, epoch/readiness and Generation checks remain independent of peer authentication.

Logical endpoint checks do not claim an OS firewall. Current `Confinement.network` grants broad remote-IP access and mDNS for remote plugins. The proof helper's NN/DN-only profile did not test the real application profile. ADR-0228 now selects a Host-supervised single-Job Reader role of the same binary, with non-secret bootstrap, numeric NN/DN-only confinement and post-confinement Hello before private secret delivery. The existing Format Worker/S3 profile stays unchanged and gets no HDFS credentials. Actual no-KDC/default-file/DNS denial is required only of the credential-holding Reader and remains unqualified; delivered bytes are not egress-confined by this choice. [Reader qualification](https://github.com/prisena/prisena/issues/813) and [integration handoff](https://github.com/prisena/prisena/issues/760) remain open. No Host body broker is selected.

The source kernel permits only read-only application RPCs to that fixed NN; their explicit SASL/RPC framing is separately checked. The Reader's allow-list is `getLocatedFileInfo` and `getListing`. Under ADR-0245 D-H3 the Host's allow-list adds basic `getFileInfo`, an HdfsFileStatus without locations or tokens, only to confirm a directory's kind before browsing and in the Mounted Root Check; the browser never calls `getLocatedFileInfo`. No writer/lease-renewal/delegation-token, hidden server-default/data-encryption-key, HA/observer/failover, redirect or alternate-namespace RPC path is admitted. Host KDC exchange has its separate bounded acquisition authority. Validate response call IDs, method/status coherence and all byte/string/correlation fields before use. The `prisena-hdfs-nn` leaf exposes basic `getFileInfo`, `getListing(needLocation=false)` and HD-10's distinct `getLocatedFileInfo(path, needBlockToken)` method. The internal Host observation caller passes false; Connection Check continues to perform only the protected handshake and no application RPC. Application browsing and Open activation retain their own HD-6/HD-15 gates.

[ADR-0230](decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md) and [Controlled DataNode](HDFS_CONTROLLED_DATANODE.md) select an independent GSS-only READ_BLOCK listener beside the ordinary Hadoop endpoint. Keep NN advertisement stock, explicitly map advertised endpoint to GSS connect endpoint/SPN and freeze only the latter in Reader connection authority. Neither metadata, a port number nor successful GSS attests the server binary. Ordinary legacy permission does not authorize client downgrade, endpoint expansion or a new source baseline. New server/coexistence and actual client/Reader qualification remain open.

## First policy ceilings

All limits are independent, versioned constructor/operation acceptance ceilings. Aggregate byte/work/native headroom can refuse earlier; no promise that all maxima coexist. A larger valid file/cluster may be unsupported under this policy and receives an actionable limit error. No silent vector truncation or partially paid collection is permitted. HDFS uses native fields, never HTTP attempt/body or S3 ETag fields.

| Surface | Ceiling and admission point |
| --- | --- |
| NN framing | Request 256 KiB; logical response 8 MiB including RPC header across protected records. Admit untrusted lengths before allocation/reassembly; malformed/over-cap closes the channel. Error responses share the cap. |
| GSS record | Protected record including overhead 1 MiB; decoded record 1 MiB. Negotiate compatible bounded receive sizes and fund both simultaneous buffers. Logical RPC/packet caps still apply across records. |
| Protobuf preflight | Depth 16, 262144 field occurrences including unknown/duplicates,65536 repeated elements, aggregate string/bytes 8 MiB. Reject malformed wire/presence/duplicate critical singular fields and invalid numeric conversions before prost or collection allocation. Unknown fields consume length/work but no unbounded owned retention. |
| Complete observation |4096 blocks,8 replicas/block,32768 locations total,64 unique DN bindings, owned decoded metadata 16 MiB. Validate complete coverage and original/fresh/copy retention charges before materialization. |
| Native fields | Generic metadata string 4096 bytes; block-token identifier 4096, password 1024, kind/service 1024 each; aggregate token bytes 4 MiB/observation. Exact selected block passwords must additionally be 32 bytes. Path/principal/endpoint limits above also apply. |
| Range and packet | Requested range 8 MiB; packet header 256 bytes and checksum+data 256 KiB. Reject negative/incoherent fields before allocation; require exact offsets/sequence/coverage. CRC32/CRC32C width 4; checksum stride 512–65536. No speculative prefetch; at most 2 queued packets/active segment, also byte-funded. |
| Per-Job native ownership |2 active DN attempts plus1 NN channel,8 queued operations,16 owned tasks; pending descriptor1024 bytes. Total live HDFS ownership128 MiB including native allocation and all raw/decoded/copied/queued/failed-attempt buffers. |
| Application aggregate and local ownership |8 active DN attempts plus4 NN channels,32 queued operations,64 tasks and live HDFS ownership256 MiB across all Readers, Host preparation/discovery and Format Worker HDFS aliases. At most4 Readers application-wide, one per reading Job. Retained Host discovery data32 MiB included. Enforce each local controller, smaller per-Job limits and actual account headroom without multiplying caps by process count. This is not whole-app RSS. |
| Credential/native allocation | Selected Rust Kerberos owner16 MiB, included in Job/process totals; reserve before native allocation and retain payment through last alias/free. A hidden unbounded native path blocks adoption. This is not a claim that the current profile/offline slices enforce it. |
| Retries |3 total attempts per logical NN call or original DN block-segment read, including replica changes and resumed suffixes;15 s aggregate retry window and original range/operation deadline. Stop/join the old attempt before a replacement, with distinct attempt identity. Security/source/expiry/revocation errors are terminal. |

Checksum alignment may consume at most 2×(stride−1) extra data bytes per **block segment**, clipped to its admitted block/file interval. A range spanning blocks funds each segment separately. Pre-reserve that upper bound, all packet/checksum/GSS/control overhead and potential in-flight buffers; reconcile actual consumption monotonically. No charging only delivered unique bytes, no retry refunds and no unqualified global pool reuse.

| Operation | Wall deadline | Logical NN calls+DN segments | Physical attempts | Decoded DN data | Socket-stream bytes received+sent |
| --- | --- | --- | --- | --- | --- |
| Open |60 s|8192|12288|512 MiB|768 MiB|
| Preview/Introspect live read |60 s|2048|3072|256 MiB|384 MiB|
| Query |300 s|20000|30000|2 GiB|3 GiB|
| Physical detail/bytes |15 s|64|96|4 MiB|16 MiB|
| Discovery operation |15 s|64 NN batches|192|No DN read|64 MiB|

Connect 5 s, NN control attempt 15 s and complete random-range attempt 30 s, clamped to the original operation/range/Generation remaining life. Queueing, credential preparation, retries, post/final fences and final channel shutdown consume the wall deadline. A DN segment keeps its original attempt budget even when resumed; progress never resets it. Reserve final-control byte/call/slot/time capacity before payload dispatch. Cooperative cleanup grace is 5 s after the operation deadline; Expiry admits no new source operations; already dispatched work is stopped/joined locally and late output is refused, without a remote-cancellation promise. Unstopped Reader activity requires actual owned-process termination/reap, never a timer-based zero or same-Job replacement. A Format Worker unable to drain or satisfy its existing obligations still faults its own epoch. Host death/orphan handling follows the separately qualified Reader lifecycle. Host acquisition must use a bounded externally driven protocol; an uninterruptible blocking login does not satisfy this contract.

## Discovery and cursor ownership

Request `needLocation=false`; server batch maximum 4096 statuses, subject to the same 8 MiB frame/16 MiB decoded limits. Hadoop chooses its batch size; a 500-row UI page does not cap that response. Split one admitted batch into public pages of at most 500 with owned funded remainder. Native one-use cursors bind Root generation, exact directory and strict local-child continuation in the order below; reject non-progress/repeat/empty continuation with remaining entries. No caller raw marker or eager recursive collection.

The NameNode orders children and applies `startAfter` by Java **signed**-byte lexicographic order: [`INode.compareTo`](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/INode.java) calls `DFSUtilClient.compareBytes`, which uses `SignedBytes.lexicographicalComparator()` (vendored Hadoop 3.5.0 [`DFSUtilClient.java`](../spikes/hdfs-dn-coexistence/integration/upstream/hadoop/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/DFSUtilClient.java), lines 334–341). Each byte compares as a signed `i8`, so bytes 0x80–0xFF, such as UTF-8 lead bytes of CJK names, sort before ASCII; a proper prefix sorts first. In-batch order, progress past the continuation marker and every merge of listed names use only this order. An unsigned `[u8]` comparison would refuse valid batches that mix such names.

Preserve existing count ceilings: 10000 inspected entries/traversal, 5000 visible/directory, 1024 cursors, 256 cached directories and 20000 entries/root. Retained byte limits may stop earlier. At most 64 NN batches under one traversal's original deadline/funding. Report incomplete/limit coverage honestly; discovery is not a complete table inventory or evidence that a file is closed/Parquet-readable. Restoration alone starts no access.

These counts are the current Explorer caps in `crates/prisena-core/src/workspace_root.rs`: 10000 inspected and 5000 visible entries per directory traversal; 1024 cursors, 256 cached directories and 20000 entries per Root. The storage browser's versioned BrowserPolicy may replace them for HDFS only after [decision gate D8](research/storage-browser-execution-plan-20261029.md#2-决策门) yields measured values and the HDFS owner accepts a revision of this guide that names them. Until then they remain in force. D8 was decided on 2026-10-29: BrowserPolicy values come from prototype measurement, and HDFS values stay on this contract. ADR-0245 D-H4 keeps these per-directory values for HDFS v1.

### Storage browser discovery — pending

These requirements of the [storage browser design](research/storage-browser-complete-design-20261029.md) govern the HDFS Namespace Driver and browsing enablement (WP-H1 and WP-H2 of the [execution plan](research/storage-browser-execution-plan-20261029.md#4-工作包卡片)). They narrow how browsing uses this contract and add no RPC, credential, protection or ceiling; the Host-only basic `getFileInfo` below is admitted by ADR-0245 D-H3. WP-H1 and HD-5 implement the Driver and its unconnected production Runtime;
HDFS application browsing remains disabled until HD-6 and native acceptance.

Child enumeration, recognition and probes use only `getListing(needLocation=false)`. The browser never calls `getLocatedFileInfo` and never obtains, caches or forwards block locations, DN addresses or block tokens. Before a listing, the merged `prisena-hdfs-nn` leaf observes the directory's kind with basic `getFileInfo`, which returns no locations; ADR-0245 D-H3 admits that call to the Host's allow-list for this check and the Mounted Root Check only, and HD-5 implements its unconnected Host caller. Activation Observation, preparation and Reader observations remain source-contract work started by activation, Open and the Reader, never by browsing.

A browser [OperationSlice](research/storage-browser-complete-design-20261029.md#5-观察操作和协议会话分开) is one Discovery operation under the ceilings above, unchanged. Its 15 s deadline covers queueing after creation, KDC acquisition and retries. Each slice acquires its own NN service credential from the original Binding ([ADR-0224](decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md) clauses 2–3); the UI cannot extend or renew a slice. At dispatch each NN attempt's deadline is clamped to the earlier of the slice deadline and the Generation's remaining life; a batch arriving later is refused. Each acquisition also counts against the Binding's Host-level KDC budget ([HDFS Connections](HDFS_CONNECTIONS.md#kdc-budget-failover-and-host-names--decided-2026-10-31)). Cursors stay bound to their traversal's original deadline and funding, so a later slice starts a new traversal.

**One directory per slice — implemented Driver/Runtime, application entry pending
(ADR-0245 D-H4, HD-5).** In v1 a slice lists, and is charged as, one directory. Cursors never cross slices; the next slice starts a new traversal. The per-directory limits stay 10000 inspected and 5000 visible entries, which the NameNode leaf and the browser's HDFS discovery ceilings already enforce. Beyond them the Pass stops with an `Entries` limit reason (or `Requests` when its 64-batch or attempt allowance runs out) and reports a partial traversal; an `Entries` stop also marks coverage `CoverageLimited`. `KnownTruncated` stays reserved for omissions known at the end of a listing, such as server-side truncation. Range relisting stays NotQualified and the completion basis stays `ServerReported`. The mock-qualified WP-H1 Driver and the observation core already report this way. The NameNode leaf distinguishes `NotDirectory` (a directory replaced by a file), `UnresolvedPath` (a symlink, refused), invalid child names (empty, slash, control characters, `.`, `..`), depth or length over the limit and exact limit reasons (counts, frames and protobuf, connection allowance, retained quota). HD-4 implements these typed leaf reasons; HD-5 preserves them through the actor,
including the exact Browser limit axis, without inferring a cause from unrelated
traversal counters.

Browser discovery is a [sub-account](research/storage-browser-complete-design-20261029.md#11-调度缓存和明确的资源界限) of the application aggregate above, inside Host discovery's 32 MiB retained-data share. Background calibration across all Windows holds at most one NN channel and never the last free one; Activation/preparation observations and Readers take precedence. HD-5 implements this shared reservation in `hdfs_account`, including priority
for ordinary Check/preparation NN funding. The browser reserves a channel before
it creates a slice, so no slice spends its deadline queueing for one. A fresh
acquisition nonce prevents cross-Slice cursor reuse. A reservation is consumable once. Local NN close releases it and wakes waiters
before join/reap; cancellation/deadline before NN construction releases the
unused reservation before vault drain. Actual unfinished tasks and live NN
socket/FD claims remain in quarantine until retirement; timeout is no receipt.
The ignored `hdfs_hd5_owned_fixture_mixed_directory` test covers the protocol
part of B-HD7 on the HD-8 `browse` fixture; it is not native app acceptance.

Hadoop 3.5.0 builds each `getListing` batch under one NameNode FS read lock ([`FSNamesystem.getListing`](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSNamesystem.java)), so a batch is namespace-consistent within itself. The browser treats HDFS listings as `ServerReported` until an HDFS cohort qualification records that property as `Qualified(profile, scope)` ([design §7](research/storage-browser-complete-design-20261029.md#7-增删改和覆盖描述观察不伪造历史)). Only then may a batch's key interval support absence inside it, and pin re-checks re-list the covering interval from a signed-order predecessor, through a native cursor form the HDFS owner approves. Before that, a name missing from a newer listing leaves the latest server-reported window but is not reported deleted.

[`getListing`](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSDirStatAndListingOp.java) has special results. None becomes an entry with an empty name or an empty directory:

| Result | Browser meaning |
| --- | --- |
| One status with an empty name and `remainingEntries=0`: the path is now a file | The directory was replaced |
| No listing (`null`) or `FileNotFoundException` | The directory does not exist |
| `UnresolvedPathException`: a symlink in the path | Refusal; nothing is followed |
| A directory's nonzero fileId differs from the one its binding recorded | Its directory binding epoch advances; old cursors and descendant references end |
| `AccessControlException` | Permission refusal for that scope; see [recovery](HDFS_CONNECTIONS.md#recognition-activation-and-recovery--pending) |

The browser makes no per-name probe and no marker probe: the first cohort has only `.parquet`/`.pq` extension hints and explicit Open As ([ADR-0227](decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md)), and directories are never table candidates. It builds no [disk index](research/storage-browser-complete-design-20261029.md#63-完整大目录体验的目标模式有配额索引) and persists no discovery reference, cursor or listing. What Check and browsing disclose to KDC and NameNode operators is stated in [HDFS Connections](HDFS_CONNECTIONS.md#kdc-budget-failover-and-host-names--decided-2026-10-31).

## Accounting, terminal behavior and required evidence

Maintain distinct counters for requested/admitted ranges, delivered bytes, validated DN packet data (including checksum-aligned/discarded/retried portions), NN logical response/decode work, socket-stream received/sent bytes including negotiation/framing/checksums, attempts/retries and actual live/peak/retained allocations/tasks/sockets. Malformed unclassified bytes remain paid socket/buffer work even when no valid data length can be attributed. Socket counters observe stream I/O at the controlled boundary; they do not measure TCP headers, kernel retransmissions, link traffic or remote server work.

Payment precedes buffer/collection/native allocation and task/socket admission. Stop registration, wake/cancel and close sockets, join actual producers and drain queues on every terminal path; keep original funding/credential/source/library owners through it. A final-control lease is pre-funded, tracked and distinct from new payload registration; close/join it too before publication. Errors/status buffers and returned values retain their original payment until actual release. No worker-wide cache or unregistered background runtime gains authority by implementing `read_range`.

Observed witness mismatch maps to source drift; confirmed absence to source loss, preventing later Live Source Reads for that retained revision. Timeout/limit/cancellation/access/Kerberos errors fail the operation but do not alone prove permanent drift. Retained evidence stays independent of live access and vault lock. Opening latest creates a new observation/Session; no retry silently retargets an existing Session.

[The source task](https://github.com/prisena/prisena/issues/788) requires checked wire/collection/range admission, wrong-authority and late-result rejection, partial/old-attempt queue isolation, actual native/account cleanup and forced-boundary tests: append/new-block append, partial/boundary truncate+regrow, concat/rename/replacement ABA, lease/pipeline recovery, reconciliation/error/stale/newer replicas and final-fence failures. Compare authentic Parquet/row/SQL oracles with rejected and passed runs clearly labelled. Do not infer “nothing changed” from a witness match or declare all ABA corrupt. The [scoped GSS task](https://github.com/prisena/prisena/issues/804) and exact 20-only matrix remain separate prerequisites. No native application behavior, dependency, stronger consistency claim, production deployment or distribution support is accepted by this guide alone.
