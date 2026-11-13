# Source-neutral native-funded bytes candidate

Application build selection: [ADR-0264](../../docs/decisions/0264-select-inventoried-native-transport-sources.md)
selects this exact maintained source through the root Cargo patch. This is build
integration only; actual original-funded caller/outer ownership, positive
Source/Some profiles and paired native Reader qualification remain closed gates.

This directory preserves every file, mode, manifest and license of the published
`bytes 1.12.1` archive. Its SHA-256 is
`fc652a48c352aef3ea3aed32080501cf3ef6ed5da78602a020c991775b0aff04`, matching
the original application lock. Upstream commit is
`76c0fbb54ed4336caf9d2311658a2f4a5627c21d`. The immutable archive and its full
40-file inventory live under `upstream/`; `native-funding.patch` is the exact
maintained source delta. Original Cargo manifests, lock and LICENSE are unchanged.
`verify-source.py` verifies archive identity, all original file modes/hashes,
maintained overlays, exact patch, and unexpected files without network access.

ADR-0257 authorizes this narrow source candidate. It is not application adoption,
a production payer, Source/profile qualification, native acceptance, an RSS or
allocator-overhead guarantee. The original/current/future original reading escrow,
disjoint output IPC debit, Host-versus-Worker retirement authority and selected
Tonic/h2/Prost/caller/build cohort remain separate gates. Root selection and its source identity are recorded in ADR-0264; neither
supplies a positive source or native qualification. The selected target is Rust 1.98.1 on
macOS/Linux with native pointer atomics; portable-atomic/loom and other targets
have not been qualified for this added API.

`native_funding::ScopeRef` privately retains an already-original-prepaid
`Arc<dyn AllocationScope>`. Its unsafe constructor creates no credit; callers
must pay the actual concrete scope/Arc/control before construction and keep its
real debt independently until physical destruction. No Arc/Weak/loan extraction
exists. `is_same_scope` compares only opaque scope identity for transitions;
equal original accounts or allowance values do not merge separate escrows and
identity grants no Source/profile authority. `AllocationScope::reserve` receives
named exact Backing, Shared and Invoice
Layouts. A real production implementation must include its own exact concrete
charge Box/controllers, enforce the same original live ownership and explicit
IPC share, preserve original limits, and retain debt on panic/poison/unknown.
A fixture payer or a byte amount does not satisfy these contracts.

`Charge` is move-only and erases a consuming `AllocationOwner::destroy(Box<Self>)`.
The implementation must move its concrete owner out through a separate unboxing
function boundary, physically free that Box and other owning controllers, then
return the original loan. A `Drop` callback with the surrounding Box still live
is insufficient. The trait-object Scope Arc has its own independent physical
retirement obligation; returning its payment from the scope value's ordinary
`Drop` would precede Arc-shell destruction and is not qualified. Only genuine sole
Format Worker reap can replace physical backing proof, only for Worker owners.

The checked API uses the existing BytesMut Shared representation. Public Bytes
and BytesMut remain four pointer-sized fields. Every native backing is promoted
before publication, so clone/split/freeze aliases retain the original invoice
without a later header allocation. New backing capacity is exactly the named
requested capacity, allocated directly with that Layout and transferred into
Vec without hidden reserve growth. New Invoice and Shared constructors follow
the same reservation. Last release unboxes/frees the Shared shell, frees the
actual Vec backing, then iteratively unboxes/frees each Invoice shell before
its own Charge is retired. Each independent charge names only its own Invoice;
other invoice nodes remain fully covered by their own original charges. Heap payment-control storage is the real scope implementation's duty;
public inline handles and enclosing caller containers remain caller-owned.

- `BytesMut::try_with_native_capacity(capacity, &scope)` pays before all new
  native constructors. `try_copy_native(slice, &scope)` makes a separate prepaid
  copy; caller source qualification still determines whose values may be copied.
- `unsafe try_adopt_native(&mut self, &scope)` is only for the precise allowed,
  demonstrated preexisting non-HDFS backing before any HDFS-owned use. It verifies
  actual full Vec capacity and unique ordinary ownership. The unsafe caller
  supplies the proven non-HDFS origin; unknown/unpaid origins use a new prepaid
  copy. Shared ordinary aliases refuse before payment/allocation/mutation.
- `try_reserve_native(additional, &scope)` and
  `try_extend_from_slice_native(slice, &scope)` return actionable refusal before
  mutation. Growth allocates the entire new backing plus controls while the
  entire old backing remains paid. It never calls Vec::reserve. The supplied
  scope must already be attached to the backing.
