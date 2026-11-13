# Native bootstrap and reserved-stream source candidate

Application build selection: [ADR-0264](../../docs/decisions/0264-select-inventoried-native-transport-sources.md)
selects this exact maintained source through the root Cargo patch. This is build
integration only; actual original-funded caller/outer ownership, positive
Source/Some profiles and paired native Reader qualification remain closed gates.

The complete published h2 0.4.15 archive, all 67 original files/modes, manifests,
lock and license are preserved. Archive SHA-256 is
`6cb093c84e8bd9b188d4c4a8cb6579fc016968d14c99882163cd3ff402a4f155`;
upstream commit is `21211d065f8acd96827414020b5f53b63653f406`.
`upstream/` contains the immutable archive and full original inventory.
`native-bootstrap.patch` records the exact maintained source delta, including
MSRV-preserving mechanical strict fixes. `verify-source.py` checks original
bytes/modes, exact patch, all maintained hashes and unexpected files offline.
The original published Rust 1.63 floor is retained; the independent source-test
helper uses the selected toolchain and a Rust 1.63 Clippy configuration.

The lazy fixed `BootstrapWake` uses the existing Streams.Actions, connection
task, Codec and FramedWrite. Normal partial frames finish before its exact
17-byte PING (`PRMPWAKE`). Partial/Pending/zero-write handling preserves the
original owner. Its consuming destruction runs outside the Streams mutex.
No new HTTP request, stream, queue, task, FD or lane is made by the wake.
PONG, flush and local completion create no Ready, delivery or retirement fact.

`reserve_native_current_stream` burns a real next client stream ID through the
same h2 sender. It creates no request, stream-store entry or HEADERS. The
non-cloneable token is matched to its private actual issuing-connection Arc and
consumed once by `send_request_reserved`; equal stream numbers or application
epochs cannot substitute for that origin. The epoch comes from the actual
caller's independently authenticated connection owner; this library does not
authenticate an application epoch from an integer, cast or peer echo.

A reserved ID must not be overtaken by a higher stream's HEADERS. Before actual
consumption, the application serializes reserve/Prepare/Ready/native enqueue on
its real existing dispatch path. Cancellation burns the unused ID and wakes
this same connection task. Once native HEADERS are queued, new stream admission
waits until the real writer finishes their complete HEADERS/CONTINUATION bytes
and downstream flush. Existing-stream body/response work is separate.
`NativeCurrentHeadersDispatched::wait` observes that actual write boundary; it
does not wait for server computation or response headers. The caller releases
its dispatch guard at this boundary, preserving logical callback concurrency.

Actual controller Box and private State Arc destruction precede the original
controller owner's consuming `destroy`. A retained witness/marker keeps that
controller alive. Unknown destruction cannot manufacture physical retirement.
These exact controller layouts and the unsafe owner contract create no funding,
Source, peer Ready or full-scope qualification. Complete queue/task/stream-store,
HPACK, HTTP/prost/Tonic, error, buffer and alias payment/physical lifetimes still
need their actual selected-source hooks. Host fees have no Worker-reap shortcut.
Open's fixed 136-byte bootstrap does not gain a shared-stream payer proof from
current v2's separate reserved-stream identity. Source/Some/native gates remain
closed until the genuine caller, full source cohort and native workflow pass.

Root's 2026-11-06 component evidence is separate from those open gates:

- `reader-h2-r10-exact-source-gates-20261106-1.log`: fresh unique primary source
  control, three private writer tests, strict checks and both compiled actual
  behavioral mutants pass. The runner records exact source/dep-info/binary SHA;
  a shared-target outside-package library previously returned a different
  `fresh:true` artifact, which is explicitly refused as compilation evidence.
- `reader262-genuine-stream-r4-20261106-1.log`: three public API tests pass,
  including an actual partial HEADERS write with Pending witness, completion
  before delayed server response, and another connection's token refusal even
  when epoch and stream number match.
- `reader262-genuine-stream-r4-20261106-2.log`: the paired forwarding source's
  strict checks pass. No application payer or native result is implied.

