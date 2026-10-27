# Wire kernel verification record

Date: 2026-10-27. Scope: the isolated public wire/count preflight only.
The primary agent agreed the interface before the first test: pre-allocation
logical length check, followed by immutable borrowed located-response preflight.
The selected source contract and standing implementation authorization supplied
that seam; no separate literal human choice of Rust method names is claimed.

## Actual vertical red/green sequence

1. The six-byte absent-file response failed with `Unsupported: not implemented`.
   Implementing checked delimiting, RPC header presence/correlation and bounded
   skipping made the public test pass.
2. The explicit empty-file fixture failed with `file status not implemented`.
   Status/permission/located-block-set required/type/presence traversal made it
   pass. The initial test had manually counted depth as 4; the schema has
   response=1, status=2, locations/permission=3. That erroneous expectation was
   corrected to 3; it was not an implementation failure or extra red cycle.
3. The nonempty one-block fixture failed on unsupported located-block field 2.
   Adding bounded block/DN/token traversal and packed-scalar handling made it pass.
4. A success header carrying an exception class incorrectly passed. The public
   refusal test failed; rejecting success/error metadata contradictions made
   it pass.
5. At a full eight-element array, a later empty packed chunk was incorrectly
   counted before decoding and refused. The public test failed with the
   per-block element limit; charging values separately from chunks made it pass.
   An initial empty-only probe had already passed; it is not counted as red.

The remaining adversarial/boundary tests qualify behavior already implemented;
they are not claimed as additional red cycles. One initial malformed-unknown
case accidentally used known field 1 and received the correct `Type` refusal;
its tags were corrected to unknown field 100. The first large work-limit case
was then strengthened to the exact 262144/262145 boundary. No private callback
mock or expected value recomputed through the implementation is used.

## Completed checks

- Repository Rust 1.98.1, separate disposable `CARGO_TARGET_DIR`, offline/locked
  dependency-free build. `cargo fmt --check` and strict all-target Clippy pass.
- 15 unit tests pass exclusively through the public interface. A compile-fail
  doctest proves a checked token cannot escape its original input lifetime.
- Literal absent response; source-pinned empty/nonempty fixtures; borrow pointer
  identity; exact 8 MiB logical payload; supplied length mismatch; malformed
  varints/tags/truncation/trailing payload; wrong call/status/header duplicates;
  missing critical presence, duplicate singulars and wrong known wire types;
  signed64 and 16-bit numeric overflow; UTF-8/known field lengths; unsupported
  features; known/unknown work; packed/mixed/empty chunks; 4096/4097 blocks;
  8/9 locations; 65536/65537 conservative repeated elements; exact aggregate
  4 MiB token data/+1; and exact 262144 fields/+1.
- Official `protoc 33.4` independently encodes both text-format statuses and the
  header against exact downloaded Hadoop 3.5 schemas. Resulting full logical
  frames equal the pre-existing worked golden literals. Tool identity, status/
  frame sizes and hashes are recorded. It is not the Hadoop Java encoder or
  an actual NameNode response.
- Exact schema hashes were verified from GitHub Git Data API content at the
  pinned Hadoop commit. `Security.proto`/`acl.proto` equal the reviewed native
  client's copies; the HDFS DN software-version addition and unrelated request
  header addition are recorded. No original source file was changed or adopted.

The library is `no_std`, uses no allocator/runtime dependency or unsafe code,
and has bounded fixed state. This is source/compile evidence for this parser,
not whole-client/native-allocator accounting or an exhaustive malformed-input
proof. The raw caller-owned wire buffer remains outside this module's payment.
The depth-16 guard and independently implied total location cap were not
forced beyond their limit: the known schema depth is six and earlier policy
caps may refuse first. All wire statistics describe successful parser work,
not network traffic, file identity or verified payload bytes.

No real credentials, KDC, NN, DN, production endpoint or application Worker was
used. All application, source witness, range, revision, GSS, funding, terminal
drain and native acceptance gates remain unrun here. Task 788 remains open.


## Borrowed semantic slice, 2026-10-27

The primary agent selected the recommended public seam under standing owner
implementation/configuration delegation: caller scratch quote, consumed immutable
wire token, and borrowed closed-file content/access views. This is not a new
literal human answer specifying Rust names. No allocator-backed materializer,
authority or transport seam was tested or added.

