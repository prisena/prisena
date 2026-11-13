# Existing-dispatch native bootstrap and reservation source candidate

Application build selection: [ADR-0264](../../docs/decisions/0264-select-inventoried-native-transport-sources.md)
selects this exact maintained source through the root Cargo patch. This is build
integration only; actual original-funded caller/outer ownership, positive
Source/Some profiles and paired native Reader qualification remain closed gates.

The complete published tonic-0.14.6 archive, all 68 original files/modes,
manifests, lock and licenses are preserved. Archive SHA-256 is
`ac2a5518c70fa84342385732db33fb3f44bc4cc748936eb5833d2df34d6445ef`. `upstream/` stores the immutable archive and complete inventory;
`native-bootstrap.patch` is the exact maintained 5-source delta. Verification
checks those original bytes/modes, the exact patch and maintained hashes offline.

The fixed original-prepaid wake traverses the existing service/dispatch FIFO,
actual h2 connection task and same ordered writer. It emits no HTTP request or
stream and introduces no extra task, FD, lane or work queue. Ordinary HTTP request,
unsent recovery and retry ownership remain explicit. Local queue completion,
PING/PONG and flush create no peer Ready or retirement receipt.

Native current reserve commands synchronously enter that same real FIFO at
Service::call; returned futures do not postpone enqueue. The actual h2 sender
reserves its real odd client ID without emitting HEADERS. A non-cloneable token
binds the exact private actual connection origin, not merely an equal epoch or
stream number. Application epoch is supplied by the genuine authenticated caller;
the library does not fabricate it from worker epoch, a constant or a peer echo.
The affine reserved service consumes the token once and has no ordinary fallback.
The real writer witness completes only after the matching complete HEADERS and
CONTINUATION bytes and downstream flush. It does not wait for server response
headers; callback/body/response work can proceed independently afterward.

Correct native caller ordering is still mandatory: serialize actual queued
ordinary enqueue, reserve, correlated Prepare/Ready and reserved native enqueue.
Before consumption, cancellation burns the ID; queued native HEADERS hold new
stream admission until their actual write boundary. Dropping a timeout future
alone is no proof that an older dispatch queue drained. A fixed bootstrap wake
and local writer witness do not establish any remote scope or physical fee fact.

This source has compiled component evidence; it is not an uncompiled-only draft.
Root's `reader-forward-composite-r5-20261106` tests/strict establish the existing
wake path and preserved ordinary request behavior. The actual genuine API pair is
verified by `reader262-genuine-stream-r2-20261106-1.log` (two tests, including
reserved affine service and writer completion before delayed server response) and
`reader262-genuine-stream-r4-20261106-2.log` (paired strict). Its independent lock
has 83 exact application registry selections and no extra registry cohort.
These are named source/component results, not an application original payer,
Source/Some admission, full-scope physical proof or native acceptance.

All real request/future/queue/controller/Box/read/write allocations require prior
SAME-original payment and actual outer-shell destruction before credit. The
inner controller owner proves only its own actual controller/Box lifetime.
HTTP/prost/Tonic buffers, HeaderMap/status/errors/chunks, task/queue backings and
all aliases require their own selected-source funding/destruction hooks. Merely
placing a scope reference in an inner Drop cannot prove outer Box/Arc freedom.
Host fees never retire through Worker reap. FullScope, codec and Source/Some
remain closed until those actual source/caller/build/native gates pass.

The root coordinator owns all Cargo application pins, manifests/lock, source
identity and build identity. The composite independent harness uses the selected
h2, Hyper and Tonic sources over bounded partial-I/O DuplexStream; normalization
must preserve the exact application cohort rather than choosing newer cached
versions. Source inventories, behavior mutants, ordinary compatibility, full
feature/artifact/caller and native workflows remain separate acceptance gates.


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


## Original encoded native sender candidate

Grpc<NativeReservedChannel>::new_native independently compares the exact affine
reservation's SAME ScopeRef before any request header/body constructor. Its
server_streaming_native_encoded method sends the existing original-owned raw
protobuf slice with one new complete original-paid five-byte gRPC prefix/payload
backing, preserving the same RPC and wire bytes without re-encoding protobuf or
JSON. A source-owned inline Body::NativeUnary holds that paid immutable alias;
no generic EncodeBody/BoxBody/encoder future allocation is introduced. Its HTTP
size hint matches the prior streaming path, avoiding new Content-Length behavior.

A paid native HeaderMap holds TE/contenttype and the exact new timeout name/value
backings. Timeout formatting uses nine stack bytes and matches existing unit/
eight-digit selection; invalid huge duration returns a copy error before any
constructor. Local binding/funding/input errors allocate no Status or message.
Body Debug never prints private protobuf bytes. Existing input/base ownership,
transport queues/futures/request/response shells and all receiver/decoder/error
owners remain separate controlled original obligations; no UI residual applies.
Persistent controllers use their genuine typed base in the already-prepared
transport, while these bytes and temporary fields remain on the real current.

The receiver path is deliberately unchanged by this sender candidate. The
before-Prost identity observer, Status/Streaming/body decoding and actual
receiver payment/retirement remain Runtime gates, never inferred from this
sender's successful return. Root must run primary/source/harness checks,
ordinary compatibility and actual caller mutations before any profile opens.
Three private sender regressions exercise exact original protobuf bytes/prefix,
paid alias retention, refusal without owned Status, and timeout compatibility.
Child did not compile or execute any helper/test. No Source/Some/native claim.

The independent checks/source-tests primary target now compiles actual
src/lib.rs with the complete selected default transport/server/channel/router/
codegen cohort and source-declared Rust1.88 floor. Package version0.14.6 keeps
the actual env-based user-agent unchanged. Only quickcheck1.1.0/macros1.2.0
are original upstream test additions; the source cohort helper rejects any
unexpected version/source/checksum. Root alone normalizes its lock and runs
private native sender/all unit/doc/strict gates. No child executed a check.