- `try_attach_native_scope(&scope)` on already funded Bytes/BytesMut prepays a
  separate original operation's complete full-capacity backing/header and its
  own invoice. Immutable invoice nodes publish atomically; no original borrows
  another's payment. Every invoice stays until the backing is physically freed.
  Populated multi-invoice growth refuses before allocation or mutation: copying
  A's data into a B-only new allocation is not inferred safe. The selected caller
  should flush/drop the logical old data before creating fresh B-funded storage.
  This optional multi-original API does not qualify h2/Tonic stores or lanes.
- `try_into_native_vec` refuses funded raw ownership extraction and returns the
  exact original owner on Err. Unique Bytes-to-BytesMut retains Shared and all
  invoices. Shared Bytes use ordinary fallible `try_into_mut` to refuse copies.

Ordinary scope-None behavior remains the upstream path. A funded BufMut reports
only actual prepaid spare capacity; chunk_mut never allocates. In-capacity
writes remain usable after the caller checks/pays the full encoded size. Standard
infallible out-of-capacity growth, copying Clone on BytesMut, raw Vec conversion,
nonunique Bytes-to-BytesMut, and unsplit across funded backings are programmer
contract failures with checked-API guidance. The infallible raw Bytes conversion
conservatively retains its raw reference on panic rather than issue an early
refund. The selected input/caller cohort MUST use the checked APIs and validate
full required capacity before an encoder/BufMut write, so user input cannot reach
those panic paths. Slice `to_vec`, arbitrary external copies, serialization and
other ordinary allocation APIs are not checked native handoffs; this patch does
not claim to control code outside its explicit seam.

The exact pristine archive was separately checked as the primary crate with
Rust 1.98.1, `cargo clippy --lib --offline --locked -- -D warnings`. The root-owned
2026-11-06 baseline reported four preexisting diagnostics: BufMut lacked a
`# Safety` section, UninitSlice::len lacked an is_empty sibling, BytesMut::set_len
lacked a `# Safety` section, and the original empty-source `put` return was
needless. This candidate adds the two accurate Safety sections and removes that
semantically redundant return. One narrowly justified `expect` on the original
UninitSlice::len declaration preserves the upstream public API. No new funding
API receives a missing-Safety or style exemption. The separate outlined native
and fixture Box-unboxing helpers retain their justified physical-shell-boundary
expectations. Original manifests, lock, and license remain byte-for-byte intact.

Run from the repository root, with the coordinator's serial target and disk
floor. These are required commands, not recorded successful results:

```sh
python3 third_party/bytes/verify-source.py
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=<serial-target> cargo +1.98.1 test --manifest-path third_party/bytes/checks/Cargo.toml --offline --locked -- --test-threads=1
CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=<serial-target> cargo +1.98.1 clippy --manifest-path third_party/bytes/checks/Cargo.toml --all-targets --offline --locked -- -D warnings
python3 third_party/bytes/checks/run-source-gates.py --target-dir <serial-target> --upstream
python3 third_party/bytes/checks/run-source-gates.py --target-dir <serial-target> --mutations
```

The independent locked harness declares `rust-version = "1.98.1"` in its own
`checks/Cargo.toml` and selects the same MSRV through its own stable
`checks/clippy.toml`, matching the actual tested Rust toolchain. It uses no
unstable custom inner attribute or compiler feature. The published crate's
original Cargo manifests and `clippy.toml` MSRV 1.57 remain unchanged. This test
configuration neither exempts a funding API from a lint nor qualifies a different
production compiler/target cohort.