The independent public and source-test locks preserve exact application
version/source selections, including the selected inventoried bytes, http,
tokio 1.53.1 and tokio-util 0.7.19 sources. Source tests retain only the two
explicitly allowed upstream test-only packages, env_logger 0.10.2 and quickcheck
1.1.0. The source-gate copies carry those same complete dependency inventories.
The 2026-11-09 test-cohort alignment changes only the two existing Tokio package
source/checksum tuples from registry to the already selected inventoried paths;
all other name/version/source/checksum tuples and application locks remain
unchanged. The normal application cohort is checked independently; original
upstream locks remain unchanged. Never resolve a fresh latest lock to replace
these seeds.

Coordinator-only commands (serial target, jobs 2, incremental 0, disk floor):

```sh
python3 third_party/h2/verify-source.py
cargo +1.98.1 test --manifest-path third_party/h2/checks/Cargo.toml --offline --locked -- --test-threads=1
cargo +1.98.1 clippy --manifest-path third_party/h2/checks/Cargo.toml --all-targets --offline --locked -- -D warnings
python3 third_party/h2/checks/run-source-gates.py --target-dir <serial-target> --work-root <persistent-provenance-directory>
```

Only Root owns application dependency selection, build identity and acceptance.
The independent checks establish their named component behavior, not full ordinary
upstream compatibility, original payment, complete native memory/RSS bounds,
source authority, application feature/artifact admission or release promotion.


## Flow control on native connections

The native frame reader holds the fixed four-byte HTTP/2 WINDOW_UPDATE increment
in its connection storage across partial reads. The fixed IPC quote includes
these bytes. h2's frame validation and stream flow control still process the
decoded increment. Message bodies, header blocks and native PINGs continue to
use their selected sources.


## Native private header policy candidate (ADR-0265)

The staged native HeaderMap loader obtains its actual same-stream ScopeRef from
the real FramedRead caller. It reserves private map backing before construction;
all normal names, values, pseudo byte strings and long Methods use the exact
HTTP/Bytes paid constructors with explicit IPC subshares. Native Huffman decode
uses a new paid bounded scratch, never the ordinary persistent decoder buffer.
Uppercase HTTP/2 names refuse before their native name constructor.

Native incremental-indexing literals refuse before field allocation or table
insertion. Existing ordinary indexed entries are borrowed only to make new paid
current copies; native aliases never enter the persistent ordinary table. The
selected native encoder emits literal-never-index raw name/value strings, while
the ordinary encoder and dynamic-table ownership remain unchanged. Required
queued size updates still run; they allocate no new table and retire only old
ordinary entries. The complete new HPACK byte backing is paid as explicit IPC
before construction. Continuations retain that same backing and source lease.

Headers/PushPromise expose load_native/load_hpack_native, physical_scope,
try_attach_native_scope and try_encode_native. Continuation has the matching
physical_scope and checked encoder. These source seams do not prove their actual
caller chooses them; Runtime's genuine raw-nine-byte registry binding and checked
FramedWrite dispatch are separate coordinated patches. HeaderScope alone is not
the genuine raw-body producer witness. Queues, stream storage, containing
Request/Response/Box/Arc and Tonic/Hyper/Prost outer controls remain separate
original-paid obligations. No profile/Some/Source or native acceptance opens.

The private unit regressions cover before-field incremental-index refusal,
ordinary indexed-entry paid copies, uppercase and scratch refusal, native
never-index wire form, ordinary compression coexistence and no retained native
encoder alias. Root must compile and run them plus real caller/artifact mutation
and native gates. This stage has not been compiled by the child agent.


## Fixed-header native read and raw-message candidate (uncompiled)

An explicit existing-registry hook enables same-IO/same-task fixed nine-byte
HTTP/2 header reads before native payload BytesMut allocation or payload IO.
Actual connection/stream lookup selects the same original scope before HPACK,
HeaderMap, fields, strings or request construction. Ordinary builders keep the
original framing path. Full frame and continuation byte backing capacities use
explicit IPC subshares and actual paid growth overlaps. Partial frames preserve
the same scope; continuation scope mismatch refuses before copy/HPACK.