Actual vertical red/green records were captured outside the repo with the
`/private/tmp/prisena-hdfs-shape-{red,green}-N-20261027.txt` prefix:

1. Absent successful response returned not-implemented; adding only Absent made
   the public test pass.
2. The strict semantic-empty golden returned file-shape-not-implemented; adding
   explicit type/presence/flags/replication/blocksize/closed-empty checks made it
   pass, including lastComplete=false.
3. The independently worked/protoc-checked two-block golden failed at its first
   located block. Adding bounded block/access/coverage/tail/duplicate semantics
   and ordered content views made it pass. Its separate tail has different
   dummy token bytes and never becomes a third vector element.
4. Content equality was not implemented and refused equal content with different
   valid token bytes; implementing only non-secret tuple comparison made it pass.
5. The private access view returned None; adding the checked borrowed token and
   replica projection made its public pointer/value test pass.
6. A field-order permutation test exposed a real defect: a location appearing
   after the parallel arrays overwrote their stored values. The public view
   incorrectly returned no storage type. Preserving already parsed parallel
   values when inserting node identity made the same test pass.

The remaining public boundary/refusal cases qualify existing behavior, not
additional invented red cycles. The first boundary-suite compilation needed a
no_std test ToString trait import and an explicit local binding for a borrowed
access view; those were test-harness mistakes, not semantic red/green evidence.
No private implementation callback/mocks, introspected private fields or expected
semantic values recomputed through the kernel were used. Fixture mutation helpers
only construct protobuf input; expected tuples and refusal rules are literal,
source-backed examples. Slot-layout output records actual compiler layout rather
than claiming a portable allocator size.

Completed local verification:32 unit tests (15 existing wire +17 semantic),
4 compile-fail doctests (wire lifetime plus semantic wire/scratch lifetime and
absence of Debug), rustfmt and strict all-target Clippy pass offline/locked on
Rust1.98.1. The4095 main-vector+tail boundary passes and4096+tail fails the unchanged
wire-occurrence cap. Exact/short scratch and outside-order-slice sentinel checks,
empty/nonempty/coverage/identity/opaque high bits, flags/presence, token/replica/
parallel-array failures, all-field-order permutation, replica order/absent storage
and content-vs-access comparison are covered through public interfaces.

Pinned official protoc33.4 plus all five schema hashes and all six consulted
Java input hashes independently check all four worked synthetic golden frames.
No authentic Java encoder, NN reply, credentials, KDC, DN or application Worker
was used. Synthetic golden/token data is public and has no authentication claim.
Old fixture bytes and Cargo.lock/manifest remain unchanged.

The compiled macOS arm64 BlockShapeSlot is360 bytes/alignment8, order element2
bytes/alignment2. Quote output for three occurrences is1086 element bytes; the
maximum4096-occurrence caller slices total1482752 element bytes, excluding owner/
allocator metadata, padding and extra capacity. The module has no allocator,
unsafe code, runtime dependency, I/O or background work. This is source/compile
and finite unit evidence, not a dynamic all-allocation proof. The original wire
buffer, caller scratch, future decoded copies and their actual funding/lifetimes
remain the caller's unimplemented source-controller obligation.

No source/budget/native/drain/mutation/application qualification is gained.
Task788 stays open. The distinct interrupted SASL validation remains stopped
and unqualified; parser tests do not resume or substitute for it.

## Detached content-copy slice, 2026-10-27

The primary agent selected the exact public ContentCopyPlan/requirements/
copy_into and destination-only DetachedFileWitness seam under the owner's
standing implementation/configuration delegation, after the read-only design.
This is not a literal human choice of Rust names. The component remains excluded,
no_std, dependency-free and allocation-/unsafe-/I/O-free. All tests call public
kernel interfaces; shared test helpers only construct independent protobuf input.

Three actual vertical public red/green cycles were recorded in
`/private/tmp/prisena-hdfs-detached-{red,green}-{1,2,3}-20261027.txt`:

1. The accepted semantic-empty fixture failed at `content copy not implemented`.
   Empty planning/copying then preserved literal FileID42/length0/mtime1 with
   no destination elements and made that same test pass.