The independent locked harness uses a test-only payer and real System allocator
observations after deallocation. Each allocation has a unique monotonic generation
and its exact pointer/Layout; address equality with an older freed allocation is
never release proof. The observer captures the exact still-live generation before
calling System.dealloc, then marks only that captured token after System returns;
it never looks up a possibly recycled address after the free. Captures additionally
mark the exact fixture requests-lock,
fixture expected-lock, concrete payer Box, and library constructor phases. The
selected Rust 1.98.1 Darwin fixture mutex lazily requests its own 64-byte,
alignment-8 control on its first lock; Linux's selected futex mutex requests
none. Such fixture controls are separately observed and excluded from native
payment witnesses. Any other fixture allocation is rejected. New backing still
requires exactly one actual Invoice, one actual Shared and one actual full byte
backing in the library phase, and exactly one separately bound payer controller;
attaching another original requires exactly its own Invoice and controller.
Constructor-role/Layout checks do not rely on a positional four-allocation guess. Every published fixture Charge records its actual controller
generation before publication. Physical cases bind each charge only to its own
actual Backing/Shared/Invoice generations. They exercise full capacity, the
original clone/split/freeze case, several originals sharing one backing (each
owns its own Invoice), and growth with old aliases alive. Old backing retirement
is observed while the later new backing is still live, so an old fee never waits
for another charge's later resources. Refusal-before-allocation/adoption, actual
old/new overlap, multi-original growth refusal, raw Vec escape refusal, real
payer-panic preservation, unknown debt retention and ordinary behavior remain.
A separate serialized recorder-replay regression deterministically models a stale
completed generation at the address of a genuinely live System Box, then records
its live generation. Only that unit replay injects a labelled historical checkpoint;
native physical gates inject none. The live generation must stay unfreed until
its real System.dealloc returns. This tests address-reuse handling without relying
on malloc to choose a particular address. A second isolated recorder regression
uses the exact same deallocation helper as the actual GlobalAlloc path: after a
real System.dealloc but before completion observation, it deterministically
inserts a labelled synthetic new allocation generation at that same address.
Only the captured old generation may become released; the new generation must
stay live. Real native gates use a no-op callback and inject no synthetic history.
Thus the regression exercises the shared ordering/marking implementation rather
than mirroring a second implementation in the test.
The upstream gate runs the unchanged published ordinary suite in a disposable
copy because its original manifest must remain intact. Mutation gates move the
payment hook after allocation and move refund before byte backing destruction;
both modified actual sources must compile but fail the behavioral tests. A
source/inventory rejection alone is not counted as a behavioral mutation result.

`ScopeRef::reserve` is public for independently source-qualified HTTP, transport
and queue constructors to share the SAME already-paid original scope. It forwards
exact source-owned `RequestedLayout` values; private HTTP Backing/Invoice requests
are not forced into the bytes Backing/Shared/Invoice shape. This visibility adds
no scope Arc, account, allowance, Source/adoption permission or retirement fact.
The actual caller must reserve before its actual constructors and retain each
charge until every covered backing and outer controller shell is physically freed.
A scope field's inner Drop is not proof that its containing Box/Arc has freed.

The explicit current-source interface uses borrowed AllocationRequest metadata:
all actual Layouts plus IpcCharge::Control or explicit layout-index/byte
Subshares. The source call site supplies each classification and subshare;
neither Role::Backing, visible length, coincidentally equal Layouts nor a default
zero/full-IPC rule determines it. Validation checks unique valid indices, each
subshare within its actual layout and checked total arithmetic. It grants no
currency, Source or classification proof.

ScopeRef::reserve_request forwards to the SAME actual scope after validation.
AllocationScope's default request implementation refuses. Real current scopes
must implement that method and reject ambiguous legacy reserve; old strict
bootstrap adapters remain independent. The tagged Bytes/BytesMut methods ending
in _request take an explicit IpcCharge. They share the same actual constructors,
backing, invoice, aliases and physical release as legacy methods, without a new
Arc, account, lane or allowance. Existing entry points remain unclassified
legacy calls and never silently choose Control or all-IPC. Read-only
native_requested_layouts quotes exact already-funded full backing and private
controls, not an alias length, Source/payment/retirement authority or raw owner.

The readonly matches_bytes_layouts family validator reconstructs this source's
complete full-capacity u8 backing, private Shared and invoice Layouts. Core may
call it only as an explicitly selected source-family check; it never infers IPC,
payment, provenance, ownership or Source authority from the matching layouts.
Caller-supplied Control/Subshares remain independent and mandatory.


## Prospective writer adoption quote, 2026-11-07

`BytesMut::native_requested_layouts` still requires an already funded backing.
The separate readonly `native_adoption_requested_layouts` quotes the prospective
full private backing, Shared and Invoice for the actual object before adoption.
A Vec view includes its original position and capacity. This getter creates no
loan, origin, uniqueness proof or authority; the unsafe adoption entry retains
all original custody and same-original checks. The h2 output caller first pays
that complete old backing with explicit IPC, then adopts and performs any paid
growth. Calling the funded-only getter before adoption had rejected every first
actually scoped HEADERS write.

Two actual default-std primary source tests pass for a 137-byte Vec with a
13-byte consumed prefix, and a shared 257-byte ordinary buffer. Shared aliases
refuse before debit, original refusal leaves the same ordinary bytes live, and
actual private pointer/Layout/generation observation proves backing, Shared and
Invoice free before original credit. The actual h2 public suite passes all 15
cases, including the four client raw-header tests which first exposed the writer
bug. These are source/component observations, not complete codec/caller/native
Reader qualification or a positive Source profile. Full original feature-mode,
source and application gates remain independently required.
