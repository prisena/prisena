# Format Worker adapter and resources

> The default catalog reads local filesystem sources. The opt-in development
> catalog serves SIMPLE HDFS Parquet through the Host Range Channel.
> Earlier S3 and Reader records describe the paused branch.
> [Remote range sources](PLUGIN_NATIVE_LIFECYCLE.md#remote-range-sources)

The [format plugin guide](PLUGINS.md) owns the declaration and Inspection Document.

## The Worker adapter

A native crate defines `struct <adapter>` at its root with
`fn new(admission: Arc<SessionAdmission>) -> Self` and implements two traits:
the generated `<Plugin>Functions` of its declaration (`CsvFunctions`,
`ParquetFunctions`, in its `declaration.generated.rs`) and the SDK's
`PluginSessions`. An adapter opting into `native.sessionStore` invokes
`declaration::impl_session_store!(Adapter)` to forward Session and owner
release to its store. Adapters with their own release protocol implement
`PluginSessions` directly. Each declared Function has the same name in the
generated trait (`page-introspect` is `page_introspect`). Its class sets its
signature.

| Class | Method | Contract |
| --- | --- | --- |
| `open`, `liveRead`, `generation` | `fn <name>(&self, job: AdapterJob, context: JobExecutionContext) -> Result<AdapterResult, AdapterFailure>` | Decode the private request and serve the Job; return an `AdapterResult` (private bytes, an optional published Session, an optional generation envelope) or an `AdapterFailure` code and subject. A generation method exists only with the `generate` feature |
| `retainedProjection` | `fn <name>(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure>` | Answer one zero-source-I/O projection of a retained Session |
| `engineExecution` | `fn <name>(&self, session_id: &str, request: QueryTableRequest<'_>) -> Result<QueryTable, AdapterFailure>`; `Result<QueryBinding, AdapterFailure>` for `schemaQualified` | Bind one retained Session in its declared Query layout for one Query Job (below) |
| `control` | none | `recognize` is the Host's |

`AdapterResult.private_result` is an immutable `AdapterPayload`. Existing Vec
producers move their bytes with `.into()` or `AdapterResult::payload`.
`page_result` and `rows_result` validate and encode the corresponding
Document payloads. `OpenScope::publish` first publishes the Session through
the store, then returns an `AdapterResult::published_session` naming it.
A producer that must retain an
original payment or another owner supplies its already paid `Arc<T>` through
`AdapterPayload::from_shared_owner`, where `T: AsRef<[u8]> + Send + Sync`.
The producer pays for constructing that Arc before allocation; the carrier's
unsizing, result retention and transfer aliases allocate no new owner control.
No owned variant exposes a naked Vec. Digesting and result/projection framing
borrow the exact bytes while retaining the same original owner. Existing bounded
wire-chunk copies keep the transport's current ownership and bounds; they are
separate copies, with no alias into the source payload. This carrier grants no
source authority, funding, working-to-retained transfer, Open seal or projection
account. Those remain the producing operation's separate obligations.

A real retained-projection callback now receives `request.memory = Some(...)`,
a source-free `RetainedProjectionContext` minted by its actual Worker runtime.
The context lends no historical Open control, Job, Query task, Session, path,
credential or read authority. A native producer uses its own allocation-free
quote and calls `reserve(bytes)` before creating its model, error, encoding or
owner controls. The original non-clone `RetainedProjectionPermit` must remain
inside the produced owning value through its last alias. A context clone grants
no additional allowance; foreign operation/Worker permits fail validation.
`RetainedProjectionControl` in the Iceberg native module adapts only this pure
memory/checkpoint vocabulary to its CompleteControl, without source I/O.

The Rust-only `JobRuntimePolicy.owned_payload_memory_bytes` and
`owned_payload_operations` defaults bound one shared pure Worker ledger to
64 MiB and 64 outstanding operations. Actual retained projections, Open response receivers and the proposed compiled-local
LiveRead result receivers share that aggregate; their nominal contexts/permits remain
distinct. Active callback concurrency
remains 4. All outstanding original leases share the same byte total, including
responses whose callbacks have returned but whose encoding/framing owners still
live. Each operation keeps one outstanding slot until its callback closes and
its last permit drops; zero-byte permits also retain that slot. Byte/slot
exhaustion refuses without evicting or refunding existing owners. The existing
generic resource report exposes `owned-payload-memory-bytes` and
`owned-payload-operations`; these count requested leases, not RSS. These
bounds are operational Rust policy, not new WebView/settings/declaration fields.

Returning or unwinding the actual callback closes its context before runtime
result validation. Further reservations fail while original permits stay
charged. Dropping an in-flight gRPC request cancels that actual call's token;
it does not abandon the blocking callback's cleanup or refund live values.
Shutdown immediately stops new reservations and waits for these callback/value
owners to drain, in addition to its existing gates. Usage/checkpoint reads do
not wake their own drain waiters. The ledger has no native/source owner
back-reference and no lock invokes adapter code or source I/O. Integer/poison
invariants fence the Worker with truthful counts; capacity refusal is a normal
error. The normal Complete Iceberg Session projector reserves from this context;
other existing adapters keep their current projection behavior. Direct legacy
unit fixtures may supply `memory: None`.
Funded native paths must refuse an absent actual context and check its stop state
before returning success. [Iceberg Complete qualification](../plugins/formats/iceberg/README.md#historical-complete-qualification-gates) records its source and artifact scope.

An actual Open dispatch alone receives `JobExecutionContext::open_result_receiver`
(`None` for Query, LiveRead and Generate). Its distinct `OpenResultReceiver`
uses the actual dispatch's private timing-allocation identity. It is never a
projection or Query context. The callback's non-clone runtime owner closes new
receiver reservations when that actual callback returns/unwinds. Response
permits retain only the pure ledger/private operation identity/bytes, without a
Job, source, per-call cancellation token, timing or context back-reference.

The source-only [ADR-0229](decisions/0229-own-local-live-read-encoded-results.md)
implementation adds a separate `JobExecutionContext::live_read_result_receiver`
only to the actual declared LiveRead callback with a compiled local resource core.
It never lends Open receiver authority or creates a Query/second source account.
Its `frozen_bounds()` is the actual dispatched Job's result policy. Reserve
`encoded_bytes_quote(capacity)` before `writer(&context, permit, capacity)`
constructs its fixed durable Vec. Additional native model/retainer/header/encoder/Arrow scratch requests
retain their own prior original-account bill; this utility grants no new
framework exclusion. The writer implements `io::Write`,
never grows/exports its Vec, and any write refusal is sticky. Existing typed Rows
limits still govern rows/cells/batches; the sink enforces its finite byte capacity
and the frozen payload bound.

`writer.mint(&context)` moves that exact Vec and typed permit into the private
source-free `AdapterPayload`, without retaining the context/timing/cancellation,
source, Task/runtime, old Open account or P/W. Refusals keep the original permit
or opaque writer. The runtime validates nominal minted output against this actual
Job/phase before callback close. With an actual compiled-local receiver, only
that current issuer's direct nominal payload is accepted: Vec and opaque Shared
wrappers (including Arc<AdapterPayload> or a custom AsRef owner) refuse. This is
a closed outer-carrier rule, not recursive inspection of arbitrary AsRef contents.
No-local-core legacy LiveRead/Open/Query/Generate keep their existing carriers;
a direct nominal LiveRead payload still cannot borrow a different phase. Closed/canceled/shutdown calls cannot grow or mint; existing
encoded aliases retain the same pure ledger charge until their last Drop.
Source stop/drain/final Required, Arrow/model last Drop, engine join and actual
local account-zero/seal still precede terminal success. The Rows/IPC writer variants
encode directly into the prior-funded sink; legacy Vec APIs and Open/Query remain.
Normal table Preview and physical callbacks use Some. The table plan
records the f985 native cohort, passing compiler composition and published
integration separately. [Current integration status](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27)

The Iceberg adapter records its [Open encoding and retained request checkpoints](../plugins/formats/iceberg/README.md#open-encoding-and-retained-request-checkpoints).

Shutdown discards the runtime's own terminal results, which cannot be fetched
after shutdown admission closes. Active transfers and escaped original aliases
keep their original receiver payments until last Drop. It does not refund or
evict a value still held by another owner. Existing-session internal teardown
has separate cleanup accounting admission after shutdown begins; public Jobs,
projections and release requests still refuse. Clean shutdown waits for the
actual adapter release callback, including its owned FD/admission cleanup.

`PluginSessions` adds the methods every plugin implements beside its Functions:

| Method | Contract |
| --- | --- |
| `release_session`, `release_owner` | Drop a Session, or everything one owner holds: an Open request, a Session, a generation, or (owner kind `process`) a closing Window's whole hold on the process; called once logically, but a retried Host release can repeat `release_owner`, so it must be idempotent |
| `revoke_connection_revision` | Install a read fence for a revoked remote Connection revision before acknowledging; the default has none to install |

The generated `<Plugin>Plugin` wraps the adapter as the SDK's
`DefaultFormatAdapter` (`adapter.rs`), which the Worker serves: it derives the
contribution from the declaration and dispatches each `<function>.v1`
operation key to its method, so an adapter spells neither. A missing or
mistyped method is a compile error.

A declaration without an Engine Function also has an optional `table_provider`
method on that same generated trait. It defaults to the SDK's unsupported Query
failure, and the existing wrapper forwards to it. This internal preparation seam
adds no Function, operation, capability, profile or Host callability. A declared
Engine Function continues to use its one required declared method and the same
wrapper/Query executor; it does not use the optional hook. The Rust name
`table_provider` is reserved against declared-Function collisions. Delta's normal
ordinary Query contribution uses this same wrapper and checked binder; its
test-support contribution forwards to that same implementation. Test-only
fixture roots, inboxes, allocation observers and trusted constructor entries are
not part of the normal binder.

The SDK (`crates/prisena-plugin-sdk`) is everything a native crate builds on;
its modules are named below where they matter. An adapter keeps its retained
Sessions in a `SessionStore<S>` (`session_store.rs`), built from the
`admission` it is given, where `S` is
only what its format retains. `publish` admits the Session's retained bytes
under the Open's frozen policy and refuses an id the store already holds;
`owned` returns a Session only to the Window that opened it (a live read or
Query), `get` to any caller (a retained projection, whose owner the Host
checked); release methods are idempotent, so the adapter's methods delegate.
Legacy release returns admission immediately; optional covered publication
retains the one original bill through actual last Session cleanup (below). A Worker
process serves one adapter, so nothing routes Sessions between adapters.

CSV uses the SDK's `OpenScope` and `LiveReadScope` in `operation_scope.rs`
and `LocalQueryScope` in `local_query.rs`.
The Open scope derives the Window and Session identifier from the Job,
resolves its deadline at capture start, reports progress and timing, and
publishes the completed Session under the frozen read policy. The adapter
selects the source, calls the leaf's validated inference scan, builds the
Document and sets the per-source retention limit. `estimate_retained_session`
adds the Session value's inline size to the format's heap allowances. After
CSV validation, the scope checks
cancellation and the observed file Revision before Document construction.
`LiveReadScope::start_local` loads the Session owned by the Job's Window,
matches the standalone local file grant and source reference, checks the
held descriptor's Revision and admits the read. `read_window` checks
cancellation between batches and attributes a failed decode to a Revision
failure when the descriptor changed. `rows` also admits completion, checks
the final Revision and frames the bounded window. Retained projections serve
the stored facts through the source-free projection path.

For a checked reader such as Avro, `read_checked_window` streams the bounded
prefix into the existing Rows encoder. It rechecks the Job's read admission
before each batch and checks the descriptor and admission when a decoder
fails. The adapter admits completion and checks the final Revision after
encoding. ORC supplies its already checked batches to `batch_window` and
admits each bounded index source range through the LiveRead scope.

`LocalQueryScope` uses the same Session binding and the actual Query's read
gate. It assembles the table with the format's Revision identifiers and
binding profile. `local_file_table` serves a DataFusion `FileSource` factory
and schema through the verified descriptor. Each scan constructs its own
`FileSource` and metrics. The ordinary guard can close and
join a blocking `SourceDrain` before admitting completion and checking the
Revision. On a failed scan the guard can return an observed source failure.
Checked readers can prepare retained schema facts before read admission and
attach their recorded failure after Revision and admission failures.
The shared `LocalQueryGuard` also accepts a local source's final read fence
and failure attribution. ORC uses that seam to keep its first recorded
source refusal and its existing per-delivery admission.
The executor maps engine failures at the engine call site. Funded table
adapters use their own source, read and retained-value ownership.

Parquet uses the same Open scope for the Session identity, capture start
and deadline, Document timing and publication. Its leaf capture still owns
Row Group progress, each admitted metadata read and delivered-byte counts.
After capture the adapter checks its descriptor Revision and read completion
before building the Document. The shared source-reference binding checks the
Job grant against the retained Session before Parquet selects its descriptor
or Range Channel reader. The reader owns per-range admission and its final
Revision check for Preview, Page Detail, Bytes and Query.

ORC uses the Open scope for Session identity, Document timing and
publication. Its checked reader owns capture, and the adapter checks
cancellation, Revision and the ORC deadline before publishing. Avro uses
the same scope for those Session and Document steps. Its adapter handles
OCF framing and checks read completion, Revision and its own deadline
after Document encoding.

`plugin_support::declared_contribution` turns the declaration into the
catalog contribution: one operation per Function with its class, the
authority it requires, request and response bounds, cancellation and its
execution permit. The engine-backed one names the
`settings.datafusion.<format>.v1`, `editor.datafusion.<format>.v1` and five
`evidence.datafusion.<kind>.<format>.v1` profiles. The declaration is the
only definition of Function semantics: it becomes the operation catalog that
`--describe` and the startup Hello carry.

At assembly the Worker keeps only the declared Functions whose features are
compiled (the `engineExecution` Function needs `query`, the `generation`
Function needs `generate`) and refuses a contribution that disagrees with its
declaration (`manifestMismatch`: another format or target, a missing or extra
Function) or whose catalog is inconsistent (`uncallableFunction`,
`invalidOperationCatalog` and the other catalog codes). A native crate's
further modules are its own (Parquet's `document.rs`, `support.rs`,
`source.rs`); its own features follow the Worker's (`generate`: the Worker's
`generate` feature enables `prisena-plugin-<id>?/generate`). A plugin that
reads a local file directly holds it as a `LocalSource` (`local_source.rs`):
the delivered descriptor beside its observed Revision, an Open's capture in
bounded chunks with the Job's cancellation and deadline, checked range reads,
readers with their own offsets, and `register_scan`, which makes the file the
one object of a read-only object store in the Query's own runtime so
DataFusion's file sources scan it (CSV does all of this). The
S3-compatible transport (`remote_store.rs`) is the SDK's `remote` feature,
which a plugin that reads remote sources enables on its SDK dependency (the
Parquet crate does); shared leaf crates (`prisena-parquet`, `prisena-csv`,
`prisena-capture`, `prisena-query`, `prisena-generator`) remain reusable.

Document construction shares two internal mechanisms in `document_support.rs`:
`bounded_utf8` cuts text at UTF-8 boundaries, and `BoundedJsonRows` keeps an
ordered prefix within both row-count and encoded JSON byte limits. It counts
one separator byte per row and stops at the first shortfall or serialization
refusal; the enclosing page/array allowance remains separate. These helpers do
not clean evidence, infer coverage or choose tree depth. Parquet and development
CSV retain those rules in their own adapters; this is not a new declaration or
public plugin interface.

The same module supplies constructors for ordinary pages, Outline entries,
metrics, properties, badges, warning blocks, embedded Rows and expanded
tree tables. The format supplies the labels, facts and counts. The existing
Document validators check the result.

### Bounds and authority

- The Host authorizes a canonical local file or table root, or a remote object
  under a prepared S3 Mount. For a local Open the Host opens the source itself,
  component by component without following a link, and delivers the
  descriptor ([ADR-0165](decisions/0165-deliver-local-sources-to-workers-as-opened-descriptors.md));
  `local_standalone_file` returns it as
  a `LocalSourceFile` (its path is display text), and
  `open_local_table_member` opens a member below the root's descriptor, one
  normal component at a time, never through a link. The Worker enforces
  read-only access, containment and the format-native Revision. The WebView
  never submits a path, object key or byte offset.
- Confined table-root sources additionally require a source-lifetime read-only
  sandbox extension for the exact accepted root
  ([ADR-0189](decisions/0189-grant-local-table-roots-read-only-worker-extensions.md)).
  The Host prepares the descriptor/token/private wire together and checks root
  device/inode around token issue. Standalone files cannot carry that token.
  The token is opaque UTF-8, nonempty, NUL-free and at most 2,048 bytes; its
  exact bytes cross the private wire unchanged, including spaces/non-ASCII.
  Shape validation grants no authority: the Worker must consume the actual
  system-issued token before installation.
  The Worker releases the handle explicitly on source release; already opened
  descriptors and another grant over the same root can remain readable.
  Per-source Job/read/publication gates still apply. Token bytes are redacted
  even in nested native protobuf Debug and never enter WebView data or settings.
- A standalone local file Revision is what the opened descriptor's `fstat` states: device,
  inode, size and modification time, not a content hash. A Session reads the
  object it opened: a file renamed over its path does not affect it, and Open
  Latest Revision opens the path again. Retained projections read no source;
  live reads and Query recheck the Revision and fail with a source failure
  (`sourceChanged`) when the object changed in place. Every read is
  positional, so the Jobs of a Session never move each other's offset.
- An Open with `localFileReadLease` accepts only the real Host-acquired
  `FileReadLease` under its exact frozen policy and selected native path; an
  ordinary `File` cannot satisfy it. File selection preserves the literal final
  basename, canonicalizes its parent and opens the leaf no-follow with an
  identity check. The Host requires a read-only regular file with nlink one,
  a nonblocking whole-file shared OFD lock and the declared byte cap. It probes
  only exact basename-plus-suffix siblings relative to its pinned parent FD,
  using no-follow `fstatat`; only ENOENT qualifies absence. Before any right is
  sent it repeats identity/negative observations under the original absolute
  Open admission deadline. The full lease/parent stays owned through the send;
  after taking the lane lock it repeats these checks before every nonblocking
  attempt and retry, also bounded by the existing two-second send limit. Known
  local checkpoint refusal commits no right and keeps the epoch; transport or
  partial-send ambiguity still retires it. Each leased prepared source holds one additional
  Host-only parent FD within the existing shared 64-right preparation quota;
  no parent or sibling authority reaches the Worker. The Worker checks the
  received regular-file/read-only kind and static cap, then observes its own
  Session Revision. Host metadata is a separate earlier observation. OFD
  ownership survives queued/received rights and issued aliases until last
  close; no explicit unlock or successful-Session deadline expiry is added.
  Open Latest prepares a fresh lease. These observations cover the selected
  parent/basename namespace, not global WAL absence, historical alias recovery
  or Complete crash recovery. Unsupported locks, multiple hard links, present
  siblings and observation errors refuse; no directory scan or path fallback
  widens authority. [DuckDB lease qualification](../plugins/formats/duckdb/README.md#declared-file-lease-qualification) records the native scope.
- Table directory observations fence member discovery; they are not a table
  Revision. A format must freeze its selected Version/Snapshot, metadata/member
  witnesses and required negative observations before publication. Root moves
  either preserve the delivered object or fail under its extension; an adapter
  never switches to the replacement at the old display path.
  The confined post-issue move proof currently observes successful source
  installation followed by member refusal (`SourceChanged`); it never reads
  the replacement's bytes. This measured path differs from an unconfined
  descriptor-only traversal and does not trigger a path fallback.
- Native table discovery uses `list_local_table_directory` with an explicit
  `LocalSourceDirectory::Root` or bounded `Descendant`; it never returns a
  cursor. Hard ceilings are 16,384 raw entries (including `.` and `..`), 4 MiB
  of retained entry/name capacity, 255 UTF-8 bytes per name, 32 relative
  components and 4,096 relative-path bytes. Adapters may narrow the policy.
  Listings use independent directory offsets and bytewise name ordering,
  check a directory witness before/after, and return complete admitted evidence
  or a limit/source failure. Symlinks, special files, non-UTF-8 names and
  absolute, empty or normalized traversal spellings are refused. All member
  opens are no-follow/nonblocking and require regular files. The listing's
  checkpoint preserves its exact Job cancellation/deadline failure; source
  liveness is checked around each operation. Only `ENOENT` becomes
  `sourceTreeNotFound`; permission and I/O errors are not absence. The retained
  component allowance is not process RSS or a complete table memory bound.
- A remote reading Job asks the Host for a fresh credential through the
  Session's original binding; the Worker has no ambient credential chain.
  Vault lock blocks later acquisition only ([Credential Vault](CREDENTIAL_VAULT.md)).
- A captured copy ([ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md))
  is the private `SourceAuthority` scope `captured_copy`: the ticket of the
  copy's read-only descriptor, delivered as a Submit-owned right like a local
  file's ([ADR-0216](decisions/0216-own-prepared-descriptors-and-worker-scratch.md)),
  and bounded non-secret provenance. It carries no credential, pin, user
  name, local path or authority to connect.
  - Provenance: protocol (SFTP or FTPS); endpoint display
    (`sftp://host:port` or `ftps://host:port` matching the protocol, at most
    512 bytes, with no user information, path, query, fragment, backslash,
    whitespace or control character, the one rule the capture kernel's
    requests also use); location display (the endpoint display, then the
    absolute server path, at most 16,384 bytes for the path, so no local path
    validates); size; content SHA-256; the server's modification time with
    its precision; the capture's start and completion as the Host's wall clock
    read them (display only, unordered); the checks it passed; and its length
    basis (`exact`, or FTPS `streamEnd`).
  - The capture kernel refuses, before any data byte, an observation no
    provenance can state: a modified time coarser than seconds or of unknown
    precision, outside 0001–9999, or for SFTP beyond whole 32-bit seconds,
    and an SFTP size that is not exact. A sealed witness then converts
    through one mapping (`provenance_of_sealed`); its checks map many-to-one,
    and every kernel check behind a provenance check, `HandleClosed`,
    `BinaryType`, `SizeWhenOffered` and `PinnedDataChannel` included, must
    have passed.
  - Host: a copy source is formed only from a `CapturedCopyDelivery`, which
    cannot be cloned: the capture module seals it from one sealed capture's
    witness and the read-only descriptor `CapturedContent::into_delivery`
    hands over, while the copy's quota lease stays with the Session until the
    Worker's source-release acknowledgement or the epoch's end. It comes with
    a delivery fence over the retained capture authority. The Open dispatch
    checks the Open's declaration (`CapturedCopyRead`) before the twin leaves
    its slot, then the fence: a revoked or changed Connection, Revision,
    Binding or trust epoch refuses delivery and frees the copy. The twin then
    leaves once. Open Latest is refused with
    `captured-copy-recapture-required`: Copy Again captures anew. The Open
    Copy dispatch (WP12f) calls `validate_captured_copy_source` when it
    accepts the source and before it captures, and
    `captured_copy_delivery_current` at its other delivery points.
  - Worker: it refuses a copy for any operation that does not declare
    `CapturedCopyRead`, and installs only an unnamed, read-only regular file
    of exactly the stated length; the Worker binary also refuses a directory
    manifest that declares the source. `captured_copy_file` returns the
    descriptor as a `LocalSourceFile` whose path is empty, with the validated
    `CapturedCopyProvenance`; reads, the descriptor witness and release are a
    standalone local file's, and the copy's Revision is `sha256:<hex>` of its
    bytes. A delivered grant binds no remote authority: it waits for no
    credential, and no Connection revocation fences it.
  - Parquet (WP12e) captures the descriptor with its existing local reader,
    retaining the local descriptor witness while publishing the copy's
    `sha256:<hex>` Revision and remote display location. Its Document says
    **Copy · SFTP** or **Copy · FTPS**, with capture start/completion (Host wall
    clock, display only), content SHA-256, server modification time and
    precision, passed checks and length basis. The Host computes the SHA-256
    while receiving; Worker reads are bound by the local descriptor witness.
    Full source facts and caveats appear only in Overview/Properties;
    other Pages keep the access tag and one Copy Revision row, including
    their Bytes route. Preview carries identity and modification-time precision
    in its `notes`, leaving its structural `scope` unchanged, and states the
    caveats in `warnings`. Extra header bytes can change a byte-limited
    window's row boundary; local/copy row oracles compare the common
    `retainedRows` prefix and its annotations. Query Results and
    Run Evidence retain the copy's SHA-256 Revision; the Run binding profile
    and fixed, path-free Parquet scan name identify the copy protocol.
  - Every recorded check is observational. The labels state: "Proves only
    the bytes received; cannot prove the server file was unchanged during
    copying or that the copy matches its current content." Same-size rewrites
    within the stated modification-time precision, non-POSIX handle semantics
    and same-size/same-time name replacements can go undetected; no source snapshot or path containment
    is proved. No local copy path or descriptor identity enters these labels.
    The Host's Open Copy dispatch (WP12f) creates these deliveries on the
    opt-in Storage Browser path only
    ([Storage Browser guide](STORAGE_BROWSER.md#captured-copies-wp12)); owner native
    acceptance is pending
    ([Local Acceptance](LOCAL_ACCEPTANCE.md#sftpftps-open-copy-wp12--owner-smoke-pending)).
    The ignored M1 remote Open measurement uses
    `ParquetOpenBudget::default()`; application Open policies are frozen and
    truncated to their Session allowance, so optional-index fallback may
    change their read count. Captured-copy Open uses the local descriptor
    path with smaller Page-header reads; M1 ratios do not measure that path.
- A Job's result allowance is the smaller of its operation's declared maximum
  and its frozen `resultPayloadMib` (default 8 MiB). Query operations declare
  the 64 MiB private-payload ceiling; every other operation declares 2 MiB.
  Every operation declares a 1 MiB request bound. Private requests are
  JSON objects; a private result is JSON unless it is a tabular frame (a
  Query Run or a `rows` window), and the fetching client names which.
- Progress is one latest snapshot (phase at most 64 ASCII bytes); failure code
  and subject are at most 96 ASCII bytes, and invalid text is replaced, not
  truncated. Optional [operation diagnostics](PLUGIN_NATIVE_LIFECYCLE.md#operation-failures) have a
  separate 2 KiB UTF-8 bound and explicit truncation/omission.
- An Open publishes its Session only after complete capture and validation;
  a failed or canceled Open publishes nothing. The Worker admits published
  Sessions and retained bytes under each Open's frozen policy
  (`SessionStore` over `SessionAdmission`); these are Worker reports, not
  host-verified RSS.


For a fresh local table delegation, `FrozenTableInput::bind_current_source`
borrows the frozen native authority and current grant. The runtime checks
current then original liveness, exact opaque Source Reference, local form and
explicit metadata member, then device/inode from the two already-held directory
FDs. It uses the grant-owned resource accessor, drops temporary Arc aliases
within the check and repeats both live fences; stale authority clones cannot
retain released grant descriptors. No display path is opened/statted/resolved,
no member is read and no descriptor, grant or Query account is created. A new
directory at the old label is refused; a fresh grant for the same held directory
survives rename when its exact form/reference/metadata member also agree.
Synthetic access refuses native binding. Both test-support native observers
forward this same matcher. The listing-only helper keeps its original meaning;
`capture_with_native_access_observer` also retains its existing check/open
observations from #775. Neither stores a new Query/read owner or grants source
rights. Original Job/account/task and Session/window ownership, source drain
and final Required namespace/member revision fences remain separate duties.
[Paimon shared source-binding verification](../plugins/formats/paimon/README.md#shared-source-binding-verification) records the qualified source cohort.

### Covered Session publication

[ADR-0203](decisions/0203-retain-original-session-admission-through-source-cleanup.md)
adds `SessionStore<CoveredSession<S>>` beside legacy publication. Delta uses it
for its existing metadata-only Session; it adds no row capability. One plain
Owned record and unique private token retain the original SessionAdmission
bill. One covered Arc owns S before its token, so metadata/FD cleanup precedes
refund. Arc clones extend that same bill; the counter map holds no S/store.
Public legacy release cannot refund an Owned record. Source revocation remains
the runtime's immediate independent gate, even while held FDs remain paid.

The native Open first pays/constructs S under its original capture. SDK
`prepare_covered` prepays the checked single-Arc wrapper/header/padding and
three Session-id String capacities plus Window capacity from that same unsealed
CaptureRuntime, before construction. It makes exactly one original global
reservation and returns an unpublished move-only owner. The caller independently
remeasures `publication.session()`, combines actual bookkeeping through
`publication.retained_audit`, drops construction working owners, seals the
original full account and runs final current Job/source gates. `publish_covered`
requires that exact original sealed full audit and ledger/record identity, then
moves prepared ownership; it creates no new String/Arc or reservation. A
temporary clone of the same capture control exists only in publication, never
in the final Session/token. Native audits remove their old Arc-header term to
avoid counting two headers.

Removal deletes lookup first and drops original paid keys before a final
covered S/token outside the store lock. Explicit whole-store Drop gives that
order without relying on private BTree destruction. Source-capable queued tasks
retain the actual covered Arc before scheduling and through reader cleanup;
an identity-only scope or naked input Arc is insufficient. Original Host File/
Run references remain unchanged. Admission-ledger poison stays charged rather
than clearing unknown state; actual store destruction can still drop known
values outside its lock. S/FD cleanup is distinct from the token's own logical
destruction epilogue, physical allocator release and RSS.

All new owned String payloads/wrapper storage join the original source account.
Existing SDK BTree node/split storage, bounded cleanup copies and shared native
framework bootstrap retain their existing bookkeeping boundary; insertion is
not claimed allocation-free. Failure preserves original capture/admission
causes. Consuming payment-commit failure can roll back temporary capture credit
before publication drops only after original liveness has irreversibly failed;
no continuing constructor may reuse it, and the global Owned bill stays held.
Safe output Bytes/Arrow/error aliases have independent original P/W payment;
they do not retain a readable Session just to retain values. Table provider/
Preview integration must compose this hold with its current-Job/source and
terminal account fences.

### Query is a runtime service

[ADR-0202](decisions/0202-prepare-one-actual-query-context-before-provider-binding.md)
prepares the one actual Query runtime, SessionContext and retained TaskContext
before synchronous provider binding, from frozen settings and the actual Job
account. `QueryTableRequest<'_>` lends `task_context` and `query_runtime` on the
existing blocking adapter caller, outside a running Query async future. The
`task_context` field borrows the actual retained `Arc<TaskContext>`, allowing a
Weak allocation identity without constructing a replacement Task or retaining a
strong Task/runtime back-reference. Native
preparation uses these resources; the same Session registers tables/plans SQL
and the exact retained TaskContext Arc drains the plan. Providers retain only
admitted values/Weak identity, not strong context/runtime back-references.
The request borrows `&Arc<TaskContext>` directly from that existing retained
Arc, allowing binding to derive an allocation-specific Weak without creating
or cloning a Task. Existing resource-only consumers borrow its Task through
Deref; no new execution context, executor or source authority is introduced.
`query_job` optionally borrows the current ordinary Query Job's IDs, original
account, context and Task. The Worker verifies the concrete QueryMemoryPool
uses that same ledger/account before lending it; native funded constructors
refuse absence, retired/foreign accounts, changed Task/context and mismatched
Session/window/source. It is not a LocalLiveRead handle or a credential, and
creates no new account. Existing adapters may ignore the optional witness.

The canonical [ADR-0222](https://github.com/prisena/prisena/blob/15c40d08269d2a141cb38794db149a01b486b794/docs/decisions/0222-retain-original-query-value-owners-through-result-encoding.md)
value hold is `prisena_query::RetainedValueOwner`, re-exported by the SDK.
`QueryTableGuard::retained_value_owner` clones an existing original paid value
allocation before SQL/planning. It supplies no new storage credit or source
permission and must not retain the active source/guard, provider/plan, Job/Task
or runtime. Delta erases its existing `SchemaResultOwner` Arc; Iceberg erases its
existing `SchemaEscrow` Arc, without allocating a new wrapper. Forwarding guards
forward this same optional hold. Guards needing no original value hold default
to None; the Delta/Iceberg funded bindings in this migration supply Some.

`prepare_datafusion_run_with_value_owner` groups the DataFrame before its value
hold for unpolled-future Drop and passes a clone to
`RowRetainer::with_value_owner` before schema measurement. `RetainedRows` drops
schema/batches before that hold on empty, trim, error and encoding paths. There
is no late settlement getter or second `ResultRows` transport owner. Bare Arrow
aliases extracted outside the retainer still need their original buffer/owner
coverage. Source stop, actual join/final Required and value last-Drop remain
separate; all values and original leases end before account-zero/terminal.

`RetainedRows::encode_to<W: Write>(W)` returns its completed sink. The native
Rows helper passes a mutable borrow of the independently paid fixed LiveRead
writer and maps that returned borrow to unit; it never moves source P/W into
the final encoded payload. The previous borrowed `write_ipc_stream` helper is a
thin compatibility entry over that one canonical implementation and creates no
copy or payment. This integration is a source-only candidate; all new Rust and
combined/native gates remain unrun. Accepted ADR-0222 alone does not qualify the
ordinary table profiles or the proposed ADR-0229 receiver.

[Retained Query value and unwind qualification](research/worker-resource-integration-checkpoints-20261027.md#retained-query-value-and-unwind-qualification) records the admitted cohort.

`QueryTableGuard::request_stop` synchronously closes new work/wakes checkpoints
on every outcome; it is idempotent, nonblocking and normally allocation-free.
Wrappers forward it. Returned tables have a stop-on-Drop owner, with explicit
stop before error/cancel/panic runtime shutdown and settlement. Settlement first
moves the source table into a local hold, then the planned attempt; on unwind,
the attempt's values/context drop before the source hold's original payment,
including a panic in the first stop request. Pre-return
binding owns its admitted stop-on-Drop attempt and transfers it only on success.
Stop neither joins queued/running work nor consumes successful final verification;
the actual runtime still joins. ORC/Avro forward to SourceDrain, whose awaited
final validation reports drain errors. Bounded encoding must drop the last
paid value/error aliases before original account-zero/terminal publication.
Covered publication supplies the original retention mechanism; actual table
provider tasks must hold it through cleanup. A table Preview resource policy
and provider adoption remain separate required integration work.

[ADR-0222](decisions/0222-retain-original-query-value-owners-through-result-encoding.md)
adds an opt-in value-only handoff: `QueryTableGuard::retained_value_owner` returns
an already-admitted `RetainedValueOwner`, erased from the original Arc without a
new allocation or allowance. Native guards can import that same type through
`prisena_plugin_sdk::adapter::RetainedValueOwner`; this is a re-export, not a
second owner or hook. Wrappers forward it. The Worker acquires it before
SQL/planning; Query preparation retains it through errors and transfers a clone
into the row retainer before schema measurement. `RetainedRows` keeps it through
batch clone/slice, trim-to-empty, typed empty schema and final IPC encoding or
encoding failure; schema/batches drop before that payment. Public bare
schema/batch extraction does not transfer this hold. Actual source stop/drain,
Required final verification and original account-zero/terminal order are unchanged.
The hold contains only independently admitted payment/schema/value state, never a
source, guard, Session, TaskContext, old Job/Open runtime or read-capable store.
It does not attach original W to arbitrary escaped bare Arrow/SchemaRef aliases;
future readers still need that separate last-buffer-alias bridge, complete
allocation/control/error admission and actual closed-source qualification. This
shared prerequisite grants no application table-provider, Preview or row authority.
[Retained Query value ownership verification](research/worker-resource-integration-checkpoints-20261027.md#retained-query-value-ownership-verification) records the admitted cohorts.

A plugin that declares Query writes no Query handler. Its legacy `query` method
(behind the runtime's `table_provider`) returns a `QueryTable`: the DataFusion provider, the
Session's source Revision (restated by the Run), the bound table profile and a
`QueryTableGuard` that validates the Revision after execution and explains an
engine failure by the source failure it recorded (`UnguardedTable` for
retained rows). The shared executor (`query_engine.rs`) decodes the closed
`{sql, captureProfile}` request — the Run Input the Workbench froze at
submission, whose `captureProfile.runtimeMetrics` is `collect` or `off`
(ADR-0180) — applies the frozen engine settings (the engine's own five,
then the plugin's declared `querySettings`, each by assigning its
`engineKeys`), registers the provider as
`data`, plans under the read-only guard (one statement; no DDL, DML or `SET`),
executes and fully drains one physical plan with cancellation, keeps terminal
metrics from that exact plan (with `off`, none: the Executed phase is drawn and
displayed without runtime metrics and no spill observation reads them), and
encodes the Run frame within the Job's row, cell and byte bounds.

A synchronous format reader can use SDK `blocking_source::blocking_source_table`
or `blocking_source::blocking_batch_source` for a direct batch stream. The
latter's `execute` uses the actual execution `TaskContext`, including its Query
memory pool and frozen batch size; it creates no replacement Session or runtime.
Each physical execution reserves its declared working allowance before creating
a fresh source iterator on a blocking worker. The direct batch factory receives
`(batch_size, checkpoint, SourceWorkingOwner)`; the table wrapper preserves its
existing two-argument factory. The opaque owner retains the same prior
memory-pool reservation. Cloning it extends that charge's lifetime and grants
no extra source authority or allocation capacity.

The queue holds one batch; the producer checks both its consumer and the
plugin's Job/source checkpoint between bounded work units. Iteration stops
after the first error. The stream and producer hold working admission until
their resources drain, including SQL LIMIT and canceled consumers. A checked
reader returning a bare `RecordBatch` must separately retain its covering batch
lease and, when needed, `SourceWorkingOwner` until the returned arrays and all
downstream clones actually quiesce. EOF does not release that obligation. All
overlapping source allocations must fit the original declared allowance; caller
adaptations and lease containers also need admission. These owners belong to
the current Query, never the Inspection Session.

The returned `SourceDrain` closes registration and waits for every scheduled
or running producer's actual Drop. A plugin using either helper must await it
in its `QueryTableGuard` before the final source Revision fence; retaining
the physical plan alone does not establish that its reader has stopped.
Producer drain does not establish that downstream consumers released their
arrays or their separate leases. The owned Parquet helper's finite profile and
the P4b excluded FileSource proof are described in its
[guide](../crates/prisena-parquet-admission/README.md#owned-captured-source-reader-p4b-excluded-proof);
these SDK interfaces grant no application Delta row, range-read or large-table
admission.

The SDK also exposes opt-in `funded_blocking_batch_source` and
`query_funding::{QueryPlanningOwner, QueryWorkingOwner, PlanningLease, WorkingLease}`
([ADR-0198](decisions/0198-fund-current-query-source-planning-and-execution.md)).
A current Query first admits actual planning P before metadata construction;
its read context must share that one P. Each execution admits its own W on the
actual execution pool. W retains P, and all clones share one fixed atomic
subdivision per original prepayment. The pool counts P+sum(live W); no clone
creates another allowance. Move-only leases keep their original owners through
last Bytes/array/error alias release. Source declaration/drain and per-execution
SDK controls are prepaid before construction, including the selected native
lock and real channel block storage. A retained checkpoint/error keeps the
same charge. SourceDrain remains a producer fence, not consumer quiescence.

The local DuckDB exception in ADR-0218 applies only to its exact native C++
configuration/catalog/decoder/execution/error/chunk boundary. The helper still
funds actual managed Rust marshalling, copied Arrow buffers/arrays/fields/timezone
controls and errors, SDK task/channel/drain controls and surviving raw aliases
from original P/W. Native ownership is not native admission; a buffer-manager
setting is not a Query debit. Opaque framework container/Arc-shell epilogue
limits retain their already documented scope, excluding controlled source value
payloads. Source quiescence, complete retained-owner Drop and actual Job zero
remain separate fences. No other caller or source receives this exception.

The pure SDK `funded_source_declaration_bytes<F>()` quotes the exact factory
capture type without constructing or invoking it; the original planning P must
cover declaration/drain storage before construction. Its public result retains
allocation-free `FundingError` refusals. Quote and actual reservation share the
same pure layout components; framework-error conversion stays at the funded
execution boundary. The existing pure
`QueryPlanningOwner::control_bytes()` getter is unchanged and grants no credit.
A private locked-source selector admits `(Notify, Semaphore)` requested sizes
`(40, 48)` with 64 native bytes per selected lock, or `(32, 40)` with 0; unknown
shapes refuse Platform. Drain/read controls pay their original 64-byte native
std lock plus two selected Notify locks; channel controls pay their two selected
native locks. Existing macOS 64-bit, native-Mutex, message-alignment and channel-
block gates remain. These are selected-source Layout terms, not a general ABI
or RSS bound. Both actual Tokio feature/artifact units and exact/one-less
SDK control allocator witnesses pass at their recorded repaired sources;
[verification](research/delta-provider-dependency-adoption-verification-20261024.md)
keeps those units separate from later standard/Complete/core checks and fresh
existing-caller/table-metadata native compatibility at46d4f28a. The actual release
SDK features are `[remote]`; its feature identity is not a native allocator/Layout
measurement, and the earlier `[]`/`[test-support]` witnesses retain their test-unit
scope. Final review/publication are tracked in [#724](https://github.com/prisena/prisena/pull/724).
Original P/W and last-alias ownership are unchanged
(ADR-0209/0211); these component results supply no total provider budget or rows.

The source-only `query_funding::QueryEncodingScope` is a separate one-use
output-encoding W entrance: a native ordinary/Local witness first authenticates
the real Job/Task/source, then `bind(original_P, &actual_Task_Arc, derived_W)`
validates original resources and records that exact Task allocation. `enter`
requires the same P and exact Task and consumes its attempt even on refusal.
It reuses the same actual pool/account W admission with zero source-driver bytes;
it adds no producer, runtime, thread, account or authority. Old P remains a
resource-only identity contract. All W leases still keep their original P.

The companion `rows_frame_funding::flat_rows_frame_quote(&schema, &RowsWindow)`
borrows the actual flat schema/metadata and <=100-row window; its derived W
includes SDK controls and the named existing retainer, UTF8/Binary truncation,
header, IPC/FlatBuffers and temporary error requests. UTF8 uses up to four bytes
per character; Binary retains the original byte rule. A window's scope and
annotations, with their targets, are priced by their actual lengths and counts
within the model's caps, in a shared `rows_annotation_funding` module that the
nested quote uses too. The header rebuilds each kept target's request entry by
entry, so it never copies spare map capacity no quote can see. An unavailable
record still refuses. The funded direct encoder
reserves that source sum before asking its iterator for a batch, and drops its
temporary Arrow/model/encoding values before refund on return or unwind. Final
bytes require the independent actual LiveRead result receiver; they carry no
source P/W. Native input/source buffers, stop/drain/final Required and work before
this entrance keep their separate original payments. This closed <=16-column
encoder source implementation and its tests are uncompiled/unrun; it supplies no
normal plugin capability, whole P/W, allocator/cohort or native qualification.

The [Delta Preview memory trial](TABLE_FORMAT_PLUGIN_PLAN.md#delta-preview-memory-trial)
uses the same flat quote and batch checks. In an armed epoch the private
Rows retainer, cell truncation, header, IPC and temporary encoder errors
use the Worker ceiling. The fixed result sink, source planning and decode
reservations keep their original owners. A write that reaches the soft
threshold returns its typed refusal through normal source stop and drain.

The additive `funded_task_table_blocking_batch_source` passes its four-argument
factory `(batch_size, checkpoint, original_W, &actual_TaskContext_Arc)` only
inside the actual funded blocking execution. Its pure
`funded_task_source_declaration_bytes<F>()` uses that concrete factory's Layout.
The pure `funded_source_execution_control_bytes()` quotes the same actual
SDK driver plus fixed W controls used by admission, returning typed
`FundingError` before any registration. Native W bills add their separately
proved decoder/alias/error storage; this getter supplies no total W policy.
The one producer keeps the actual Arc while queued/running and drops it before
its working owner and source registrations. Driver controls use the actual
`SourceProducer` Layout, including this hold; no fixed extra scratch amount is
substituted. Existing Fn3/legacy factories keep their interfaces. Native code
may bind a Weak exact-task identity per execution, but must still validate
Session/Job/source compatibility; neither task nor old scope enters a retained
Session. [Funded source execution verification](research/worker-resource-integration-checkpoints-20261027.md#funded-source-execution-verification) records the scoped component results. Full source/allocator/native qualification
and each format’s complete P/W and row admission remain required.

Funding validates only Weak runtime/pool/exact immutable-options identity.
Different Session IDs sharing those resources are not distinguished; the
separate official Delta Session/execution contract remains required. There is
no strong runtime/store/cache/output-registry back-reference in these owners.
Legacy factories receive no new subdivision. The funded driver's owned-control
profile is checked for the pinned macOS64 cohort. Ordinary opaque DF/Tokio task/
JoinSet/stream/tracer and global scheduler/thread bookkeeping remains the engine's
runtime responsibility, outside this source/RSS account. Source/Arrow/error
payloads still require real covering leases. Pool registration and admission
errors have existing framework bootstrap costs; a refused admission does not
mean zero global allocations. The funding primitive adds no held-member read authority,
classified I/O, checked metadata/DV engine or native Delta/Iceberg rows.

This source subdivision does not acquire the central Query service's SQL parser,
ordinary Analyzer/optimizer or Run-evidence allocations merely because they
reference a native table. Those retain their existing engine ownership and
checks. Native source/schema/value/error payloads and explicit source controls
remain covered by original P/W through their last aliases. This includes
format-specific future boxes, factory captures and adapter wrappers owning
source work or payloads; opaque engine/runtime treatment does not exempt them.
The historical
fixed-Preview `logical_quote` experiment does not supply a production P quote or
add its nine whole-logical diagnostic families to this source-account contract;
see the [current scope mapping](TABLE_FORMAT_PLUGIN_PLAN.md#source-account-scope-clarified-2026-10-26).
A plugin still receives no SQL: it admits original P while binding its provider
from the borrowed actual Task, before source constructors, and fresh execution W
comes from the actual source factory.

The optional `local_table::query_reads` primitive
([ADR-0200](decisions/0200-fund-classified-held-member-reads-from-original-query-owners.md))
uses that same original P/W through one shared held-descriptor loop. It borrows
the original covered input and current Job per read; the scope stores input
identity, not naked input ownership or an Open Job/deadline. Metadata/Data/total
requested/delivered counters are shared across view clones, separately from
last-alias buffer/error memory. Planning accepts Metadata; an actual execution
view also requires W from the same original P. Callback storage/error controls
are prepaid before construction, and returned Bytes retain their original lease.
Full Session/source binding and funded native table-provider adoption remain
required in [the table plan](TABLE_FORMAT_PLUGIN_PLAN.md). The optional
Required verification/activity layer below is a separate SDK mechanism.

For a current table Query delegation, `FrozenTableInput::bind_current_source`
borrows the original native authority and the fresh grant. The runtime first
checks current liveness, then exact opaque Source Reference, local form and
selected metadata, and compares device/inode from both already-held root FDs.
It opens no display path/member and creates no descriptor or grant; a renamed
path that now names a different directory is refused. Synthetic access grants
no native binding; the native-listing observer forwards the same matcher.
Actual current Query account/task, Session/window ownership, Job gates and final
Required revisions remain independent. The matcher supplies no table-factory
or row capability by itself. `native_table_root_label` only borrows the original
native grant's provenance label for pure URL geometry; it clones no path/grant,
opens no member and supplies no read authority. Synthetic inputs return None.

[ADR-0201](decisions/0201-fence-query-table-source-activity-before-final-verification.md)
adds `verify_required` on original P and the same private verifier as legacy
capture. Every original input has one inline CAS verification slot; independent
Query scopes and legacy calls cannot multiply its four-temporary-FD headroom.
Busy refuses before another listing. A bounded whole listing/member witness
pair is one current-Job dispatched request: attempt before it, completion gates
inside/after it, including after stop. No per-syscall expiry or payload-byte
count is invented. Original typed errors retain their prepaid overlap.
`required_verification_attempt_bytes` borrows the original sealed input and
prices one sequential Required attempt: its existing first-error grant plus
the largest original Required directory-listing/scratch grant. Discovery-only
namespaces contribute no published verification listing. This excludes read
controls, concurrent attempts, prior independently retained failures and Bytes;
callers pay those separately. It creates no source/Job/admission authority.


Move-only activity registers before scheduling and drops after actual queued/
running cleanup. `funded_table_blocking_batch_source` registers in real execute
before the existing blocking queue; its declaration holds no active guard.
Idempotent synchronous `QueryTableReads::request_close` and
`SourceDrain::request_close` stop/wake before error/panic/runtime cleanup; they
join nothing. The unique close/wait/final path waits actual activity exits and
settled tickets, refuses faults/original failures, then verifies Required input
with the current Job. Escaped views cannot start late work. Success evidence
contains identity/observations, no read-capable scope or bare input.

Safe original buffer/error aliases may remain paid after source quiescence;
the actual Job still requires all Query registrations/reservations zero before
adapter return/terminal. Retain covering original Session/Open admission through
all read-capable holds, not a naked Arc of input. Covered publication above
supplies the optional original admission hold. Complete metadata/DV/provider
admission, Preview resource policy and table rows remain required. These primitives and
native mechanism probes select no new production ceiling or row capability.

The shared executor uses the leaf's preparation/drain interface: preparation
returns a `PlannedRun` holding the actual root and the first three plan
artifacts; its single drain attempt borrows the owner and only drains. A
consumed attempt cannot be retried. Planning that fails or is canceled leaves
no owner and no Capture Outcome. However the drain ends — success, execution
failure, cancel or panic — the owner leaves the Query runtime and the Worker
settles it outside the runtime (ADR-0180 decisions 10–12,
`prisena-query::terminal_capture`):

1. The Run's state is decided first. Its Results stand once the drain
   completed and the source Revision was confirmed; a cancel before that
   cancels the Run.
2. With `collect`, the terminal barrier: the Query runtime is shut down on a
   thread of its own, which drops every task the execution spawned (their
   cleanup writes run) and joins its workers and blocking work. The capture
   waits for that until the bound passes — 2 s after the root stream ended,
   and never more than half the Job's cancel drain.
3. The owner draws the Executed phase and takes the inventory of its metric
   handles with the plan alive, so membership is final, then releases the
   plan, its context and its providers; only then are values frozen.
4. The Capture Outcome follows: `complete` for a succeeded Run past a proven
   barrier, `incomplete` (producers still running) when the bound passed
   first, `partial` for a canceled or failed Run, `notKept` when the
   frozen `runMetricsMib` is exceeded, freezing fails, or the reader
   canceled a succeeded Run while it was being kept, and `notCollected`
   with `off`. An ended Run's capture also stops at three quarters of the
   cancel drain. A panic in an operator's metrics or display is `notKept`,
   never a Run failure.

A cancel after step 1 stops only the capture, wherever it lands until the
capture is kept: during the barrier, during the wait for the runtime's last
cleanup once the bound passed (which can outlast it), or while the capture
is frozen and its segment written. The Run stays Succeeded with its Results
and plan phases, and its capture is `notKept` (canceled while keeping). A
succeeded Run keeps its capture at one Worker-local claim that the reader's
cancel races (`JobExecutionContext::keep_run_capture`), as a Generation's
publication races its cancel. Every succeeded Run takes that claim once its
segment is sealed or found absent, whether its capture kept metrics, kept
none or collected none, so a late cancel is answered alike: one that
arrives after the claim has nothing left to stop and is answered
`AlreadyApplied` (`kept`), the Run succeeding as it was kept and the WebView
reading the cancel as too late. The runtime keeps a Query Succeeded when the reader's own cancel
arrived after its adapter had its Results (closing the owner, revocation and
shutdown still cancel it). With `off` nothing traverses or freezes runtime
metrics and the Query runtime is dropped after the plan and providers, as
before. The runtime's shutdown is always joined before the adapter returns.

Every started Run then writes its Run Evidence segment through its Job
context's writer (ADR-0181 decision 3, held to its bounds by
[ADR-0183](decisions/0183-hold-a-runs-staged-evidence-to-its-limit.md)), a
succeeded Run's after its Results frame is encoded: the head, the plan phases
it keeps as operator graph v2 (`prisena-query::segment_plan`; the Executed
phase's nodes name the operator instances they draw), the operator,
observation and summary records its capture kept, and the end record with the
counts. The writer seals a segment whole or not at all. The frozen
`runMetricsMib` bounds the head, metric section and end; the freeze leaves
room for the head and end. The plan phases are held together to 16 MiB
besides each phase's own limits: each is kept in the executor's order while
it fits, one that would pass the bound is not kept, and a later one that fits
still is. The Worker's staged evidence (`stagedEvidenceMib`) counts every
byte of every pending segment — head, plan phases, metric section and end —
and no segment is staged past it: when it cannot admit the metric section
beside the plan phases, the capture is `notKept` (exceeds budget,
`stagedEvidence`, never a subset) and the segment holds the plan phases
alone, naming no instance; when it cannot admit every phase either, each is
kept in order while it fits; and when it admits not even the head and the
end, the Run has no segment. The pool stays at least 16 MiB above the per-Run
budget (`runMetricsMib + 16 ≤ stagedEvidenceMib`), so an empty pool always
holds a Run at its full budget beside its plan phases, unless the pool was
lowered after the Run's Job froze that budget. Evidence never decides a Run's
state: each phase not kept is named in the envelope's
`evidenceSegment.planPhasesNotKept` with the bound it did not fit
(`planPhases`, 16 MiB, or `stagedEvidence` and its limit); the Results'
coverage counts it among the Run's phases (`totalPlanArtifacts`) but not
among those kept (`retainedPlanArtifacts`); and a Run that kept no phase
states its plan evidence kinds `notRetained` (`planPhasesNotKept`). A
succeeded Run stages the segment beside its Results, or — with none — states
it absent (no byte, no chunk); a failed or canceled one stages it with an
envelope that has no `resultCoverage`, as an evidence-only result, or with
none ends with its failure alone. The Run envelope
(`prisena-query-run-envelope-v3`) states the Capture Outcome (`capture`) and
the segment's byte length, chunk count and record counts (`evidenceSegment`);
Metrics and Profile are available exactly when the capture keeps
observations. The Results frame (`prisena-query-run-result-v3`) carries no
plan evidence: the WebView reads every plan phase and metric of a Run from
its segment, a failed or canceled Run's evidence-only result included
([Results and acknowledgement](PLUGIN_NATIVE_LIFECYCLE.md#results-and-acknowledgement)).

Each Query owns a Tokio runtime for the complete adapter execute call.
`queryEngine.executorThreads` is frozen in its settings profile
(`settings.datafusion.<format>.v2`) and Run: 1 preserves the current-thread
builder; 2–16 creates that many async worker threads. The calling thread is
additional, as are nested blocking tasks (the existing maximum of 512 per
runtime) and result finalization on the main runtime. Dropping the Query
runtime waits for workers and blocking tasks before returning on every exit,
so capacity and terminal events still follow drain; a collected Run's
barrier drops it on a thread of its own and joins that thread before the
adapter returns, so there is no background shutdown either. `targetPartitions` separately configures DataFusion's partitions;
0 keeps its CPU-count default, even on the current-thread executor. Neither
setting is a process CPU or thread budget.

A `QueryTable` may also carry `metadata`: at most 16 more tables, registered
beside `data` in the order given, each a `MetadataTable` of a name and a
provider. A name is a lowercase SQL identifier (`[a-z][a-z0-9_]*`, at most 64
bytes) other than `data`, listed once; otherwise the executor refuses the
Query with `queryTableInvalid` before planning. These tables hold what the
Session retained and read no source: the SDK's `RetainedTable` takes a schema
and a closure, builds its one batch only when a plan scans the table, and
reads it in slices of the Query's batch size. `RetainedTable::projected`
builds only the columns the scan projects, in its order; a projection of no
column keeps the table's row count, so a `COUNT(*)` is still answered from
it. `RetainedTable::new` builds every column and lets the plan project them.
Both plan a `MemorySourceConfig`: nothing is streamed, cached across scans
or filtered and limited at the table. The Job's source binding and
the guard's final Revision check are unchanged, so a statement that reads
only metadata still fails when the file changed after Open. Parquet registers
`row_groups`, `column_chunks` and `pages` (`prisena_parquet::metadata_tables`),
each built column by column for the scan's projection:
one row per retained Row Group, Column Chunk and Page, with the readings the
Inspection pages state under SQL names, and `NULL` where the footer or a Page
header declares none. A plugin states the same tables at Open with
`document_support::query_tables(&tables)` in `DocumentOverviewV1::query_tables`:
each name with its columns, as `query_columns` names `data`'s. The Run header's
`tables` names the Session tables the statement's plan read, subqueries
included: `data` first, then the others in registration order. A read of
`information_schema` alone names none. Planning refusals fail `queryPlanningFailed`,
engine failures `queryExecutionFailed` or the recorded source failure. Typed
SQL-parser and schema planning errors may include the bounded public detail
described in [Operation failures](PLUGIN_NATIVE_LIFECYCLE.md#operation-failures); other engine failures retain their fixed code. Plugins never
see SQL and define no Run type.

A table plugin whose Query is funded from original P/W (ADR-0198,
ADR-0200–0203) never registers a `RetainedTable`: its batch would be the one
unpaid payload in the Query. It uses `prisena_plugin_sdk::metadata_table`
instead (ADR-0234):
- The plugin lends its retained rows through `RetainedRows`: fixed
  `MetadataColumn`s (a SQL name; `Utf8`, `UInt64`, `Int64`, `Boolean` or
  `TimestampMillis` in UTC; nullability) and `MetadataCell`s borrowed in
  place. A cell of another type, or `NULL` in a column that is not nullable,
  refuses the scan.
- `funded_metadata_table(name, rows, &planning)` makes the provider on the
  Query's original P after the binder admits it, paying the provider and its
  schema first (`funded_metadata_table_bytes`). The schema's hold,
  `FundedMetadataTable::values`, joins `data`'s through `combined_value_owner`,
  and the guard returns that one owner from `retained_value_owner`, so a result
  can keep the schema through Results encoding (ADR-0222).
- A scan prices its whole batch exactly before it builds anything: every
  buffer's storage, its custom owner and Arrow's buffer control, the arrays,
  the column and slice vectors, and the copied projection. It reserves that
  from the same P, then builds every column. Each buffer owns the payment, so
  the batch stays paid until its last alias drops, wherever that alias lives.
  A scan that P cannot cover fails with the funding refusal and builds
  nothing. DataFusion applies the projection; its plan bookkeeping stays its
  own framework boundary.
- Open states the same tables with `metadata_table::describe`, at the price
  `describe_bytes` names.

Delta registers `files`, `tombstones` and `history` this way beside an
admitted `data`: one row per active Add, Remove tombstone and captured JSON
commit, with the readings the Files, Tombstones and History pages state.
Paimon registers `snapshots`, `schemas`, `manifests` and `files`: the
selected Snapshot, each captured schema, each manifest-list record and each
active data-file declaration. Hudi registers `timeline`, `properties` and
`files`: each active timeline member, each `hoodie.properties` occurrence and
each held base (or MOR log) file; a timeline row re-reads its name's
declaration without allocating. A Session with refused rows has no Query and
states none.

A binder whose P is a policy ceiling, like Delta's, pays the tables from its
headroom. A binder whose P is exact or composed, like Paimon's and Hudi's,
adds the tables' bill before admitting it: `funded_metadata_table_bytes` for each table,
`metadata_scan_bytes` times the scans it admits (Paimon admits four of each
table at the Query's batch size), `combined_value_owner_bytes`, and the
guard that returns the combined owner. Hudi's Open also states `data`'s
column hints from its declared schema when the `_hoodie_` meta columns are
stored: those five, then the declared top-level fields.

A table plugin's landing Rows block names the columns its whole-table
Preview reads, before the read, as Parquet's names its file's top-level
columns: Delta's top-level fields, Paimon's bound columns and Hudi's stated
`data` columns, each kind a number, a boolean or text by its declared type
(`document_support::columns_hint`, `hint_kind`). A name that could not be a
label, or that repeats, leaves the block with no hint rather than a misstated
one. A file's or slice's Rows block, like a Parquet Row Group's, states none.

Database producers opt into `queryTableLayout: "schemaQualified"`. The generated
Query callback then returns `QueryBinding::Schemas(QueryCatalog)` through
`DefaultFormatAdapter::query_binding`; the default hook wraps existing
`table_provider` results as `QueryBinding::Data`. The declaration's closed
`QueryTableLayoutV1` is frozen before the actual SessionContext/TaskContext is
created and must match the returned binding. A schema-qualified Query has no
injected `data` table or engine `information_schema`: source schemas named
`public`, `datafusion`, `system` or `information_schema`, and a source table
named `data`, retain their ordinary source identities.
The layout-owned `datafusion.catalog.information_schema` option cannot be a
plugin switch: the generator, native catalog admission and settings decoder
refuse it. The context constructor reapplies the layout policy after all
declared engine assignments, before the actual TaskContext is created.

`QueryCatalog` carries at most 256 `SchemaQueryTable` providers, the common
Revision/profile facts and one aggregate `QueryTableGuard`. Each raw schema
and table component is 1–1,024 UTF-8 bytes without control characters. Exact
duplicate pairs, oversized names/counts and layout mismatches refuse the whole
binding; an empty set is valid. `query_registration.rs` admits one common
facts/guard owner and registers components programmatically, without parsing,
splitting or normalizing SQL strings. Only the fresh context's known-empty
default schema may be merged; an existing provider is never accepted as a
replacement. All providers keep the same actual Query resources and existing
stop, drain, final-source and account-zero duties. Registration itself does
not authorize source reads, qualify a native reader or create P/W credit.
SQL identifiers follow DataFusion semantics; quoting preserves source spelling.
This layout does not promise another database engine's case-folding dialect.

Run `tables` remains a bounded list of opaque evidence labels: legacy names
remain unchanged; catalog labels quote and escape each component separately
as `"schema"."table"` (at most 4,101 UTF-8 bytes, at most 256 labels). The
actual logical plan, including subqueries, is intersected with full resolved
catalog/schema/table registration keys. Aliases and self-joins are deduplicated
in registration order; `SELECT 1` reports no source relation. Reading a real
source `information_schema.tables` reports that source relation.

The Open overview's optional Rust-owned `queryCatalog` states the same callable
relations, raw column-path components and an optional explicit default relation.
It is mutually exclusive with legacy `queryColumns`/`queryTables`; a present
empty catalog means zero tables. Unknown defaults, duplicate relations/paths,
more than 4,096 column paths in total or paths deeper than 16 components refuse
the Document. Raw hint text and canonical encoded catalog JSON each have a
1 MiB ceiling, independent of the Open result's existing transport bound.
`document_support::query_catalog` derives hints from provider schemas and fails
rather than truncating a callable catalog. Lists/maps create no invented member
path. Catalog completion quotes components without guessing a default table
from SQL text or merging unrelated page/window hints. An explicit default
starts `SELECT * FROM "schema"."table" LIMIT 100`; absent defaults, including
empty catalogs, start `SELECT 1`. These neutral interfaces select no DuckDB
dependency, provider or native row authority.
Catalog help pages 32 relation labels at a time. Its caption and pager remain
visible while the names alone scroll, including the focused paging control
after keyboard opening; Escape returns focus to its trigger.

To write such a table, keep each column's SQL name, Arrow type, nullability
and the function that builds it from the retained rows in one list, and derive
the schema from that list, as `prisena_parquet::metadata_tables` does. A field
list kept apart from a builder chosen by schema index can put one reading
under another column's name with no error. Arrow checks a batch's structure
against its schema (column count, lengths and row count, types) and a
non-null field's nulls, but it cannot tell whether a column of the right type
and nullability holds the reading its name states. The closure given to
`RetainedTable::projected` builds only the columns it is asked for, in that
order, a repeated column once; for no column it returns a batch of zero
columns that keeps the row count (`RecordBatchOptions::with_row_count`), from
which DataFusion answers `COUNT(*)` by statistics (`PlaceholderRowExec`) and
builds no array. Tests to start from: the `metadata_tables` tests in
`prisena-parquet` compare every projection (reordered, repeated, empty, past
the schema) with the whole table, show a column is built once and only when
named, and read each column by its name against the footer and offset index
as parquet-rs reads them apart from the Open, on the tracked fixture and on a
file written at test time whose Row Groups and columns differ; the Parquet
native crate's `projected_metadata_tables_read_what_whole_tables_read` runs a
SQL corpus over projected and whole tables; the SDK's
`a_projected_table_builds_only_what_a_scan_projects` and
`a_projected_table_keeps_the_projection_semantics_of_a_whole_one` hold the
provider. The Parquet metadata Query test checks the plan and `sourceChanged`
through the Host. [Parquet metadata Query test](../plugins/formats/parquet/native/host_tests/metadata_query.rs)
The SDK has no column-list type: one plugin has such tables.

A build configuration with `testControls: true` that compiles Query also
compiles the Worker feature `query-test-controls`: a statement beginning with
`/* prisena-test:hold */` holds until canceled (at most 120 s, then
`queryHoldExpired`), one beginning with `/* prisena-test:fail */` fails with
`queryInjectedFailure`. The development configurations set it; `default.json`
never does.

### Generation

A Generate operation receives `DelegatedOutputAuthority`: one normal child
name under a parent the Host authorized for that Window, delivered as the
directory descriptor the Host holds; its canonical path is display text
([ADR-0166](decisions/0166-deliver-generation-output-parents-as-opened-descriptors.md)).
The Worker checks the descriptor's identity, creates an exclusive hidden
mode-0700 staging directory relative to it, validates the complete output set
by walking from the staging descriptor and publishes once by a same-parent
no-replace rename. A plugin's `GenerationExecutor` receives the staging
directory as a `GenerationStaging`, never a path: `directory()` for a writer
that creates relative to it, `create_file(relative)` to create a new file
(missing parents created, never through a link) and `open_file(relative)` to
read one back. Parquet's writer creates its files with `mkdirat`/`openat`
and reads each back through `open_file`. The confined Worker may write there
only under the sandbox extension the Host issued for the Job
(`DelegatedOutputAuthority.sandbox_extension`, ADR-0167); without one it
refuses the grant, and if the directory moves during the Job its writes fail.
Every fallible step precedes the publication claim. That includes the result
envelope the Job will report (its outputs, totals and binding): the Worker
builds and validates it, as JSON of at most the result envelope budget of
60 KiB (`MAX_GENERATION_RESULT_ENVELOPE_BYTES`, see
[the Job channel](PLUGIN_NATIVE_LIFECYCLE.md#the-job-channel)), before it claims. An envelope past the
budget fails the Job `resultTooLarge` (`result-envelope`) with nothing
published and the staging removed. The 64 outputs and 512-byte paths a plan
may state can exceed the budget, so it is the bound that binds first. After
the rename nothing fails the Job.
Cancellation and publication race at one
Worker-local claim; the disposition is `notPublished`, `published` or
`unknown`, and nothing retries, adopts, overwrites or deletes after a lost
race. A forced exit can leave an unpublished staging directory, which no later
epoch scans for. See [Data Generator](DATA_GENERATOR.md).

## Optional local LiveRead resource accounts

[ADR-0204](decisions/0204-retire-local-live-read-accounts-before-terminal-capacity.md)
owns the runtime-minted account and terminal retirement.
[Proposed ADR-0206](decisions/0206-lend-one-actual-local-live-read-engine-context.md)
adds the optional actual local engine context/callback mechanism. The finite
Delta/Iceberg normal factories now select Some profiles as recorded above.
The plugin guides record local LiveRead qualification for [Paimon](../plugins/formats/paimon/README.md#local-liveread-qualification) and [Hudi](../plugins/formats/hudi/README.md#local-liveread-qualification).

The mechanism alone grants no row authority.

The generated Functions hook `local_live_read_profile(&self, operation_key)`
returns `Option<LocalLiveReadProfile>`. The SDK profile combines
`resources: LocalExecutionResourceProfile` with `execution: LocalExecutionOptions`.
Options are typed `executor_threads: u64`, `target_partitions: usize`,
`batch_size: usize` and `enforce_batch_size_in_joins: bool`. Assembly resolves and
validates the combined hook once for selected validated declarations, outside
runtime/account locks, and caches it in those declaration values. The generated
Plugin forwards it; the engine-free runtime's same-named hook returns only the
cached resource core. No parallel hook, registry or Query settings snapshot is
introduced.

Threads retain the existing1–16 domain; partitions and batch size must be
nonzero. The prepared SessionConfig keeps recursive CTEs disabled. Local contexts
disable disk spill. These options accept no arbitrary engine-key list or scratch
choice and define no production numeric default.

A selected start owns both ordinary LiveRead and local slots, including
credential wait. Only launch issues the real JobRecord-owned account handle.
The Worker checks Job/Worker/epoch/core identity and builds the actual local
runtime and finite pool; SDK `PreparedLocalContext` uses the cached config and
that runtime/pool to create the one Session/task. Its private origin retains the
original 2 analyzer/25 logical/21 physical rule Arcs and planner Arc. The generated
synchronous callback still borrows `LocalLiveReadContext` outside block_on and
uses those actual resources. `with_current_default_state` checks current original
Session/task/runtime/pool/config/planner/rule identities under a nonblocking read
borrow; StateBusy refuses and the closure must not re-enter raw Session methods.
`validate_snapshot_origin` checks an owning read_table Snapshot before immutable
use. Neither method proves arbitrary mutation history or authenticates a Job;
Worker admission remains separate. Raw Session negative controls remain valid,
and restoring the same original Arcs is accepted. The fixed witnesses add inline
storage/Arc retention; on every callback outcome they drop with task/Session
before the actual runtime joins. Owning aliases retain their existing account
obligations. The default callback stays unsupported and None constructs no local
engine context. [Scoped proof](research/delta-logical-origin-components-20261025.md).

The existing memory-pool transaction composes one private Query/Local account
choice. The inner pool and authoritative local account observe the same
reservation; this grants no second allowance. Fallible account refusal rolls
back prior growth. Infallible growth remains honestly counted before an overrun
fences the epoch. The finite core is not an allocator/transient-memory or RSS
bound. Query constructors, settings/cohort/weight, executed-plan identity and
Run evidence remain governed by the existing Query path.

On callback success, failure, cancellation or unwind, the caller drops retained
context/task owners and joins the real runtime before returning the original
result/failure or resuming the original panic. The Job runtime then seals zero
bytes and registrations before result preparation and closes before either slot
returns. Leaks, faults or stale mutation fence the epoch with truthful counts;
an empty unlaunched credential exit can close directly. Timeout/background
shutdown does not substitute for actual queued/running work cleanup.

The actual blocking outcome owns one optional unwind-payment slot. A local
callback may call `LocalExecutionHandle::retain_unwind_payment(original_arc)`
with its already-funded original payment before fallible source work; this
creates no credit and copies no payload. The outcome holds the slot strongly,
the handle references it weakly, and the slot references Account weakly, avoiding
a strong payment→pool→handle→slot→payment cycle. Duplicate installation returns
Capacity and preserves the first owner; closed/late installation is an invariant
fault that fences the epoch. Payload/payment release happens outside slot,
account and runtime-state locks; pass no Job/control/Scope back-reference.

For local unwind, the outcome retains the exact original `Any` panic payload,
drops it first, then closes the slot and releases the same original payment.
Discarded/abandoned outcomes also drop their contained payload/result before that
payment. An ordinary `AdapterResult` or failure moved out of the outcome closes
the slot immediately: escaped schema/buffer/error aliases still need their own
original payment owner. This mechanism does not automatically fund arbitrary
ordinary results or arbitrary panic destructors. Open/LiveRead have no execution
timeout; the real Tokio timeout/discard unit probe is framework evidence only.
The new slot/control/handle/backend Layout remains unqualified for native P/W
admission. [Unwind compatibility checkpoint](research/worker-resource-integration-checkpoints-20261027.md#unwind-compatibility-checkpoint) records the native evidence.

The producer still owns nonblocking stop-on-Drop before source activity, stop on
failure/cancel/unwind, actual producer drain and final Required source validation
before success. Original covered Session, P/W/control/Arrow/error credit must
survive every real last alias. Source quiescence, runtime join and account zero
are separate gates. Detached bounded rows keep the existing result budget.

`QueryPlanningOwner::control_bytes()` performs pure Layout arithmetic for the
controls that `admit` itself withholds; it creates no registration, source or
credit and chooses no P allowance. The shared Worker Snapshot tests retain
the real read_table/SessionState clone route and observe original payment,
one-less refusal and owning-error last aliases.
[Current Snapshot ownership and gates](../crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/README.md)

[Local Snapshot qualification](research/worker-resource-integration-checkpoints-20261027.md#local-snapshot-qualification) preserves the source-bound context checks.

## Shared Query resource policy

[ADR-0169](decisions/0169-share-query-resource-reservations-by-worker-cohort.md)
adds two of the 22 Worker Job settings: `queryMemoryMib` (null or
256–65,536 MiB) and `queryExecutionUnits` (null or 1–256), both default null.
They share reservation capacity/weighted execution within one plugin's Worker,
retain per-Query memory/spill settings and have nextAdmission cohort timing.
Changes ACK target promptly while effective/draining are read separately; all
old nonterminal Query Jobs finish before the latest target activates. New
Queries are rejected while draining; other classes and old result claims remain
available. A queued old Query larger than the new target keeps the old effective
capacity, so it cannot strand the barrier. A new weight larger than target is
rejected explicitly, without clamping.

The assembled adapter owns the common runtime's single neutral memory ledger.
The engine supplies the pure validated executorThreads weight and composes the
existing local pool with an account in its RuntimeEnv. `try_grow` enforces both
limits transactionally; `grow` accounts overcommit as DataFusion requires.
Infallible overcommit pauses new Query admission/starts and shrink wakes the
queue. Query result preparation/normal terminal/permit release require zero
reservations and registrations after all engine owners and the Query runtime
have been released. Accounting faults fail the epoch, retaining truthful counts.

Window FIFO/rotation uses bounded bypass for heads whose weight cannot fit:
max(P−1,0) actual starts for the then-pending P Windows, including credential
wait, then hold capacity for the protected head. New arrivals cannot renew it;
other classes continue. Resource activation/disable, target withdrawal and an
actual Query concurrency change reset protection; a pending target preserves it.

The common Run envelope is `prisena-query-run-envelope-v3`, with frozen cohort,
resource revision, limits and execution weight, the Run's Capture Outcome and
its evidence segment's counts; `resultCoverage` is present exactly when the
Run succeeded. Usage is a separate typed
policy-ACK resource report, scoped to producer/exact epoch/current revision and
ordered by reading sequence; unavailable readings are unknown. The 24 KiB
settings snapshot, 60 KiB result envelope and 64 KiB complete control-message
bounds stay unchanged. No engine enters the Host/contract/common runtime.
These limits do not cover Session retained evidence, metadata arrays, decode
buffers, results or RSS; execution units are not CPU quota or total threads.

Opening & Resources summarizes configured target capacity, each acknowledged
Worker's effective capacity, reserved memory/execution units at its last ACK,
and applied/draining/overcommitted status. It states that capacity is a limit
and use is not a live sample; unavailable is never zero. Disclosure retains
complete producer/entry/epoch/cohort and target/effective revision identities,
the real reading sequence, exact byte counts and policy details. Refresh still
performs the existing explicit settings read and projects the returned ACK;
presentation adds no polling, settings or Worker protocol.