2. The independently worked/protoc-checked two-block fixture failed at
   `nonempty content copy not implemented`. Exact pool/slot/wrapper measurement
   and detached ordered copying made its literal two-tuple test pass. The
   separate tail never became a third block.
3. Comparing a retained copy against new valid private token/replica metadata
   failed at the not-implemented equality result. Comparing all selected content
   values, independently of addresses and access metadata, made that test pass.

The remaining boundaries qualified already implemented behavior; their first
run passed and is not reported as extra red cycles. No expectation correction,
compilation/harness mistake or implementation defect occurred in these three
cycles. No private callback mock, fake Job controller or test-only secret getter
was introduced. A parent replay overlapped the final max-vector shortage test
and source-comment formatting edits: its42+12 checks passed but its pre/post source-hash mismatch correctly
refused a frozen-source receipt. That is an orchestration race, not a test red;
the parent retains it and reruns only against subsequently frozen source.

Completed current local check:42 units (32 previous +10 copy),12 compile-fail
contracts (4 previous +8 copy), rustfmt and strict all-target Clippy all pass
with the exact locked offline Rust1.98.1 graph and dedicated disposable target
`/private/tmp/prisena-hdfs-detached-target-20261027`. Final combined check output:
`/private/tmp/prisena-hdfs-detached-check-20261027.txt`. No original fixtures,
manifests, locks, source pins or earlier verification sections were replaced.

New positive/refusal coverage includes:

- Literal empty/two-block identity and exact counted pool bytes; no tail append.
- Actual overwrite and free of the original wire Vec, semantic slot Vec and order
  Vec before first reading retained copied content; the return type carries only
  the caller destination lifetime.
- One-short slots, one-short byte arena, both empty and maximum-vector one-short
  slot refusal, with whole initialized destinations unchanged. Strict subsets of
  larger destinations and extra unused suffixes remain unchanged; destination
  reuse after the witness's last use succeeds.
- Independent stored copies compare by values, new valid token/owner/atime/
  replication/replica/storage/cache data stays outside identity. Nine admitted
  content variants cover FileID, mtime, visible length, pool, ID, GS, segmentation/
  offset/length, ordered identities and vector count. Every mismatch is followed
  by equality to the same retained original baseline; no comparison rebaselines.
- Exact UTF-8 pool bytes and high-bit opaque ID/GS.4095 main blocks plus tail copy
  successfully with the tail excluded;4096+tail still fails the unchanged wire
  occurrence cap before an admitted shape exists.
- Current actual slot40/alignment8 and inline wrapper56/alignment8, two-block
  element84/component140 bytes and max4095 fixed two-byte-pool component172046.
  These measurements include typed slot padding, not backing allocator metadata
  or caller excess capacity. Full observation/Job/app funding is external.

Independent direct rustc replay of the eight exact new doctest snippets records
intended failure codes in
`/private/tmp/prisena-hdfs-detached-compilefail-20261027/receipt.json`:
plan Debug E0277; destination slots escape E0515; arena escape E0515; pool and slot
mutation while later used E0503/E0506; block-view escape E0515; absent token/access
API E0599; witness Debug E0277. Thus missing imports or unrelated syntax errors
were not silently counted as ownership-contract verification.

The internal static `expect` is reachable only through a private plan over a
privately constructed immutable admitted shape: its exact main-vector count
selects initialized slots, valid in-status pool spans and preflight-checked UTF-8.
It is not used to handle malformed input. The quote and complete destination
capacity check finish all fallible work before copying; no partially admitted
witness escapes. Arithmetic/16 MiB guards are not forced beyond their bounds by
this narrower preflight-limited input domain; that guard coverage is unclaimed.

The unchanged four public synthetic fixtures retain their earlier independent
protoc/source oracle. The parent additionally reran all four at the same pinned
protoc/five-schema/six-Java identities; its receipt and any fresh parent cargo
replay are recorded separately in verification.json. No authentic NN response,
network, credentials/native authentication, source authority/payment/closed
controller, range fence, Reader lifecycle, native/app integration or account-zero
was tested. Complete owning access observation and source qualification stay open.
The interrupted separate SASL validation stays stopped and unqualified.
