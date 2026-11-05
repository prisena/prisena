# Reader range backend kernel

`src/source/reader_range.rs` implements the Parquet side of one serial Reader
range lane. This is HD-14's **unregistered kernel**, developed before HD-13's
real Open source/Job import is available. It does not enable HDFS Open,
register an admitted native backend or label ordinary bytes as an observed
HDFS witness. Full caller integration and qualification remain pending.

The production channel implementation accepts only the existing SDK
`FundedRangeChannel<A>`. Its synchronous read performs the existing complete
range-token check, private paid quarantine, Bytes seal and post-seal authority/
original-deadline fence. The kernel adds no source grant, transport retry,
prefetch, complete-file staging, background task or runtime. The implementation
uses the existing `ParquetRandomAccess` interface, but both creation and polling
of its one named future are restricted to the same original blocking producer
thread. A `Send` future moved to another thread refuses before payload I/O.
After acquiring the pending slot, admission rechecks the sticky failure before
allocating the named Future. A foreign destructor can release its slot before
its old Box backing is freed; that release cannot admit a second backing. The
deterministic regression holds the old Drop open across the new CAS and verifies
that the new refusal remains zero-sized, with the original loan still held.

A borrowed Mutex serializes the caller's channel and 468-byte control workspace.
One pending future is admitted before its Box is constructed. Refusal uses a
zero-sized future and an empty internal String, without a second future backing
allocation or error-body allocation. The typed first failure is sticky. **The
final native adapter must consume that typed failure and map it to the fixed
`AdapterFailure` context before returning any error to a product caller. An
empty internal error is never product copy.** The tests exercise that mapping.

Dropping an unpolled future cancels the lane. Canceling during a synchronous
read closes admission; the live call and its original payment are retained
until the actual call returns under its original authority/deadline. Its body
is then discarded and the channel closes. No cancellation here proves a remote
join, Reader exit or Host reap. A successful adapter-local `retire` only returns
the borrowed lane to the original owner; that owner still has to finish the
Reader and pass independent Host current-source/reap and value-alias gates.
Raw adapter Drop closes rather than implicitly finishing a Reader.

## Original funding seam remains closed

`OriginalBlockingAdapterHold<P>` has no public admission constructor. Its
test-only constructor owns a finite fixture loan; that is **not** a production
payer or native qualification. The private HDFS component maps the hold only
from the actual HDFS Open execution account, original
source/Job and authenticated disjoint Host Format share. It must establish that
the caller is the original registered blocking producer, then reserve before
construction and borrow the hold until the adapter, native Mutex and boxed
future backing are actually gone. It cannot be made from caller amounts,
quotes, `true`, a Query/local/S3 account or a captured-copy account.

`BlockingParquetRanges::layouts()` identifies the actual requested Rust layouts
of the complete adapter and its named future. It does not price the selected
platform Mutex backing, the 468-byte control workspace, the external caller/
driver/Task or allocator overhead. Those require the owning complete cohort
census, without double-paying any existing extent. The channel, quarantine and
returned Bytes retain their existing separate original loans through aliases.
No layout measurement opens this constructor or proves payment.

The external hold owns `P`, and a single-claim retirement latch belongs to that
same owner. A normal adapter Drop physically destroys its Mutex before marking
adapter retirement; the borrow keeps the external payment alive until that Drop
and the actual future Box destruction return. Forgetting an unpolled or already
Ready future leaves the pending slot unresolved. Forgetting the complete adapter
never marks retirement. In either case the external hold conservatively retains
the **actual owned payment** with `mem::forget`, rather than refunding it or merely
reporting a nonzero counter. Finite fixture tests check normal loan retirement
and all three forgotten-owner paths. This retention is a failure fallback, not a
successful drain, account-zero proof or substitute for the original owner join.

The unit fake implements only the private channel seam. It uses the tracked
trusted Parquet fixture to test the real leaf's bounded capture, exact extents,
one-slot behavior, typed refusals, cancellation and thread affinity. It mints
no validated SDK token, authenticated partition, source authority, final Host
receipt, Session or native acceptance. HD-13 supply/import, schema v12/backend
registration, observed-witness provenance and paired native qualification remain
separate unfinished work.

## Initial Stage F request and inspection components

