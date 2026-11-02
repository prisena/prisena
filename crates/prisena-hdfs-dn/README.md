# HDFS DataNode segment transport (HD-11)

This native leaf owns one fresh numeric GSS-listener connection and one
DataTransferProtocol READ_BLOCK. It reuses `prisena_hdfs_nn::sasl`, the exact
RFC 4752 state machine used by the NN. It grants no application entry, Reader
role activation, source authority, resolver, credential acquisition, token
refresh, retry, connection cache or cross-process funding adapter. `prisena-core`
does not depend on it (ADR-0245 decision 17).

`read_segment` accepts an immutable configured DN mapping, a Host-frozen numeric
GSS tuple, a checked service credential, a captured block/token/range, original
`Control` and `Funding`, and a disjoint `SegmentAllowance` with the original
deadline. Numeric address and port, exact client/SPN, nonnegative range/length
and token shape are checked before connection admission. Host-resolved names
still require the caller's original numeric association and authority check.
There is no DNS here. The stock advertised tuple is never used for connecting.

The handshake sends the Hadoop SASL transfer magic and bounded delimited
DataTransferEncryptor messages. AP-REP, the integrity-only RFC 4752 offer,
auth-conf selection and empty outer SUCCESS all precede READ_BLOCK. The actual
message-protection key is enctype 20 and 32 bytes: the acceptor subkey when
present, otherwise the initiator subkey. Per-message flags must match that
choice and direction, and sequence numbers are strict. NN behavior is unchanged;
its mechanism and selected-provider sealed overhead are public as `sasl`.

The request contains the full pool/opaque block ID/generation/declared length
and original READ token, with checksums requested. BlockOpResponse is preflighted
before packets. Hadoop's response and packets do **not** echo a block ID: local
construction preserves the captured request identity and the server must verify
the token's original block association. The client cannot infer that association
from an opaque identifier. The in-memory wrong-ID case models that server check
and confirms ERROR_ACCESS_TOKEN terminates the attempt without a second request,
fresh token, new endpoint or mechanism. Neither CRC nor GSS replaces Reader
initial/post-range/final NN witness checks.

Packets require exact offsets, increasing sequence numbers, fixed signed-field
shapes, checksum-aligned coverage and an empty final packet. CRC32 and CRC32C
use compile-time reflected lookup tables, independently checked against standard
`123456789` oracles. Every chunk is verified, including discarded alignment
bytes. Only exact requested bytes are copied into the private output. CHECKSUM_OK
(`ClientReadStatus`), write-half closure, actual peer EOF and a final authority
check all precede returning it. Trailing plaintext or wire bytes, premature EOF
and every refusal discard the output and end the attempt. Drop closes the real
stream and GSS owners; no task or producer is detached.

## Bounds and original payment

All policy values in this leaf are D8:
**已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正**.
Protocol constants (magic/version/opcode, checksum width and crypto overhead)
are wire/cohort facts, not policy values.

