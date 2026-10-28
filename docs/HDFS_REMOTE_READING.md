# Native HDFS remote reading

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
retains those boundaries.

[HDFS Connections](HDFS_CONNECTIONS.md) and [ADR-0227](decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md) own the selected non-secret configuration, native credential input, Check/recognition/activation and recovery contract. Those flows remain unimplemented and natively unaccepted. [ADR-0228](decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md) and [HDFS Reader](HDFS_READER.md) refine reading ownership, private handoff and shared aggregate funding; all Reader enforcement/native gates remain unimplemented.

## Source and validation basis

Support one ordinary, closed, regular, replicated live file through an explicit native `hdfs://` authority. Directories are Host discovery scopes. First acceptance is macOS Apple Silicon, exact Hadoop 3.5.0 and one NN. HA/federation/observer/viewfs/defaultFS, EC, encryption zones/KMS, snapshots, symlink traversal and data mutation are excluded. No full-file staging or raw DataFusion HDFS store substitutes for the checked random reader.

The guarantee is **observed-witness validation**: successful operations passed their required fresh observations; payload requests remained bound to captured blocks, original source and Job; an observed revision mismatch cannot produce success. It is not an atomic conditional read, snapshot, read lease, content digest or promise to detect every intermediate mutation. Retained source provenance must label this basis and its limitation. Stronger coherent-version assertions remain unqualified.

One bounded `getLocatedFileInfo(path, needBlockToken=true)` observation must retain raw field presence and actual type before projection. Require a nonzero File ID, regular live type, construction=false, supported replication and no EC/encryption declaration. For nonempty files require complete-last-block evidence. Empty files require explicit zero length/empty vector; Hadoop's empty last-complete=false is not an invented incomplete block, and the Parquet adapter may then reject the empty file normally.

Freeze Connection Revision, namespace/NN service association, contained path, File ID, visible length, modification time and the complete ordered content vector: block-pool ID, block ID, GS, offset and declared length. Preserve opaque block-ID bit patterns; reject missing identity, zero IDs/GS and invalid signed lengths/offsets or totals. Require exact contiguous coverage, no duplicate blocks/gaps/overlaps, checked arithmetic and coherent separate lastBlock evidence. Length/offset/mtime must fit the selected nonnegative signed64 native representation. Access time, replica locations/storage IDs and tokens do not become content identity. Freeze each Job's access vector separately; its tokens stay private and are never retained evidence.

The Host owns Explorer/check/preparation observations and KDC acquisition. Each reading Job's separate Reader role owns its initial, post-range and final NN observations using its supplied exact NN service credential; no Host metadata broker is selected. The Reader compares its initial content observation to Host-prepared source authority and, for a retained Session, that Session's original witness before any DN read. Retain that complete non-secret original witness independently of the ephemeral Reader; process exit never substitutes a new baseline. The Format Worker receives only bounded source-neutral ranges, safe provenance and correlated completion, without HDFS service credentials or block tokens. Only frozen authorized service bindings may be used; changed preparation or missing service fails rather than enlarging the set. Host preparation has a disjoint preassigned share of the same operation's counters/deadline; the private handoff preserves consumed counts and remaining ceilings without reset/refund or duplicated spending. All roles pay retained copies and aliases under their local controllers and one shared application aggregate. This required transport/controller is not implemented by the current wire.

Fresh Jobs compare new content observations to the retained witness before reads; equal content permits fresh authorized locations/tokens and a new exact service set, with a new fixed Generation. Within a Job there is no location/token refresh or cross-Job socket/data cache. Every range uses captured tuples, exact checked coverage and CRC32/CRC32C plus authenticated GSS. Buffer it privately until a fresh complete post-range NN fence passes; deliver nothing on failure. Delivered ranges remain provisional until final operation success.

After plan/payload quiescence, execute pre-reserved final NN validation in the Reader, close/join its actual control work, compare the original witness and retire native owners. The Host must observe actual Reader exit/reap, clean delivery copies and revalidate authority before issuing the correlated final receipt that permits Format Worker publication. Distinguish payload quiescence, final control quiescence, last-value release and account-zero. Final validation cannot dispatch new payload or reacquire credentials. No timer, dropped future, Arc count or wrapper handle count proves actual stop. On failure never publish a successful partial Session/row result or substitute a latest witness.

## Paths and endpoint authority

The native Host constructs an absolute path from a validated Mount root plus retained relative components, comparing containment by components. Ceiling 4096 UTF-8 bytes, depth 128 and 255 bytes/component. Reject NUL/control characters, dot/dotdot, repeated slashes, unqualified/foreign authorities, viewfs/defaultFS, `.snapshot` and reserved namespace components. Treat the typed path literally; no double URI decoding or symlink-target interpretation. Source paths are not translated. First-cohort getLocatedFileInfo/getListing throws UnresolvedPath on symlink traversal; preserve the exception as refusal. Listed child symlinks remain typed unsupported entries rather than ordinary files.