The internal `source::hdfs_job_open::capture_from_job` entry consumes the actual
`AdapterJob` input and validates its original execution against both the input
and actual `JobExecutionContext` before any native provenance allocation. It
derives the witness-labelled provenance and actual Session ID from that same
Job, then calls the original-funded capture kernel. The captured value and real
Open receiver payload remain private in `PendingHdfsOpen`; one original keeper
independently observes their retirement. Metadata/model refusal still attempts
the same admitted channel's Finish, actual Host completion, range retirement
and current checks. Only the genuine matching completion fence exposes a
`CompletedHdfsOpen`; failure never publishes a partial Session.

Every native internal refusal is an inline static `HdfsOpenFailure`, including
cancellation, closed context and known owner-registration refusal. This path
constructs no naked `AdapterFailure` strings. Its external failure/result-header
and copied-library delivery owners, original-funded opaque Store/base admission
and actual adapter publication/lookup remain separate closed integration gates.
The current retained payload handoff validates every real current permit and
uses Runtime's owner-preserving canonical carrier without rebilling data heaps.

`hdfs_native_sessions.rs` now holds only the sealed capture and projection limit
in the actual SDK opaque Store. Its internal Open path consumes the three
nominal factory-bound uses, runs the actual capture/final fence, and publishes
through `HdfsSessionPublication`; known refusal returns the exact nonpublished
value. Before Store mutation, the actual Runtime `OwnedHdfsOpenSuccess` validates
canonical payload provenance, the genuine completion fence and the same actual
Job's Session ID. Store publication borrows that nominal outcome's exact ID and
fence; it returns the same owning success without constructing a naked String.
All native failures return a static descriptor tied by Runtime to the actual
original/current identity. External funded header/transport conversion remains
closed. The internal pure
projection path requires the actual Runtime HDFS Session marker and current
native-base use before lookup, decodes the existing numeric Rust DTOs without
allocations, routes to the funded metadata projectors, and mints the actual
current-owned payload. Ordinary Local/S3 markers return before any HDFS lookup.
Its Schema Outline route decodes the existing Rust Schema DTO with a closed
allocation-free syntax/UTF-8 count pass, then reserves each exact decoded String
backing from the genuine current context before construction. The text owner
keeps its DTO before its permits, including partial-failure cleanup. Escaped
keys, Unicode and surrogate pairs, duplicate/unknown fields, nulls and numeric
rules retain the existing DTO grammar. The whole Schema Page now routes through its own current-paid constructor.
Schema field now uses the same current-owned route and its separate named
constructor. Quick Look now routes through the same actual opaque Session and
current issuer, using the sealed leaf's named funded projection and wire assembly.

The monotonic successful-publication history bit is solely a no-op cleanup
hint: ordinary release before any HDFS publication must not initialize an
unpaid lazy store mutex. It creates no Source or funding qualification. Publish
and get still require the actual sealed uses/fence; a post-publication genuine
Context/current check cleans a raced closed Window. The real concurrent first
publication/Window-release fixture remains required before native admission.

The selected initial HDFS Open request profile accepts only an empty JSON
object, with JSON whitespace allowed. `source/hdfs_open_request.rs` checks this
without allocating a JSON value or parser scratch. The actual frozen Worker's
Session retention and evidence-window limits can only narrow the default
Parquet policy. Custom Open/remote budgets and `tableMember` are explicitly
unsupported for this initial profile; they do not fall back to Local, S3 or
captured-copy reading. The existing Local/S3 request parser is unchanged.

The original-funded Open Document omits live Rows, Preview actions and SQL
hints and states that live reads and SQL are unavailable for this source.
`document/hdfs_retained.rs` separately prices the named Row Group, Column
Chunk and physical Page Outline constructors from the genuine **current**
`RetainedProjectionContext`. Its separate Schema Outline census covers parent
selection, path/descriptor success and refusal, breadcrumb elision, and both
backings when the next request serializes an existing JSON value. The census
includes model strings and vectors,
their growth overlaps, JSON maps/numbers, validation workspace, encoded bytes
and its own permit-journal backing. These source-free metadata projections
borrow the sealed capture's plain evidence; they acquire no Reader, expired
Open control, Query task or new memory account.