| Surface | Bound |
| --- | --- |
| Segment requested bytes | 8 MiB, clipped to one captured block |
| Native field shapes | Match the file-observation leaf: nonempty pool at most 4096 UTF-8 bytes without controls; nonzero opaque 64-bit block ID/generation; block length 1..i64::MAX, checked nonnegative contained range; token identifier 1..4096 B, password exactly 32 B, kind exactly `HDFS_BLOCK_TOKEN`, service 0..1024 UTF-8 bytes without controls |
| Packet header | 256 B, checked before reading the header |
| Checksum + packet data | 256 KiB, checked before body allocation |
| Queued packets | At most 2 per segment; implementation materializes one and has no prefetch or packet queue |
| Checksum | CRC32 / CRC32C, 4 B, stride 512–65536 inclusive |
| Decoded segment data share | At most 8,519,678 B, derived from 8 MiB + 2 × (65536 − 1); each admission reserves length + alignment upper bound, clipped to block length |
| Stream share | Caller-assigned, at most the existing Query operation's 3 GiB; received + sent, including handshake, checksums and framing |
| SASL/control protobuf envelope | 128 KiB (same envelope ceiling as NN); strict fixed-schema, allocation-free, nonrecursive field preflight |
| Actual shared GSS records | Existing `sasl` limits: 64 KiB control token; 16 KiB plaintext and 16 KiB + 72 B advertised protected receive token |
| Received protected records | At most 8192 per segment, checked before the next record read/allocation; D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正 |
| Decoded protected record quote | 64 KiB `DecodedRecord` through actual Pending/plaintext release, aligned with NN; raw token and seal/control scratch have separate payments. This quote alone is not complete provider allocation qualification |
| Socket/context/scratch quotes | Existing NN socket quote (2 MiB platform + 16 KiB Rust owner), 2 MiB context, 1 MiB crypto workspace; DN request/control workspace 256 KiB |
| Socket backing | Request 64 KiB each receive/send; refuse reported backing above 1 MiB each, as NN |
| Deadlines | Original deadline, additionally clamped to 15 s per segment and 5 s for connect; the segment clamp is taken from the source guide's 15 s aggregate retry window. The caller supplies the original 30 s complete random-range deadline and remaining shared retry deadline through `limits.deadline`; the leaf never starts/resets that window or extends it by progress |

`reserve_connection` prepays the resource and disjoint original stream/data
share before socket construction. `reserve` prepays each live context, scratch,
raw/decoded record, packet and output owner before allocation. These requested
ownership quotes are not allocator usable-size, native Job account-zero, kernel
or RSS claims; generic permit internals, allocator/runtime overhead and original
configuration/credential/token owners remain caller-funded. HD-12/HD-13 must
qualify the actual Reader/original-account adapter and aggregate enforcement.

`record` synchronously commits segment and decoded-data admissions, actual stream
reads/writes, packet data received, validated packet data/checksums and final
delivered bytes to an account that outlives the future. Partial packet data copied
from authenticated records is counted before the next await; malformed or
unclassified bytes remain paid stream work. Failed CRC work does not become
validated packet data. Spending is never refunded when live permits retire.
Returned `SegmentData` exposes only borrowed bytes and safe proof metadata; its
original payment survives through actual byte release, with no unpaid Vec or
clone escape. This transport success is still provisional to Reader fences.
The proof's AuthConf flag is read from the live mechanism phase. Its ACK flag
comes from a completed protected CHECKSUM_OK write, and its EOF flag from an
actual zero-byte read. Progress retains those two completion counters even on
later refusal; tests independently compare them to the peer's observations.
Every failure ends this attempt. Only Connect/Io/Eof are candidates for an
externally qualified same-source replica attempt; all other classes, including
Protocol/Protection/AccessToken/Remote and limits, stop the original read.
Opaque bounded error text is skipped after status classification, never copied
into errors, so malformed explanatory text cannot reclassify a token refusal.

## Checks and evidence

T-N5 / B-HD32 unit tests use fictitious keys and a memory-only protocol peer.
They check positive controls (both CRCs, both subkey choices, partial IO and
fragmented records, WouldBlock/Interrupted), malformed SASL/packets, block/token
mismatch, typed refusal/Terminal/no delivery and live-owner baseline. Exact
request/ACK counts identify the refusal phase; the FnOnce connection factory
and absence of a replacement path structurally admit one stream, rather than
being evidence from a real reconnect experiment. SASL cases also assert the
mechanism's specific first failure; wrong-subkey-flag tokens pass independent
MAC verification under the correct key before testing the flag check.
Every checkpoint and allocation admission is tested, along with dropped waiting
futures. DN tests program Ok-valued wall-clock rollback/expiry and use paused
Tokio time for admission/deadline and the silent-peer timeout branch.
Captured raw client bytes are searched for fictitious token identifier/password,
session/acceptor keys and the actual fictitious initiator subkey. The peer also
confirms the token in the decoded sealed READ_BLOCK. Ticket ciphertext in the
AP-REQ is expected protocol data and is excluded from this plaintext-key search.
Actual ReadProof/Progress/Limits/SegmentAllowance Debug output and field-bearing
NN errors are searched for raw, Debug-byte and hex forms of the same secrets.
Formatting fixed error enums checks only those surfaces; it is not independent
evidence of secret exclusion from all diagnostics. This leaf emits no logs.
The NN's complete T-N1 suite still tests the shared mechanism. These are design evidence, not native
socket/confinement or real Reader/Job ledger evidence. The optional `test-support`
feature exports the fictitious `Peer` for later HD-12 tests; it is off by default.