One explicit NN endpoint and principal are immutable Connection access configuration. NN-returned DN locations must match a configured finite endpoint/service allowlist; no arbitrary address or `_HOST`/implicit reverse-DNS principal derivation. Host-only bounded resolution freezes concrete endpoint/service bindings for a Generation, with no Reader ambient DNS/canonicalization. Each Job may use at most 64 unique DN bindings plus its NN. Endpoint tuples are at most1024 bytes, host spelling 255 bytes and exact canonical principal 1024 bytes. Returned UUID/storage/location metadata is bounded and validated, not automatically trusted authority. Binding, Job, source, epoch/readiness and Generation checks remain independent of peer authentication.

Logical endpoint checks do not claim an OS firewall. Current `Confinement.network` grants broad remote-IP access and mDNS for remote plugins. The proof helper's NN/DN-only profile did not test the real application profile. ADR-0228 now selects a Host-supervised single-Job Reader role of the same binary, with non-secret bootstrap, numeric NN/DN-only confinement and post-confinement Hello before private secret delivery. The existing Format Worker/S3 profile stays unchanged and gets no HDFS credentials. Actual no-KDC/default-file/DNS denial is required only of the credential-holding Reader and remains unqualified; delivered bytes are not egress-confined by this choice. [Reader qualification](https://github.com/prisena/prisena/issues/813) and [integration handoff](https://github.com/prisena/prisena/issues/760) remain open. No Host body broker is selected.

The source kernel permits only read-only `getLocatedFileInfo` and `getListing` application RPCs to that fixed NN; their explicit SASL/RPC framing is separately checked. No writer/lease-renewal/delegation-token, hidden server-default/data-encryption-key, HA/observer/failover, redirect or alternate-namespace RPC path is admitted. Host KDC exchange has its separate bounded acquisition authority. Validate response call IDs, method/status coherence and all byte/string/correlation fields before use.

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

Request `needLocation=false`; server batch maximum 4096 statuses, subject to the same 8 MiB frame/16 MiB decoded limits. Hadoop chooses its batch size; a 500-row UI page does not cap that response. Split one admitted batch into public pages of at most 500 with owned funded remainder. Native one-use cursors bind Root generation, exact directory and strict lexicographic local-child continuation; reject non-progress/repeat/empty continuation with remaining entries. No caller raw marker or eager recursive collection.

Preserve existing count ceilings: 10000 inspected entries/traversal, 5000 visible/directory, 1024 cursors, 256 cached directories and 20000 entries/root. Retained byte limits may stop earlier. At most 64 NN batches under one traversal's original deadline/funding. Report incomplete/limit coverage honestly; discovery is not a complete table inventory or evidence that a file is closed/Parquet-readable. Restoration alone starts no access.

## Accounting, terminal behavior and required evidence

Maintain distinct counters for requested/admitted ranges, delivered bytes, validated DN packet data (including checksum-aligned/discarded/retried portions), NN logical response/decode work, socket-stream received/sent bytes including negotiation/framing/checksums, attempts/retries and actual live/peak/retained allocations/tasks/sockets. Malformed unclassified bytes remain paid socket/buffer work even when no valid data length can be attributed. Socket counters observe stream I/O at the controlled boundary; they do not measure TCP headers, kernel retransmissions, link traffic or remote server work.

Payment precedes buffer/collection/native allocation and task/socket admission. Stop registration, wake/cancel and close sockets, join actual producers and drain queues on every terminal path; keep original funding/credential/source/library owners through it. A final-control lease is pre-funded, tracked and distinct from new payload registration; close/join it too before publication. Errors/status buffers and returned values retain their original payment until actual release. No worker-wide cache or unregistered background runtime gains authority by implementing `read_range`.

Observed witness mismatch maps to source drift; confirmed absence to source loss, preventing later Live Source Reads for that retained revision. Timeout/limit/cancellation/access/Kerberos errors fail the operation but do not alone prove permanent drift. Retained evidence stays independent of live access and vault lock. Opening latest creates a new observation/Session; no retry silently retargets an existing Session.

[The source task](https://github.com/prisena/prisena/issues/788) requires checked wire/collection/range admission, wrong-authority and late-result rejection, partial/old-attempt queue isolation, actual native/account cleanup and forced-boundary tests: append/new-block append, partial/boundary truncate+regrow, concat/rename/replacement ABA, lease/pipeline recovery, reconciliation/error/stale/newer replicas and final-fence failures. Compare authentic Parquet/row/SQL oracles with rejected and passed runs clearly labelled. Do not infer “nothing changed” from a witness match or declare all ABA corrupt. The [scoped GSS task](https://github.com/prisena/prisena/issues/804) and exact 20-only matrix remain separate prerequisites. No native application behavior, dependency, stronger consistency claim, production deployment or distribution support is accepted by this guide alone.