The whole Schema Page pays the original node/trail/segment builders and each
ordinary SchemaRow's complete declaration, stored token unions, descriptor and
vector constructors before that row is built. It counts only that already paid
immutable row's serialization to reserve the next bounded serde/vector requests;
this preserves the ordinary row/depth/byte cutoff. Its separate body census pays
ranked leaf bars, stable-sort scratch, overflow folding, figure/column/warning
constructors and complete TreeTable validation. Exact typed route inventory
retains every metadata field link; the same current-paid Source capabilities
card explains the unsupported live operations. No raw schema or old Open escapes.

The Schema field constructor prices its own stored rollup, declaration, figures,
token-list fallback text, leaf table/paging, complete-series picture, group
Members, statistics warnings and privately constructed Preview scope before the
shared ordinary body runs. Its bounded group rows use the same paid SchemaRow
loop. Plain ColumnChunk clones pay all six String backings and the encoding
Vec/Strings before construction. Table totals keep the original file population;
an unavailable retained whole population omits only the picture. The current
path retires only unsupported live Rows, preserves every metadata link and
pays the complete typed validator and current output carrier.

Quick Look separates its ordinary leaf Projection constructor from its ordinary
wire filter/finish assembly without changing the account. The sealed capture
borrows its private Subject only inside that named leaf seam; it exposes no raw
Subject, metadata/schema/Field Arc, reader or callback. Its current invoice covers
all axes/cells/flags, path/label/identity copies, spans/layout sorting/regions/
folding and notes. The separate wire invoice covers filter syntax, original
case-insensitive matching, source scale, group/index/accumulator/flag trees,
folded heads, bounds, identity copies and every note/error constructor. The
selected Rust1.98.1 lowercase and in-place collection sources are explicit:
reused backing keeps its old current payment without a second debit. The opaque
model retains both journals, including the moved layout, through physical free;
fixed output encoding independently pays its actual current Vec.

The Quick Look DTO decoder preserves the existing ignored unknown fields,
internally tagged variant-last/map/sequence forms, defaults/nulls and Unicode.
Its two named Serde visitor passes avoid a Content tree: the first preserves
Subject syntax/depth while scouting the tag, and the second constructs the same
existing DTO with current-prepaid row-filter text. Both passes reserve the pinned
serde_json1.0.151 scratch/enclosing stack, numeric-lexeme String and complete
error Box/message families before creating a Deserializer. The actual fixed SDK
request cap is checked first. Source/allocation/model oracles are component
proofs; the source/profile and original transport/native gates remain closed.

The named physical metadata Page path separately prepays the complete ordinary
`physical_page_page(chunk, page, None)` constructor before calling it on borrowed
retained evidence. Its typed cleanup retires only unsupported live
Preview/detail/bytes/Query references before publication and preserves retained
metadata Rows routes. A complete route inventory rejects unexpected block
grammar; it does not normalize arbitrary JSON. Its Source capabilities card and
any new vector growth are paid by that same current context before construction.

The Row Groups Page likewise uses one borrowed window and the full retained
group population for its exact ordinary figures and series. Its named census
includes temporary median vectors, every privately built bar/descriptor,
folded runs, sorting text, table cells/columns and metadata paging/validation.
It preserves all retained metadata routes and adds the same current-paid source
capabilities. The ordinary Local/S3 wrapper keeps the same body and model.

The Row Group's Column Chunks Page has its own current source census, including
all type/codec/statistic text, descriptor boxes, complete paging clones, figure
and layout growth, and privately built Preview routes. Its Quick Look custom
payload is checked as the exact subject-only seed schema, with no hidden
operation references or JSON rewriting. Live Preview routes retire before
publication; all table/descriptor/paging metadata routes remain intact.

The Column Chunk's physical Pages listing borrows the exact retained per-column
warning window as well as its pages. Its current census includes every warning
copy and the ordinary eager scope constructor even for an empty warning list.
Only genuine live Preview links in table cells become a separately prepaid
Absent value; metadata cell links and metadata Rows routes remain intact. The
strict ordinary-model oracle asserts these specific changes and preserves all
known page-metadata warnings and collection windows.

The encoded Open owner reports its actual byte-Vec and original-loan-journal
Vec capacities to the real Open receiver; the receiver's own controls and
disjoint output IPC remain independent obligations. The retained projection
owner similarly keeps its current permits through its byte/journal backings.
The private current payload carrier, opaque Session publication, complete
Schema/Page/Quick Look pricing, actual caller/source fences and full native
qualification remain separate gates. These components register no `Some`
native resource profile and grant no fresh Preview, Page Detail, bytes or SQL
authority.