```sh
CARGO_TARGET_DIR=./target cargo test -p prisena-hdfs-dn --locked
CARGO_TARGET_DIR=./target cargo test -p prisena-hdfs-nn --locked
CARGO_TARGET_DIR=./target cargo test -p prisena-hdfs-dn -p prisena-hdfs-nn --locked --features test-support
CARGO_TARGET_DIR=./target cargo clippy -p prisena-hdfs-dn -p prisena-hdfs-nn --all-targets --locked -- -D warnings
cargo fmt --all -- --check
bun run format-host:check
```

## B-HD31: coordinator-only fixture run

The ignored test is compiled by ordinary tests but has **not** been run in the
agent sandbox. It uses HD-8's owned `read` profile, acquires only alice's fixture
NN/DN service credentials through the existing checked auth adapter, performs
one test-only bounded getLocatedFileInfo, then reads a 1025-byte range beginning
257 bytes before the first block boundary. Both segment results must match the
tracked Parquet oracle byte for byte, report verified CRCs, auth-conf, ACK and
EOF. DN connects use only `127.0.0.1:19868`; the advertised `19866` is checked
as metadata and never connected. This is protocol-library proof only; C2,
confinement, final fences, operator deployment/restart/rolling upgrade (#826)
and application/native acceptance remain separate (D-H1/D-H14).

The NN RPC transport in this test is explicitly scaffolding. At this source,
`prisena-hdfs-nn::NnClient` exposes Check and directory getFileInfo/getListing;
it has no public getLocatedFileInfo transport, and its generic RPC call is private.
The test reuses the public checked RFC 4752 mechanism and the real bounded
file-observation decoder, but cannot reuse the NN socket owner for this RPC.
Do not expose unrestricted RPC or add Reader file authority just for the test.
Replace `FixtureNn` with the admitted NN API when HD-10 supplies it. B-HD31
proves the DN leaf with that scaffolding, not NN/application activation. Preserve
the coordinator's KDC shutdown handling: ENOTCONN after a complete reply does
not turn that successful exchange into failure. Coordinator reruns should retain
only nonsecret packet/received-record counts to calibrate the D8 record cap.

From the repository root, outside the sandbox, with the cached HD-8 image:

```sh
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py up --profile read
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py verify
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py observe mark hd11-before
CARGO_TARGET_DIR=./target cargo test -p prisena-hdfs-dn --locked transport::tests::acceptance_fixture::b_hd31_read_fixture_cross_block_range -- --ignored --exact
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py observe diff hd11-before
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py down
```

Always run `down`, including after a failed check. The test reads the private
alice keytab from the fixture's default state; for a custom state set
`PRISENA_HDFS_FIXTURE_STATE` locally to the same state used for HD-8. Do not
include its path, keytab, tokens or private object identities in evidence.
Keep only source/artifact/command outcomes, counters and sanitized observations.

HD-12's only production leaf change is the `DataNodeBinding.config` borrowed
service view, shared by valid Host metadata and the separate KDC-free Reader
configuration. The Reader owns retries/fences and never supplies a Host KDC
configuration. `HD12.source.json` inventories every current source file against
its exact merged pre-HD-12 base, with the additive
`hd12-reader-service-config.patch`; it does not relabel earlier test evidence.