Typed actual binding passes from h2 Headers to its real Stream/RecvStream,
Hyper Incoming, Tonic Body before erasure, and Streaming's exact contiguous
DecodeBuf before Prost-owned fields. The original raw bytes/extent are observed,
never a re-encoding of a decoded message. Missing raw observer hard-refuses;
native compression and streaming RPC decoding are refused before their decoder
work. No HTTP Extensions map or new carrier Arc/queue/task/connection is added.
Tonic explicitly configured native servers use direct Hyper HTTP/2 in the same
accept loop/service/connection task; ordinary auto-server behavior is unchanged.

Native writer dispatch prepays/adopts its exact actual output BytesMut capacity
and growth before checked native HEADERS/CONTINUATION encoding. Refusal propagates
as a static existing rejection/io kind and cannot complete the HEADERS witness.
Host's independent ADR-0265 source path emits literal never-index native fields;
ordinary HPACK tables retain their previous semantics.

This is uncompiled source groundwork, not full codec, provider, Source/Some or
native acceptance. Worker matching lookup still hard-refuses while the canonical
source bridge/full constructor/failure/outer-owner family installation is absent.
Earlier Tonic Body/decoder Box/status/Prost-owned field allocations, h2 stream
stores and all failure/alias/backing retirement need their original payments and
source/caller/cohort/mutation/native gates. No positive native profile is opened.


The actual writer independently checks expected scope from its real reservation
WriteWatch (client) or genuine same-stream original registry (server) against
header payment metadata before choosing ordinary/native HPACK. A missing/swapped
Header scope cannot supply ordinary fallback. Continuations compare a separately
retained expected scope in the actual Encoder before encoding. Component tokens
without a physical scope remain unqualified minimum fixtures; application native
callers must independently require the original physical scope before reserve.
Known native Runtime registry writes remain unavailable until source installation.


After an actual fully written native output buffer (all continuations included),
the source replaces it with allocation-free empty ordinary state and physically
frees the exact native backing before its associated byte fee. A later ordinary
write can allocate ordinary storage; a later native write prepays anew. This
preserves ordinary growth compatibility without ordinary reserve on a funded
BytesMut, synthetic flush cleanup or a persistent debt refund. Stream/current
and all other original backing retirement remain independent.


Native client source conversion now chooses Pseudo::request_native BEFORE the
ordinary URI/long-method constructors; input HeaderMap must already validate
against the genuine reservation scope. Native server responses choose their
same read-binding scope before conversion and reject unpaid fields. Ordinary
paths are unchanged. Actual native backing provenance prevents either native
input or a native-backed old table entry laundering through ordinary HPACK.
These fixes still do not qualify containing Request/Stream/queue/task/control
owners or a positive Source profile; all original caller/retirement gates remain.


## Refused initial HEADERS queue rollback (2026-11-09)

A native initial HEADERS Frame Cell or pointer-array funding refusal can occur
AFTER the new stream joins `pending_open`, before any public stream reference
exists. The unchanged caller then unlinks/removes that stream. The send error
path now rolls back only the tail membership added by that same locked call;
earlier pending streams, stream counts and all funding refusals are preserved.
The success-path queue ordering and wake behavior are unchanged.

The source-private `actual_new_headers_source_refusal` regressions exercise real
`Send::send_headers`, the real caller's unlink/remove, then EOF/drop queue cleanup.
They cover an empty queue, earlier pending HEADERS, initial pointer-array refusal
and growth refusal with four earlier Opens. Both Frame Cell cases reproduced a
dangling Store key before the fix. These isolated source checks do not qualify an
application original, Source profile, full Reader or native acceptance.

Run these explicitly as well as the independent public checks and existing
source-gate positive/mutant cases (whose filter targets bootstrap tests):

```sh
cargo +1.98.1 test --manifest-path third_party/h2/checks/source-tests/Cargo.toml --offline --locked actual_new_headers_source_refusal -- --test-threads=1
```
