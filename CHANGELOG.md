# Changelog

## 2026-11-16

- Scope `main` to local filesystem work. Keep the remote storage implementation
  and Stage F draft on `remote-storage-development`. [ADR-0293](docs/decisions/0293-maintain-local-filesystem-on-main.md)


All notable project changes are recorded here. The project follows semantic
versioning in intent, but `0.x` releases may make incompatible changes while the
interfaces are still experimental.

## Unreleased

- Make the checked ORC reader's documented Clippy gate lint the vendored
  crate: `cargo clippy` never reached that path dependency. The gate now
  compiles the `checks` harness with `clippy-driver` as the compiler wrapper
  on its exact lockfile, allowing four style lints only because they fire in
  unmodified upstream lines. The reader's own stream-kind check now reads the
  raw value, as metadata admission does; prost's getter had mapped an unknown
  kind to the default, so the check could never fire (metadata admission
  already refused unknown kinds).

- Move the engine to DataFusion 56.0.0 with Arrow/Parquet 60.2.0 and
  `object_store` 0.14.2.
  Parquet Open reads files the 60.x writer marks with IEEE 754 column orders,
  NaN counts or the `FILE` logical type. Query keeps refusing `SHOW`
  statements, which DataFusion 56 would otherwise answer, and newly plans ASOF
  joins. Paimon's metadata decoder uses Zstandard 1.6.0. The checked ORC
  reader builds on Arrow 60 unchanged; the checked Avro reader is re-based on
  the published `arrow-avro` 60.2.0, which fixes its sync-marker defects
  upstream. Iceberg moves to official core and provider revisions built on
  DataFusion 56, with its checked patches re-applied and its quotes
  re-derived. The Delta Lake plugin is paused under `plugins/paused/delta`
  until `deltalake-core` publishes a DataFusion 56 release; no build can
  open Delta tables meanwhile.
  [ADR-0301](docs/decisions/0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)

- Show the dictionary index each value was looked up by on a
  dictionary-encoded Parquet Page. The **Physical entries** Tool gains a
  **Dictionary index** column beside the physical-value ordinal, the value
  provenance a dictionary-index step, and the value stream's byte range its
  index bit width. The indices are decoded from the Page's own value stream,
  never inferred from a value: a `PLAIN` fallback Page has none, and a stream
  that does not decode as one index per present value says why and keeps the
  values. The admission crate's checked RLE/bit-packed walk moves into its
  default protocol layer, which the physical reader now shares unchanged.
  [Inspection contracts](docs/agents/inspection-contracts.md)

- Open local `.parquet` and `.pq` files from Finder. The default macOS bundle
  appears in **Open With** and can be chosen as the default for double-clicks.
  [Finder usage](docs/USER_GUIDE.md#open-a-file)

- Report vulnerabilities through GitHub's private vulnerability reporting.
  [SECURITY.md](SECURITY.md#reporting-a-vulnerability) describes the report,
  the best-effort response and disclosure; secret scanning and push
  protection are on.

- Link the project website, [prisena.app](https://prisena.app), from both
  READMEs; the Chinese README links its Chinese page.

## 0.1.0 - 2026-11-30

- First release. Its attached build is the default product, Parquet only,
  for Apple silicon Macs with macOS 26 or newer. The build is not signed with
  a Developer ID or notarized.

- License Prisena under the [Apache License, Version 2.0](LICENSE).
  Contributions are accepted under the same terms. Every Cargo workspace
  package and the plugin scaffold declare the license and the repository,
  and none can be published to crates.io.

- Rewrite the README as an introduction: what Prisena is for, a format and
  storage status table, a shorter quick start and current limitations. Usage
  details, gestures and keyboard shortcuts move to the new
  [User guide](docs/USER_GUIDE.md). Add a
  [Simplified Chinese edition](README.zh-CN.md) and screenshots of the
  Overview, a Page's bytes and a query Run, captured from the Browser Mock by
  `bun run readme:screenshots`.

- Make Cancel the default in the native SFTP host-key and FTPS certificate
  sheets. Return and Escape cancel the review.
  [#1248](https://github.com/prisena/prisena/issues/1248)

- Propose how Delta, Paimon, Iceberg and Hudi tables could be read on HDFS
  and S3: a table range scope per Job, Sessions pinned to the opened version,
  new budget axes, Delta first and eight decisions for the owner. Nothing is
  implemented. [Design](docs/research/remote-table-formats-design-20261125.md) ·
  [#1097](https://github.com/prisena/prisena/issues/1097)

- Read only Page-header windows during remote Parquet Open. HDFS and S3
  Opens no longer transfer the bodies of large Pages, and up to eight Column
  Chunks are scanned at once over the Range Channel. A file larger than the
  512 MiB Open allowance now opens when its Page headers fit.
  [#1257](https://github.com/prisena/prisena/issues/1257)

- Open SFTP Parquet files through bounded Host-captured copies in the
  remote development build. Preview, Page reads and SQL share the copy's
  SHA-256 Revision and read-only descriptor.

- Browse saved FTPS directories in the remote development Explorer. MLSD
  streams bounded windows through Host Storage Access and reports coverage
  after authenticated transfer completion. Cancellation retires the data
  socket and bounds cleanup of the original control connection.

- Restore native FTPS Connections, password entry, certificate confirmation,
  and literal mounted path checks in the remote development build.

- Restore the FTPS Storage Access backend for explicit and implicit TLS,
  certificate observation, MLST and bounded MLSD. The native FTPS Connection
  and Explorer integration is tracked in [#1245](https://github.com/prisena/prisena/issues/1245).

- Enable SFTP Connections, native credential and host-key sheets, mounted
  path checks and read-only Explorer browsing in the remote development build.

- Restore the pinned loopback S3 fixture and its protocol checks.

- Verify native HDFS XML import, Active NameNode failover and Parquet reads
  after a DataNode stops.

- Show erasure-coded HDFS files and encryption-zone files in Explorer with
  distinct refusal reasons for Open and live reads.

- Define Browser v2 evidence and terminal Open refusals for the two unsupported
  HDFS file layouts.

- Import Hadoop client XML into an editable new HDFS Connection draft.

- Verify hostname-based reads on stock HDFS after a retained DataNode stops.
  Prefer the advertised IP within the authorized hostname's DNS answers.

- Enable ordered NameNodes in native HDFS Connections and show the responding
  endpoint in Checks and the file Revision.

- Add bounded NameNode failover to the HDFS client for correlated Standby
  responses and connection failures, preserving the original protection.

- Add a stock two-NameNode, three-DataNode Hadoop fixture with verified
  NameNode failover and replicated Parquet reads after a DataNode stops.

- Enable protected stock Kerberos HDFS Open, Preview and SQL from native
  Explorer. Show observed DataNode protection and cipher for file reads.

- Carry stock Kerberos HDFS reads and their observed DataNode protection
  through the Host Range Channel. Verify paired Parquet reads in a confined Worker.

- Add stock HDFS DataNode AES/CTR negotiation, NameNode encryption-key
  mode and privileged-port handling to the opt-in transfer client.

- Implement bounded stock HDFS DataNode block-token authentication, integrity
  and 3DES privacy in the opt-in transfer client.

- Add stock Hadoop fixture profiles for secure DataNode block tokens, AES/CTR,
  and transfer encryption keys, verified against the fixed Parquet oracle.

- Keep HDFS projection batches within Browser capacity when stock Hadoop
  returns a full NameNode listing page.

- Measure HDFS Browser first-window and paging behavior against stock Hadoop
  directories with 10,000, 100,000, and 1,000,000 entries.

- Record the Paimon retained projection audit and close the table memory
  rollout at its first no-go.

- Use the armed Delta development Worker ceiling for the optimizer's
  temporary filter decisions in Delta Query.

- Use the armed Delta development Worker ceiling for temporary Preview Rows
  encoding. The checked source and fixed output retain their original owners.

- Extend the armed Delta development Worker model path to captured Actions,
  including its original byte windows.

- Use the armed Delta development Worker limits for CDF model and validation
  scratch, with the original encoded-owner payment and reply gate.

- Check the Delta development Worker’s 48 MiB Rust request threshold at
  existing work checkpoints. Refused operations keep their Sessions live.

- Add the Worker Memory Ceiling to the explicit Delta development trial.
  Report allocator and footprint stops with the affected epoch and Retry.

- Route shared format navigation through the generated catalog. Verify
  maintained Markdown links and Architecture and Plugins line budgets in
  `verify-local.sh`.

- Link the Worker adapter, native lifecycle and diagnostics contracts from
  the plugin guide. Move source-bound checkpoints to their owning guides.

- Route format implementation records to their owning guides and move Storage
  Browser architecture to its dedicated guide.

- Generate the format catalog from plugin declarations and named build
  selections, with links to each plugin's guide.

- Measure allocator overhead and watchdog overshoot for the development
  Worker Memory Ceiling. Record the proposed Delta CDF pilot limits and
  acceptance criteria in [ADR-0296](docs/decisions/0296-pilot-a-development-worker-memory-ceiling.md).

- Show actionable English failure copy for the default product. Failure
  details retain the original Code, Subject and Origin.

- Generate a checked failure-code inventory from Rust producers and derive
  the default product subset from its build selection.

- Retain fixed Paimon reasons for funded Query and Preview setup, source
  retirement, bounded field projection and held footer failures. Finish
  removing legacy cause-discard exceptions.

- Preserve fixed reasons for Iceberg retained JSON, held footer, Complete
  Document encoding and funded Preview and Query failures.

- Preserve fixed Hudi Preview, source verification and Document encoding
  reasons at their original failure boundaries.

- Retain fixed Delta causes for Preview, held-source validation, Raw UTF-8
  and local execution origin checks.

- Preserve fixed Worker runtime reasons for Generation I/O, result validation
  and blocking result preparation failures.

- Report bounded I/O and JSON categories in Host Worker startup diagnostics.

- Retain fixed shared Worker explanations for Query configuration, result
  encoding and Run Evidence staging failures.

- Preserve fixed SDK explanations for held-source I/O, result encoding,
  local runtime setup and funded Rows admission.

- Verify Kerberos Connection and Path Checks, Explorer ticket reuse and Vault
  lock recovery across the stock metadata fixture matrix.

- Add a managed stock Kerberos NameNode and KDC fixture for the three
  NameNode protection levels and AES ticket enctypes 18 and 20.

- Enable stock Kerberos Connection and Path Checks and directory browsing in
  the macOS development selection through the native Vault resolver.

- Pause HDFS Storage Session admission for the rejected Kerberos Binding and
  reopen it through a successful explicit Connection Check.

- Reuse Kerberos TGT and NameNode tickets in the metadata-only Storage Access
  backend, refreshing expired tickets for later operations and discarding the
  cache when the Session drains.

- Carry the actual negotiated NameNode protection and verified Kerberos ticket
  facts from completed RPCs into the Host Storage Access projection.

- Set up or unlock the credential Vault and import or replace a keytab from
  the Kerberos Connection form in the macOS development selection.

- Save validated HDFS keytabs from a native owner-Window picker to the
  encrypted Vault, with Settings mirror protection and deferred cleanup.

- Restore the native HDFS Vault payload format and prepare keytab imports and
  replacements against the original Settings and Connection identities.

- Use the stock Kerberos NameNode's negotiated authentication, integrity or
  privacy stream for bounded, correlated read-only RPCs.

- Negotiate authentication, integrity and privacy from signed NameNode SASL
  offers and enforce the configured minimum and negotiated record bounds.

- Start checked NameNode GSS contexts from Host-owned tickets for all four AES
  enctypes, with bounded initial tokens and terminal AP-REP validation.

- Bind HDFS keytab login to the original Credential Binding and use bounded
  TCP exchanges to try the configured KDCs in order.

- Verify the stock HDFS provider's same-realm ticket exchanges and fixed
  refusal reasons for AES enctypes 17–20 against an isolated MIT KDC.

- Restore the pinned `krb5 1.0.0` source and verify version 2 keytabs for the
  configured HDFS principal and AES enctypes 17–20.

- Restore Host-owned credential protection and native AppKit controls in the
  remote development selection, using the pinned SQLCipher 4.19.0 source.

- Document the stock SIMPLE paired macOS run-sheet, the live HDFS security
  boundary, the opt-in Parquet scope and the first native acceptance.
  Archive the earlier controlled DataNode, Reader, accounting and
  implementation records.

- Classify DuckDB's paid Query refusal paths and retain fixed Developer Detail
  for catalog admission and drain failures.

- Preserve eligible local Parquet Open, Query and Generate causes and
  classify the existing projection and read-limit refusals.

- Retain Avro's row-schema explanation and classify Query schema mismatch
  and decoder stop causes at their existing adapter boundaries.

- Check the remaining `legacy` cause counts against regional ceilings and
  preserve the eligible local cause if CSV Preview reader construction fails.

- Show bounded Development Notes and unclassified panic messages in the
  Worker Log for verified local development callbacks. Keep the original
  Job outcome, panic payload ownership and Window-scoped export.

- Check new-format scaffolding with an isolated Extension Probe and
  run the first Worker gate in five selections for a clean plugin addition.

- Add `bun run plugin:new` to scaffold a local file or directory plugin
  with an SDK adapter, sample, Driver and optional source-metadata Query.

- Use the SDK's source-reference check and result constructors in DuckDB.
  Keep the Host lease and original Covered Session admission.

- Use the SDK's Parquet result constructors, source-reference binding and
  generated Session release.

- Use the single-file SDK defaults in ORC while retaining its checked source,
  its bounded index reads and its first source failure during Query.

- Use the local-file SDK defaults and streaming Preview window in the Avro
  adapter. Share Query producer draining, Session release and result encoding.

- Use SDK defaults for CSV Session binding, bounded Preview windows, the
  descriptor-backed Query table, Document construction and Session release.

- Add a digest-pinned stock Hadoop SIMPLE fixture for automated browsing,
  cross-block reads, Parquet parity and source-change checks.

- Generate a default Browser Mock recording from a plugin's conformance
  Driver, including its Open, retained projections, first Rows windows and
  count Query.

- Open regular SIMPLE HDFS files through the Parquet Range Channel in the
  remote development build. Add Open As, Preview and SQL, report observed
  protection and fence live reads against file changes.

- Move Delta's ordinary table Browser Mock recorder into its Host tests.
  Dispatch every existing recorder through generated registration.

- Restore directory browsing and Connection and Mounted Root Checks for SIMPLE
  HDFS in the remote development build. Show observed protection and mark
  unencrypted links.

- Move Iceberg's selected-metadata Browser Mock recorder into its own Host
  tests.

- Move Hudi's provenance-checked COW Browser Mock recorder into its own
  Host tests.

- Add the HDFS Storage Access backend with NameNode connection reuse,
  complete file witnesses and bounded cross-block reads.

- Move Paimon's append-fixture Browser Mock recorder into its own Host tests.

- Restore the bounded HDFS NameNode and DataNode clients for SIMPLE
  authentication and unprotected block reads against stock Hadoop.

- Restore Connections on the remote development selection. Save SIMPLE HDFS
  Connections and mounted paths, preserve legacy records, and write settings
  schema 9 only while an HDFS V2 Connection exists.

- Move DuckDB's Browser Mock recorder and native catalog assertions into
  its own Host tests.

- Move Parquet's Browser Mock recorder into its own Host tests, including
  its paired-Worker failed Open recording.

- Move ORC's Browser Mock recorder and its extra Stream pages into its own
  Host tests.

- Add v12 plugin declarations and an opt-in Range Channel backing for
  Parquet Open, Preview, Page detail, Page bytes and SQL.

- Add the native loopback development selection and its read-only Parquet
  File command.

- Move Avro’s Browser Mock recorder and lazy Bytes requests into its own
  Host tests.

- Discover plugin-owned Browser Mock recording entries in the generated
  Host test registry. CSV runs its existing recording through that entry.

- Let plugin test drivers declare a named shared conformance exception with
  a reason. Preflight still requires a valid request for each operation.

- Run deterministic fixture mutations through each standalone format's
  compiled Open and Session operations.

- Check held table member revisions and Document Rows window boundaries
  through the shared Host conformance harness.

- Extend shared conformance to directory LiveRead cancellation, Session
  ownership across Windows, and recovery after reaching the Session limit.

- Check canceled Open publication and standalone-file LiveRead through the
  shared Host conformance harness.

- Check in-place changes and rename-over for standalone-file LiveRead and
  Query cases through the shared conformance harness.

- Give every operation conformance case reusable request data and preflight
  it across the compiled catalogs before dispatch.

- Derive frontend bundle profiles and support temporary `--plugins`
  development selections. Keep CSV's Open messages in its own catalog.

- Generate Worker plugin features and optional native dependencies from
  plugin sources. Discover plugin-owned leaf crates in Cargo registration.

- Report each plugin CLI step's wall time, Worker timing, observed progress
  and result bytes. Add a compact `--timeline` text report.

- Serve remote range Jobs through the Host storage layer and gate publication
  on start and final Revision Witness checks. Verify the path with loopback.

- Add Range Channel v2 and the Worker's per-Job range client. The paired
  protocol v4 replaces the dormant Reader supply.

- Add the engine-free Storage Access Layer, with session lifetimes, operation
  and process limits, and a non-networked loopback backend for development.

- Specify the planned Host Storage Access Layer, private Range Channel v2
  and HDFS Connection configuration V2 for the remote storage restart.
  [Architecture](docs/ARCHITECTURE.md#storage-access-layer)

- Add `--inherit-stderr` to the standalone plugin harness for raw stderr from
  a confined Worker.

- Retain bounded, labelled unclassified causes in local development Query
  failures and their Workbench and CLI details.

- Explain unknown Query tables and rejected write statements with public
  planning diagnostics. Show the matching guidance in the Workbench.

- Report generic Query execution and memory failures at the engine mapping
  site while preserving the priority and origin of a source failure.

- Record the owner's direction for restarting remote storage on `main`:
  unmodified HDFS clusters whose protection the client follows
  ([ADR-0297](docs/decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md)),
  one Storage Access Layer in the Host with a per-Job Range Channel to Format
  Workers ([ADR-0298](docs/decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)),
  and operation envelopes with process limits
  ([ADR-0299](docs/decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)).
  Decisions and the [restart plan](docs/research/remote-storage-restart-plan-20261119.md)
  only; no remote capability is implemented.

- Isolate selected Worker Host-test dependencies and share the CSV engine
  build across the Worker, CLI and Host tests.

- Record the format extension plan, review baseline and development
  diagnostics policy in [ADR-0295](docs/decisions/0295-admit-unclassified-local-development-diagnostics.md).

- Add a Format Plugin authoring walkthrough and route format evidence to
  the owning plans.

- Match the private payload schema fingerprint from Worker discovery during
  startup and Retry. Adapter-only rebuilds can recover a failed development
  Worker with the same build identity and catalog.

- Share Avro Open Session publication and Document timing through the SDK.

- Share ORC Open Session publication and Document timing through the SDK.

- Use the SDK Open scope for Parquet capture and Session publication.

- Share CSV Open and Preview lifecycle steps through the plugin SDK.

- Document the resource accounting guarantees of the four local table
  plugins and the criteria for a possible Delta retained projection pilot.

- Add static development failure details to classified Hudi Open,
  held-footer, Preview and Query refusals.

- Add static development failure details to classified Paimon Open, Raw,
  held-footer, Preview and Query refusals.

- Add static development details to classified Iceberg Open, Raw and
  held-footer refusals. Record the row-admission origin for Preview and SQL.

- Add static development failure detail to classified Delta Open, retained
  Raw, held-footer, Preview and Query refusals.

- Move Iceberg's Complete capture, ordinary metadata, Rows, held-footer and
  conformance tests into the plugin. Resolve every plugin's operation
  conformance driver through generated registration.

- Move Delta's Document, checkpoints, strict source, held-footer, ordinary
  Rows and operation conformance tests into the plugin.

- Record the shared Worker ownership, active feature gates and inventory of
  the Snapshot tests and their cross-format allocation tracer.

- Move Hudi's Host-path properties, COW and MOR compatibility, Preview,
  held-footer, metadata Query and conformance tests into the plugin.

- Move Paimon's ordinary Open, file Preview, held-footer, Query and
  conformance tests into the plugin.

- Move DuckDB's catalog, source lease, selected-table Preview and
  operation conformance tests into the plugin.

- Move Parquet's Document, Page Bytes, metadata Query and operation
  conformance tests into the plugin.

- Move Avro and ORC Host-path coverage into their plugins.

- Check one plugin's native sources and Host tests with
  `bun run default-worker:check --plugin <id>`. Changes outside the plugin's
  native code and Host tests select the full Worker matrix.

- Generate Worker test registration from plugin-owned Host test entries.
  CSV owns its Document tests and operation conformance cases.

- Run a selected Format Worker from the terminal through the Host with
  `bun run plugin`, with bounded results and correlated failure evidence.

- Run plugin Host-path tests through a shared development harness for a
  locally assembled adapter or an explicitly selected confined Worker.

- Verify that the local Parquet catalog refuses Captured Copy before a
  descriptor can be delivered. The remote development branch owns the
  positive Captured Copy tests and recording workflow.

- Preserve DuckDB's native diagnostic truncation marker and explain an
  out-of-scope Preview table request in development builds.

- Attribute Avro failures to their native mapping sites and explain bounded
  source I/O and out-of-scope Block requests.

- Record ORC Open failures at the adapter's mapping site. Development
  diagnostics explain metadata I/O refusals and out-of-scope Stream reads.

- Check new cause-discarding sites during local verification and document
  tracing a failing operation from the Workbench to its Worker and Rust producer.

- Show structured operation failures across the Workbench. Copy recorded
  failure details or open the log for the operation's original Worker Epoch.
  The Format Workers panel can browse retained attempts and export a log.

- Carry Failure Origin and separately gated Developer Detail through the
  Job and retained projection protocol. Add Window-scoped Worker log reads
  and explicit native export.

- Preserve first-party failure locations and record terminal failures and
  panic observations through a separate Worker log sender. The Worker
  retains selected developer explanations behind its development feature.

- Record confinement, launch failures and observed exits in a Host-owned
  Worker Log. A full or disconnected log pipe cannot block Worker startup.

- Record the local Worker failure diagnostics decision and stage the plugin
  authoring work in the
  [delivery plan](docs/DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md).

- Retire the old Workspace Root listing, recognition and entry Open path
  (WP-L), its native commands and the Explorer fallback selection. Local/S3
  always use Storage Browser. The original native Root descriptor and mounted
  S3 AccessLease remain shared with Browser handoff; accepted Sessions and Runs
  retain independent source ownership. HDFS/SFTP/FTPS still require explicit
  `=1`; the old `PRISENA_STORAGE_BROWSER_LEGACY` marker continues to deny that
  protocol opt-in without selecting another Explorer. Existing source-bound
  native records and the owner's unrun Sleep/Wake exception remain in the
  [gate inventory](docs/research/storage-browser-default-path-gates-20261103.md).

- Stack Connection detail labels above their values in narrow panes, including
  HDFS authentication and Root Check proofs. At the 400×270 minimum Window,
  status text uses the available width instead of a tiny fixed second column.

- Describe mounted storage paths in the shared Explorer and Open Folder help,
  so the labels also cover the implemented SFTP, FTPS and HDFS connections.

- Implement the confined HDFS Reader's internal producer, private source and
  service supply, original funding and final observation checks (HD-12,
  ADR-0249). The source-only increment passed the complete Worker selection
  matrix in #972; Host delivery and application source admission remain staged.

- Fix explicit HDFS refresh after a coverage-limited directory. CR-6's native
  preparation origin is assigned only by the validated Core retry path and
  checked with the final purpose/class by HDFS. A new Slice acquires fresh
  credentials and starts listing from the beginning while preserving the UI
  viewport. Ordinary/automatic work, original payments, budgets and Ready
  provenance rejection retain their existing rules; paired native acceptance
  remains separate.

- Present native passive remote layout hints on expanded directory rows and
  Root headers (WP14-3). All hinted formats and their native callability are
  included in the description; ambiguity uses a neutral mark. Hints never
  add an Open action or request, and disappear when the directory is collapsed.
  The Browser Mock specimens prove presentation only; native production and
  acceptance remain the separate WP14-2/4 work. System/Light/Dark
  Browser Mock checks at 1280×720 and 400×270 passed; the
  [verification record](docs/research/storage-browser-layout-ui-verification-20261102.md)
  preserves the source, keyboard checks and native/VoiceOver limits.
- Offer an explicit move to the bottom Panel in Customize Layout for Tools
  suppressed by a narrow window. The popover scrolls within the available
  height and keeps controls visible across keyboard focus loops; existing
  region minimums and requested visibility remain unchanged.
  Keyboard navigation in a short Storage Browser viewport keeps its new scroll
  anchor when selection updates arrive, so the focused row stays visible.
- Use source-neutral wording for generic reported observations, and distinguish
  paging through already observed items from resuming a paused listing when a
  partial traversal requires a restart. Paging actions and limits are unchanged.

- Accept bounded large NameNode directory replies through an NN-only 1 MiB
  application receive profile (ADR-0250). The advertised limit and original
  frame/decoded payments now cover ordinary 1,000-status batches; frame-limit
  refusals no longer appear as server identity changes. DN, handshake/send,
  cryptographic checks and total budgets remain unchanged. Component traversal
  reaches 5,000 visible entries with an Entries limit; paired native acceptance
  remains separately recorded.

- Produce passive remote layout hints from admitted directory rules on S3,
  SFTP and FTPS (WP14-2, ADR-0244), with no extra request, credential acquisition
  or recognition work. Matching retains exact component spelling and the S3
  Prefix delimiter; ambiguity is preserved. Per-lease evidence survives window
  eviction/filtering but withdraws on admitted absence and lifecycle fences.
  Original observation funding covers rules, evidence and retained status copies,
  including old ACK/snapshot hints after withdrawal. Hints do not grant Open;
  presentation, container qualification and native acceptance remain separate.

- Document the Storage Browser's current per-source large-directory bounds
  and add the WP13-0 regression that rejects index sorting before source work.
  Ordinary observations remain resident windows; this adds no index, whole-
  directory search, source seek or new limit. WP13-M measurements and the
  ADR-0243 trigger decisions remain separate.

- Add the contract-only optional Storage Browser layout hint (WP14-1, CR-5,
  ADR-0247). Native construction and generated/receiver checks bound its
  positive format list, preserve native callability, and reject duplicate or
  unsorted ids and UTF-8 byte overflow. Every current producer omits the field;
  passive matching, presentation and native acceptance remain separate. The
  hint is not recognition or Open authority and adds no requests or sources.

- Add opt-in HDFS Mounted Root Check and manual directory browsing (HD-6).
  A Root Check keeps exact directory/missing/symlink/permission outcomes and
  inspects only basic file info plus one listing batch. New operations acquire
  from the current registry under the original Host KDC budget; Root edits,
  including A→B→A, synchronously fence old work. Only an original accepted
  native activation can continue across a document replacement, with fresh
  leases and credentials. File Open, automatic calibration and native browsing
  qualification remain separate gates.

- Refresh the Connections projection when application preferences advance the
  shared Settings Document Revision. A form opened after an appearance change
  now uses the current revision instead of failing before native credential
  input. Already-open drafts still require reopening, and in-flight Checks
  retain their original task and Connection Revision.

- Keep rejected HDFS Ready actors visible through CR-4's native rejection
  policy. Explicit rejection, deadline arithmetic refusal and begin refusal
  close locally and transfer the real actor plus its original reservations to
  quarantine until join. A single handoff Box is prepaid before acquisition
  from the original control account; it never counts itself as a projection.
  Successful begin releases the unused quote, and synchronously closed grants
  return no fictitious retained work. Source/credential limits and application
  activation are unchanged.

- Make Storage Browser Ready rejection preserve actual unfinished ownership
  (CR-4, ADR-0246). Prepared envelopes explicitly select a static rejection
  hook: synchronous idle release returns no owner, while an actor returns its
  real owner and original payment for endpoint quarantine. Preparation cost
  is charged once. Raw Drop remains a stop/retention fallback, so the core
  must drive stopped work to explicit reject or finish. This native contract
  correction adds no wire, limit, authority or HDFS application capability.

- Keep an unsettled SFTP connection permit reported exactly once while its
  session and queued key-decryption work exit. A shared owner now has one fixed
  report instead of moving between watches, which could briefly omit or double
  count the permit during concurrent sampling. Only the last work's actual
  exit releases it; dropping its report does not release live work. Deterministic
  tests cover both interleavings without changing protocol limits or pins.

- Connect the opt-in HDFS Connection Check end to end (HD-3, ADR-0245): the
  Host drives HD-1's credential acquisition and NN mutual GSS/auth-conf on its
  dedicated supervised runtime, drains original work and fences the Revision
  before constructing a typed non-secret proof. Show answering KDC order,
  identity/protection facts, ticket expiry and elapsed time, with fixed failure
  classes and AuthPaused's next allowed explicit Check. Legacy refusal stays
  unchanged; directory, DataNode and cluster availability are not claimed.
  Browser Mock specimens are presentation only; fixture and native acceptance
  remain separate. No dependencies, capabilities or resource limits change.

- Close HD-5 acquisition-order and retirement gaps: Check and browse take the
  Binding preparation hold before reserving an NN channel; canceled Checks
  release that hold before waiting for the actual vault owner. Accepted work
  waits for full preparation slots and wakes when a hold becomes an acquisition.
  Directory scheduling state stays paid by its Root through the last alias,
  independently of the Slice that first visits it. Discovery preflight reserves
  room for two complete existing KDC request/reply envelopes before any vault
  or network work. Resource ceilings and application activation are unchanged.
  Seven regressions and the affected HDFS unit suite pass. Both HD-8 mixed-name
  directory tests now pass against the owned Hadoop/KDC fixture; they establish
  protocol/component evidence, not native vault/UI or application acceptance.

- Repair HD-5 retirement and concurrent acquisition: external projections and
  actual unfinished work determine owner liveness; pre-vault synchronization
  and read-only settlement wakes serialize unproven Bindings without another
  KDC request. NN reservations are single-use, Reader-aware and released at
  actual local close independently of reap; Check queues at Priority before
  credentials. Tests now exercise the production command loop and real
  Driver/Scheduler retirement, with deterministic shared-ledger isolation.
  Deadline/configuration/limit failures preserve their categories. Numeric-only
  DNS cause remains native for HD-6; no frozen WebView or application entry
  changes. Both HD-8 protocol/Driver fixture checks are opt-in and were unrun
  at this first review checkpoint; the later result is recorded above.

- Add the unconnected HDFS browse Runtime (HD-5, ADR-0245 D-H3/D-H4/D-H5):
  one paid NN-only actor per Slice, shared private Check/discovery acquisition,
  query-only Host KDC snapshots and AuthPaused refusal before vault IO. The
  aggregate reserves channels before Slice time, with foreground/priority
  precedence and at most one background channel, never the last. Close/join
  or retained quarantine preserves original owners, payments and typed leaf
  failures. Adds in-process B-HD9/cancellation/retirement/baseline tests and
  an ignored HD-8 mixed-directory B-HD7 protocol check. Application entry,
  native acceptance, DNS and HD-7 automatic calibration remain separate;
  dependencies, WebView contracts and resource ceilings are unchanged.

- Document SFTP/FTPS captured-copy reading and its owner acceptance (WP12h,
  ADR-0242, map #912). Documentation only: no code, wire type or D8 value
  changes, and no native run is claimed.
  - WP12 as merged on 2026-11-01: the capture kernel seam (#940), copy store,
    quota and capture runtime (#944), SFTP (#942) and FTPS (#947) capture
    transports, the private `captured_copy` source (#948), WebView wire
    (#953), Parquet copy Sessions and labels (#954), Host Open Copy
    orchestration (#959) and the Explorer and Tab frontend (#960). On the
    opt-in Storage Browser path a Parquet file of at most 512 MiB on SFTP or
    FTPS opens, previews and queries through Open Copy: the Host copies it
    once into an unlinked, Session-bound local copy, and the Worker reads only
    that copy's read-only descriptor. The entries below record each step;
    #940, #942, #944 and #947 added none.
  - Architecture: Captured copies is one subsection with an overview, the
    Explorer and Tabs contract, and the SFTP and FTPS transports beside the
    kernel; the SFTP and FTP subsections route Open there, and the evidence
    note now lists the container harnesses and measurements.
  - SFTP and FTPS Connections gain "Opening files"; Credential Vault gains
    Open Copy credential use; Security gains "SFTP/FTPS captured copies
    (ADR-0242)" with the scoped trust-model exception, data on disk and a
    threat table, plus a known limitation and a release gate; Product Map,
    README and the plugin guide (Job events, delivery status) are updated.
    ADR-0140's status preface and the decision index now say ADR-0242 is
    implemented on the opt-in path; ADR bodies are unchanged.
  - Local Acceptance gains the owner checklist "SFTP/FTPS Open Copy (WP12)"
    (B-R1, B-R2, B-R8, B-R14, B-R16, B-R19, B-R20, B-R23, B-R24, B-R26, B-R27)
    with its container steps, cross-referenced from the run-sheet. WP10b and
    WP11b step 5 now expect the copy summary and Open Copy rows, and two test
    names renamed by WP12f are corrected.
  - New [WP12 verification record](docs/research/storage-browser-sftp-ftps-reading-verification-20261101.md):
    the SFTP (22/22) and FTPS (17/17) harness results bound to their commits,
    M1 and SFTP capture throughput, and what is not measured yet.
    The FTPS harness guide now links its final recorded evidence; acceptance
    starts always use the separate owner-session profile, and the concurrency
    bound is stated per credential Binding.

- Notify the original Storage Browser Window after scheduler payment release,
  and its installed pump after Local budget payment release or Root retirement
  (PS-E, performance record F13). Closed Windows keep reaping retired owners;
  task payments alone wait for release notifications without a periodic timer.
  Retirements stay visible while a peer inspects them. Publication failure fences
  both single and batched recognition, and settled or ineligible rows skip
  recognition deadline scans. Local sync tests use controlled time and bounded
  diagnostic waits; a default test attempts real watcher startup and checks
  its budget baseline after startup failure or completed teardown.
  Non-notifying retained monitors still use the
  existing retirement fallback; no D8 values change.

- Refine Open Copy presentation (WP12g round three): oversized rows show only
  their refusal with an exact byte count, and the Copied metric retains its
  last transfer reading while the Worker opens the copy, including across
  progress events or snapshots that omit counters.

- Complete the typed Open Copy frontend (WP12g round two, ADR-0242): native
  accept/reopen focus replies activate the existing Session without dispatch,
  and captured-copy attachments drive File/Document/Properties access labels
  and content-SHA-256 Revision facts. Copy Again captures into a new Session,
  preserves the old copy, and asks for the current Root when authorization
  changes. Failed retries re-accept with a fresh Opening id. Fix the Connection
  picker's S3-only filtering so SFTP/FTPS Mounts are listed. The development
  `storageBrowserScenario=openCopy` preview preconfirms both example Mounts
  and opens one Root, selected by `openCopyProtocol=sftp|ftps`; its copy, focus,
  recapture and refusal flows remain presentation evidence only.

- Add the first Open Copy frontend slice (WP12g, ADR-0242 item 9): SFTP/FTPS
  file actions follow the Root's `fileOpen` profile and selected plugins'
  `capturedCopy` declarations, disclose temporary storage and the displayed
  cap, disable oversized files, and carry explicit copy consent through row,
  menu, keyboard and Pane-drop activation. Opening Tabs show formatted copy
  bytes, Opening copy and the existing cancellation flow; typed copy failure
  codes have exhaustive readable messages. Root summaries retain sign-in and
  replacement limitations. The Browser Mock offers recorded-copy success,
  transfer failure and oversize examples after trust review; it proves
  presentation only. Native dispatch awaits WP12f, and File Tab access labels
  and Copy Again await its typed Session marker.

- Correct the Open Copy command fixture's remote-source state: borrowing the
  Local metadata driver no longer also prepays Local Open descriptors. Command
  tests retain the existing recognition share and assert the remote preparation
  quote, preserving the Root's FD ceiling with a live native watcher.

- Close the remaining Host Open Copy races (WP12f review R-1–R-7): reserve
  release capacity before capture, register delivery before publication, and
  drain releases independently per Worker epoch. Remounted pending Opens
  require new acceptance; completed vault changes notify despite canceled
  waiters. Direct-source Open Latest retains its default route. Command-level
  tests cover captured-copy scope, event order and failure/cancel termination;
  WebView contracts remain unchanged.

- Repair Host Open Copy lifecycle and admission (WP12f, ADR-0242): published
  copies stay readable after Connection changes, preparation payments end at
  Worker submission, unlock sheets cancel with their Opening, and Copy Again
  uses the current Root's permit pool. Accept/reopen now return a typed
  Opening/focus union; Session attachments carry typed copy facts. A bounded
  process release queue replaces per-copy retry threads.

- Connect Host Open Copy orchestration (WP12f, ADR-0242): SFTP/FTPS files
  advertise bounded copy consent, run as a cancellable Host pre-submission
  Job, and deliver one sealed read-only descriptor after authority/epoch
  checks. Copying uses no Worker Job slot; Driver permits and quota follow
  actual settlement and Worker release acknowledgement. Retained authority
  supports Copy Again, and observed size/mtime supports native focus matching.
  Parquet/UI integration and native acceptance remain separate gates.

- Avoid rebuilding recognition slots during ordinary Storage Browser
  publication (PS-C second review): prepare the resident-slot/pin cache only
  for actual recognition, with no resident hashing when no recognizer is
  installed. Retry transient batch-parent failures through each candidate's
  bounded walking path. Descriptor tests measure D=3's actual peak and payment
  tests include witness bytes. Directory admission uses the selected compiled
  marker peak and borrows the existing marker root FD: current table markers
  require 7 total FD, so Root/watch/recognition/Open/Pass fit the unchanged
  32-FD Root limit. The watched-directory regression is now an ordinary test.

- Fix Storage Browser recognition throughput and repeated directory opens
  (PS-C, WP-P card C3, map #912): sibling candidates share one blocking task
  and one publication/Patch, with the existing rate charged per candidate.
  A Root-relative no-follow ancestry chain uses the recognition operation's
  existing FD share, preserving Open/Pass/watch headroom; deeper paths fall
  back to bounded walks. One pre/post fence per candidate checks ancestor
  links, identity, kind and observed metadata. Root/parent/entry replacement and symlinks refuse;
  cancellation retains unfinished work's payment until its actual exit.
  Existing aggregate FD limits and the ordinary Open/Session path are
  unchanged; insufficient cache headroom uses the original descriptor walk.
  D8 batch admission limits are 32 candidates / 20 ms, **已按 owner 授权委托
  采纳（2026-10-31），WP-P 测量可修正**. In-flight synchronous I/O can exceed
  the admission wall. Tests use an injected clock and assert the batch's own
  payment returns to baseline independently of FSEvents cleanup. Recognition
  candidates cannot enter Open/Session authority. A conservative final batch
  fence can mark A-B-A results Unavailable until fresh observation.
  Performance/native remeasurement remains separate.

- Add the source-only HDFS DataNode transport (HD-11, ADR-0245 D-H1/D-H9/D-H14
  and decision 17): one paid mapped-GSS READ_BLOCK with the NN's now-public
  shared RFC 4752 mechanism, bounded packets, CRC32/CRC32C, CHECKSUM_OK and EOF;
  no internal retry or token refresh. Memory-peer tests cover T-N5/B-HD32 and
  an ignored HD-8 cross-block oracle check supplies the B-HD31 coordinator
  entry. No external dependency, Host edge or application/Reader activation is
  added; fixture and native acceptance remain separate. Leaf policy values are
  D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正.
  Review follow-up adds DN clock/deadline and captured-wire checks, exact SASL
  refusal reasons and packet/response boundaries, shared mock/native admission,
  an 8192-record receive cap and NN-aligned 64 KiB decoded-record payments.
  ACK/EOF proof fields now reflect observed completion; NN source records cover
  HD-4 interfaces, shared SASL exposure and its unchanged overhead export.

- Split HDFS NameNode metadata failures (HD-4, ADR-0245 D-H4, B-HD8/B26):
  distinguish file replacement, unresolved paths, invalid child names,
  unsupported direct status kinds and typed limit causes. The Driver preserves
  exact Browser limit axes without counter-based guesses; optional leaf
  `test-support` constructors exercise paid bounded responses and opaque
  cursors. No ceiling, dependency, WebView contract or application entry changes.

- Enable the Host's HDFS Kerberos acquisition behind its finite qualification
  (HD-1, ADR-0245 D-H2/D-H5/D-H7); nothing in the application calls it yet.
  `DriverTaskQualification::selected` binds the build-time pins, measured
  Layouts and a closed current-thread `HdfsHostRuntime`; `tokio_unstable` and
  `tokio_taskdump` builds are refused at compile time.
  - Per-Binding KDC budget: 12 foreground and 1 automatic acquisitions per
    60 s, `AuthPaused` after an identity-matched authentication refusal, and
    one acquisition in flight until the Binding records a success (an
    acquisition cancelled after its preauthentication was sent keeps the slot
    until its deadline). The scheduler gets a read-only snapshot.
  - KDCs are tried in order and switch only before any reply; the native Check
    result names the answering KDC.
  - Failures are classified into bounded classes without peer text; a vault
    adapter that has not retired stays in a bounded quarantine.
  - D8 values (12/1 per 60 s, one in flight) are adopted under the owner's
    2026-10-31 delegation and revisable by measurement.

- Parquet accepts the Host's captured-copy source (WP12e, ADR-0242): its
  existing local descriptor reader serves Open, Preview, Page detail/bytes
  and Query from the same bytes. Documents and retained Pages say Copy ·
  SFTP/FTPS, name the copy's SHA-256 Revision and observational provenance,
  and disclose modification precision and undetectable changes. Preview and
  Query evidence keep the copy identity without local paths or credentials.
  Preview source notes preserve deep structural scopes; full capture facts
  and caveats appear once in Overview/Properties, with only the access tag
  and Copy Revision on other Pages. Byte-limited row oracles compare their
  common retained prefix when source labels change window boundaries.
  Adds local-byte oracle tests, a synthetic captured-copy Document recording
  and the ignored M1 remote-Open source-byte measurement (B-R19/24/29).
  Application Open Copy dispatch, frontend actions and native acceptance are
  separate work packages.

- Prepare Open Copy's WebView wire (WP12f0, ADR-0242 item 9): add Root
  `fileOpen`, optional Browser `copy` consent, Host-only `copyingSource`
  progress and the kernel-derived `OpenCopyFailureCode` subset with
  `vaultCanceled`. S3 advertises direct Open; SFTP/FTPS still advertise none,
  and every request carrying `copy` is refused before source preparation.
  Capture and dispatch remain deferred to WP12f.

- Fix the Storage Browser scheduling gates before the default switch (PS-A,
  WP-P C1/C6/C4(a)(b), F6/F8 and independent review P1–P3).
  - Commands, revocation and configuration changes notify after state changes;
    pump sleeps are capped at 5 s, also bounding uptime-based system-wake
    detection. Idle/resource retries retain the 1 s floor.
  - Only authority-recorded LocalVolume shared request-rate refusals receive
    C6's progress exemption and rate-interval fence. Finite Slice requests,
    attempts, batches, input-byte reservations and authentication quotas keep
    B07 accounting. Remote Requests never shorten source cadence: SFTP/FTPS
    retain recovery from 60 s with exponential backoff, and S3 retains its
    normal window cadence. A previously completed Local scope's dirty refresh
    does not accumulate no-progress attempts for repeated interrupted prefixes;
    it still obeys finite Slices, shared rates and coverage/requalification bounds.
    A truncated S3-compatible window refresh stays an ordinary bounded
    observation without a spurious Requests pause; query changes clear old
    completed-scope eligibility, and a separate pause retains its own backoff.
  - ExplicitRetry bypasses the 600 s coverage requalification fence on idle,
    running and receipt-held paths, including SFTP/FTPS. Its foreground class
    survives cached interests and automatic Advance/recovery. Failed admission
    leaves coverageLimited unchanged. S3 also retains this foreground gesture
    after a cached Visible observe instead of downgrading it to Unauthorized;
    ordinary S3 calibration keeps its existing admission and credential rules.
  - Runner retirement waits on actual JoinHandle notifications, without a
    self-wake loop. A joined task with no terminal becomes a sanitized protocol
    failure; outstanding tickets retain payment. Retirement timers are Window
    scoped, and real shared-resource release wakes eligible queued Windows.
    Recognition spends its last rate token on work, resumes at rate_end and
    treats an unavailable locator as progress instead of delaying later rows.
  - Running Local watches use 60/300/600 s fallback calibration; polling keeps
    5/15/60 s. Watch loss is published before asynchronous finish completes.
    The watch cadences, 1 s retry floor and 5 s sleep cap are D8:
    已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正.
    The 100k hard-link regression is explicitly ignored in ordinary unit runs.
    Native acceptance and release idle/FSEvents measurements remain separate.

- Align the HDFS owning guides with ADR-0245 (HD-0, #912). Documentation only;
  nothing is implemented or natively accepted, and each guide states the
  current code behind the decisions.
  - HDFS remote reading: basic `getFileInfo` for Host discovery only (D-H3),
    Host Activation and preparation observations with `needBlockToken=false`
    (D-H12), one directory per browsing slice with no cross-slice
    continuation (D-H4), and no file-source storage in the Host graph
    (decision 17).
  - HDFS Connections: one Host-level KDC budget per Binding (12 foreground
    acquisitions per 60 s, 1 automatic within them) with `AuthPaused`, the
    failure classes, the HD-7 calibration floors and the 4-per-minute
    fallback (D-H5); bounded host-name resolution (D-H6); ordered KDC
    failover (D-H7); HDFS rows saved but unavailable on the legacy path
    (D-H11); and what Check and browsing disclose to KDC and NameNode
    operators.
  - HDFS Reader: the C2 activation of the Reader role (D-H1) and the finite
    opening criteria and residual risk of its partition gates (D-H2).
  - Controlled DataNode: #826 stays off the owned-fixture application
    acceptance path; restart, rolling upgrade, rollback and multiple
    DataNodes remain operator deployment qualification (D-H14).
  - HDFS implementation plan: the merged HD cards (HD-8 in #941, HD-2 in
    #946); HD-1 in progress.

- Fix Storage Browser S3-compatible endpoint page ordering (PS-B, WP-P C2):
  merge Contents and CommonPrefixes within each native page by raw unsigned
  key bytes. Entry comparators remain `NoGlobalOrder`; global source ordering
  and consistency remain Unknown (ADR-0243 parity).

- Add the captured-copy source shape (WP12d, ADR-0242) for SFTP/FTPS Open
  Copy. Nothing outside tests captures, opens or declares a copy yet; the
  Open Copy dispatch and the Parquet declaration are separate work packages.
  - Private wire: `SourceAuthority.captured_copy` carries the ticket of the
    copy's read-only descriptor and bounded non-secret provenance (protocol,
    `sftp://`/`ftps://` endpoint display, location display made of that
    endpoint and the server path, size, content SHA-256, server modification
    time with its precision, wall-clock capture start and completion, passed
    checks, length basis); no credential, pin, user name, local path or
    authority to connect. The endpoint rule is one function shared with the
    capture kernel (WP12a0). The protobuf descriptor is re-pinned.
  - Kernel: the admission refuses, before any data byte, an observation no
    provenance can state (a modified time coarser than seconds or unknown,
    outside 0001–9999, SFTP beyond whole 32-bit seconds or without an exact
    size); `provenance_of_sealed` is the one witness-to-provenance mapping,
    many-to-one over the kernel's checks.
  - Host: `DelegatedSource::captured_copy` accepts only a non-cloneable
    `CapturedCopyDelivery` sealed from one capture's witness and the read-only
    descriptor the copy store hands over (its quota lease stays with the
    Session), with a fence over the retained capture authority. The dispatch
    checks the Open's declaration before the twin leaves its slot, then the
    fence (a revoked or changed authority refuses and frees the copy), and
    delivers the twin once as a Submit-owned right (ADR-0216); Open Latest is
    refused with `captured-copy-recapture-required`. Plugin admission allows
    the source for file targets only and offers it as its own source mode.
  - Worker: `AdapterSourceAuthority::captured_copy_file` returns the copy as a
    `LocalSourceFile` with an empty path plus its validated
    `CapturedCopyProvenance`; a named, writable or misstated descriptor is
    refused, a directory manifest declaring the source is refused, and
    release is a local file's.
  - Declarations: `prisena-format-plugin-source-v11` adds the `sources` kind
    `capturedCopy` (`CapturedCopyRead`); every repository declaration moves
    to v11 without declaring it.

- Record WP-P Storage Browser performance and parity evidence before the
  default switch (`docs/research/storage-browser-performance-20261031.md`):
  legacy RootSource versus the opt-in adapter for Local (1k/100k/1M) and
  loopback S3, FSEvents latency under write load, idle CPU/wakeups, large
  directory reach and order, S3 window-refresh scaling and SFTP/FTPS 1M
  passes at injected RTT. Test-environment evidence, not native acceptance.
  - Fix: the first observation of every Local child directory (Expand) no
    longer pauses on `continuationInvalid`; a CapabilityFinding the core
    adopts now stops that operation and restarts a fresh Pass under the new
    epoch instead of refusing its next batch.
  - Fix: runners wake the application pump only after their message is in
    the channel. A Driver-side wake could precede the enqueue and leave the
    handoff to the 100 ms fallback timer (S3 first windows of ~225 ms instead
    of ~125 ms).
  - Fix (review F1, card C4(c)): a re-observation of an unchanged file
    (same kind, identity, size, modification time and ETag, no capability
    change) keeps its settled recognition. Every calibration used to reset
    it to Unknown, so the Explorer dropped the format mark and Open until
    recognition ran again.
  - D8, from measurement: `background_recognition` 16 → 256 requests per
    interval (a 50-row window took 3–4 s to recognize) and
    `background_calibration` 32 → 512 (Local rescans were cut by the class
    rate and the live view froze after a few changes in a 4,000-entry
    directory). Only LocalVolume accounts get them above the visible rate
    (review F5): a remote account is capped at the visible rate in both
    background classes, and a non-gesture Observe accepts only the visible
    and expanded interests. The report states that C1, C4 and C6 are P1
    fixes required before the default switch and that C2 gates it.
  - D8 values and coordinator recommended defaults are now labelled “adopted
    under the owner's delegated authorization (2026-10-31), revisable by
    measurement” (已按 owner 授权委托采纳（2026-10-31），可由测量修正) in the
    Storage Browser documents and code comments; ADR bodies are unchanged.

- Add one owner run-sheet to Local Acceptance for the six pending Storage
  Browser native smokes (WP3, WP7, WP8, WP9, WP10b, WP11b; #912). Every step
  is tagged Must (native-only) or Extended (with the tests or harness records
  that already cover it), giving three tracks: the WP-F gate (about 2 h), all
  Must steps (about 3½ h) and everything (about 7¼ h). Preparation runs the
  app under a separate identifier (`./run-dev.sh --config
  '{"identifier":"app.prisena.owner-session"}'`) with directory and `lsof`
  checks before the first start, after it and before the import and
  **Reset all…** blocks, saves and restores the `prisena` defaults domain
  (window frame) that the identifier does not separate, and keeps a guarded
  fallback. It gives the S3 Connections' Transport and regions, a Web
  Inspector reload with a restart fallback, `--count` on every fixture rule
  and a fixture reset before Must steps, clipboard and FTPS-harness hazards,
  and a teardown that runs from the repository root with Prisena quit. A
  result checklist goes back to #912. Two existing steps are corrected: WP7
  step 4's slow server must echo `EncodingType=url`, which the opt-in S3
  Driver requires, and WP10b step 1 names the actual Connections buttons. No
  native run is claimed.
  - `spikes/storage-browser-s3-fixture/`: a standard-library S3-compatible
    loopback endpoint with a runtime control API (failure rules where the
    newest matching rule wins and only applied rules spend their count, held
    responses, `Retry-After` forms, malformed, oversized and chunked bodies,
    encoding cases, outage, a TLS-handshake stall port, object edits and a
    request log without header values; JSON-only, Origin-free control
    POSTs); `verify.py` passed all 31 checks and always cleans up.
  - `spikes/storage-browser-sftp/serve.sh`: a session-long SFTP server
    (`up`, `check`, `rotate`, `status`, `down`) with its own names and port
    and a Docker preflight; the harness entrypoint can now run again on
    `docker start`, keeping its accounts and a rotated host key.
- Record the HDFS track decisions as ADR-0245, adopted by the coordinator under
  the owner's 2026-10-31 delegation (#912). Documentation only; nothing is
  implemented or natively accepted, and no issue is edited by this change.
  - D-H1 to D-H16 as recommended, with one change: `readerRange` enters the
    plugin declaration schema with HD-14 as v12, not with WP12d's v11. The
    coordinator added decision 17: the Host must not depend on
    `prisena-hdfs-mapped-storage`, and HD-10 may add at most an edge to
    `prisena-hdfs-file-observation`, with the Host graph gate updated.
  - Stage C splits into Host C1 and Reader C2; the Host role (Check and
    browsing) activates after C1, the Reader role after C2. Open-ended gates
    get finite criteria; the stopped 2026-10-27 validation stays stopped and
    new in-process defensive tests provide the assurance.
  - The owner-accepted ADR-0224, ADR-0230, ADR-0231, ADR-0232 and the #752
    scope are unchanged; ADR-0224 to ADR-0228 gain status prefaces that link
    ADR-0245, with their bodies untouched.
  - The HDFS research note is added under `docs/research/`; the execution plan
    replaces the HDFS placeholder with HD-0 to HD-16 (WP-H2 = HD-1 to HD-6,
    WP-H3 = HD-10 to HD-16); the HDFS implementation plan records the C1/C2
    split and the per-role activation checklist.

- Record the Storage Browser wave 4 designs that the coordinator decided under
  the owner's 2026-10-31 delegation (#912). Documentation only; nothing is
  implemented or natively accepted.
  - ADR-0242 (D10): SFTP and FTPS files are read through bounded Host-captured
    copies; no Reader role; live SFTP reading deferred, live FTPS reading not
    qualified. ADR-0140 gains a status preface for this profile.
  - ADR-0243 (D9): directories stay window-only until measured demand, with
    gates by remedy (ordered paging and streaming passes need T1 and T4, the
    memory index T1 to T4, a disk spill T5 and a new record), plus a parity
    override that can make WP13-A/WP13-C prerequisites of the default switch.
  - ADR-0244 (D11): passive, zero-request remote layout hints; no remote table
    Open, copies or Catalogs; C1–C6 for any future Catalog.
  - Their design research is added under `docs/research/`; the execution plan
    gains wave 4 (default-switch line WP-P → owner acceptance package → WP-F →
    WP-L, WP12, WP13, WP14 and the HDFS track), the new cards, shared-file
    rules and checkpoints CP4/CP5. WP-F is gated on the Local/S3 acceptance
    only; SFTP/FTPS stay off the default path until their own native
    acceptance passes, and WP-F will record the change in a short ADR.
  - The decision index records the D8 values and recommended defaults as
    adopted under the delegation, with WP-P measurement able to revise them.

- Add FTPS Connections on the opt-in Storage Browser path (WP11b, ADR-0241).
  Owner decisions: D7 (credentials only over verified TLS, no downgrade, no
  plaintext FTP, no anonymous profile), the 2026-10-30 rule that the UI shows
  each protocol's own facts, and the three SFTP rules accepted on 2026-10-31
  (#912) that FTPS follows: exponential recovery from the calibration floor
  capped at 30 minutes, 4 connection attempts per Connection per minute
  counted before DNS/TCP/TLS, and read-only FTPS rows on the legacy path
  (every FTPS mutation or command refused as `unsupportedConnectionProtocol`,
  opening an FTPS Mount as `{"code":"unsupportedProtocol","subject":"ftps"}`).
  - Settings: local V8 / portable V7 with an `ftps` access (host, port,
    explicit or implicit TLS mode, user) and Mount variant.
  - Password: an owner-Window native sheet names server, TLS mode and user,
    refuses a password holding CR, LF or NUL before the vault, and stores a
    distinct PFTP v1 envelope.
  - Trust: a local-only certificate trust record (SHA-256 leaf pin plus the
    certificate's own display facts) with a trust epoch; trust-epoch
    rebinding (D4) with a pin check at every acquisition.
  - Verification: every operation has its own leaf verifier that decides only
    after the TLS handshake signature verified, so an observation proves the
    server holds the certificate's key. The control connection's first
    contact or change stops before `USER`/`PASS` and becomes a native opaque
    observation; a certificate that does not prove its key or cannot verify a
    handshake (an X.509 v1 certificate) is refused with nothing to confirm; a
    data connection that presents another certificate than the verified
    control certificate makes the endpoint not qualified and is never
    reported. Before the control certificate is checked, explicit FTPS has sent
    `AUTH TLS` and the ClientHello, implicit FTPS the ClientHello, and with TLS
    1.3 possibly a compatibility ChangeCipherSpec; the refusal closes the
    connection without a guaranteed TLS alert. A first contact reads no
    password and never asks to unlock the vault.
  - Certificate text: a bounded display-only reader (no new dependency)
    renders every server-chosen string as printable ASCII with single
    interior spaces, `\u{…}` escapes and RFC 4514 escapes in distinguished
    names; the trust record admits nothing else.
  - Confirmation sheet: server, mode and fingerprints first, then the
    certificate's own fields, then the escaped settings text; wrapped values
    hang at column 17; Return and Escape cancel.
  - Mounted Root Check: MLST of the path, then one MLSD of a directory (the
    first batch plus a look-ahead name): directory (server-reported,
    known-truncated with the server's notice and Prisena's omissions named, or
    first batch only when the check's own limit stopped a running listing),
    not a directory with the MLST entry kind, interrupted listing, 550
    indeterminate, not qualified with the Driver's finding, or refused with
    one closed cause per sentence.
  - UI: the Connections form, certificate panel and check result; the
    Explorer's FTPS label, summary disclosures and FTPS wording for an
    unverifiable certificate, an unknown cause, the attempt budget, omitted
    names and NotQualified reasons.
  - Coordinator recommended defaults pending owner review: leaf pin only
    (system roots and private CAs deferred to a dependency/policy decision),
    local-only trust records, per-operation acquisition, the local-only
    Connection Check, and refusing the user names `anonymous` and `ftp`.
  - D8 proposals pending owner review: FTPS calibration floors 60/300/600 s,
    the one-attempt reserve, the check's 20 s, two batch steps and 500 + 1
    names, two operations per Binding, 256 observations and a 60 s match-hint
    throttle, the certificate display bounds (64 KiB, 512 bytes, 16 names), a
    4096-byte password, a 4096-byte and 256-component Mount path, and the
    trust epoch range.
  - FTPS Open/Preview/SQL (WP12) and native acceptance remain pending.

- Fix shared Storage Browser and Connections behavior found by the WP11b
  reviews (S3, HDFS, Local and SFTP benefit too):
  - The core reports a Pass whose only omissions are the client's (names it
    cannot represent, lines it cannot parse) as
    `Partial { UnrepresentableEntries }`, not `ServerTruncation`, which now
    needs the source's own notice. S3, Local and SFTP report client omissions;
    HDFS reports none. Scheduling is unchanged.
  - The shared Connections failure table words every native code these paths
    return (a stale settings document, portable-settings errors, an
    unavailable registry and more) and falls back to one generic sentence, so
    no Connections action shows a raw code. `unsupportedConnectionProtocol` is
    worded per protocol (SFTP and FTPS need the opt-in Storage Browser; HDFS:
    the operation is not available for HDFS Connections).
  - SFTP and FTPS Connection names are also refused when they hold a space
    other than U+0020 or a default-ignorable code point, and native sheets
    escape those and any leading, trailing or repeated space; the SFTP and
    FTPS forms mirror the full native name rule.
  - The SFTP host-key sheet shares the FTPS sheet's facts view: wrapped values
    continue right of the value column, and Escape cancels again (it pressed
    nothing once Cancel took Return).

- Add SFTP Connections on the opt-in Storage Browser path (WP10b, ADR-0240,
  owner D6): local settings V7 / portable V6 with an `sftp` access and Mount
  variant; owner-Window native sheets for a password or an OpenSSH key
  (bounded no-follow read, optional passphrase, Driver admission and trial
  decryption before the vault) stored as a distinct PSSH v1 envelope; a
  local-only host-key trust record with a trust epoch; native opaque
  observations of first contact, changed keys and certificates, confirmed only
  in a native sheet that defaults to cancel (certificates never); a strict stop
  while an observation is unresolved; trust-epoch rebinding (D4); per-operation
  vault acquisition (a locked vault pauses new SFTP operations, gestures
  included); the SFTP Mounted Root Check (LSTAT in the parent, or one
  OPENDIR/READDIR batch for `/`, at most server-reported); the Connections
  form, trust panel and check result; the Explorer's SFTP label and summary
  disclosures. Owner-accepted on 2026-10-31 (#912): SFTP recovery backs off
  exponentially from the calibration floor (min(floor × 2^(n−1), max(floor,
  30 min)), reset on success); each Connection makes at most 4 connection
  attempts per minute, counted before DNS/TCP/handshake, so first contacts,
  changed keys and failed connections count; on the legacy default, existing
  and imported SFTP rows stay read-only and every SFTP mutation or command is
  refused as `unsupportedConnectionProtocol` (opening an SFTP Mount as
  `{"code":"unsupportedProtocol","subject":"sftp"}`). D8 proposals still
  pending owner review: SFTP calibration floors 60/300/600 s, the one-attempt
  foreground reserve, a 20 s / one-batch check cap, 256 observations, a 60 s
  match-hint throttle, a 64 B key-file minimum; the local-only Connection Check
  is an implementer choice pending owner review. Review fixes: native sheets
  show observed facts first and renderer-supplied name and user after them,
  escaped, and SFTP names and users refuse control, format and separator
  characters (users are 128 ASCII characters at most); pending host-key
  reviews survive later matches and stale reports, the observation store
  follows deletes, imports and resets, and a full store refuses before
  connecting; the foreground attempt reserve holds at the debit; a host with
  `:` must be an IPv6 literal; Check Path results bind the Mount's echoed path;
  abandoned Connections tasks release only their own busy state; decoders
  refuse cross-protocol or cross-endpoint host-key facts and unmatched
  confirmations; the Explorer reads SFTP from the transport, words a pending
  key as a review, names the attempt budget, shows an Open Connections action
  when the vault is locked and offers no Open on SFTP rows. SFTP
  Open/Preview/SQL (WP12) and native acceptance remain pending.

- Enable bounded Local auto calibration only on the opt-in Storage Browser
  path: lazy FSEvents startup beside the first scan, a paid single-slot handoff,
  observed-interest routing, RootChanged refusal, wake/gap invalidation and
  budgeted fallback on network volumes or unavailable watchers. Legacy remains
  default. The first window does not wait for `FSEventStreamStart`; admission
  and stop/join stay in the paid prepare. In the test environment, Local's first
  50 rows took 203–206 ms with Start before the scan and 5.7–10.3 ms with Start
  beside it. Views stay CatchingUp, not Observed, until the started stream's
  CheckpointExpired re-baseline completes; that one bounded follow-up finds
  changes made between the first scan and Start.
  Local D8 uses 100 ms dirty follow-up and suspended-clock
  noise tolerance, plus formula-funded watcher/map headroom (8 FD / 2 tasks),
  adopted under the owner's delegated authorization (2026-10-31) and revisable
  by WP-P measurement; these derive from the 50 ms
  watcher setting and bounded queue/map capacities. Rust tests preserve 5,000
  visible / 10,000 scanned reach. Counting-allocator measurements, real watcher
  test commands and pending owner smoke are recorded in Architecture and Local
  Acceptance. Implement coordinator-approved CR-3: bounded Local network-volume
  and unavailable-watch reasons persist in Observed Status/snapshots, with
  Unknown/NotQualified disclosure and user-language copy. Retry only on native
  activation under paid preparation, joining the old watch before replacement;
  successful startup clears the reason without claiming a source barrier.
  Record the coordinator's real FSEvents WIP p95 of 58.116 ms (30 samples) and
  passing RootChanged/spelling/flush library tests. These are test-environment
  measurements; native application acceptance remains pending.

- Enable WP9 S3 window calibration only on the opt-in path, with the review
  repairs: D2 fresh acquisition is background-only; explicit gestures retain
  WP7's valid mounted Generation. Reserve one of the existing four Binding
  acquisition slots for foreground work, refund zero-authentication preparation
  failures only in their original interval, and preserve unstarted work,
  checkpoints and queue age across quota/lock/deadline refusal. Recover missing
  forward Passes under restart budgets; publish parked forward coverage during
  calibration and retain it at revoke/capability change. Final dispatch refusals
  are not endpoint failures; bounded 429/503 bodies preserve Retry-After and
  circuit classification. Shared health uses process-owned memory, while Root
  pool and finite operations retain separate payments. Incrementally order S3
  positives and skip already ordered projection sorts. Also disclose the WP7
  AWS End repair: validate Qualified scope/profile first, then publish only
  ServerReported until application qualification, rather than Protocol.
  D8 cadence 30/60/120 s, three-failure circuit, 60 s backoff cap, 256 health
  records, 128-byte Retry-After parsing and one idle pool connection remain
  proposals pending owner review, based on the existing page/attempt, quota,
  calibration, directory/reference and keep-alive baselines. Loopback sweeps
  with 1/2/4/6/8 windows and 1,000/50,000 keys observe bounded background work,
  fair delayed progress and one successful explicit Next after a full turn.
  Shared reservation-deadline recovery also affects non-S3 budgeted sources;
  ManualOnly still requires a gesture. Native acceptance remains pending;
  default/legacy selection, contracts, dependencies and HDFS policy are unchanged.

- Add the opt-in WP7 Local/S3 Storage Browser adapter with native owner/document
  retirement, per-lease Channels, receipt-confirmed deferred preparation,
  registry rebinding, paid recognition and shared descriptor-relative Browser
  Open (coordinator-approved ADR-0239 / CR-2). Admit narrowed effective Slices
  and retain original mount handles/leases; S3 in-flight close/revoke and
  loopback migration tests pass. Legacy remains the native default until full
  Explorer/Open parity and owner native acceptance; opt in with
  `PRISENA_STORAGE_BROWSER=1`. Automatic sync and HDFS/SFTP/FTPS application
  activation remain outside WP7. Repair the independent review findings:
  unconfirmed leases stay out of the queue and expire under proposed per-owner
  limits; recognition/control rates are isolated correctly; cancellation,
  sequencing and rebind failure keep recovery available. Restore legacy
  recognition identity/rename behavior, async shell controls, keyboard directory
  Open and mode/confirmation transport recovery. Add isolated Rust heap and
  Local-operation measurements using the production pump.

- Run Storage Browser WP1's seeded property suite on the real observation core
  for B01/B02/B04/B05/B07–B13/B21/B22/B25/B30: journal-backed mutation/old-reply
  oracles, bounded 100k/1M fixtures, ACK/reset/replay, credential fences and paid
  cancellation/quarantine. Expose outstanding dirty observations as
  CatchingUp/Stale, align the fake attempt/cleanup and reference-consumer ACK
  behavior with contract v2, and narrow harness dead-code allowances to unused
  diagnostic APIs. This is design correctness, not source qualification,
  protocol-library proof, native acceptance or performance evidence.

- Adopt Storage Browser CR-1 v2: core-owned bindings, epochs and settlement,
  shared physical-request delivery fences, clock/cleanup budgets, owned probes,
  cumulative omissions, generated wire constants and qualification copy.
  Refused deliveries restart their Pass; idle runners stop without polling;
  identity, ManualOnly discovery and complete capability refresh are enforced.
  Pay leases incrementally outside Pass accounts, preserving 256 directories
  per Root, 500-row delivery and reachable resident baselines; align snapshot,
  reset and quarantine limits with separate minute-level credential throttling.
  Driver fixes bound FTPS batches, preserve SFTP tickets and late-byte charges,
  qualify S3 connection-time accounting, route HDFS directories through one Root
  Driver, learn Local cross-volume traits and run every Driver under its
  proposed_v1 effective limits; the frontend refuses Status as a new epoch's
  opening event. D8 values await owner review under ADR-0238, protocols retain
  self-implemented Drivers, and application integration/native acceptance remain
  separate.

- Enable all nine current format plugins by default in the native development
  launcher (`bun run dev`, `npm run dev` and `./run-dev.sh`) through
  `all-formats-development.json`, with Query, Parquet Generate and development
  test controls. Preserve explicit `PRISENA_BUILD_CONFIG` overrides and pass
  the same selection to the Worker, Tauri and Vite. Product and direct-build
  defaults remain Parquet; each plugin's scope and recorded native acceptance
  remain separate.

- Implement the unwired Storage Browser observation core (WP2): bounded resident
  identities/pins and evidence reconciliation, finite source-specific authority,
  independent owner/document receipts and ACK/reset delivery, shared budget
  scheduling and paid cancellation/quarantine. Add injected-clock/fake-Driver
  unit coverage and a WP1 core API guide. Preserve prefix paging and backward
  anchors across native batches, retain identity witnesses through unknown
  attributes, apply omission-qualified batch evidence, separate transient-error
  recovery from traversal restart limits, and reclaim destroyed Window control
  state while its work drains. Separate returned-key membership from attribute
  admission, scope identity witnesses to incarnations, request Partial finish
  for transferable Slice pauses, consume bounded navigation tokens once, keep
  Unknown completeness distinct from truncation, and preserve recovery cooldowns
  under change hints. Keep transferred checkpoint ownership paid without
  quarantining it, align real S3 Deadline/Capacity Partial handoff, and latch
  hard stops across late commit refusal and drain. No application command, dependency,
  frozen wire contract or production policy default changes; native acceptance
  and measured D8 values remain separate.

- Offer an Explorer storage browser listing's earlier window whenever native
  sends an anchor, whatever its relocation: the anchor means the earlier rows
  are reachable now. Only an AtAnchor refused as evicted, on a source that
  cannot seek back, reads as earlier items no longer shown.

- Add the read-only FTPS Namespace Driver for the Storage Browser (WP11a,
  ADR-0236): a hand-written client on the Host's existing rustls/tokio-rustls
  (ring), explicit or implicit TLS only, `PROT P` before credentials, root or
  leaf-pin trust, control-peer data addresses, MLSD-only listings with raw
  names, completion only on TLS `close_notify` plus 226/250, ServerReported or
  KnownTruncated bases, and ABOR/NOOP settlement with retired connections.
  Servers without MLSD are NotQualified with a bounded reason code. Stop and
  the Slice wall gate every dispatch and publication; a window cut by a Slice
  entry or byte limit publishes what it read within it, a failed transfer
  window nothing. Reads stay within window, Slice and cleanup quotes, and an
  unfinished host-name resolution is quarantined holding its permit, which
  it releases itself as it exits. The container harness now drives this
  Driver; nothing is installed in the application.

- Add the Storage Browser deterministic observation simulator for WP1, compiled
  only in test builds: a virtual Tick clock, a hand-written seeded PRNG that
  prints replay seeds, a journaled namespace model, programmable fake Drivers for
  ordered-token, ordered-range, unordered-handle, non-resumable-stream and
  server-reported sources, an await-point injector, change-hint, authority and
  payment-ledger doubles, a Driver conformance runner, and the
  `BrowserUnderTest` seam with a minimal reference oracle. Fakes resume only
  after delivered batches, keep stopped in-flight work paid until drained,
  quarantine a Local descriptor whose read is still blocked instead of resuming
  from it, complete cleanup tickets on results, and never probe through a
  replaced directory binding; conformance checks read the authority, ledger and
  journal rather than Driver self-reports, accept Draining only with its
  retained owner, and judge completeness only for whole traversals from
  Beginning. Harness self-checks and rule-level properties (B25, B21, B30, B22,
  B09, B10) are design-correctness evidence only; the core property suite
  follows WP2. No runtime path changes.

- Repair Local Browser continuation admission and pause semantics, preserve
  per-entry omission counts, release probe reservations at settlement, and scope
  capabilities to the actual volume. Match FSEvents paths by component and measure
  only the written file's Changed hint; flush is not a write barrier.

- Implement the inactive Local Storage Browser Driver (WP4): shared no-follow
  directory handles, volume-scoped traits, paid forward continuations, raw
  exact-name probes and bounded CoreServices FSEvents stop/flush hints. Add
  replacement, spelling, lifetime and capacity tests plus opt-in APFS/native
  watcher checks and repeatable measurements. Existing browsing and recognition
  stay unchanged; application wiring and automatic calibration remain WP7/WP8.

- Implement the native-only WP5 S3 Namespace Driver with bounded streaming XML,
  exact URL-decoded key bytes, metadata and omission evidence, scoped native
  continuation/StartAfter, and per-attempt/late-result fences. Support fresh
  per-operation credentials by default plus explicit mount-generation reuse;
  reject directory buckets and retain Unknown compatible-endpoint guarantees.
  Decode URL-encoded `+` as space and `%2B` as plus, retain only a small separate
  continuation reservation, separate failed-attempt omissions, and preserve the
  Root's connection pool across fresh Generations. Add fake HTTP, real-AccessLease
  and reqwest transport tests; record D8 observations and the missing-EncodingType
  compatibility limit. Existing Root browsing stays on its current
  path; application integration and automatic refresh await WP7/WP9.

- Add the Storage Browser WebView projection for WP6 (ADR-0235): a pure
  per-lease reducer that applies Snapshot, Patch and Status only on their epoch,
  exact base and committed view, keeps the old view marked stale until a
  segmented snapshot ends, latches one reset and acknowledges only applied view
  boundaries; a controller over an injected port that sends one ordered,
  coalesced command stream; and an Explorer tree that states what is shown,
  whether there is more, the last check, catching up and pause reasons without
  protocol details. Ordered sources select an anchor and a key range; unordered
  windows select only resident rows. Expansion, focus and selection hold while
  their rows stay resident and close with a stated reason when they leave. Only
  the Browser Mock's `?storageBrowser=mock` preview drives it; native keeps the
  current Workspace Root path until WP7.

- Implement the WP-H1 HDFS Namespace Driver over the existing paid NN listing
  pages/cursors, with signed-byte order, one-directory finite Slices, fixed
  Generation completion gates, aggregate reservation and acquisition-budget
  seams, typed failure pauses and charged projection ownership. Preserve explicit
  retry after transient failures and permission refusal; apply pending D3 quotas
  only to automatic work, with pre-reservation checks and capped jittered backoff.
  Directory replacement retires its binding, and only actual traversal bounds
  limit restart. Known remaining counts stop oversized-directory prefix rescans;
  budgeted requalification can recover combined coverage/permission pauses,
  and missing jitter entropy uses finite backoff. Mock regressions and an optional
  public-Cargo-JSON leaf-source fixture cover B25/B26/B27/B28/B30; production
  Stage E/WP-H2 wiring and native acceptance remain pending. HDFS browsing and
  automatic calibration stay disabled.

- Add the read-only SFTP Namespace Driver for the Storage Browser (WP10a, owner
  D6 route B, ADR-0237): russh 0.65.0 with only `ring`, Prisena's bounded SFTP
  v3 browse codec, pinned host keys that stop on first contact or change,
  Ed25519/ECDSA keys (at most 128 bcrypt rounds) or a password (RSA user keys
  refused before any connection), request-order delivery under a read-ahead
  window that overtaking replies cannot widen, each request reserving what its
  reply holds once arrived, replies decoded only when their decoded size fits
  the retained bytes, input never read past its allowance, ServerReported EOF,
  PathResolvable LSTAT probes, fixed request costs charged when sent, and
  drain → CLOSE → STATUS settlement with EOF-first channel retirement under
  each cleanup ticket's deadline, calls and both-way bytes (automatic SSH
  replies included), the connection paused while no ticket is live.
  `spikes/storage-browser-sftp/run.sh --driver` drives it against OpenSSH
  10.3p1 and fails on any failed check (`--fail-check` proves that path). Not
  wired into the application (WP10b).

- Define the Storage Browser native Driver/observation contract and generated
  bounded wire protocol for WP0 (ADR-0235, accepted), including stopped Grant
  preparation, paid reservations, native input validation, registered tickets,
  scoped capabilities and bounded probe/hint batches. Permit concurrent
  prepare/begin on a shared Driver, retain failed preparation costs/owners,
  route bounded Root/subtree hints and omit unsafe sequence echoes. Align HDFS
  cursor rules with #915 and define Status during segmented snapshots. Runtime
  integration and measured BrowserPolicy values remain pending; Root behavior
  is unchanged.

- Move Workspace Root listing, recognition and source validation outside state
  locks; keep Root snapshots and other Windows responsive during slow discovery.
  Closing/rebinding a Root or retiring its Window stops new attempts while issued
  work drains, and S3 completion admission rejects revoked late pages before
  updating entries/cursors. Fix the existing stale Mounted Root owner left by
  Window retirement, so reopening that Mount creates a live owner. Native
  slow-S3 acceptance remains separate.

- Align the HDFS discovery, recovery and Stage E contracts with the storage
  browser: Java signed-byte child order, location-free browsing within the
  unchanged Discovery and aggregate ceilings, special listing results, the
  owner's D3 automatic-discovery and D4 post-edit rebinding rules, and browser
  prerequisites for Stage E. Documentation only; HDFS browsing stays disabled.

- Check HDFS listing order and continuation progress in Hadoop's Java
  signed-byte name order instead of Rust's unsigned byte order, so directories
  mixing CJK and ASCII names no longer fail NameNode listing preflight as a
  protocol error. Repeated or reversed children are still refused; directory
  discovery remains unwired in the application.

- Integrate the ten reviewed HDFS source increments into main and record their
  exact commits and local Parquet/SQL native regression. Client/authentication
  remain pure Rust; HDFS Check, browsing, Open, Preview and SQL stay unavailable
  pending production wiring and native qualification.

- Add original-account matching NN-RPC/DN-segment transport assignments with
  disjoint final control. Preserve separate KDC/NN-connection facts and every
  cap; unified whole-operation allowance export/native import stays closed.

- Add internal exact range storage with actual Task W/P, separate local
  Format/quarantine subdivisions and private full-Bytes anchors. Native Host
  partition construction remains closed; no application source is enabled.

- Add an internal original reading-Job account and five-domain live escrow using
  the same Host aggregate. Remote commitment retains actual debit; transport
  shares, private import/refund and application access remain unimplemented.

- Add internal Host HDFS vault-read ownership, a fixed-capacity Check supervisor
  and original aggregate-paid process controls. Runtime/source/native gates stay
  closed; no application action starts authentication or file access.

- Add inline HDFS configuration and literal mounted-path editors with explicit
  endpoint/service mappings. Native owner-window principal confirmation and
  keytab selection store a bounded distinct vault envelope; no keytab path or
  bytes enter the WebView. Each access edit requires fresh import and a new
  Binding/Revision. Forms freeze their original mutation basis and refuse
  stale submission. Check, browsing and Parquet access remain disabled; native
  credential acceptance is separate from the earlier settings evidence.
  Import failures explain fixed safe file/admission requirements without
  returning the selected path, principal or provider diagnostics.

- Preserve the reader's original Bytes owner for a complete Parquet range of at
  most 8 MiB, avoiding an extra allocation/copy. Larger-range aggregation keeps
  its existing behavior; this adds no HDFS source or payment authority.

- Classify native NN authentication/SASL/protected-record and mixed IO-controller
  ownership in the existing 16 MiB Kerberos dimension, preserving every selected
  quote and original Job/aggregate cap. The source-only purpose record retains
  historical proofs; complete provider/layout/native qualification and application
  integration remain separate.

- Add a private per-Job Reader range grant with exact native Job/Worker/source
  identity, one consumed supply attempt and move-only descriptor ownership.
  Source installation remains refused until its native authority and funding
  adapter are implemented; this adds no application HDFS read capability.

- Add an internal bounded service-only Host-to-Reader capsule with full
  preflight, original Host payment and pure Rust checked import. Its controlled
  provider borrowed-view/preflight surface is source-refrozen; native Reader
  funding, private delivery and application activation remain unqualified.

- Add internal same-binary HDFS Reader startup and source-neutral range
  foundations with exact correlation, bounded framing and retained native/process
  ownership. They remain unconnected to app actions, credentials and Parquet;
  real startup/source funding and native acceptance are still required.

- Show a Delta table's schema from its own fields, and each file's declared
  statistics (table-format alignment S7g). The schema no longer lists the
  reader's synthetic root, so its count matches the table's fields. Query
  completion and the first draft name only the table's top-level columns.
  A data file's page lists each column's declared minimum, maximum and null
  count, and its partition values open from its figure.

- Open Hudi's deeper pages the way Parquet's do (table-format alignment
  S7f, Hudi). Property and raw windows, timeline and instant windows, the
  COW recipe, the declared schema and every evidence catalog now open with
  a few figures. The COW recipe also draws each base file's bytes.

- Open Paimon's deeper pages the way Parquet's do (table-format alignment
  S7f, Paimon). Snapshot, Schemas, a field, a schema's options, Manifests,
  a manifest-list record, a data file, Index manifests and Captured
  metadata now open with a few figures. Data files draws the bytes each
  file declares, and a page's own declarations are in the Properties Tool.

- Open Delta's deeper pages the way Parquet's do (table-format alignment
  S7f, Delta). Files, a file, Schema, History, Metadata, Tombstones,
  Transactions, Domain actions, Actions, an action and the change data feed
  now open with a few figures. Where a page lists sized parts, a picture
  follows: bytes per data file, and top-level fields per type family. Each
  page's own declarations are in the Properties Tool, and the Actions and
  change data feed pages drop their coverage paragraphs.

- Read Hudi's captured metadata as text (table-format alignment S7e). A
  commit's captured bytes now read as JSON beside their byte view, and the
  properties file as text, instead of a hex block that repeated the byte
  view. The byte view marks the tokens the evidence pages read: each file
  group's partition path, file ID and base file path, and the schema. A
  timeline listing no longer repeats every file name as hex, and each
  window page's Previous and Next windows are in its subject bar.

- Name each table's columns before its rows are read, and state what kind of
  table it is (table-format alignment S7d). The landing Rows blocks of
  Delta, Paimon and Hudi list the columns their Preview reads, as Parquet's
  does. A Session's first Query draft lists the columns its Open states
  instead of `SELECT *`, for every plugin without a draft of its own.
  Paimon's landing now states its table kind, keys, bucket, file format,
  merge engine and deletion vectors. Hudi's states its record key,
  partition, precombine and base-file-format properties, and its Revision as
  a revision.

- Title table pages by what they show, and make their breadcrumbs full
  trails (table-format alignment S7c, part two). Delta's file and tombstone
  pages are titled by the file's name, transactions by their application
  ID and domains by their name. Paimon's pages are titled by their data
  file, manifest or member name, a schema by its id and a field by its name,
  and its Outline rows read as those titles. Paimon's cards draw their
  page's mark, manifest-list records read as such, and deletion-vector
  ranges are byte spans. Hudi pages' breadcrumbs now trail the Outline rows
  that nest them. A name too long or unreadable for a title falls back to
  the page's ordinal.

- Match held data files' footer pages to Parquet's (table-format alignment
  S7c, part one). Their page kinds now read as Parquet's do ("Row groups",
  "Row group", "Column chunk"), and each codec and encoding draws Parquet's
  storage mark beside its name. Delta, Paimon, Hudi and Iceberg share these
  pages.

- Open every held data file's footer from where the file is listed, and come
  back (table-format alignment S7b). Delta's Files listing and each File page
  now open a held file's Parquet footer, and Paimon's Data files listing
  does too. Each footer's data file page leads back: Delta to the file's Add,
  Paimon to the file's rows and its manifest entry, and Hudi to the slice's
  rows and page, or a MOR member's associations. Hudi's Slices catalog
  offers every slice's rows and footer, and each landing bar opens its own
  file group.

- Say why a table's rows are unavailable, and title each table by its source
  (table-format alignment S7a). Delta, Paimon and Hudi now state their Open's
  caveats in the Properties Tool as "Open Attempt caveats", as Parquet does:
  one plain sentence each. The reason Preview and Query are unavailable comes
  first, when they are, then the Version, Snapshot or instant the table stays
  at. A refused table's Rows card states the same reason. Each table's
  Document is now titled by its directory's name. Stale text is gone: Delta
  no longer calls data-file detail unavailable, Paimon's Snapshot page no
  longer calls its rows unmeasured, and Hudi's timeline pages no longer say
  its slices and payloads are unread.

- Verify a separately frozen pure Rust HDFS directory normal cohort after the
  selected caller-account correction. Genuine authentication, zero-RPC Check,
  bounded listing and original payment/owned Docker retirement pass with the
  existing caps. Earlier successful evidence and its classification gap remain
  preserved; complete native memory, Host/Reader and app activation remain open.

- Charge explicit HDFS caller Rust authentication owners and the dedicated KDC
  controller to the original 16 MiB Kerberos dimension as well as the same
  Job/aggregate account. The operation and aggregate caps remain unchanged; a
  new exact-source normal component exercises the selected caller payments;
  complete native source/cohort qualification remains a separate gate.

- Record a real pure Rust HDFS directory normal cohort using the installed NN
  library and original Core account. Check and directory listing, protected IO,
  owner retirement and owned Docker cleanup pass; a subsequently identified
  caller-allocation classification gap remains explicit in that historical
  cohort. A later corrected cohort is recorded separately; application HDFS
  actions remain disabled.

- Install the native Host HDFS singleton resource account as an internal Core foundation, with owning permits and retained nonrefundable spending. No business IO or Reader caller is enabled; producer retirement, cross-role funding and native acceptance remain pending.

- Add an internal pure Rust NameNode Check/directory metadata transport with bounded response/cursor owners and mandatory original funding/spending. Its production library and engine-free graph are checked; application Host/Reader callers and native protocol acceptance remain pending.

- Correct the controlled HDFS provider's overlapping authentication quote while
  retaining the original 16 MiB Kerberos-owner cap. The new source-bound normal
  Docker cohort uses the installed auth/file-observation/mapped-storage leaves,
  verifies protected native reads and retires all selected payments. This is
  internal component evidence; application HDFS actions remain disabled.

- Add the bounded single-RPC HDFS file-observation leaf and a concrete prepaid
  mapping-storage adapter. Content identity and private access remain separate;
  mapping release precedes payment retirement. These are internal reading
  foundations and do not enable application HDFS actions.

- Name each Paimon append row's data file, and Preview one data file's rows
  (table-format alignment S6e). An append table's Preview rows now carry a
  Data file column whose links open each file's page. Each held append
  file's page holds its own rows and offers "Preview data", which reads that
  file alone. Primary-key tables keep their whole-table rows, with no file
  column.

- Preview one Hudi COW file slice's rows (table-format alignment S6d, part
  two). Each file slice page now holds its own rows block and offers
  "Preview data" beside its footer action. The Preview reads only the slice's
  one base file, after the same whole-recipe checks. Its rows state the slice
  they belong to, and a Base file column on every row opens that file's
  footer page. MOR tables have no slice pages yet, so they offer no slice
  rows.

- Let funded Preview frames carry a scope and row annotations (table-format
  alignment S6d, part one). Both funded Rows encoders now admit a window's
  scope (what its rows are rows of) and its per-row annotations with their
  page targets: the flat one Delta, Iceberg and Paimon use, and the nested
  one Hudi uses. Both price them by their actual lengths and counts within
  the model's caps. No Preview states them yet; Hudi's file-slice Preview
  comes next. A Rows header now rebuilds each annotation target's request
  instead of cloning it, so its copy never keeps a map's spare capacity. The
  frames are unchanged.

- Query a row-admitted Hudi table's capture as SQL, and complete its columns
  (table-format alignment S6c, ADR-0234). Beside `data`, a Hudi Query now
  registers `timeline`, `properties` and `files`: each active timeline
  member with its declared times, action and state, each `hoodie.properties`
  occurrence, and each held base (or MOR log) file. They are read from what
  the Open retained. Open states them, and when the `_hoodie_` meta columns
  are stored it now also offers `data`'s columns for completion: those five,
  then the declared schema's top-level fields.

- Query a row-admitted Paimon table's recipe as SQL (table-format alignment
  S6b, ADR-0234). Beside `data`, a Paimon Query now registers `snapshots`,
  `schemas`, `manifests` and `files`: the selected Snapshot, each captured
  schema, each manifest-list record and each active data-file declaration,
  with the readings their pages state. They are read from what the Open
  retained. Paimon's Query budget is exact, so the binder adds the tables'
  own bill, including four full scans of each, before admitting it. Open
  states the tables, so SQL completion offers them and their columns.

- Query a row-admitted Delta table's log as SQL (table-format alignment S6a,
  ADR-0234). Beside `data`, a Delta Query now registers `files`,
  `tombstones` and `history`: one row per active Add, Remove tombstone and
  captured JSON commit, with the readings the Files, Tombstones and History
  pages state. They are read from what the Open retained, never from the
  source. A new SDK metadata table prices each scan's batch and pays for it
  from the Query's own planning budget before building it. Open states the
  tables, so SQL completion offers them and their columns. The Delta
  normal-rows Host tests now run their bodies; their child process had
  matched no test since the tests were added.

- Add the pure Rust HDFS authentication leaf with exact controlled provider
  selection, borrowed native keytab admission, current-KVNO enctype20 selection,
  exact configured service subsets and paid service-only acquisition output.
  An independent locked production harness checks its public ownership surface.
  Existing package versions remain pinned; native callers and HDFS access are
  still disabled.

- Draw a held Hudi base file's Parquet footer (table-format alignment S5,
  ADR-0233). The COW recipe's base members and the MOR association windows
  gain a Footer column, and each COW file slice page a "Parquet footer"
  action. The new `hudi.physical` read, Hudi's first metadata Function, opens
  the same data file, physical schema, Row Groups, Row Group and Column Chunk
  pages as the other table formats. It reads only that file's footer under
  Hudi's larger footer profile, pays every request from its own original P,
  and refuses a changed file or Required member as `sourceChanged`.

- Store protocol-qualified Connection access and mounted roots in local V6 /
  portable V5 settings. Legacy S3 migration preserves IDs, vault Bindings,
  preferences and cleanup obligations without rewriting settings at startup;
  portable import still creates fresh local identities and requires native
  credential re-entry. Restored HDFS metadata shows its unchecked protocol
  summary, while access refuses before AWS credential or S3 work. HDFS editing,
  keytab input, authentication Check, browsing and application Parquet access
  remain unavailable. The scoped native migration/display and local Parquet
  regression are recorded in `docs/research/hdfs-settings-migration-verification-20261028.md`.

- Keep a page's reads inside its pane. Wrapped under the page's name, a row
  of reads wider than the bar ran past the pane's edge, because every button
  takes the widest label's width and the row never shrank: a Paimon data
  file's four reads needed about 824px, so "Parquet footer" was cut off in a
  510px editor. The row now shrinks to the bar, still one row of buttons of
  one width, and a label that no longer fits elides; its accessible name
  stays whole. Under a 500px Pane the reads still show icons only.

- Draw a held Paimon data file's Parquet footer (table-format alignment S5,
  ADR-0233). An active data file's page under Data files links "Parquet
  footer" when the Open holds that file for rows. The new `paimon.physical`
  read opens the same data file, physical schema, Row Groups, Row Group and
  Column Chunk pages as Delta and Iceberg. It reads only that file's footer,
  pays every request from its own original P, and refuses a changed file or
  Required member as `sourceChanged`.

- Draw a held Iceberg data or delete file's footer like Parquet's own pages
  (table-format alignment S5, ADR-0233). Iceberg now uses the same footer
  leaf as Delta: data file, physical schema, Row Groups, Row Group and Column
  Chunk pages in place of "Footer record" cards. Every request is still paid
  from the read's original P, and still traced in tests.

- Draw a held Delta data file's footer like Parquet's own pages (table-format
  alignment S5, ADR-0233):
  - The new `prisena-parquet-footer-document` leaf builds the data file, its
    physical schema, its Row Groups, each Row Group and each Column Chunk,
    with figures, one picture and typed values. Footer declarations and the
    read's counters sit in the Properties Tool.
  - Delta's "Footer record" cards of debug text are gone. Its footer pages
    now pay every request from the read's original P, and page through 32
    records at a time.
  - Iceberg, Paimon and Hudi follow in their own PRs.

- Add the complete controlled pure Rust HDFS authentication source and verify its
  externally driven Host acquisition and checked GSS entry in normal Docker.
  The exact cohort reads the six-block Parquet file and five ranges over dual
  privacy links; it retains the initial failures and RFC4120 inner-tag fix.
  This excluded component does not enable application HDFS or select a root
  crypto dependency.

- Show a one-row Document table's row as soon as its page opens in a narrow
  pane (ADR-0079):
  - Since #514 a wrapper sat between the card's body and its collection, so
    the narrow-pane rule no longer recognised the collection and made the
    body a scroller. A one-row table then opened with its row hidden under
    its header until the window was resized.
  - The collection is the body's own child again and marks itself busy. A
    test holds that shape and the stylesheet's rule together.

- Nest Hudi's Outline and give its file layout pages (table-format alignment
  S4, revised D8):
  - Each family of window pages sits under one section row that opens its
    first window: properties, captured bytes, the active timeline with its
    instant members, and each evidence catalog. A family of one window stays
    one row, and each producer's catalogs sit under one evidence row.
  - A COW recipe's file groups form a Partitions → partition → file group →
    slice tree. While the document has room, each partition, file group and
    slice also gets its own page with figures, a listing and its declaration.
    Otherwise the rows open the evidence windows that list them.
  - Hudi's pages stay inline; the planned on-demand `hudi.page` projection is
    withdrawn. MOR's tree waits for its base write statistics to be decoded.

- Give Hudi's pages their pictures (table-format alignment S3, Hudi;
  ADR-0177):
  - The landing page draws each held base file's observed bytes after its
    figures. Each bar is labelled `Group #n`, captioned with the file ID its
    name declares, and opens the page that lists the files.
  - The first active-timeline page opens with the instants each action names,
    captioned with how many are completed. Unknown actions share one bar.
  - The landing pass and the timeline producer raise their working quotes by
    each picture's bound. Tests measure both at their largest.

- Give Paimon's pages their pictures (table-format alignment S3, Paimon;
  ADR-0177):
  - The landing page draws the active data files at each LSM level after its
    figures, captioned with the bytes they declare.
  - Manifests opens with the records each declared manifest adds and deletes,
    each bar opening its captured records, or its declaration when the body
    was not captured.
  - A negative or inexact declared count is no bar and gets no numeric
    caption.

- Give Delta's pages their pictures (table-format alignment S3, Delta;
  ADR-0177):
  - The landing page draws each active data file's declared bytes after its
    figures, each bar opening its file. Up to 16 files are bars; a longer run
    is a series.
  - History opens with each JSON commit's actions as a series, each column
    opening the commit's JSON.
  - Past 256 parts, either picture folds consecutive runs into their mean, as
    Parquet's Row Group series does.

- Give the table formats their marks (table-format alignment S2, plan D4–D6):
  - Fresh pictorial target marks, each with a Prisena-authored seed, bound as
    each plugin's `open.icon`:
    - `target.delta-table`: a river delta's distributaries, green;
    - `target.paimon-table`: the approved LSM levels under a new id, indigo;
    - `target.hudi-table`: file groups of a base file and its log files, rose;
    - `target.iceberg-table`: an iceberg at the waterline, pale ice blue.
  - Eleven fresh structure glyphs, one per concept and shared by every format
    that has it: commit, history, manifest list, manifest, table data file,
    partition, file group, file slice, deletion vector, tombstone and
    changelog. Hudi's log block reuses Avro's record block. Every retired
    table-format id stays tombstoned.
  - The table plugins declare Parquet's three levels plus `tableDataFile` in
    slot 4. The Shell's `dataFile` keeps its own tone across plugins.
  - Delta, Paimon and Hudi draw the new marks on their landing pages, Outline,
    crumbs and figures. Iceberg's landing takes its mark now; its other pages
    wait for its own pass.

- Finish Delta's page grammar (table-format alignment S1, second Delta part):
  - Value windows, declared values, tombstones, transactions, domain actions,
    checkpoint members and their JSON windows name their kind and their whole
    trail: Files › File #n › …, Tombstones › Tombstone #n, Checkpoint base ›
    Checkpoint member #n, and so on.
  - A captured action trails under Actions once it opens; a listing row's
    link keeps one crumb within the row's payments.
  - The held footer reads "Parquet footer".
  - These pages' scope paragraphs are removed. A text window that cannot
    show its bytes still says why.

- Bring Hudi's Inspection Document onto the page grammar (table-format
  alignment S1):
  - A final landing pass, run once every stage has appended its pages,
    rewrites the head. The page reads "Hudi table" and opens with four
    captioned figures: Table version, whose caption gives the declared type
    and layout; Completed instants, linked to the timeline; Base files,
    linked to the recipe or MOR associations; and Base-file bytes.
  - The stage navigation lists the Outline already holds are removed. The
    Properties caveat is one sentence.
  - Pages name their kind: Properties, Captured properties, Active timeline,
    Instant member, COW recipe, Partitions, File groups, File slices, Physical
    inventory, Write transitions, Observed members, Base and log associations.
  - Declared schema types are typed values with Data Type family marks.
  - Recipe, catalog and schema scope paragraphs are removed.

- Bring Delta's landing and retained pages onto the page grammar (table-format
  alignment S1, first Delta part):
  - The landing page reads "Delta Lake table". Its subject bar offers Preview
    data first, then the held data file's "Parquet footer" (a shorter name).
  - It opens with four captioned figures. Version, Data files and Schema
    fields link to their pages, and the fourth states the active Adds'
    declared bytes. Declared table, Open account, Measured reads and
    Checkpoint base move to the Properties Tool.
  - Refused rows state their reason there instead of a page paragraph.
  - Data files and captured-source windows name their kind and trail under
    Files, History or Schema. Schema types are typed values, and declared
    record counts and mapping IDs are numbers.
  - The History page states its coverage after a checkpoint as a fact.
  - The Browser Mock records `test-data/delta-ordinary-v1`, a generated
    three-commit partitioned table with a tombstone, with Preview and Query.

- Bring Paimon's Inspection Document onto the page grammar (table-format
  alignment S1, [plan](docs/TABLE_DOCUMENT_ALIGNMENT_PLAN.md)):
  - The landing page reads "Paimon table" and offers Preview data. It opens
    with four captioned figures: the Snapshot, Data files and Schema fields
    figures link to their pages, and the fourth states the active files'
    declared bytes. Capture counts move to the Properties Tool's Open account.
  - Every page names its kind (Schema, Data file, Manifest record and the
    rest) and its whole breadcrumb trail. Sections read Schemas, Snapshot,
    Manifests, Data files, Index manifests and Captured metadata.
  - Declared integers are numbers, declared sizes are bytes, and declared
    milliseconds are UTC timestamps, through the chrono spec Avro and Delta
    already use. Field types are typed values with their Data Type family
    marks.
  - Every figure has a caption, and every page's explanatory scope paragraph
    is removed.

- Start aligning the table-format development plugins with Parquet's page
  grammar. The [plan](docs/TABLE_DOCUMENT_ALIGNMENT_PLAN.md) records the
  owner's accepted decisions and stages. Its first stage fixes four defects:
  - A Delta held-footer page could build more than the four page actions the
    model admits, so a table with three held data files refused its footer
    navigation. The overview now moves between held Adds, and each section
    page offers its way back and its windows.
  - Hudi's snapshot rows are now the landing page's Preview block, and the
    landing and recipe pages offer Preview data. The Evidence scope caption no
    longer denies the rows a frozen recipe serves.
  - The Hudi schema page's kind reads "Declared schema" instead of an
    identifier.
  - Delta's Actions, Captured action and Change data feed pages state their
    kind and crumb, and an action page's title matches its link.

  The Browser Mock now records Paimon, which had no recording, and a real Hudi
  v6 COW table with Preview and Query, which replaces the properties-only
  recording. Delta is re-recorded with current code.

- Verify finite HDFS mixed-peer presence: two ordinary and two GSS clients finish
  real oracle reads, retain four established connections in two passive censuses,
  then all20 owned children exit normally. The [source-bound ledger](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/dual-listener/overlap/VERIFICATION.md)
  records the409ms phase and exact sources/runtime/cleanup. Shared-resource
  concurrency, restart, full credential/source/native and application gates remain open.

- Verify finite ordinary HDFS TCP reuse through two complete first-block reads,
  actual worker identity, both PID-owned socket inodes and normal owned shutdown.
  Preserve the new fixture's failed-first A–C and successful D in its
  [ledger](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/dual-listener/tcp-reuse/VERIFICATION.md),
  including the explicit bounded observer-census correction. Native NN20,
  full credential/source/funding, concurrency/restart and application HDFS remain open.

- Integrate published mainf7 DuckDB/shared Query value-owner changes with the
  finite Hudi reader at `c0e91da2`. Current automated and matched-native
  checks and scoped final review are complete; see [the source record](docs/research/hudi-mainf7-integration-verification-20261028.md);
  prior752c/83 acceptance and every earlier failed run keep their source labels.

- Verify the first finite real shared-storage HDFS dual-listener normal cohort:
  ordinary Java write/close/readback and positioned reads, seven same-connection
  GSS block READ/ACKs, exact runtime class origins and normal owned shutdown.
  Preserve failed-first bootstrap/configuration results in the
  [normal ledger](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/hdfs-dn-coexistence/integration/dual-listener/normal/VERIFICATION.md).
  Native NN20, ordinary TCP reuse, complete credential/source/funding and
  application HDFS remain unfinished; this historical Java cohort is not shipping.

- Restore the shared `dataFile` icon's existing data/storage role when a plugin
  declares it as its target icon. DuckDB's declaration no longer overrides the
  Workbench binding or changes unrelated Properties/metric tones. The source83
  fix has focused97/full2422 tests, build/selection and BrowserMock appearance
  checks; its BrowserMock appearance is presentation-only; native evidence remains
  source752c. No mark
  meaning, Semantic Role, Color Owner or generated source graph changes.

- Complete scoped local v6 Hudi COW/MOR integration at `752cbaf9`: original
  source fences/P/W, same-P Preview staging/encoding and shared read-only Query,
  with full affected automated/Worker checks and matched native verification.
  The213/94 failures and earlier native observations retain their source labels.
  [Source-bound record](docs/research/hudi-cow-mor-integration-verification-20261028.md).

- Add paged Hudi COW declarations/observations, MOR held-member associations and
  a latest declared logical-schema TreeTable using original Raw links and generic
  Document blocks. One original-C encoder counts the complete bounded output
  before allocation. Actual recordings/native views are source-labelled above;
  declaration pages do not grant physical schema or row authority.

- Connect finite MOR ordinary Open to original-P schema planning and complete
  original-W overwrite/delete selection, returning surviving original rows through
  shared Preview/SQL. Failed admission never falls back to base-only/COW.

- Replace Hudi Preview's legacy frame Vec with the actual receiver's prior-paid
  fixed writer and nominal result. Two once-only W scopes on the same original
  P/task/account prepay bounded staging and the existing nested Rows encoder's
  scratch before construction. Preserve original physical-buffer W, schema P,
  source cleanup/final fences and typed receiver failures. Schema comparison
  permits the actual fixed metadata prefix or data-only fields when population
  is false, while user fields remain strict. The explicit helper adds canonical
  List<flat Struct> and exact INT64 DECIMAL(10,5), with helper195/native-plugin211
  component tests and final independent source review0. Default/GZIP-only
  subsets are unchanged; this does not accept Some or native rows.

- Retire a Query binding's providers before its guard after requesting source
  stop, including admission refusal and unwind. This preserves original schema
  payment until the binding releases every provider; the complete Job's
  canonical value hold still spans runtime and encoding cleanup.

- Accept local DuckDB catalog inspection, selected-table Preview and multi-table
  shared SQL only under ADR-0218's explicit native C++ funding exception at
  `cf2f1997b94702d893e80ba73150305c37620d65`. Managed payments, raw aliases, source/Job fences and default
  Parquet remain unchanged; no DuckDB writes/Generate/remote or native SQL.
  [The verification record](docs/research/duckdb-local-readonly-development-verification-20261027.md) separates signed ARM `5f7b5c47` workflows,
  current `cf2f1997` automation, final gates and every historical nonpass.
  Native heap/RSS/read volume and hard native-call limits stay unqualified;
  Intel compile/link is not runtime/release acceptance.

- Preserve the shared retained Query value-owner verification at source
  `7393e45b`, including the matched Parquet Query/Hudi metadata native scope
  ([record](docs/research/query-retained-value-native-verification-20261027.md)).
  Main #738 incorporates #772's canonical owner, actual Task Arc and first-stop
  unwind fixes. Existing results keep their original labels; they do not qualify
  main's new table Some bindings or Hudi physical W/COW/MOR rows.

- Record the owner-approved separate ordinary/GSS DataNode listener boundary
  in [ADR-0230](docs/decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md). Ordinary
  Hadoop legacy compatibility stays on its stock endpoint; Prisena keeps20-only
  dual privacy, explicit mapped endpoints and no fallback. The new GSS listener,
  shared server resources, coexistence and native application remain unimplemented.

- Preserve the original case of evidence chips, including quoted SQL table
  bindings and producer-issued block labels. General status tags keep their
  existing presentation.

- Preserve established Workbench evidence tones when a plugin reuses a shared
  Open icon. Target-file inference now fills only an unassigned icon role;
  explicit declared structural levels keep their palette-slot precedence.

- Preserve negative zero in Arrow cell text and keep 64-bit integer window
  sorting exact beyond JavaScript's safe-integer range. Data remains in typed
  Arrow IPC throughout Preview and Query.

- Historically add a DuckDB row-reader source candidate with native ordinal projection,
  zero-column counting, bounded selected-table windows and funded DataFusion
  providers. Adopt the accepted Query `RetainedValueOwner` interface and retain
  that same owner through the complete bound Job, including early failures.
  Original buffer, Array, timezone and weak-control payments remain separate.
  Preview/Query and schema-qualified bindings are now declared and wired as
  source candidates; Open publishes the complete eligible relation hints.
  The older test-only stage passed 303 component tests/four ignored and its
  frontend build. The historical scoped `fe0bce50` batch passed 321 tests/four
  ignored and five-package all-target strict, including all ten actual DuckDB
  Hosted and seven neutral lifecycle tests. Recorded pre-rebase activation
  frontend postimages passed 2,433 tests and the development build. These
  results alone did not qualify a later composition; their remaining gates are
  historical at that stage. The current source-bound record above owns closeout.
  Historical nonpasses and exact cohorts are preserved in the
  [P5 source record](docs/research/duckdb-row-source-candidate-20261027.md).

- Revalidate Iceberg dependency compatibility at exact main2e source7c with new
  application, four independent-mode and artifact gates,11 compatibility tests
  and fresh scoped native checks on the newly bound Saved app. Preserve earlier
  failed/partial results and record the separate Avro First rows Document
  supplement; minimum Raw scrolling remains unobserved. This does not enable table rows;
  [exact verification](docs/research/iceberg-application-dependency-selection-20261025.md#main2e-synchronization-verification--2026-10-27).

- Complete Iceberg dependency compatibility after source8d synchronization with
  main: retain both parent identity/edge sets, execute the full affected matrix,
  qualify new source/artifacts/backend, and verify the new ordinary app through
  confined tests and fresh five-format/cancel/revision/appearance/minimum-window/
  resource-release/normal-Quit checks. Closed unchanged harness results retain
  explicit original-source equivalence. This does not enable table rows;
  [exact verification](docs/research/iceberg-application-dependency-selection-20261025.md#post-synchronization-verification--2026-10-26).

- Prepare pure bounded Hudi MOR log framing, deltacommit/embedded-Parquet
  declarations and finite legacy key-index selection. Current tests/strict
  pass at `2f6cc97b`; no native MOR rows, source/payment or snapshot authority.

- Complete the listed finite local Paimon inspection/Preview/Query slice through
  the fifth Function and512 MiB/K1 operational profile. The [4719 native record](docs/research/paimon-finite-local-read-only-native-acceptance-20261027.md)
  binds append/PK/DV/sequence/evolution, paging, source recovery, Run/FD/Quit and
  minimum-window appearance checks to real App/Worker artifacts. Rust/confined
  source composition and explicit profile/runtime limits remain separate.

- Implement the finite normal-entry Paimon PK Query route: typed-partition MOR,
  one BIGINT user sequence and admitted field-ID mappings, plus the narrower
  unpartitioned/internal-sequence/same-Schema standard-DV subset. The current
  source now integrates shared #798/#802 and its Paimon caller updates. Frontend
  checks pass at that checkpoint. Source `171b9dab` passes native unit/strict in both
  modes and the full in-process Paimon Worker namespace; fresh ordinary Worker,
  confined-child and paired native checks remain pending. Private predecessor Native89/Worker24
  results are not transferred. The ordinary Preview source candidate now
  declares one512 MiB/K1 local profile; its combined-source Worker/native gates
  remain pending. Parquet remains the only default product. See the
  [source-bound status](docs/research/paimon-production-pk-query-verification-20261027.md).

- Paimon P4 intermediate: implement finite fixed-Snapshot append Query with
  original held-member source authority and Task/pool P/W, field-ID mapping,
  manifest partition constants and final source fences. Component and real
  in-process Host and scoped source-constructor/FD qualification pass;
  the separate `ed2a1203` record passes scoped spawned/native append Query.
  That historical acceptance does not qualify the changed normal PK route.
  Preview and the remaining P5/P6 work are unfinished; see `plugins/formats/paimon/native/README.md` and `docs/PAIMON_PLUGIN_PLAN.md`.

- Add a pure conditional Paimon PK metadata recipe, composing bounded file paths
  and DV association with an explicit schema-only `None` Snapshot case. Original
  source/payment duties and native PK Rows/Query acceptance remain separate.

- Add the explicit checked `reader_with_flat_signed_int8` Parquet range method.
  Signed INT32-backed INT8 values and all dictionary entries are checked before
  Arrow narrowing. Existing reader policies and limits stay unchanged; this
  helper prerequisite grants no native Paimon PK rows.

- Add a replayable official Java Paimon PK reference oracle with32 literal
  sort/merge cases, eight physical Parquet readings and two real DV spans/CRCs.
  Ambiguous unequal-add sequence ties explicitly refuse the proposed finite
  profile. This oracle prerequisite changes no INT8 reader, application
  dependency, native/Query capability or P/W admission; P5/P6 remain incomplete.

- Add a bounded Paimon append-recipe prerequisite and independent official Java
  append fixtures. This pure protocol slice does not enable Preview or Query.

- Record the historical Paimon Query lifetime prerequisite's component and
  native Parquet/metadata regression, including a retained filtered-join
  cancellation failure reproduced in the earlier accepted P3 cohort. The
  [record](docs/research/paimon-query-lifetime-native-regression-20261026.md)
  does not qualify the later unified owner or Paimon Rows.

- Retain an original admitted Query value hold through cloned/sliced results,
  empty schemas and final IPC encoding, while preserving source shutdown and
  final verification order. The optional shared SDK handoff and focused component
  checks are recorded in [the verification record](docs/research/query-retained-value-ownership-verification-20261026.md);
  fresh native Query and full application acceptance remain pending. Shared
  binding now borrows the exact Task Arc for Weak identity; settlement preserves
  payload-before-payment cleanup even if its first source stop unwinds.

- Add the intermediate local `paimon` metadata plugin through the generic
  declaration, development selection, generated wire requests and retained
  Inspection Document. Snapshot/schema and complete bounded manifest metadata
  are captured through held native members. Scoped local metadata acceptance
  is complete at `aa5f78ce` ([record](docs/research/paimon-metadata-native-acceptance-20261026.md)),
  with fresh `2af3261e` [main-integration acceptance](docs/research/paimon-metadata-main-integration-acceptance-20261026.md)
  covering Host descriptor/scratch ownership, Worker loss/recovery, running Query
  Quit and existing Parquet generation/query regressions.
  Preview/SQL and primary-key merge/delete semantics remain required stages
  in the [Paimon plan](docs/PAIMON_PLUGIN_PLAN.md).
  Typed decoded readings use decoder provenance; only original byte windows
  use source-artifact provenance, while source witnesses retain observed origin.
  Its Open menu order is 80, following the independently introduced Hudi entry.

- DuckDB P4 source candidate: explicit local metadata development selection,
  declared Host OFD/negative-WAL lease, generic paged schemas/relations/columns
  and normalized declared constraints. The native bridge remains non-evaluating;
  view columns and row counts stay uncollected. Scoped ARM native metadata,
  refusal/Open Latest, last-owner, loss/Retry and normal-Quit checks pass at
  `b99d1001` ([record](docs/research/duckdb-metadata-native-verification-20261027.md)).
  This records the older metadata-only declaration; current P5 row candidates
  and automated cohorts remain separate. ADR-0218 stays Proposed.

- Add neutral, bounded schema-qualified Query bindings beside the existing
  `data`/metadata layout. Database catalogs retain exact identifier components,
  plan-derived Table Bindings, quoted completion and explicit or empty defaults;
  the existing shared Query lifecycle and source guards remain authoritative.
  Catalog help keeps its caption, paging controls and keyboard focus visible
  while only the bounded relation-name list scrolls.
  [ADR-0219](docs/decisions/0219-bind-session-query-catalogs-with-qualified-relations.md)
  is accepted after the integrated automated, scoped browser and fresh existing
  native-caller regression gates. No DuckDB dependency or native row support is
  selected by this change.

- Retain prepared source/output descriptors in the Host until Submit and own
  Worker scratch cleanup through actual process reap, including native Quit.
  Rejected rights and retired source grants release their owners explicitly.

- Extend the local Hudi development Open source with bounded fixed active
  namespace capture, original filename declarations and inline raw instant
  payload windows. This source has no state reduction, archived history,
  payload/schema interpretation, snapshot or row authority. Exact-source confined
  and paired local native qualification passes at `4fc02769`, including themes/
  minimum window, source changes/recovery, Parquet regression and normal
  retirement. Properties-only acceptance stays bound to its earlier source.
- Add source-neutral bounded Hudi v6 commit/replacecommit declarations over the
  shared JSON grammar, preserving original ranges and unknown nodes without a
  DOM or heap strings. It enables no application snapshot, Preview or Query.

- Add a generic local Hudi properties-only Open plugin with inline decoded
  occurrences and original hex/Bytes pages, a development selection and bounded
  descriptor-backed capture. Scoped properties-only native qualification is
  recorded at `c64fb874`;
  timeline/snapshot inspection, Preview and Query remain unfinished.

- Add an isolated exact-source Hudi dependency probe on DF55.1/Arrow59.3, with
  complete source inventories, an optional-Lance patch, independent locked
  graph and five fresh-fixture/control tests. COW and MOR compatibility results
  do not adopt an application provider or grant native source/row authority.
- Add a dependency-free bounded Hudi properties prerequisite: Java InputStream
  decoding, ordered duplicate evidence, last-value lookup, exact source ranges,
  typed limits and interruption, and an explicit unpaired-surrogate refusal.
  This leaf does not validate/open a Hudi table or enable Preview/Query.

- Plan a local read-only Hudi development plugin through the current generic
  Inspection Document and Query path, delivering COW before MOR snapshot reads
  through incremental PRs. The scope decision and execution plan add no
  application capability or dependency; writes and Generate remain excluded.

- Prepare normal Iceberg same-capture row descriptors, generic Document Rows and
  selected-schema hints, ordinary registered read-only SQL and actual central-
  Task bounded Preview. Reuse the original provider/Plan/source P/W/guard/final
  Required and shared funded direct Rows/result-receiver paths. New source and
  genuine generated-factory/row/null/count/recovery/cleanup tests are uncompiled/
  unrun; full combined/native qualification and wider P6 remain required before
  adopting this activation candidate.

- Prepare bounded original Delta DV execution through the official decoder and
  same held source/Task/P/C/W, with structural preflight, real physical ordinals
  and last-buffer payment. Add source-only inline/external, refusal, recovery,
  cancellation and account/alias tests; all new Rust is uncompiled/unrun and
  normal Rows remains off.

- Prepare original Delta checkpoint base+tail seeds for the held checked reader,
  preserving Add tags absence/null/empty, actual pre-tail metadata inputs and
  Required multipart/sidecar ownership. Add bounded recipe C/P and real Host
  regression source; all new Rust is uncompiled/unrun and normal Rows stays off.

- Prepare finite mixed Iceberg position/equality deletes through the same
  official Task-local parsers/filter pipeline and existing original payments.
  Add source-only bounds, both Task/manifest order checks and real Host
  row/error/alias/recovery tests; runtime and native qualification remain open.
  Other P6 partition/evolution/key families and ordinary Rows remain pending.

- Prepare Iceberg V2 equality deletes through the actual held NativeReader and
  original official parser/binder/filter, with same-account stage payments.
  The finite flat Boolean/Int/Long/String key family includes NULL, duplicate
  keys, strict delete/data sequences and key-independent projections/COUNT;
  floating equality keys refuse. New native/Host tests are written, unrun.
  This source does not activate Rows or complete P6/native qualification.

- Prepare Delta's original C/P/W checked reader behind one private normal-factory
  binder and the existing generated table hook. Test-only contributions now use
  that same wrapper; normal declarations/policies stay metadata-only with no
  Rows/Some. Runtime/graph/native verification is still required for this source.

- Iceberg: connect the original planned source to a concrete paid checked reader
  and actual-task funded producer. Add prior-W stream/task/batch/alias/error
  controls and sealed COUNT schema escrow through result consumption. This new
  source and its tests await compilation; complete transforms/deletes, scan P,
  native gates and ordinary Rows/Preview/SQL activation remain unfinished.

- Prepare Iceberg original-P Table/provider/expected-schema construction and bind
  that exact owner into the inline planner. Add an explicit residual-only filter
  policy to preserve WHERE/LIMIT ordering. New source/tests are uncompiled;
  remaining scan P, official W, concrete Fn4/native gates and Rows stay pending.

- Add an unverified Delta test-support whole-file composition using its original
  Session/Job/P/C/W, official provider, checked FileSource and SDK Fn4, with
  per-buffer lease ownership and ordinary Preview/SQL lifecycle probes.
  Production stays metadata-only; complete P/W and row acceptance remain open.

- Add a finite direct-constructor C source ledger and add independently
  paid configuration/visitor/canonical-field/validation-type/encoded-path request
  families. Source-separated real-Job observations, actual Required-prefix
  failure probes and real supported/forbidden data filenames check that
  argument. Constructor8/fresh-child4, native40, workspace1,585 and scoped/full
  strict checks pass on recorded sources. Preserve original typed error/P at
  selected-file metadata admission; independent default43/checked89 and both
  strict modes pass after retaining and diagnosing the earlier REDs. Broader
  integration remains required; no production Some/Rows or whole P/W authority.
  [Source ledger](docs/research/delta-direct-constructor-c-source-ledger-20261025.md).

- Add an explicit test-support Delta direct-constructor C candidate from the
  original covered replay, with prior exact-q funding and q−1 refusal, genuine
  provider/first-error and original alias/panic escrow probes. Correct named
  Scalar, nested-array and Map ownership families while preserving existing terms and all production
  gates. Record whole-entry Layout-family observations and checked mtime helper
  cases without claiming attributed/full C or real filesystem overflow. Component
  and independent core checks pass on recorded sources. All ten application
  gates pass at7f8f349e, including the full26-selection Worker matrix; the PR
  records final fixed-head review/publication. No Some/Rows or whole P/W;
  [proof](docs/research/delta-direct-constructor-c-candidate-proof-20261025.md).

- Add an explicit test-support held Delta Add range-reader bridge. Its private
  source and concrete controls join the original covered Session, actual local
  Job/task, planning P and factory-minted execution W; footer/framing and column
  reads retain their separate original charges. Physical batches keep global row
  positions and their original range lease. Implementation and verification
  status are recorded in the [range proof](docs/research/delta-held-range-reader-proof-20261025.md);
  production remains None/metadata-only without complete P/W or Rows admission.

- Iceberg: prepare the bounded selected-metadata/Complete OCF capture pipeline with actual parent occurrences, staged original-account constructor payments, eager official schema indexes, pure inventoried Layout/retained-capacity helpers and a concrete same-account covered retention transition. Three source-quote stages pass39 library tests on their recorded source; the subsequent owner transition remains unverified. The generated development plugin remains JSON-only; production constructor/retained qualification and manifest native acceptance are still required.

- Select the owner-approved inventoried official Iceberg core/provider through
  exact root Git identities and source patches (ADR-0212), retaining all previous
  external identities and adding 56 registry plus three path packages. Current
  Rust/engine/source pins stay unchanged. Frozen `e44b5a73` passes compiler,
  strict/selection, source-bound Complete/backend artifacts and fresh scoped
  native compatibility on the qualified new app pair, including cancellation,
  revision recovery, appearance/400×270 and source-FD/normal-Quit checks.
  Format constructor/source/P-C/W and row admission remain separate. Iceberg
  still reads selected JSON only; no row/source/default-product capability is added. [Selection record](docs/research/iceberg-application-dependency-selection-20261025.md).

- Preserve bounded native sandbox tokens containing spaces or Unicode path
  bytes. The private validator keeps its nonempty/2,048-byte/NUL limits and
  passes the issued token unchanged to native consumption; source/output
  classes, descriptor binding and read-only containment remain unchanged.
  After a cfg(test)-only core literal correction, all ten source-bound gates and
  the full 26-selection Worker matrix/strict pass. The d3582574 pair verifies
  special-name Delta/Iceberg metadata roots and Generate publication, active
  cancellation/recovery, retained Run evidence, five Worker source-FD0 and normal
  Quit; the first disk-stopped build remains a non-pass. Production stays
  None/metadata-only, without complete C, P/W or Rows admission; see the
  [table ledger](docs/TABLE_FORMAT_PLUGIN_PLAN.md#p4-prerequisite--opaque-native-sandbox-token-encoding).

- Prepare genuine Delta constructor inputs from the immutable held replay:
  independent log/schema byte limits, explicit file-URL geometry, official
  borrowed visitors and exact missing/null/empty Add tags. Preserve real unit-
  fixture/native-token failures and their narrow repairs; repaired units and
  genuine Host/fresh-child checks pass. Add real leaf-admitted missing-metadata
  and case-collision guard controls; all ten application gates pass on final
  source, with intentional/disk-stop attempts retained separately. At that
  prerequisite's tested source, Host token validation rejected space/Unicode;
  its pure URL tests did not claim native admission. Fixed-cache
  cold/warm observations provide no complete C. Production stays None/metadata-
  only; [proof](docs/research/delta-constructor-inputs-proof-20261025.md).

- Retain one already-funded original local payment through original panic or
  discarded-outcome cleanup, releasing payload before payment outside runtime
  locks. Weak links avoid a payment/pool/account cycle. Actual runtime 3 and
  Host 3 tests/five Jobs plus parent 36/selected strict pass; ordinary moved
  result aliases still need their own owner. All ten application gates pass;
  both disk-guard interruptions are retained. The clean 122ef pair passes
  confined 7/1/2 and separate in-process conformance 1, scoped five-format Query/
  metadata and Parquet Generate/cancel compatibility, retained Runs, five live
  Worker source-FD0 and normal Quit. Host retains one generation-parent DIR until
  Quit. New control/handle/backend Layout remains unqualified;
  production stays None without complete P/W or Rows authority.
  [Proof](docs/research/local-unwind-payment-proof-20261025.md).

- Add a test-support bridge from a real strict Delta Open to a genuine reconciled
  NoDV/NoStats provider in the original central logical pipeline. Keep the
  legitimate File live for positive work and independently verify real
  sourceReleased refusal, paid-error retention and last-Drop FD cleanup.
  Focused 3/parent 33/selected strict and independent core 43/89 gates pass;
  ten application gates pass at one frozen source, including workspace
  1,569/0/24 existing ignored and the complete Worker matrix/strict. Retain the
  first disk-guard matrix interruption and same-source retry.
  The controlled optional test-support kernel edge preserves all 751 package
  identities/checksums and feature unions. Production stays None/metadata-only;
  [proof](docs/research/delta-reconciled-logical-fixture-proof-20261025.md).

- Move the actual local Session/task constructor into SDK and add current
  original-rule/resource identity checks without replacing the central runtime.
  Add test-only ordinary logical source components, correct small-schema merge
  qualifier growth and retain both real REDs. The current Snapshot/logical/origin
  parent passes 30 tests; ten automated gates, including the full Worker
  matrix/strict, pass at the same frozen source. The clean 0c302 pair passes actual
  confined 7/1/2 and separate in-process conformance 1, scoped five-format GUI,
  retained Runs, source-FD release and normal Quit. This prerequisite merged in
  [#726](https://github.com/prisena/prisena/pull/726) as c5cd2a10. Production stays
  None/metadata-only; complete budgets and rows remain
  unfinished. [Scoped proof](docs/research/delta-logical-origin-components-20261025.md).

- Add offset-aware named FileScanConfig/Limit source components for the finite
  official NoDV/NoStats Preview source family. Preserve the first 6/1 failure;
  zero-offset 2 and positive-offset 4 clone families now receive matching prior
  component quotes. Repaired focused 7 and independent core 43/89/strict/source
  gates and ten source-bound application checks pass, including the complete
  26-selection Worker matrix/strict. Preserve the initial fatal-account submit
  race and lint failures with their minimal test-only repairs. A new 48d7 pair
  passes confined 7/1/2 and separate in-process conformance 1, scoped five-format
  existing-caller/table-metadata GUI compatibility, retained Runs, source-FD
  release and normal Quit. This prerequisite merged in [#725](https://github.com/prisena/prisena/pull/725)
  as 1069d183. Production stays
  None/metadata-only, without complete native budget or row admission.

- Select inventoried deltalake-core 1.1.2 for the native Delta dependency graph,
  with defaults disabled and datafusion/rustls; raise whole-app and ten affected
  engine-dependent package floors to Rust 1.95, retaining tested 1.98.1. Add the
  pure SDK declaration quote and two known native-lock Layout branches under
  original P. Controlled lock resolution follows ADR-0209/0211's single allocator
  exception. Provider invocation, Delta Open+MetadataPreview, six None profiles,
  default product and source authority stay unchanged. SDK controls, the standard
  suite with explicit source bindings, Snapshot, OCF/reader and selected Complete
  checks and fresh independent core tests/strict/format have recorded results.
  A new five-format pair passes confined checks and scoped existing-caller/table-
  metadata native regression at46d4f28a, including retained Runs and normal Quit.
  This dependency/SDK slice merged in [#724](https://github.com/prisena/prisena/pull/724) as b761d52a;
  broader table rows remain unfinished;
  [verification](docs/research/delta-provider-dependency-adoption-verification-20261024.md).

- Restrict two decoded serde Value representation keys locally before Iceberg
  metadata/OCF schema construction and semantic funding. These legal JSON keys
  become explicit caller restrictions; neutral defaults, original causes/owners,
  source authority and ceilings stay unchanged. Metered comparisons may increase
  work/checkpoints. Leaf/source/cohort and consumer/Layout gates, full standard/
  Worker checks and fresh five-format native refusal/recovery and lifecycle
  regression pass at source `2cd0093c`; [verification](docs/research/value-key-guards-verification-20261024.md).
  Complete still excludes raw/AP; native table-row migration remains separate.

- Add the optional actual local LiveRead context/callback mechanism and pure
  planning-control getter. Historical main638+22-path Snapshot18/focused10 and
  standard13 results retain their original identities. Fresh89f3befd on
  main586a724a repeats Snapshot18/focused10, passes exact paired filters and a
  five-format native existing-caller regression with retained Runs, source-FD
  zero before normal Quit and independent process reaping. All production
  adapters remain None; the test-only partial quote retains4 requirements and
  supplies no complete Preview budget/admission. ADR-0206 remains Proposed;
  production profiles, Delta/Iceberg rows and migration closeout stay separate.
  The fresh current-parent13 standard gates pass separately at89f; historical
  totals keep their original source identities.

- Reject exact decoded `$serde_json::private::RawValue` and
  `$serde_json::private::Number` object keys in Delta JSON before Value
  construction, including escaped and nested spellings. These legal JSON names
  are a Delta input restriction; the neutral parser's optional metered caller
  list preserves its original empty-list API behavior. Memory ceilings and
  production features remain unchanged. Leaf/shared-reader and actual Complete
  cohort checks pass. At source2f33c38e, all13 standard gates, eight paired
  Worker tests and native Delta/ORC/Avro/Parquet regression pass, including
  retained Run evidence, zero source handles and normal process retirement.

- Add excluded Delta execution-Arc handoff, prior rebuild admission and owning
  metadata-error controls with pure requested-Layout proofs. Main-based43/82
  tests and independent source gates pass; the broader native layout gate stays
  closed. Application dependencies and metadata-only Delta capabilities remain
  unchanged.

- Add an intermediate local Iceberg JSON metadata plugin through the generic
  path. Explicit root/member selection, bounded v1/v2 declarations and paged
  captured JSON use original covered admission; declared locations are not
  followed. Private focused Host/browser evidence remains separate from the
  completed historical public-main checks and current984db983 automated checks.
  Paired305cd0f5 confined/functional native checks pass. A separate third cohort
  at that same pair passes native400×270 presentation, three appearances and
  File/source-FD/normal-Quit cleanup. Fresh37454827/main638 builds a distinct
  pair and passes confined Parquet7/Iceberg2 plus selected-member/raw and
  Parquet COUNT/Plan/Profile/retained-Run/normal-Quit native smoke.
  Manifest/data/delete reads and Preview/SQL remain later stages.

- Preserve literal DEL/C1 bytes in Iceberg captured-JSON pages using labelled
  continuous hex when Code cannot represent the original text. Source windows
  remain at most 8 KiB with the same offsets/UTF-8 boundaries; hex is at most
  16 KiB. Corrected automated verification records workspace at 8dc8fbb6 and
  the test-only a9ec61e9 follow-up separately. A fresh pair passes real raw
  paging, all three themes, source mutation/refusal/restoration and File/Run/FD/
  normal-Quit cleanup. A separate305cd0f5 cohort later completes native400×270
  presentation; historical results retain their original source bindings.

- Add a private Complete OCF-to-Value consumer in the excluded Iceberg harness,
  preserving exact writer representation and original owning credit through EOF
  or failure. Historical matrix and writer-Drop regressions remain preserved;
  fresh merged-main verification passes 40 null / 41 native Deflate tests and
  strict/artifact gates. Finite fixture allowances grant no production allocation
  bounds or native authority.

- Share bounded OCF framing/schema and the existing checked reader in the
  source-neutral `prisena-ocf` crate. Avro retains every public name, fixture
  generator and native behavior through identity reexports. Reader source pins,
  limits and codec semantics stay fixed; complete-record admission and Iceberg
  metadata/rows remain subsequent migration work.

- Add an owned checked Parquet handoff and direct SDK batch source, sharing
  the existing producer/account loop. Explicit batch leases retain the same
  prior working charge through downstream Arrow ownership. The excluded
  Delta FileSource proof keeps official DeltaScanExec semantics and rejects
  foreign execution contexts; finite whole-file proof limits do not enable
  application Delta Preview/SQL or complete the table-format migration.

- Add an excluded, inventoried Delta provider read-context source proof
  (ADR-0194): explicit metadata-engine, data/DV-footer and pre-conversion
  admission hooks, complete Add URL checks and closed serde/COUNT behavior.
  It preserves the official provider and exact engine cohort. Application
  dependencies and metadata-only Delta capabilities stay unchanged; production
  row admission and native Preview/SQL remain subsequent gates.

- Connect bounded Delta checkpoint/base-plus-tail replay to native metadata
  Open: exact checkpoint/sidecar source closure, complete recipe Revision,
  checkpoint/member facts and Bytes, retained tombstones/transactions/domain
  actions and complete decoded-value windows. Captured Bytes use declared
  retained projections under ADR-0193; source-backed byte reads retain their
  existing Job/lifecycle rules. Data-file Preview/SQL and Iceberg remain later
  stages; default builds remain Parquet.

- Add an opt-in checked physical Parquet memory reader for table checkpoint
  prerequisites: resource admission before constructors, strict Page/payload
  preflight and Map/Struct alignment before Arrow batches. Supported codecs,
  types and limits are explicit. Native Delta uses it for metadata checkpoints;
  the default Parquet product stays unchanged.

- Share the existing bounded Parquet Page-header protocol and add a separate
  zero-tree Compact footer-shape/count preflight as checkpoint prerequisites
  (ADR-0192). Parquet keeps its private inspection/field recorder and existing
  behavior. Footer preflight enables no checkpoint or new row decoder.

- Add the intermediate local Delta Lake metadata plugin through the generic
  directory/Inspection Document path. A complete bounded JSON history from
  Version 0 produces Version-bound Overview, Schema, History, Files, Metadata
  and raw JSON pages. Directory discovery and selected member witnesses have
  separate roles; retained pages read no source. Checkpoint metadata extends this initial delivery; Preview, SQL and Iceberg
  remain migration stages. Default builds remain Parquet.

- Share bounded JSON preflight through `prisena-json`, with Avro writer-schema
  capture as its first caller (ADR-0191). Format semantics and the checked
  Avro source policy remain separate. Delta/Iceberg integration and complete
  manifest payload admission are later stages.

- Add generic directory recognition through bounded literal markers and an
  explicit native root-plus-metadata picker. Explorer directory Opens keep
  their metadata choice fresh; canceling a chooser fences late acceptance.
  Common file size and source modification time may be omitted when unknown,
  and tooltips keep known zero values. Source-v10 and the regenerated wire
  contracts require paired Host/Worker builds (ADR-0190). These prerequisites
  add no Delta/Iceberg declaration or product support.

- Add confined local table-source primitives for the Delta/Iceberg migration:
  source-lifetime read-only root extensions and bounded no-follow member
  discovery. Standalone files keep descriptor-only access. ADR-0189 states
  process-wide subtree scope, explicit release and already-issued-FD limits;
  table adapters remain later stages.

- Approve staged migration of local read-only Delta Lake and Iceberg to the
  current generic plugin path (ADR-0188). The execution plan separates
  dependency/source-authority prerequisites, inspection, Preview, Query and
  native acceptance; this decision adds no implementation or default format.

- Add local read-only Avro OCF through the generic Document and Query/Run
  path: bounded Header/Writer Schema/Block capture, Preview, source-backed SQL
  and stored/decoded Block Bytes. ADR-0187 selects an inventoried checked
  Arrow Avro reader. Fresh Avro target, OCF Header and record Block marks
  preserve retired IDs; only the target owns a hue, and Blocks use their
  declared structural level. Default builds remain Parquet.

- Add bounded ORC Row Index and Bloom Stream details through generic pages,
  with paged entries/raw vectors and separately stated stored statistics.
  Stripe, Column and Stream share the existing physical-group, field-segment
  and stored-payload silhouettes with Parquet; their neutral Color Owners
  stay unchanged and ORC declares its three structural palette slots.
- Add bounded ORC Preview and real source-backed read-only SQL through the
  shared Query/Run path, using the inventoried checked reader of ADR-0186.
  Incremental Preview stops at its result limits; Query reserves scan working
  memory and drains readers before its final source Revision check. The
  development selection adds no remote source or Generator.
- Align a framed Arrow body's backing view before decoding when its variable
  header or enclosing response leaves it unaligned. Dense/Sparse Union values
  remain readable across all tested header/subview offsets; frame limits are
  checked before the optional bounded copy.
- Add the development ORC metadata plugin through the generic Inspection
  Document path: bounded Schema, Stripe/Column/Stream inventories and checked
  Stream Bytes windows. Its new `target.orc-file` mark has its own identity
  color; shared data-file marks retain their existing meaning. Preview/Query
  await checked row decoding, and the default product remains Parquet.
- Approve staged reintroduction of local read-only ORC and Avro OCF as generic
  development plugins (ADR-0184), preserving the default Parquet product.
  The execution plan records dependency, implementation and native acceptance
  gates; this scope decision adds no format implementation.
- Run Results return to the bottom Panel as their own Tool. The Run page's
  Results control, its Outline address and ⌘1 reveal the Tool; the control's
  active state follows whether the Dock actually shows it. Plan or Profile
  stays in the editor, so results and their evidence can be read together.
  Rows and Batches remain the Run's addresses, and the Tool reads only the
  active Run Tab's retained producer-bound result. The selected Plan
  operator's quick look moves from beside the Map to a dedicated Plan
  operator Tool in the right Side Bar; its Profile and Raw actions still use
  that Run's evidence. Phase Pair keeps its two inline quick looks. These are
  Tab-scoped presentation projections, with no new read, refetch or evidence
  ownership. The eight fixed Tools and their placements are remembered in
  Workbench state schema 5, with earlier layouts migrated to add the two
  Tools while keeping the reader's other choices.
- The Browser Mock shows a Run page for every Capture Outcome it has a real
  recording of, so the partial and not-kept pages can be looked at, not only
  tested (#656 scenarios 10, 15, 26 and 27). The Parquet recording adds a Run
  of a statement that fails part way through its execution — its `failed`
  event, no Results and the partial evidence it left — and a Run of a
  statement whose metrics exceed the smallest per-Run budget, 16 MiB, at 64
  target partitions, made after the recorder applies that budget as a new
  revision of the Worker's settings; no envelope or segment is hand-written.
  Each replays when its own statement runs with metrics collected (any
  other statement still replays the recorded statement's Run), a
  recorded Run's Properties now show its recorded Query settings and frozen
  policy as a native Run's do, and `?seedRuns=recorded` seeds the Browser
  Mock's Session with every recorded Run. An interrupted delivery stays
  covered by Bun tests only: the one recorded segment of more than one chunk
  belongs to the not-kept Run, which has no metrics to lose.
- A Run's staged evidence holds to its limit (ADR-0183, the owner's answer to
  the #649 review): "Staged evidence" is never passed, and a Run it cannot
  hold gives up its metrics first, then plan phases, then its segment, never
  its Results — where ADR-0181 had kept every plan phase. The pool now stays
  at least 16 MiB above "Metrics budget for one Run"
  (`run-metrics-fit-staged-evidence` is `runMetricsMib + 16 ≤
  stagedEvidenceMib`, from the catalog constraint's new `margin`), so an
  empty pool always holds one Run at its full budget: a 512 MiB budget needs
  528 MiB, and the 64 MiB pool holds at most 48 MiB. Settings, the Host, the
  Worker and the Browser Mock refuse a pair without that headroom, never
  lowering it. A Settings Document or portable export saved under the
  earlier rule still opens and keeps both values until one is changed; its
  Runs use the pool less 16 MiB, which the view states
  (`workerJobs.runMetricsMibInEffect`) and Settings shows on the budget's
  row.

- Acceptance fixes to a Query Run's evidence (#649 review), Worker side:
  - A Run whose Results succeeded is never failed by its evidence. Plan
    phases that together pass the 16 MiB they are held to are kept in order
    while they fit; the one that does not is named not kept in the Run
    envelope (`evidenceSegment.planPhasesNotKept`, `planPhases` 16 MiB) and
    the Plan view says which phase and why, once. A Run that folds a
    1.1-million-character literal used to fail `resultTooLarge`
    (`plan-evidence`); it now succeeds with three phases.
  - The Worker's staged evidence counts every byte of every pending segment —
    head, plan phases, metrics and end — and no segment is staged past it: a
    segment is sealed whole into exact chunks once the ledger admits it all.
    A Run it cannot hold keeps its plan phases without its metrics
    (`notKept`, staged evidence), then fewer phases (`stagedEvidence`), then
    no segment, whose envelope states no byte and no chunk and whose claim
    fetches none; submissions are still never turned away.
  - A reader's cancel during a succeeded Run's wait for its runtime's last
    cleanup — past the terminal barrier's bound — kept its metrics; it now
    stops the capture as a cancel during the barrier does (`notKept`,
    canceled while keeping). The capture is kept at one claim the cancel
    races, which every succeeded Run takes whatever its capture kept, so a
    cancel after it is answered too late (`AlreadyApplied`, `kept`) alike,
    as for a published Generation.
  - Plan's "N of M plan phases" and the Plan Tab count only the phases the
    segment holds: a phase the Worker could not keep is named apart, never
    counted as delivered.

- Acceptance fixes to the Query work surface (#649 review), WebView side:
  - The SQL editor's open completion list has the Query keys as a popover
    does (#658 Q2, Q5), as the owner decided on 2026-10-18: the first ⌘↩ or
    Query › Run closes it and runs nothing — no Run of a half-typed
    `SELECT d`, no inserted line — and the next runs; ⌘. and the menu's
    Cancel Run close it as Escape does. A word typed out in full no longer
    keeps the list open: no completion source offers the word as typed, and
    a keyword or schema name typed in full offers only options that go on
    from it or write it otherwise, so `SELECT * FROM data` runs on the first
    ⌘↩ and `… ORDER BY trip_id DESC`, which still offers DESCRIBE, on the
    second, while a column `Open` typed so still offers `"Open"` (unquoted,
    SQL reads `open`) and `"Fare` still offers `"Fare_Amount"`; Ctrl-Space
    keeps every option but the word as typed.
    Back and Forward keep working with the list open, as #658 left them, and
    an editor they put away keeps no open list. A list CodeMirror parks out
    of sight, with the caret scrolled away, takes no key.
  - Profile's heat cells draw only the cells in and around their view, the
    active one always, under sticky label and partition heads, and keep only
    the cells that hold an observation: a metric of 3,001 label values over 64
    partitions drew all 192,064 cells and now draws about a thousand, every
    one still reachable by scrolling and by the keys. A label value is
    written over every few columns from the first — as few as the longest
    value needs, at most eight, a longer value cut in its middle so file
    names sharing a start still differ (`rep…0008.parquet`) — so every view
    of the grid reads its heads, where a wide grid had one every few
    thousand pixels; a head the view starts inside is drawn from the
    partition heads' edge, whole or not at all, never a stray last digit. The
    focus ring goes round the cells' scroller, where the ring round the whole
    45,000 px grid showed only at its far edges.
  - A label list is its labels' names and values, never their `name=value`
    text: names and values holding `, `, `=`, quotes, control characters or
    nothing no longer make two lists one, which had marked false repeats
    ("1 of 2") and hidden one of them from a search; the label facet keeps
    `a=b`=`c` and `a`=`b=c` apart and counts an observation once however often
    it carries a label; and heat cell columns read their values from the
    labels, so `report, draft=2.parquet` is no longer shown as
    `report, 2.parquet`. Re-measured over the generated Run of 393,216
    observations, search and listing take 4.4 ms (median) and a sort by value
    78 ms (93 ms with clustered timestamps), inside #656's budgets.

- A Run's page gives way in a small Pane by its own size, as #651 and #659
  decided and #656 scenario 37 accepts: no line wraps and no word is cut at
  400×270, beside both Side Bars at 980×680, or in a split down to the
  narrowest Editor Group.
  - The head is one line. Where it cannot hold everything, it gives way the
    duration (a pending Run's clock), then the capture word, then the state's
    word — its light stays, halo whole — then the name, and last Use this SQL,
    and gives back what a later step made room for: a 218px running page that
    gives way Use this SQL keeps "Run 1,234". The status keeps every fact in
    its words and its hover ("Run 3 · Succeeded · 1.84 s · metrics not
    kept"); the capture stays on Profile's Tab, the name and state on the Run
    Tab, and Use this SQL in the Run Tab's menu, the Query menu and the Runs
    menu. "Run 3" no longer sits over "● Succeeded 1.50 s" beside both Side
    Bars, and a running Run's clock passing 100 s re-measures the head.
  - The Run page shares the editor page's 576px: below it Cancel shows only its
    stop mark, its words still its name and its hover naming ⌘., and a short
    page's evidence Tabs drop their counts (where #651 said 420px). Edit SQL
    never gives way. Below 320px the page's insets narrow to 10px and its gaps
    tighten.
  - The evidence Tabs are always whole: their counts and then their marks give
    way as their bands say and as far as they must ("not kept" no longer pushes
    Profile out of view), and at 400×270 with the editor's SQL changed Use this
    SQL leaves the short page's row beside them, its marks taken first and
    given back once it has gone. "SQL · metrics off" reads SQL where its line
    cannot hold it, whole in its hover.
  - A short page keeps each view's toolbar to one compact row, so the evidence
    keeps the height; Results shows its first row at 400×270. A failed or
    canceled Run's reason scrolls its short page under one stuck row of Tabs
    and Edit SQL, and keyboard focus never lands beneath it.
  - Where a view's toolbar cannot hold its controls it scrolls sideways in its
    own strip, as Plan's phases and Profile's facets did, and the edge with
    more beyond it now fades (an owner-visible assumption).
  - Profile keeps a 240px surface, as Plan's Map and Raw do, scrolling inside
    its view rather than cutting its inspector's head and bar. On a narrow
    page the tree's toolbar and the inspector's bar keep one line each, the
    operator's label folds to one line (focus unfolds its scrolling block,
    its hover holds it whole), and the tree and a reading take less of the
    height, so the inspector's body keeps room beside both Side Bars. A narrow tree row drops whole the operator's
    id and repeat mark once its name has ellipsized, then its share's percent,
    instead of cutting them; its hover keeps them. Resizing the Pane no longer
    scrolls the tree back to its selected operator, and the heat cells' focus
    ring is drawn inside their grid, never cut at its edge. Plan's toolbar
    follows its Pane rather than the Window: below a 1,080px Plan Pane, where
    four phases and the controls no longer fit one row, the phases take a row
    of their own; beside them the controls keep their width. Below 360px the
    evidence's origin is its dot, its words its name and hover, and a narrow
    Map's path gives way its title. Phases, coverage lines, the Map's status,
    the quick look's operator and attribute names and Profile's count keep
    their whole words in hover where they ellipsize.
  - `tests/browser/run-page-give-way.html` draws the production Run page over
    the recorded Run in eleven states and four views at 23 Pane sizes, reads
    every word it draws, and checks every line on one row, the bands' rules,
    steps given back where they fit and what gave way still reachable.

- The Run page's Profile reads as #655 decided. **Operators** draws the
  executed tree in plan order — an instance with two parents under each — each
  operator with its share of the Run's summed engine `elapsed_compute`
  summaries and its rows; it opens on the hottest operator, orders by share of
  time on request, and a search marks the operators with a match and dims the
  rest without changing the tree. Its inspector reads the chosen operator one
  line per metric: the engine summary with the rule it was merged by (Σ, min,
  max, Σ each, or a ratio's own strategy: Σ/Σ, Σ/set or set/Σ), "recorded M
  of N" for a time some of whose sources recorded nothing, and a strip of one
  real observation per partition (a labelled metric's highest per partition)
  with the highest marked and named, with its partition and labels, beside
  it and in each cell's name. Its one toggle lists all of the operator's
  observations instead; a metric's name does so for that metric alone under a
  removable chip that also reads its summary, a labelled metric — more than
  one label value in some partition, on one partition or many — with heat
  cells (partition × label value) whose highest is named and whose active
  cell stays in view. **Observations** is one table of every observation of
  the Run: one row per metric — its engine summary and how many of its
  observations are listed, `2 / 4` — or, after its one toggle, every
  observation, virtualized, `a–b of N`, never paged or capped (past 15
  million pixels of rows a scroll position stands for its share of them, so
  millions of rows stay reachable in every engine); a search over
  operators, metrics, labels and the engine's display, facets with counts
  (operator, metric, partition, label), three toggles (not recorded, repeated,
  native only), and plan, value, metric or partition order (one row per
  metric reads a partition order as plan order, and says so). A filter changes
  what is listed, never what a summary covers. A value reads by its type
  through the formatters, its exact digits in its hover, its details and the
  Exact column; not recorded is muted italics with an exact 0; a Custom metric
  is its native display only, never summed; repeats each keep a row, `1 of 2`.
  A picked observation states its operator instance, its position in that
  instance's metrics, its ordered labels, variant, MetricType and category and
  the summary it belongs to, which leads back to every observation it merged.
  The two toggles are the Run Tab's own state and go with it; ⌘F and `/` focus
  the shown view's own search; below 760px the tree sits over the inspector
  and the tables scroll sideways in their own scrollers, and narrow, a tree
  row's reading gives way whole — its rows, then its summed time; its share
  stays — as does what the foot's count is of, each under a title that holds
  all of it (#656 scenario 37). Plan and Profile lead to each other with the
  same Operator Instance selected: Show in Plan reaches Plan even for an
  operator past the Map's node limit, which Plan says it did not draw; the
  Map states how many operators it did not draw, and a cut Raw text states
  where it ends its limit, its full length and the operator it was cut in or
  stopped before, each pointing to Profile; the quick look lists
  every `summary`-type engine summary, then "See all N in Profile" and "Show
  in Raw". The interim key-metric reading, its eight-operator pages and the
  metric-sequence explorer are gone. Over a generated Run of 393,216
  observations, Bun (JavaScriptCore) searches and lists in 3.7 ms (median;
  7.9 ms at most) and sorts every observation by value in 75 ms — 84 ms (91 ms
  at most) with every timestamp inside the same four milliseconds — inside
  #656's 50 ms and 250 ms budgets, so both stay on the main thread
  (`scripts/measure-profile-reading.ts`, `spread` and `clustered`).

- The WebView now reads every Run's Run Evidence segment (ADR-0181). A Query
  Run's claim fetches its Results frame, then each 1 MiB chunk of its segment
  once, in order, then acknowledges both once; a failed or canceled Run that
  left evidence is claimed the same way, without Results. The Results frame
  becomes `prisena-query-run-result-v3`, without plan evidence: its Executed
  phase is drawn once, and the bounded V2 node metrics, their six limits and
  their six metric shortfall kinds are gone — a plan node now names at most
  eight shortfalls, each of its own projection. Plan reads the segment's phases and,
  on its Executed phase, the engine summaries of each operator's instance;
  Profile reads every Operator Instance and every observation, repeats kept,
  values above 2^53 exact, a Time of zero and a `null` timestamp as not
  recorded. Once a Run's Results decoded, a chunk refused or invalid, or its
  Worker stopping, keeps its Results and the plan phases that arrived whole
  (Plan says `3 of 4`), and its metrics are not kept; a cancel during
  delivery is "not kept, canceled while keeping"; closing its Run Tab during
  delivery releases the Job and publishes nothing of it. The acknowledgement
  still decides: only a Worker lost before it confirmed installs a Run
  without one, and a revoked source's refusal fails the Run. A Worker lost
  before a Run's Results decoded fails it as `workerLost`, also when the
  Host refuses the Results fetch before the Worker directory reports the
  loss. A failed or canceled Run that
  left evidence offers Plan and Profile, and its Results say it has no rows.
  The Capture Outcome is shown, never as the Run's state: one word in the
  head for partial metrics or metrics not kept, `partial · N`, `not kept` or
  `off` on Profile's Tab, and its reason once, in Profile. The Browser Mock
  re-records two Runs — metrics collected and off — each with its envelope
  and segment, replayed through the production decoders in 1 MiB chunks.

- Every started Query now writes its Run Evidence segment (ADR-0181): its
  head, the operator, observation and summary records its terminal capture
  kept, its four plan phases as operator graph v2 with the Executed nodes
  naming their operator instances, and its end record. A succeeded Run stages
  it beside its Results; a failed or canceled one leaves it as an
  evidence-only result. The Run envelope becomes
  `prisena-query-run-envelope-v3`: it states the Capture Outcome and the
  segment's length, chunks and record counts, and its Results coverage only
  when the Run succeeded; the Worker and the Host refuse an envelope whose
  segment disagrees with the staged one. Two Worker Job settings bound it:
  "Metrics budget for one Run" (`runMetricsMib`, 16–512 MiB, default 64,
  frozen with each Job, counting the head, metric records and end) and
  "Staged evidence" (`stagedEvidenceMib`, 64–2,048 MiB, default 256, at least
  the per-Run budget); the catalog has 24 settings. A cancel accepted after a
  Run's Results were in no longer turns the Run into a canceled one in the
  WebView. The WebView does not read the segment yet: it still presents the
  bounded V2 plan evidence and discards a failed or canceled Run's
  evidence-only result.

- Settle every executed Query with a terminal capture (ADR-0180 decisions
  10–12). After the drain, whatever its outcome, a Run that collects metrics
  shuts its Query runtime down first — waiting at most 2 s after the root
  stream ended, or half the Job's cancel drain — so every task the execution
  spawned has stopped and its cleanup has run. The Executed phase and the
  metric inventory are then taken with the plan alive, the plan, context and
  providers are released, and values are frozen into a Capture Outcome:
  complete, incomplete (producers still running), partial (canceled or
  failed), notKept (over budget, freeze failure, or a cancel while keeping)
  or notCollected. A cancel that arrives after the Results are in and the
  source Revision is confirmed no longer cancels the Run: it keeps its
  Results, and the Worker runtime keeps such a Query Succeeded unless its
  owner was closed or its source revoked. The capture is not delivered yet;
  the Results frame still carries the bounded V2 plan evidence, now drawn
  after the barrier.

- Tighten the Run Evidence contract before its first producer adopts it
  (ADR-0181). The frontend reader now accepts a complete segment only with
  the four plan phases in executor order, and requires every Executed node to
  name the operator instance it draws whenever the segment holds operator
  records, and none when it holds none. The head and plan phases gain static
  caps on every string and collection, so the plan half of a segment is
  bounded outside the per-Run budget. The freezer's buffers never grow past
  their allowance and keep only their encoded length, and a budget failure
  reports at least every observation the walk read. A tracked Rust-emitted
  golden segment is now decoded by the Bun suite. Summaries keep DataFusion's
  own arithmetic, as its EXPLAIN ANALYZE prints it: Times [0, 0, 5] summarize
  to 7 ns. A multi-partition scalar subquery input now executes through a
  `CoalescePartitionsExec` that preparation places in the plan, where
  DataFusion would otherwise build a temporary one whose metrics no plan
  reaches; current V2 Runs show that wrapper in their Planned and Executed
  phases. Production Query Jobs still use the V2 frame.

- Fix the Query editor's give-way of [#659](https://github.com/prisena/prisena/issues/659)
  as [#669](https://github.com/prisena/prisena/pull/669) shipped it.
  - The Current Run line no longer cuts its state. It gives way in #659's
    order, only as far as it must: the duration, the name while Go to Run N
    carries it, then the words of SQL changed, the Runs menu and Go to Run N
    down to their marks, then the Runs count. "Run 1,234 Succeeded" reads
    whole at every width, and the idle line drops its explanatory clause
    before **No Run yet** would be cut.
  - With the Current Run's Tab closed, the line keeps the Run's name, and
    its live status always names the Run.
  - A refusal moves into the run line wherever its full alert would push the
    line below a short page, not only below 576px or 240px. Keyboard focus
    follows it between its two forms, its details no longer announce it a
    second time, and only the one-line form carries a tooltip.
  - Below 576px, Run and Cancel show only their marks; their words stay their
    accessible names and titles. Cancel's mark is now a stop square
    (`workbench.stop`) instead of the Close ×. Below 320px the Runs menu
    keeps its count, and the hidden Query heading stays the page's heading
    for assistive technology.
  - A short Pane that scrolls keeps the header with Run and Cancel in view,
    also when the page returns to a remembered offset.
  - Popovers opened from the run line stay inside the Window at 400×270, and
    a narrow Runs menu stacks each row's SQL under its facts instead of
    cutting them; keyboard focus on a row shows its whole first line.
  - The binding summary uses the header's free space before it ellipsizes,
    and a lost Session's editor takes the rest of a tall Pane.
  - The first width boundary stays 576px, an owner-visible assumption that
    #659 D3 lets acceptance move while the order holds; the Run page will
    share it.

- Fix the Run Tab organization of [#657](https://github.com/prisena/prisena/issues/657)
  as [#665](https://github.com/prisena/prisena/pull/665) shipped it.
  - An inactive Run Tab is as wide as its **Run N** needs, up to the Tab
    width limit. A fixed 120px cut "Run 12" and every later number beside a
    failed Run's badge to "Run 1…", and "Run 1,234" even without one. A
    crowded strip still scrolls rather than squeezing it.
  - A disabled Close or Unpin, such as a pinned Run's while its Session
    closes, stays dimmed on the active and the hovered Tab.
  - After Reopen, a new Run follows the replaced Session's Runs instead of
    landing between them and the File Tab that took the lost one's slot.
  - The Runs menu uses the same batch rules as a Run Tab's menu instead of
    its own copy. Every batch names the Runs it leaves open by one rule:
    queued, running, pinned, or held while the Session's last Query settles.
    That **Kept open** text is also the action's accessible description, so
    a screen reader reaches it on a disabled action too.
  - The Runs menu's batch closes stay at its foot while only its list
    scrolls, and the menu keeps to the room beside its trigger, so neither
    end leaves the Window.

- Read a Run's evidence on its page and retire the Run Result Tool
  ([ADR-0182](docs/decisions/0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md),
  map [#649](https://github.com/prisena/prisena/issues/649)).
  - A succeeded Run's page has three views, chosen by its evidence Tabs (each
    stating its count) or the Outline: **Results** (Rows, or Batches with the
    batch total), **Plan** (one retained phase, Map or Raw) and **Profile**
    (Operators, Observations). Each choice is a Back/Forward position, and
    the view chosen carries to the next Run's page. The Summary and Arrow
    pages are gone; their batch summaries are Results' Batches, unavailable
    with the reason where none were retained.
  - The selected operator's quick look sits beside the Plan Map: its kind,
    label, attributes with output schema, then its summary metrics, with
    **Show in Profile** and **Show in Raw**. A Plan Phase Pair shows it on
    each side; the Outline no longer holds a Plan inspector.
  - Profile is interim: it reads the executed phase's bounded node metrics
    and says what they hold, never a complete capture, until ADR-0181's
    evidence segment is delivered.
  - Properties states the Run on a Run Tab: the file it read with its
    Revision, access, remote requests and bytes and any cleartext warning,
    the bounds that held its Results back and any truncated cells, its Table
    Bindings, resource reservation and engine settings, the same on every
    view. A queued or running Run states what is known so far.
  - The Outline lists a Run Tab's addresses — Results, its retained phases in
    the engine's names, Profile — only what the Run has, nothing under a
    queued or running Run.
  - The Run Result Tool, its context rail and its two automatic reveals are
    removed. On a Run Tab the Panel says it has no Tool for the Tab and offers
    Hide Panel; nothing opens or hides by itself.
  - The Workbench State Document is schema 4: a schema 1, 2 or 3 layout loses
    the Run Result View, its Region's first remaining View becoming active
    where it was, and keeps everything else; the rail's remembered choice is
    dropped.
  - Marks: a new `workbench.profile` mark (pulse) for the Profile view;
    `workbench.results` now means a Run's Results view and `workbench.arrow`
    its Batches.

- Run, cancel and switch a Run's views from the keyboard and a native
  **Query** menu ([#658](https://github.com/prisena/prisena/issues/658)).

  | Key | Action | Where it acts | Does nothing |
  | --- | --- | --- | --- |
  | ⌘↩ | Run | The editor page, including inside the SQL editor | A Run page; while the Session's Run is queued or running |
  | ⌘. | Cancel Run | The editor page's queued or running Current Run; a queued or running Run page's Run | Everywhere else |
  | ⌘1 · ⌘2 · ⌘3 | Results · Plan · Profile | A Run page whose Run delivered evidence | The editor page; a queued, running, failed or canceled Run page |
  | ⌘F · / | Focus the current view's search | A Run page's Plan Map (/ only outside a text field) | Elsewhere; ⌘F in the SQL editor stays its own find |

  - ⌘1–⌘3 choose the Run page's Results, Plan and Profile views through the
    same `selectRunView` as its evidence Tabs and the Outline's view rows, at
    the address last chosen in each view.
  - The SQL editor no longer binds ⌘↩ (CodeMirror's blank-line command), so
    the key never inserts a line. A refused submission still explains itself
    beside Run, and an accepted Run's Tab takes focus as a click on Run does;
    ⌘. moves no focus.
  - Every key yields to IME composition and to a component that already
    handled it. An open dialog, menu or popover takes the key: ⌘. closes it
    as Escape does, including the confirmation before closing a running Run's
    Tab, and the other keys do nothing behind it. ⌘P, ⌘,, ⌘O, ⌘⇧O, ⌘⇧N, ⌃-
    and ⌃⇧- keep their meanings.
  - The menu bar's **Query** menu lists Run ⌘↩, Cancel Run ⌘., Results ⌘1,
    Plan ⌘2, Profile ⌘3, Edit SQL and Use this SQL. Its entries are enabled
    or greyed, never hidden, by the frontmost window's active Tab; choosing
    one acts there as the key and the page's button do. Keys act on the
    active Tab of the window they are pressed in, an Editor Window included.
  - Run, Cancel and the Run page's three evidence Tabs name their key in
    their tooltip and `aria-keyshortcuts` (`Meta+Enter`, `Meta+.`,
    `Meta+1`–`Meta+3`) at every width, including when Run or Cancel shows
    only its icon.

- Split the standalone Run Evidence freezer into inventory and final value
  capture. Inventory copies the actual graph's identity and native labels and
  keeps its metric handles without directly retaining the execution plan.
  Callers can release engine owners before reading final values, including
  updates made by their destructors. Inventory is a registration snapshot;
  it does not prove producers stopped or include later registrations. Current
  Query Jobs still use V2 capture.

- Carry a Query Run's evidence segment from the Worker to the WebView
  (ADR-0181). A Query Job's result can hold a second part: the Worker stages
  the Run's NDJSON segment under a per-Run budget that counts every byte but
  the plan phases (64 MiB until `runMetricsMib` exists) and a Worker-wide
  staged evidence limit (256 MiB until `stagedEvidenceMib`), checked only as
  metric pages are allocated, so neither refuses a submission and nothing
  staged is evicted. After the Results object the Host fetches the segment
  on the bulk lane in 1 MiB chunks, each once and in order, verifies the
  joined segment's length and SHA-256 before it hands out the last chunk,
  and keeps none of them; `fetch_format_job_result` with `evidenceChunk`
  returns each chunk as one framed raw response. One acknowledgement or
  discard settles both parts, and a chunk that cannot be delivered keeps the
  Results claimable. A failed or canceled Query that kept partial evidence
  finishes with an evidence-only result and states `resultAvailable` on its
  terminal event. No Query stages a segment yet; the Query adapter and the
  frontend reader adopt it next.

- Query editors adapt to their own Pane's size ([#659](https://github.com/prisena/prisena/issues/659)).
  SQL keeps at least three visible lines; with the Tool Panel closed, the
  minimum 400×270 Window fits the editor and one Current Run line without
  page scrolling. Below 576px,
  binding text, the Run name/duration and the SQL-changed text give way;
  below 320px, the heading gives way and Collect metrics reads Metrics.
  Controls retain their full accessible names and help. Binding and refusal
  details remain reachable, and only a shorter Pane scrolls the Query page,
  using its existing remembered scroll position.

- Separate Query preparation from its single execution attempt. The Worker
  keeps the prepared owner and its actual plan through success, execution
  failure or cancellation, then releases engine owners before runtime drain.
  A dropped execution future cannot be resumed or run again. Existing V2
  results, metrics bounds and failure presentation remain unchanged; this
  does not establish the later complete-capture barrier.

- Retain DataFusion's actual multi-partition execution root, including its
  implicit `CoalescePartitionsExec`, for the Executed plan and spill readings.
  Add a separate native Run Evidence freezer and incremental frontend NDJSON
  reader: native values are detached once, summaries use the engine's rules,
  and runtime records are kept whole or discarded on a byte-budget failure.
  The reader validates arbitrary chunk boundaries, identities and counts before
  publishing observations. These helpers prepare ADR-0181; current Jobs still
  use V2 results, without the new terminal barrier or segmented delivery.

- Define the separate Run Evidence record contract of ADR-0181 and generate
  its TypeScript types and validator. The model keeps all 17 native metric
  variants, exact decimal-string values, nanosecond timestamps, ordered labels
  and native displays; engine summaries identify their rule and sources and
  exclude Custom metrics. Plan-only projections use operator-graph version 2,
  separate from observations.
  This adds the model foundation; current Query Jobs still use their V2 frame
  while capture and segment delivery are implemented in subsequent slices.

- Run Tabs can be pinned and closed in batches ([#657](https://github.com/prisena/prisena/issues/657),
  the second slice of the Query redesign).
  - A new Run Tab opens after its Session's last Run Tab in the editor's
    Pane, or immediately after the File Tab when that Pane has no earlier Run.
    Inactive Run Tabs keep the compact **Run N** title; hover keeps the full SQL.
  - A Run Tab's menu adds **Close Other Run Tabs**, **Close Run Tabs to the
    Right**, and **Close Failed and Canceled Run Tabs** for its Session in
    that Pane, plus **Pin / Unpin**, **Use this SQL** and **Copy SQL**. The
    editor's Runs menu adds **Close Failed and Canceled Run Tabs** and
    **Close All Run Tabs** across its Session's Panes and Editor Windows.
    Long context menus scroll within the window, including its minimum size.
  - Run batch actions show the number they will close when the menu opens,
    disable a zero count, and leave queued, running and pinned Runs; their
    hover names the Runs they leave. Closing releases each Tab's evidence
    and leaves its Run Record. Nothing closes automatically.
  - A pin stays with its Tab when moved and replaces the close button with
    an Unpin action; an explicit Close can still close it. The neutral
    `workbench.pin` mark uses the existing Codicon `pinned` and has no Color Owner.

- Every accepted Query Run has its own Run Tab
  ([ADR-0180](docs/decisions/0180-give-every-accepted-query-run-its-own-run-tab.md),
  map #649, the first slice of the Query redesign).
  - The Run Tab opens when the Worker accepts the Run (the Job's
    `submitted`), in the editor's Pane, with its number, a queued or running
    page and its own Cancel, and takes focus unless the reader moved on after
    pressing Run. It then keeps its outcome: a succeeded Run's evidence pages,
    a failed Run's typed failure (`workerLost` when its Worker stopped), or a
    canceled Run's note. Failed and canceled Runs keep their number. The
    loading page that covered the File Tab while a Query ran is gone; the
    File Tab stays on its Query page.
  - A submission refused before acceptance is not a Run: it opens no Tab,
    takes no number, and its reason stays beside Run on the editor page.
  - The editor page gains a **Collect metrics** checkbox beside Run, on for a
    new file and kept per Session. It is frozen into the Run Input, which the
    Query request now carries as `captureProfile.runtimeMetrics`
    (`collect` or `off`); with metrics off the Run keeps its Results and all
    four plan phases, the Executed one without runtime metrics.
  - One run line under the SQL states the Current Run — the Session's most
    recently accepted Run, whatever its state — with **Go to Run N** while its
    Tab is open, a **SQL changed since Run N** chip when the draft differs
    beyond whitespace, and a **Runs** menu listing every open Run and the 100
    most recently closed, each with **Use this SQL**. The Current Run stays
    current even when its closed record ages out of the menu. While the Current
    Run waits or runs, Run becomes its Cancel. The Latest successful Run pointer
    is gone.
  - Every Run page carries **Edit SQL**, and **Use this SQL** while the editor
    holds different SQL; both reopen a closed File Tab beside the Run Tab,
    and after Reopen reach the Session that replaced the Run's. Use this SQL
    replaces the draft as one edit Undo takes back, and runs nothing. These
    actions and Go to Run activate the destination's Editor Window and focus
    SQL there; replacing SQL stays undoable when that editor first opens or
    the reader has just typed.
  - Closing a queued or running Run's Tab asks first, then cancels the Run
    and closes it; batch closes skip such Tabs, and closing an Editor Window
    by hand sends them back to the main window without asking. A File Tab
    closes while its Run runs. Closing a Run Tab releases its evidence and
    keeps its record in the Runs menu; it is not reopened.
  - Reopen and Open Latest carry the draft and the metrics checkbox into a new
    Session whose Runs menu starts empty. An Explorer open or Query Current
    File of a source whose live Session only Run Tabs still reference gives
    that Session its File Tab back; Query Current File now replaces the draft
    with `SELECT * FROM data` (undoable) and runs it as Run does.

- A living design-system reference, `design/design-system/`, opens from the
  dev server at `/design/design-system/index.html`.
  - It reads from the working tree every token for both themes, the Semantic
    Mark catalog, the English catalog and the formatters.
  - It draws the shared controls, figures, navigation and shell with the
    product's own classes, beside the markup that makes them.
  - Its token roles, rules and an audit of the styling code are written by
    hand and dated by commit.
  - Its Export section copies a resolved token snapshot as CSS or JSON.
  - It is never a build input. `tsconfig.design-system.json` type-checks it
    with the frontend.

- The Preview Tool reads the rows of the page it shows while the reader sees
  it ([ADR-0179](docs/decisions/0179-read-a-pages-rows-while-the-preview-tool-is-shown.md)).
  On a local source it no longer offers a **Read** action: it opens straight
  into its loading state, drawn in the window's own frame, and then the rows,
  for the file's landing page and every page with rows the reader opens. A
  Tool the reader does not see — another Panel Tool selected, a collapsed
  View, a closed region — reads nothing until it is shown. While the
  Session's Query runs it says the read waits and reads once the Query ends;
  a window the Query refused is read again then; a failed one keeps its
  Retry. A remote source keeps the Read, since navigation there performs no
  network I/O. The Tool's Close button is gone: a shown Tool would read its
  page's rows again at once, so hiding it or leaving the page ends a window.
  The Session I/O gains `ensurePreview` in place of the Tab's
  `dismissPreview` action and its reducer transition.

- A physical Page's bytes can be browsed whole
  ([ADR-0178](docs/decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md),
  issue #642). The Page's page previews them in place of its 64-byte On-disk
  payload sample: its parts with their sizes and its first 64 bytes as
  stored. The preview's chevron, a part, a byte or the subject bar's new
  **Bytes** read opens the Page's **Bytes page** (`… › Page #1 · Data Page V2
  › Bytes`), which Back, Forward and the breadcrumb leave and return to, and
  which every Tool follows as the Page. Its **On disk** view runs from the
  Page header's first byte through the stored payload's last, at Page or file
  offsets; a compressed Page adds **Decompressed**, its codec-decoded payload
  at payload offsets of its own, or the reason it was not decoded. Bytes draw
  in hexadecimal or binary beside ASCII, as many to a row as the width
  allows; a strip and legend name the parts, each in a hue of its own
  (`--byte-header`, `--byte-repetition`, `--byte-definition`,
  `--byte-values`, `--byte-opaque` — repetition and definition levels no
  longer share a violet, nor the header the accent) and by a mark of its
  own, with the codec, encoding and type tags its decoder stated after it;
  an offset field takes a decimal offset or a hexadecimal one after `0x`.
  The Bytes page fills its pane as the Query editor does, drawn as every page
  is, with no card and no frame of its own: the page's own identity bar
  heads it — the bytes mark in the page's tone, `Bytes · On disk`, the page's
  name and kind, its Selected bytes read — and under the section rule its
  choices and parts sit on the page's text edge, the grid takes the rest
  under a head band in the page's tone, each byte a flat tint of its part's
  hue rather than a key, and a status strip at its foot states how much of
  the view is loaded and where it comes from. The
  reader selects bytes by pressing them: a click selects one byte, and Shift
  or ⌘ with a click every byte from where the selection began through it;
  Control-click stays the secondary click. Pressed and dragged more than
  five pixels, the pointer sweeps every byte from where the selection began
  through the one it reaches, in hexadecimal or ASCII as it was pressed, so
  a click's tremor still selects one byte; held past the grid's top or
  bottom it scrolls the grid, faster the farther past, and moving it with
  no button held selects nothing. Shift with an arrow key extends the
  selection, Escape keeps one byte and ⌘A (Ctrl+A) selects the view; a
  legend entry selects its part whole. The selection is the
  editor's selection wash in place of each byte's part tint, the region it
  covers outlined in accent, and the byte the reader is at solid accent. A seventh Tool, **Selected bytes**, opens in the bottom Panel when
  a Bytes page does and reads the selection in the Properties Tool's
  grammar, its groups in the hue of the part that holds it: where it is and
  its length, one byte in each base or a span's hexadecimal and UTF-8 text,
  the little-endian numbers exactly its length holds — int8 and uint8 for
  one byte; int16, uint16 and float16 for two; int32, uint32 and float32 for
  four; int64, uint64 and float64 for eight; a varint and its zigzag only
  when the selection is exactly one — and what decoded it: the Page header's
  field (path, value and bytes, where the decoder read it) with every field
  of the header, each selecting its bytes whole, or its parts' facts (codec,
  encoding, physical type, declared values, entries…), and for levels and
  values a way to the Physical entries. The
  remembered Workbench layout becomes schema 3: a layout remembered before
  keeps its arrangement and gains the Tool beside Physical entries. Hex or
  Binary and the offsets are remembered across restarts; where the reader
  was is kept for the 64 most recent pages until the app quits. The detail
  read brings each view's first 16 KiB and the header's fields; the rest is
  read one 16 KiB window at a time through the new live read
  `parquet.page-bytes`, which the WebView addresses by the view's own request
  and a window ordinal, never an offset; a byte not read yet is dots. The Document's `bytes` block becomes a block of byte views with
  fields and facts, at most one to a page (a new `header` byte tone, the
  `prisena-document-bytes-v1` window and the `loaded` and `prefix`
  coverage), and the Browser Mock is re-recorded. Two fixes came with it:
  Page Detail no longer reads a Page past its 8 MiB decode limit whole (such
  a Page failed the read's range bound), and a canceled, timed-out or
  budget-limited read no longer makes a Session report its file as changed.
- Marks for a Page's bytes (ADR-0178, `docs/SEMANTIC_MARK_SYSTEM.md`): the
  byte grid `structure.stored-payload`, which nothing drew since the 64-byte
  Stored payload route retired, is bound as `bytes` and now means a Page's
  stored bytes and bytes no decoder tells apart; it heads the Bytes page,
  the page's bytes card, the Bytes crumb and reads and the Selected bytes
  Tool. Three Workbench marks are admitted for the parts of a byte view —
  `byteHeader` (Codicon `bracket`), `byteValues` (`symbol-variable`) and
  `byteDictionary` (`symbol-enum`) — and repetition and definition levels
  take the REPEATED and OPTIONAL marks. The Bytes page's legend, the page's
  preview, the Parquet Page's picture of its bytes and the Selected bytes
  Tool name each part by one of them, replacing colour squares and the
  borrowed `pageData` and `introspect` icons.
- Every page figure now carries actual supporting text on its bottom line.
  Parquet figures explain their scope or counted unit where no range or
  compression detail was supplied, and Run figures state retained result
  evidence. Existing specific captions and aligned three-line layout remain.
- Intermediate breadcrumbs now open parents known through the Outline even
  if those pages were never visited. Direct jumps to a physical Page can
  return through its Column Chunk and Row Group; bounded ancestor discovery
  also works while the Outline is hidden, without guessing unknown targets.
- Navigating directly to a page now reveals its Outline row even when the
  ancestor branches have never been expanded. The Outline follows the
  page's real breadcrumb trail through bounded retained listings, opens the
  path, and selects and scrolls to the row without taking editor focus.
- Page figures share three aligned lines at every width: label, value and
  bottom caption. Compression ratios stay on the caption line, and figures
  without supporting detail reserve its space across pages and wrapped rows.
- The Explorer and the Outline follow the active editor, as Code-OSS's
  `explorer.autoReveal` and Outline reveal do. Making another Editor Group or
  Tab active — or a new Route in the same Tab — opens every folder and Outline
  row on the way to it, a folder never listed listing its first page as a
  click would (a reveal never follows a Load more), and scrolls the row to
  the middle of its tree when it is not already in full view. Its Outline
  row reopens even where the reader had shut the path, and the row becomes
  the tree's keyboard stop without taking focus from the editor. The
  Explorer's selection is now only the active Group's source; another
  Group's source keeps the open-elsewhere dot, so the selection visibly moves
  with the Group the reader is in. A hidden Explorer or Outline reveals once
  it is shown, and anything the reader does in the tree first stops a reveal
  still waiting on a listing.
- Every layer page now reads as the file's landing page does: a few figures,
  one picture of its parts, then its details
  ([ADR-0177](docs/decisions/0177-open-every-layer-page-with-figures-a-picture-then-details.md)).
  The Row Groups listing states how its Row Groups are sized (median rows and
  median stored bytes with their least and most, page-index coverage of the
  file's Column Chunks, Row Groups that declare a sort order) and draws every
  Row Group's stored bytes in file order against their decoded size. A Row
  Group and a Column Chunk open with their rows or values, chunks or nulls,
  retained physical Pages (with their dictionaries) and stored bytes above
  their Structure overview. A physical Page opens with its rows over their
  range, its values, nulls and stored bytes, and draws where its bytes go —
  header, stored payload, then each codec-decoded section once its detail
  read lays it out — so a Page no longer opens empty while that read runs.
  The Schema page draws each leaf's stored bytes largest first, a leaf field
  its Column Chunk in every Row Group and a group its member leaves; every
  bar opens the page it stands for, and the bars are one Tab stop walked
  with the arrow keys. The Document contract gains the `bars` and `series`
  layouts and a bar's row `link`, and the Browser Mock is re-recorded.
- The macOS traffic lights sit on the title row's mid-line with the app name
  and the Command Center. tao reads `trafficLightPosition.y` as the height of
  AppKit's title-bar container less a button, not as the buttons' top, and
  macOS 26 and later keep the 14pt buttons 9pt above that container's bottom
  edge, so `y: 17` had drawn them 2.5 points high (centred at 15 on the
  35-point row). Every window now takes `y: 19.5` from one
  `TRAFFIC_LIGHT_POSITION`, centring them at 17.5; `x: 14` keeps the close
  button on the Activity Bar's icon column.
- Pages say each thing once and stop explaining themselves
  ([ADR-0175](docs/decisions/0175-state-each-reading-once-and-rule-one-line-listings.md)).
  The Properties Tool, now alone on the right, names its subject by kind and
  name only: the file's path and Revision are its Source facts (the path cut
  in its middle so the file's name stays read), where a subject sits is the
  breadcrumb's, and "Ready" and "decoder native" no longer sit on every
  subject line. The status bar no longer repeats the file, its size and
  modification time; the Revision page no longer repeats the path, size and
  modification time or explains the hash and the guard; Column Chunk and Page
  pages lose the Location the breadcrumb states; the Row Groups listing and
  the Arrow page no longer repeat the Overview's and the Run Summary's
  figures; and a page titled "Row Group #0" no longer says "Row group" above
  it. Figure captions that restated their labels, the Preview, Explorer,
  Query, generator and Connections explanations, the Plan's evidence labels
  at rest, the Physical entries' context rail, a rows window's note
  restating its own title and the caveat every Open repeated are gone; a
  reason stays wherever something is unavailable, partial or refused.
- Tables draw a hairline between columns, head and body, and every column is
  its own cell: the two-line compound cells ("16.6 KiB / of 34.9 KiB 2.11×")
  are split into columns of their own, the row's way in frozen while a wide
  table scrolls sideways. No table row, fact or rail reading grows past one
  line any more: a value too long for its column ends in an ellipsis, with
  its whole text on hover and in a copy. The Document contract drops its
  column `groups`, and the Browser Mock is re-recorded.

- Frozen table headers and body cells use CSS sticky positioning, keeping
  their horizontal position synchronized with browser scrolling. Pinning no
  longer waits for a scroll callback or writes an inherited style property on
  every movement. Multiple frozen columns follow the resolved column widths,
  including manual resizing.

- Virtual tables no longer rebuild their rows for every pixel of scrolling.
  The browser retains the exact scroll position while React updates only when
  the virtual row window changes. Precise scroll callbacks, keyboard focus,
  restored positions, resizing, page replacement and first-visible evidence
  retain their existing behavior.

- A full Workspace page reload, including Vite's full-reload fallback, no
  longer leaves an old hidden Editor occupying the warm-window slot. The
  native owner now releases its old Editor presentations when the replacement
  document starts loading, so subsequent Tab tear-offs can connect again.
  Other Workspaces and the replacement document's new Editor are unaffected.

- macOS development and release builds now offer **Settings → Appearance →
  Prefer high refresh rate**. The choice persists and takes effect after
  restarting Prisena, including for future Workspace/Editor Windows; import,
  reset and recovery follow the same boundary. A saved change shows Restart
  required and returning to the startup choice cancels it. Off restores WebKit's
  system policy; the old experiment environment variable is retired. The
  detected private adapter verifies readback and attempts rollback on failure
  ([ADR-0176](docs/decisions/0176-support-a-persisted-high-refresh-preference-on-macos.md)).
  Real native testing found that changing the private flag in a live page does
  not reliably change WebKit's cached cadence, so saving a preference never
  reloads the user's work. The development line reports `rAF/s` with a bounded
  median reference; Performance measures callback intervals. These are not
  screen-frame counts, and the development line stays excluded from release
  builds. See [build instructions](docs/BUILD.md#native-high-refresh).

- A View dragged by its header shows where it will land, as Code-OSS does:
  among a Side Bar's Views the half of the View it would take lights up (a
  collapsed View marks the edge instead), the space below the last View takes
  it to the end, and the header's image follows the pointer while the
  grabbing cursor holds over the whole window. Nothing lights up over the
  dragged View itself, and a View released where it already was keeps its
  place and stays collapsed instead of opening. The whole Side Bar used to
  light up, so a short drag often ended without moving anything.

- Every boundary in the Workbench follows the pointer, as Code-OSS's sashes do
  (ADR-0174). A sash between two Views stacked in a Side Bar resizes them,
  carrying on into the next View once one reaches its minimum, and a
  double-click shares them evenly; their heights are remembered across
  restarts. Side Bars and a side-docked Panel no longer stop at 420px and every
  sash runs until the Editor keeps 220px (bottom Panel: down to its restore
  strip). A Side Bar or Panel dragged below half its minimum closes, and a
  closed one can be dragged back out from its edge; a double-click on a
  Region's sash returns it to its default size. Editor Splits stop only at
  their Editor Groups' minimum instead of 10–90 percent and even out on a
  double-click; the Preview metadata rail and the Plan's Phase Pair splitter
  lost their fixed limits too. The Settings window resizes from any edge or
  corner and moves by its header, as Code-OSS's modal editor does, settling
  back into the centre near it; a double-clicked edge restores its default. While a sash is dragged the whole page keeps its
  resize cursor and selects nothing, and a sash highlights after the pointer
  rests on it, as upstream's do.

- The Outline stands under the Explorer on the left by default, and Properties
  reads alone in the Secondary Side Bar. Clicking the selected Explorer item in
  the Activity rail closes that Side Bar, Outline and all, as Code-OSS does. A
  remembered layout keeps its own placement; Reset Layout returns to the new
  default.

- Windows go down to Code-OSS's 400×270 (the main window stopped at 1080×700,
  Editor Windows at 720×500). A narrow title bar keeps the Command Center
  centred by showing only its search glyph, then hiding the history arrows; a
  narrow Status Bar clips instead of running items into each other.

- The Workbench State Document is schema 2: the layout also keeps each stacked
  View's height. A schema 1 document is read as before and rewritten as schema
  2 by the next change; the previous build leaves a schema 2 document
  untouched. The wire type generator no longer mistakes a field named
  `properties` for the JSON Schema keyword.

- The Workbench remembers how the reader left it (ADR-0173). A restart keeps
  the Tool Dock layout — which Region holds each Tool, which Regions are open,
  their sizes, the Panel's position, alignment and maximized mode — and the
  main window's position and size (AppKit's frame autosave, recentred when its
  screen is gone). Presentation choices are kept too, in every window: the
  Quick Look's colour, range and numbers, the Plan's Map, Profile or Raw view
  and its map's zoom and Fit width, the metric profile's order (now kept when another metric is chosen, and read
  in plan order where a metric cannot be read by value), the Preview and
  Physical entries metadata rail, its width and the metadata columns, and the
  Run Result's context rail. The empty startup Welcome still opens with every
  Region closed; the first Tab opens the remembered ones. The state lives in a
  native `workbench-state.json` beside the settings, not in Settings or its
  export; a torn-off Editor Window starts from its main window's current
  layout but keeps none of its own.

- Properties reads beside the page by default: the Secondary Side Bar holds
  the Outline with the Properties Tool under it, and the Panel holds Preview,
  Physical entries and Run Result. Reset Layout returns to this.

- Hiding the Panel's last Tool while the Panel is maximized also leaves
  maximized mode; before, the closed Panel kept the Editor replaced by an empty
  area.

- Detached Tabs keep rendering through the native window's reveal growth. The
  React fallback now uses the Tool Dock's own minimum viewport instead of a
  stale 422px height that could throw and clear the entire Editor Window.
  Failed Editor Window startup also displays its error without waiting for a
  presentation callback that a failed connection cannot receive.

- Closing an Editor Window closes its Tabs (ADR-0172). Each closes as its own
  Close would, one after another; a Tab whose Close is refused then (a running
  Query, an Open that cannot be cancelled) or whose release fails returns to
  the main window once the rest have closed, as Code-OSS 1.139.1 closes an
  auxiliary window's editors and merges back only those that must confirm.
  Before, every Tab came back to the main window. To keep a Tab, drag it to
  another window or use Move All Tabs Back to Main Window, which still returns
  them all.

- Editor Tabs follow Code-OSS 1.139.1's connected Tabs. The strip takes
  `editorGroupHeader.tabsBackground` (#202122 dark, #EAEAEA light) with no rule
  beneath it. The selected Tab is the document's own surface from the strip's
  top to its foot, with a 5px cap and 5px concave shoulders flaring into the
  breadcrumb row, and no hairline around it. The first Tab starts at the
  strip's edge with a straight left side. Unselected labels use
  `tab.inactiveForeground` (#8C8C8C / #606060) and a hovered Tab fills with
  the foreground at 6% over the strip. Close keeps its reserved column, now
  28px plus the shoulder. An inactive Pane still quiets its selected Tab.
  Segmented choices keep their raised strip and hairline: they no longer
  borrow the editor Tabs' look, which they were drawn after.

- Tool Tabs are buttons again, apart from the Editor's connected Tabs: as
  Code-OSS 1.139.1 draws every pane tab, each is a 32px hit target holding a
  24px pill inset 2px, filled with the list selection colour when selected and
  the list hover colour under the pointer, with unselected labels in
  `panelTitle.inactiveForeground` (#8C8C8C dark, #606060 light). The row sits
  on its card with no raised strip and no rule beneath it, and keyboard focus
  rings the pill. This reverses the folder-tab presentation the Panel Tools
  took on 2026-10-02 (#553); segmented choices keep their own look.

- The title bar's layout toggles show each part's state as Code-OSS 1.139.1
  does: the Primary Side Bar, Panel and Secondary Side Bar marks while the
  part is requested open, and their `layout-sidebar-left-off`,
  `layout-panel-off` and `layout-sidebar-right-off` Codicons while it is
  closed. The hidden state is a new `off` variant of `workbench.primary-sidebar`,
  `workbench.bottom-panel` and `workbench.secondary-sidebar` (meaning text
  updated; no id added), and `WorkbenchIcon` takes a `variant`. The Customize
  Layout dialog keeps the parts' fixed marks beside their stated visibility.
  The title bar's actions draw in `titleBar.activeForeground` (#8C8C8C dark,
  #606060 light), as do the title row's text and the Settings window header,
  which upstream's modal header colours the same way; they fill with
  `toolbar.hoverBackground` under the pointer and `toolbar.activeBackground`
  while a menu is open, keeping their colour.

- The Activity rail and the window shell follow Code-OSS 1.139.1 Modern UI.
  Which surfaces join is unchanged: the rail and the Primary Side Bar are one
  surface with a single seam, and the Editor, the Panel and the Secondary Side
  Bar are separate cards. The rail's selected square now takes
  `activityBar.activeBackground` (#313233 dark, #D6D6D6 light), the colour VS
  Code actually renders because its theme rule for the checked item is
  appended after the bundled Modern UI rule it ties with; ADR-0095 had read
  `list.inactiveSelectionBackground` from the token chain. The title bar is
  part of the shell: one colour with the gutters and no line or shadow under
  it, so the cards' own top edges are the only seam. The shell keeps
  upstream's 4px gutter on both window sides and between the cards and the
  status bar, whose 22px row now has the 6px gutter floating panels reserve
  beneath it; the Editor is 4px wider and 8px shorter at every window size and
  the smallest projection is 576×427. An inactive dark window repaints the
  shell, title bar and status bar #121314 while the rail and the cards keep
  their surfaces; the light theme does not change.

- Native development starts from `bun run dev`, `npm run dev` or `./run-dev.sh`
  without a separate dependency install. The launcher prepares a project-local
  pinned Bun when needed, checks native prerequisites and prepares the pinned
  Rust toolchain before the locked install; Tauri generates the current app icon
  before compiling the development Host.

- Remove repeated validation of accepted Generator requests and fixed options
  during local state reads, settings catalog self-comparisons, and Document
  scalar checks already enforced by generated schemas. Result envelope limits
  use the actual encoded bytes; route, publication and resource checks remain.
  Local acceptance runs shared checks once and adds separate feature matrices.

- Plans keep a usable Map, Raw and Profile height when expanded capture warnings
  fill a small window. Keyboard scrolling reaches both the original warnings
  and the plan without changing the Panel's requested size.

- Worker clock probes run on the diagnostic receiver and retry bounded unsent
  delivery, preserving clock proof when a caller races socket activity. Begin
  starts its lease-renewal interval immediately; only delivered probes authorize
  a clock reply, and unavailable diagnostics keep their honest coverage.

- Editor Windows receive application settings and Worker availability events
  through callbacks registered in their owner's realm. Warm and visible Editors
  keep those updates without native missing-callback warnings; closing a child
  retires its subscriptions once, including an installation still in flight.

- Plan capture shortfalls identify their real operators and measured omissions.
  Repeated warnings become one located summary with the original scope counts
  and verbatim evidence available in details. Profile leads with captured key
  metrics and folds other observations; capture limits remain unchanged.

- Answered Worker credential requests remain claimed by their readiness nonce,
  so a retained earlier snapshot cannot prompt for the same request again.
  Pending answer handles expire on completion; later readings keep the Worker's
  pushed state and original source binding.

- The Generator's steps scroll independently above a launch area that reserves
  its own height. Step navigation and focused inputs stay reachable at the
  minimum window size with the Panel open.

- Performance previews pair readable stage labels with verbatim wire names,
  scroll the report separately and keep export actions visible. Automatic
  deadline, settled-Job and extension-limit ends announce readiness without
  opening a modal; explicit Stop, including the native menu, and Watching
  snapshots open the preview from the Host's frozen end reason.

- Run Result shows a labeled Maximize Panel action and lets readers hide its
  context rail for the window session. A Panel whose assigned Tools do not
  apply to the active Tab explains that state and offers Hide Panel, while
  preserving its requested size and its drop target during Tool drags.

- Opening & Resources leads with configured capacity, effective capacity,
  last-ACK use and status. Complete Worker identities, cohort, revisions and
  ACK readings remain in expandable details; unavailable use is never zero.

- Performance captures after a Worker loss recover without restarting the Host.
  Retained Sessions and Runs no longer enroll closed diagnostic endpoints in
  later captures, and stopped receivers no longer consume the WebView final
  segment deadline. The capture that loses a source keeps its incomplete coverage.

- Query planning failures explain how to check table and column names and list
  the Session's retained tables. Query owns the failure notice; shell and
  Properties no longer repeat it. Native codes and bounded diagnostics remain
  available verbatim in details, and a successful Query clears the failure.

- Successful Runs receive a stable Workspace-wide number and a short SQL excerpt
  in Tabs, breadcrumbs, Quick Access, page headers and result titles. Closing a
  Run never reuses its number; Editor Windows show the owner's same names. Exact
  Run handles and complete SQL remain in details and hover text.

- The Generator's automatic folder name follows Scale Factor edits while keeping
  the batch timestamp. Editing the name preserves it across later scale changes;
  New batch restores automatic naming, and accepted batches keep their frozen name.

- Performance capture messages belong to their capture. A new capture clears
  saved, copied, canceled, failed and expired notices, including captures started
  from the native menu; late export, clipboard and preview results cannot write
  a notice onto a newer capture.

- A page's Properties and other Tool reads show the requested Tool when it lives
  in the Primary Side Bar by switching back from Generator or Connections to
  Explorer. The Tool keeps its position and subject; reads in other regions keep
  the current Activity.

- Native WKWebView capture state updates work again. The WebView's timer port
  passed `clearTimeout` as a method, which WebKit rejects, so the owner's state
  update threw when a capture froze: its Status Bar stayed on "Finishing", the
  preview did not open until another render, and the error path left WebView
  collection enabled after Off. The port now calls the timer functions directly
  and turning collection Off no longer depends on cancelling timers. Found during
  native GUI acceptance; Bun's receiver-tolerant timers had hidden it.

- Exported captures omit absent optional values instead of writing `null`:
  unlimited Query/Generate settings, unknown device counts and an unmeasured
  WebView refresh interval. The capture schema allows them only as absent, so a
  native export from a session with unlimited settings or a hidden warm Editor
  Window failed `scripts/perf/analyze.ts` validation.

- Copied capture summaries use the same wire names as the preview table, such as
  `webview/query/eventTimingDuration · pointerInput`, write `unavailable` for
  missing values and list unavailable measurements by name, instead of Rust debug
  names and `Some(…)`/`None`.

- Worker diagnostic records are no longer lost to momentary contention. Every
  producer now enqueues into one bounded lock-free queue and the Worker's
  diagnostic thread alone sends, keeping a batch a full peer buffer or the packet
  budget refuses for its next turn; only a full queue or an invalid record is
  loss. The Host delivers the associated records of a mixed batch at once and
  counts only a never-associated Job's records as lost. Phase5's warm Recording
  baselines had lost 2 and 4 records this way.

- Add bounded Rust-validated local capture summary/compare tools and explicit
  release baseline probes with source/binary/fixture provenance, balanced warm
  Query and process-cold Open samples, paired Off controls and separate V1 sink
  evidence. Keep normal/profiling and GUI/subprocess evidence distinct; native
  GUI acceptance remains pending. V1 stderr BrokenPipe cannot change Job results.
  Preserve actual 24-sample Off/On warm and process-cold experiments. The first
  measurement's two lossy warm Recording runs are kept; after the Worker send-path
  fix every re-measured Recording and Watching run has complete coverage and a
  qualified comparison, with native clock uncertainty retained.

- Repair Worker capture lifecycle and accuracy: stale Off cannot stop a newer
  recording; genuine Worker spans and resource counters appear in exported
  timelines with their native clock error. Source loss remains visible across
  owners, and finalization/partial failure and cancellation totals reflect the
  actual terminal commit. Diagnostic contention no longer delays Worker readiness
  or adds a loss/peak mutex wait under Job state. Native GUI remains pending.

- Performance capture accuracy: independent WebViews and reloads now retain
  distinct UI action identities; uninspected Event Timing entries are counted
  separately from dropped records; report and summary group omissions are retained
  in exported coverage. Native GUI acceptance remains pending.

- Add an opt-in independent Worker diagnostic FD, real startup/Job scopes and
  cutoff partial evidence. Queue reason sets, Query/cohort reservation peaks and
  exact executed-plan spill metrics enter bounded local captures; spill rows stay
  bucketed. Receiver Off/retirement isolates diagnostics from Jobs and authority.
  Native GUI acceptance remains pending; actual phase5 evidence is recorded
  separately with source/artifact/fixture provenance and comparison limits.

- Activate cold/reconnecting Editor diagnostics from the authenticated owner's
  cached capture state before the first projection, preserving real initial
  receive/commit observations without waiting or changing the Tab acknowledgement.

- Add bounded foreground WebView Event Timing, separate registered-handler delay,
  heartbeat lower bounds, window/refresh observations and actual Editor projection
  commits. Closed environment/capability facts and report definitions keep absent
  physical memory/occlusion explicit. The explicit `build:profiling` flavor observes
  actual/base React render elapsed in five fixed regions; normal production uses
  the ordinary renderer and labels React render measurements unavailable. Off and capture changes isolate child-only renders and
  immediately cancel pending collection. Native GUI acceptance remains pending;
  phases 4/5 are still outstanding.

- Isolate Performance state/token and flush events by native window, including
  owner-realm Editor callbacks. Save Last 30 Seconds now drains all relevant realms
  at a fixed Host cutoff for up to one second while Watching continues. Rebase
  unaligned clocks in every freeze mode, reject unproved calendar offsets, preserve
  genuine client losses separately from Host refusal counts, and reject stale clock
  probes without panicking the recorder. Native GUI acceptance remains pending.

- Add ordinary-build, default-off local Performance recording, explicit Watching,
  bounded preview/Copy Summary and native single-JSON export. Rust-owned closed
  segments, owner/generation/realm admission, quotas, four timestamp clocks and
  dense relative export preserve Job results; NSSavePanel uses atomic 0600 saving.
  ADR-0170 records R1+W/structuralExact. Native GUI acceptance remains pending.
  Off and generation changes immediately cancel pending scroll, Job-frame and
  render probes; non-reusable lifetime tokens and callback identity checks keep
  new capture periods isolated in both ordinary and development builds.

- Opt-in V1 WebView diagnostics split framed-envelope parsing/validation,
  plugin validation/model construction and Arrow decoding while preserving
  the total decode span. Result and Preview grids record their first visible
  row commit and bounded scroll-gesture/frame-gap aggregates, without offsets,
  content or new commands ([semantics](docs/PLUGINS.md#shutdown-and-diagnostics)).

- A development frontend (`bun run dev`, `bun run dev:browser`) shows one
  performance line in each Workbench Window's Status Bar: the last Open,
  Preview or Query attempt's measured stages (WebView dispatch to terminal,
  the Worker's execution and finalization, fetch, parse, decode, publish,
  commit, frame opportunity, result size) and the last second of that
  Window's animation frames (callbacks, nearest-rank p95, longest interval,
  intervals over 16.7, 33 and 50 ms). Clicking it or ⌥⌘P hides it for the
  session, and a hidden line runs no frame loop; `PRISENA_DEV_STATUS=0` and
  every build remove it, which `frontend-selection:check` verifies. The
  Job Channel's `completed` and `failed` events gain an optional, bounded,
  numbers-only `workerTiming` from the Worker's terminal snapshot, including
  all ten Open/Query phase fields. Query queue wait appears separately;
  execution shows its observed coarse phases, with absent or saturated
  durations omitted. The
  opt-in `PRISENA_TRACE_PLUGIN_PERF` records and stderr output are unchanged
  ([build](docs/BUILD.md#development-performance-line),
  [plan](docs/research/observability-plan-20261006.md)).

- Worker terminal diagnostics add fixed optional Open and Query phase durations,
  including runtime Query queue wait. Coarse local monotonic observations keep
  missing phases unavailable, ignore duplicate reports and saturate microseconds;
  the existing opt-in bounded Host diagnostic stream emits each present stage
  once, without source paths, SQL, values or raw errors. Job results, cancellation
  and authority are unchanged ([semantics](docs/PLUGINS.md#jobs-and-events)).

- Optional per-plugin Worker Query memory reservation capacity and execution
  units preserve each Query's own memory/spill limit and frozen executor weight.
  Both default to unlimited. Resource changes ACK target immediately and drain
  accepted Query cohorts before activation; Settings shows target/effective
  policy and explicit usage readings, while Runs freeze their accepted limits.
  Weighted Window rotation has bounded bypass; retained engine reservations or
  accounting faults fail the epoch before capacity release. These are scoped
  reservations/scheduling limits, not CPU or RSS caps ([ADR-0169](docs/decisions/0169-share-query-resource-reservations-by-worker-cohort.md)).
  Query-disabled builds hide the resource controls while retaining the complete
  persisted catalog. Settings replies/events preserve document and exact-epoch
  reading order; unavailable or incomparable Worker readings remain unknown.

- Query Engine adds `executorThreads`, default 1, range 1–16, frozen with
  each Run. 1 preserves the current-thread executor; higher values create a
  separate async worker pool per Query. Partitions remain a separate setting.
  Runtime shutdown still joins workers and nested blocking tasks before the
  adapter returns and the Job releases capacity. Pending owning Windows now
  rotate inside each Operation class, with FIFO per Window; running Jobs and
  credential waits are not preempted. Query concurrency, timeouts, partitions
  and memory defaults are unchanged. Shared executors and process budgets
  remain deferred ([implementation](docs/research/plugin-followup-executor-scheduling-20261005.md)).

- An ignored probe now runs the same bounded Queries through the Host API
  against the release Worker binary the Host spawns and confines, and against
  the Worker served in-process
  ([record](docs/research/plugin-followup-runtime-policy-20261005.md)):
  metadata tables at the Page cap, a CPU-bound join aggregation, a cancel while
  a join runs, and a second Window's Query behind it, with the Worker's CPU
  time, footprint and threads. `scripts/probe-plugin-runtime.py --stages
  spawned` builds that Worker for the default configuration in a target of its
  own and records the rustc options it and the harness were compiled with
  (the same, without cross-crate LTO; the follow-up's phase 2 record wrongly
  implied the release build had LTO). On this machine a running join's cancel
  was acknowledged in about 0.1 ms but only ended the Job when the join had
  finished, about 380 ms later; and at the default Query concurrency a second
  Window's 2 ms Query waited about 520 ms for the first, against 3 ms at a
  concurrency of 2. Designs for a Query executor and for cross-Window fairness
  and process budgets are recorded, not implemented; no default changed.

- Parquet's `row_groups`, `column_chunks` and `pages` tables define each
  column once: its SQL name, type and nullability sit beside the function
  that builds it, and the schema is derived from that list. A reordered or
  inserted field can no longer put one reading under another column's name.
  Their schemas, rows, plans and build costs are unchanged. New tests read
  each column by name against the footer and offset index as parquet-rs reads
  them, on the tracked file and on a varied one written at test time. The
  [plugin guide](docs/PLUGINS.md#how-to-add-a-format) now states the
  conformance entry a compiled plugin needs besides its one Worker feature
  line, the SDK's test aids, how to write a retained table, and which checks
  each kind of change needs, including format leaf tests that
  `default-worker:check` does not run.

- Three runtime costs measured in the follow-up's phase 2 are gone
  ([record](docs/research/plugin-followup-runtime-costs-20261004.md)):
  - A Worker no longer holds its Job state lock while it hashes a result.
    It prepares the result's SHA-256 and envelope JSON first, then checks the
    Job and records the result under the lock as before; the bounded
    (at most 60 KiB) envelope check stays there. An 8 MiB result held up that
    Worker's other requests and snapshots for about 23 ms (optimized test
    build); now the probe's median shows no hold over its 20 µs threshold,
    and no sample over 0.08 ms. The reported `workerFinalize` still includes
    the hashing.
  - A credential answer that panics now fails its Job once and cancels it on
    the Worker, instead of leaving its Open slot held for the credential
    wait.
  - Parquet's `row_groups`, `column_chunks` and `pages` build only the columns
    a statement reads. At 500,000 Pages a `COUNT(*)` builds nothing (its Job
    takes 1.7 instead of 67 ms) and a one-column read builds 3.8 instead of
    61.8 MiB; results, plans and the Run's `tables` are unchanged. The SDK's
    `RetainedTable::projected` offers the same to any plugin.
  - The Host answers each remote Job's credentials as a task of its own, so a
    slow resolution no longer holds back other Jobs' events on the same
    Worker connection. A Job that ends, is canceled, loses its Window or its
    connection while its credentials resolve has its answer abandoned.

- More reproducible ignored unit probes measure Parquet metadata-table
  construction near the default Open budget, Job channel pressure, the Worker
  runtime's state lock and JobEventHub credential waits. The probe script's new
  `--profile` builds them unoptimized or optimized, each in its own target.
  Production behavior is unchanged.

- A Job's result envelope and its submit now have bounds that fit the one
  64 KiB control message carrying each Job channel message. A Generation
  result past its budget, or a submit past the message, now fails on its own
  instead of ending the channel and with it every Session of that plugin.
  - A Query Run or Generation result envelope is at most 60 KiB (was 128 and
    256 KiB, which no snapshot could carry): the message less a 4 KiB reserve
    that tests prove for the widest snapshot.
  - A Generation builds and validates its result envelope before its
    publication claim. One past the budget fails that Job `resultTooLarge`
    (`result-envelope`) with nothing published and its staging removed.
    Within the 64-output and 512-byte path bounds such a plan was valid, but
    after publishing it would have ended the channel.
  - A Query's settings snapshot is at most 24 KiB (was 64 KiB), so it fits
    one submit beside a 32 KiB inline request. That is above the widest
    snapshot a declaration admits.
  - The Host measures each submit as the channel sends it and, before
    staging anything, refuses one past the message as `payloadTooLarge`
    (`job-request`) instead of sending it.
  - Credentials keep their own bounds (8 KiB access key, 16 KiB secret,
    32 KiB session token); a test shows the widest credentials fit a message.
  - No current plugin could reach these limits: today's Parquet generation
    reports at most 8 short outputs.

- Each Worker connection now carries its Jobs on one ordered Job channel
  (ADR-0168). The Worker pushes each Job's snapshot when it changes, so the
  Host sees a finished Job about 1 ms after the adapter returns instead of
  about 106 ms, its next poll.
  - The Host submits, cancels, answers and settles every Job on the channel
    and answers each request in order. A request the Worker leaves unanswered
    for the control timeout fails the connection; no submission is left
    uncertain.
  - Removed with the polling: the unary Job calls, submission sequences and
    deduplication on both sides, the retirement watermark, sequence fences,
    the Worker's receipt reconciliation window and ADR-0162's observation
    recovery. A Window forgets a Job once nothing is left to settle; the
    settlement receipts of ADR-0163 still answer retried acknowledgements.
  - A dispatch replies with its Host Job id alone, and every Job event names
    the Job. `cancel_format_submission` is gone: a cancel asked for before
    the Host names the Job is sent as soon as it does.

- Each Worker process now confines itself with a Seatbelt profile before it
  reads its first request (ADR-0167), and exits if it cannot. The profile
  denies by default beyond Apple's base rules.
  - A Worker reads only the descriptors it is delivered and writes only a
    private scratch directory (where Queries spill, removed when it stops)
    and a Generate Job's output directory. The Host issues a per-Job sandbox
    extension (`DelegatedOutputAuthority.sandbox_extension`) for that
    directory.
  - Only a plugin that reads remote sources gets the network. The S3
    transport now trusts the system TLS roots loaded once before the Worker
    confines itself, so a trust-store change takes effect when the Worker
    next starts.
  - A selected output directory moved during a generation now fails the
    generation.

- Generation output is written through descriptors, never paths (ADR-0166).
  The Host delivers the selected output directory as the descriptor it holds,
  over the descriptor lane, and the Worker creates its staging directory,
  checks the final name, publishes with its no-replace rename and cleans up
  only relative to it. Writers receive the staging directory
  (`GenerationStaging`) instead of a path; the Parquet writer creates its
  files with `mkdirat`/`openat` and reads each back through the staging
  directory. If the selected directory is moved during a generation, the
  output now lands in the moved directory and is shown without Open or
  Reveal, where before the Worker refused to publish.

- A Worker no longer opens local source paths (ADR-0165). For a local Open
  the Host opens the file or table root itself, component by component
  without following a link, and sends the descriptor over a new inherited
  datagram lane (descriptor 201) under a random ticket the Open's grant names.
  The Worker reads only that descriptor and opens table members below the
  root's descriptor without links. A Session reads the object it opened: its
  Revision is that descriptor's `fstat` (device, inode, size, modification
  time), so a file renamed over the path no longer fails the Session's reads,
  while an in-place change still fails them with `sourceChanged`; Open Latest
  Revision opens the path again. Every read is positional. The SDK's
  `local_source::LocalSource` is the local read interface (capture with
  cancellation and deadline, checked ranges, readers, and a scan store for
  DataFusion); CSV's Preview and Query use it, and CSV's Query scans through
  DataFusion's CSV source instead of a path-based listing table. The protocol
  is `prisena-worker-protocol-v3`.

- Seeded mutation tests hold Parquet Open, Page detail and Preview, and the
  CSV Open, to malformed input: each mutant must yield a value or a failure,
  never a panic or a hang. They found three panics in parquet-rs and
  arrow-rs: a dictionary index bit width, an RLE run width and an embedded
  Arrow schema naming an unknown type. Every `prisena-parquet` entry point
  that decodes source bytes now runs contained. Such a file fails its read
  with the read's own failure instead of `adapterPanic`, and a panic in a
  Query's scan fails the Query `queryExecutionFailed`. The seeds that found
  them stay in their tests.

- A Session's Query reads more than `data`. A plugin may register tables
  beside it, built from what its Session retained (`QueryTable.metadata`,
  each a `MetadataTable`; the SDK's `RetainedTable` builds its batch only
  when a plan scans it). Parquet registers `row_groups`, `column_chunks` and
  `pages`: one row per retained Row Group, Column Chunk and Page, with no
  read of the file. The Open names these tables with their columns
  (`queryTables`), and SQL completion offers them. Unqualified columns
  complete from the one Session table the draft reads. The Query editor
  lists them under the `data` binding. The Run header names the Session
  tables a statement read (`tables`), and the Run's context rail shows them.
  The read-only guard is unchanged and refuses DDL and DML on these tables
  too. The Browser Mock recordings were re-recorded.

- A plugin declares its documents' structural levels. Declarations are
  `prisena-format-plugin-source-v9`, with an optional `levels` list in
  palette-slot order, each with an id and the icons that name it. The
  Workbench draws a selected plugin's levels in slots `level-1` to `level-4`,
  and takes each plugin's `open.icon` as its file. Shared code keeps only the
  Workbench's own levels (file, data, data file, schema, document page). The
  Document's `BlockTone` and `ColumnTone` lost Row Group, Column Chunk and
  Page. A table column names a declared level with `level`. Parquet declares
  `rowGroup`, `columnChunk` and `page`, and its colours are unchanged: the
  slots carry the old hues. The Browser Mock recordings were re-recorded.

- A plugin declares its own Query switches. Declarations are
  `prisena-format-plugin-source-v8`, with an optional `querySettings` list of
  boolean switches, each with its message keys and the DataFusion keys it
  sets. Parquet's filter pushdown is the first, and its words moved to the
  plugin's catalog. Settings lists a selected plugin's switches after the
  engine's own. The Worker applies a switch through its declared keys, and
  CSV's Query no longer carries a Parquet switch. The settings document is
  unchanged: the value stays at `queryEngine.parquetPushdownFilters`, and the
  Host stores plugin switches by key, keeping those of plugins a build does
  not describe. The Host API's `setParquetPushdownFilters` became
  `setPluginQuerySetting`, and the view's `parquetPushdownFilters` became
  `pluginSettings`.

- Each format's Open caps belong to its plugin: `ParquetOpenBudget` moved
  to `prisena-parquet` and `CsvOpenBudget` to `prisena-csv`. The shared
  `OpenBudgetPolicy` keeps only the cross-format `common` and `process`
  sections. Version 2 is unchanged, and a document that still carries format
  sections decodes and ignores them. The caps' values are unchanged.

- The Quick Look account contract left the shared `prisena-model`. It now
  lives in the Parquet plugin's new wire crate,
  `plugins/formats/parquet/wire` (`prisena-plugin-parquet-wire`), together
  with the rules that assemble an account. A plugin directory may hold such
  an engine-free crate of its payload types. The schema export compiles it,
  and `format-host:check` now proves the export reaches no engine, format
  leaf or native crate. The schemas and the generated validators are
  unchanged apart from one description that named every format's subjects.

- The Quick Look picture belongs to the Parquet plugin. Its components and
  stylesheet moved from `src/components/quicklook/` and the global
  `quick-look.css` into `plugins/formats/parquet/frontend/quicklook/`, which
  now also holds the heat-ramp tokens and the block rule. A build without
  Parquet carries none of it. A plugin can now declare its own message
  catalog (`messages`, `prisena-format-plugin-source-v7`), and the catalog
  merges the selected plugins' catalogs. Parquet's 185 keys moved there: its
  Open labels, writer options and every Quick Look word. `MessageKey` covers
  every plugin's keys, and a key two catalogs share fails to compile.

- A plugin's frontend module and Generator options live in its own directory,
  `plugins/formats/<id>/frontend/` and `generator/`. Parquet's frontend
  module, Quick Look renderer and writer options moved there from
  `src/formats/`. Declarations are `prisena-format-plugin-source-v6`: entries
  are named relative to the plugin directory. `plugin-imports:check` now
  owns sources by directory. A plugin may not import another plugin's
  directory or framework internals. Shared code under `src/` reaches a
  plugin only through the generated registrations. `frontend-selection:check`
  asserts that nothing of an unselected plugin's directory is bundled.

- Each plugin's Rust adapter is its own crate beside its declaration,
  `plugins/formats/<id>/native` (`prisena-plugin-csv`, `prisena-plugin-parquet`).
  Plugin crates build on the new `prisena-plugin-sdk`, never on the Worker.
  The SDK holds the declared facts and the catalog they imply, Session
  retention, Document and `rows` encoding, and the S3 transport behind its
  `remote` feature. The generator writes each crate's
  `declaration.generated.rs`, and the Worker's `plugin-<id>` feature now only
  adds that crate. Declarations are `prisena-format-plugin-source-v5`: `native`
  names the adapter struct, and the crate's place is fixed. The described
  catalogs are byte-identical.

- Plugin declarations are `prisena-format-plugin-source-v4`: `functions` maps
  each Function to the class it runs as, and `sources` names what the plugin's
  Open, live reads and Query read. The generator renders each plugin's
  `<Plugin>Functions` trait, one method per Function, and a wrapper that
  derives the operation catalog (keys `<function>.v1`, authorities, Query
  profiles) and dispatches to it. The CSV and Parquet adapters implement
  their traits instead of spelling operation keys, classes and authorities;
  the described catalogs are byte-identical.

- Adapter contributions no longer declare Function and operation
  prerequisites. Both graphs were validated for cycles inside the Worker and
  read by nothing else; the Host and Workbench keep their one rule, that an
  Open needs its format's recognition. The `unknownPrerequisite` and
  `prerequisiteCycle` catalog codes are gone.

- Worker adapters keep their Sessions in a shared `SessionStore`: admission
  under the Open's frozen policy, duplicate refusal, owner-Window checks and
  idempotent release by Session or closing Window. CSV and Parquet no longer
  carry their own copies, and the Worker no longer routes Sessions between
  adapters, since each process serves one. The S3 transport compiles from a
  `remote` support feature that `plugin-parquet` enables. Failure codes and
  wire shapes are unchanged.

- Parquet logical types read as the Parquet schema printer writes them
  (`TIMESTAMP(MICROS,true)`, `INTEGER(16,true)`, `DECIMAL(12,2)`) on the
  Schema page, field pages and Column Chunk facts. They were Rust debug
  spellings, which the Parquet 59 upgrade had lengthened to
  `Timestamp(TimestampType { … })`.

- An Open result can state `overview.queryColumns`: the Query table's column
  names as SQL reads them, struct members as `parent.member`. Parquet and CSV
  derive them from their Arrow schemas, and the generic SQL completion offers
  them. Parquet's frontend no longer rebuilds names from the Schema page, so
  completion no longer offers the unaddressable `route_segments.list.element`.
- A `custom` block may carry up to eight static `fallback` blocks, drawn when
  no renderer draws its kind. A renderer that throws is now contained to its
  own block, replaced by that fallback or an explained placeholder, instead
  of failing the whole File surface. The Browser Mock recordings are
  re-recorded; they had predated the Parquet 59 labels for codecs and
  logical types.

- A plugin can declare `recognition.magic.extensionless`: a local file whose
  name has no `.` is then recognized by its declared magic alone. Parquet opts
  in, so Explorer and Open File accept Hive-style `000000_0` files that carry
  `PAR1` at both ends. Remote listings still recognize by extension only.
  Unused code left from the multi-format era is removed: the CSV Quick Look
  projection, the Host's polling `wait_for_terminal` helper and two table
  heights.

- Ignored `spawned_worker` unit tests start the built Worker binary through
  the Host's own supervision: description, spawn and Hello, Open, a retained
  projection, a Preview window and a Query, then Shutdown with process-group
  reaping. A `SIGKILL`ed Worker fences its epoch, its Session turns lost, and
  Retry starts a new process that rebinds nothing. No integration-test target
  or CI workflow is added; the commands are in `docs/PLUGINS.md#checks`.

- Reproducible ignored unit probes measure Query executor choices, retained
  projections, Job watch latency and default/development build-flavor pairing.
  The report keeps raw debug samples and separates in-process measurements from
  native acceptance. Production runtime, polling and build admission are unchanged.

- In-crate operation conformance tests compare each compiled callable catalog
  with valid semantic fixtures, including capability subsets without Query.
  They execute real Parquet/CSV operations through the Host path and read back
  generated Parquet before acknowledging results.

- Parquet and development CSV share the Document UTF-8 truncation and bounded
  JSON row collector. The collector preserves an ordered prefix within row and
  encoded-byte limits; format cleaning, coverage and tree-depth rules stay in
  their adapters. Tiny text bounds never exceed the requested byte allowance.

- Query failures can show bounded, verbatim SQL-parser/schema diagnostics;
  retained projections preserve their adapter code and subject. Unclassified
  engine and IO errors keep fixed codes. Diagnostic text is limited to 2 KiB
  of UTF-8, with explicit truncation or omission. Host polling batches eight
  Jobs; the Worker enforces the 64 KiB response ceiling and refuses an oversized
  base reply. Malformed diagnostic envelopes fence their actual connection;
  valid domain refusals leave it usable. No structured SQL span is added
  ([ADR-0164](docs/decisions/0164-preserve-bounded-operation-diagnostics.md)).
- Acknowledgement transfers a decoded Job result to the Workbench and releases
  the Host's raw copy, including successive Preview windows. A bounded receipt
  cache reconciles lost replies after submission retirement without recreating
  Sessions or republishing generated data. The client retries only uncertain
  settlement, at most three attempts, with one fetch and one decode (ADR-0163).
- A transient known-Job observation timeout keeps the Channel and cancellation
  route alive. Persistent timeouts cancel the original Job without replay;
  unresolved recovery closes only its original Worker epoch after a bounded
  allowance, preserving real terminal results already observed elsewhere
  (ADR-0162). Unknown-submission and credential-supply behavior are unchanged.
- Whole-page Document replacement drops inline rows slots whose operation
  moved, changed or disappeared, including pending replies, across every File
  Tab of the Session. Same-operation paging and the independent Preview slot
  remain intact; newly decoded blocks remount local presentation state instead
  of inheriting the previous block's state at that position.
- The plugin import gate rejects direct Tauri API/plugin package access across
  imports, re-exports, type imports and literal dynamic imports, including
  forwarding through shared presentation barrels. Ordinary React/Arrow imports
  and host-owned native presentation helpers remain supported.
- Decision navigation separates current constraints from obsolete history:
  61 superseded or removed-subject ADRs move to `docs/decisions-archive/`
  unchanged, with explicit reasons and successors. `DESIGN_DECISION.md`
  lists all 100 retained records by domain and routes to current contracts.
  Minimal navigation notices preserve immutable peer links; agent and
  contributor entry points consult history only when needed, and `.ignore`
  keeps archived bodies out of default ripgrep searches.
- Tables scroll in one body that owns both axes, so the vertical scrollbar
  stays on the table's visible edge however wide its columns run; the header
  is sticky inside it and moves with the rows. A table sized to its window
  puts its sideways scrollbar below its rows instead of taking a row's
  height, columns within a few pixels of fitting give the pixels back instead
  of drawing a scrollbar for them, and the last column's resize handle no
  longer adds sideways scroll. Focus in a table with frozen columns scrolls
  clear of them, and a press on a scrolled, unfocused grid selects the row
  under the pointer instead of jumping to the active row. Releasing or
  canceling the press outside the table, or leaving its window, clears that
  focus suppression so keyboard re-entry restores the active row. A number
  column's head ends where its numbers end, its sort mark leading the words; every
  other sort mark sits beside its words. A long Arrow column name ends in an
  ellipsis. "No rows" centres in the visible body. An empty Panel's note fills
  the Panel, and Preview scope chips mix their tint into transparent so they
  read over the rail's bands in dark mode.
- Panel Tool Tabs open one continuous workbench page. Loaded Preview,
  Physical entries and Run Result keep their subject and controls at the top
  of the context rail beside data that fills the work area height. The subject
  speaks the Document's identity grammar: a tinted emblem, the Tool's kind as
  an eyebrow and the subject's name, the same whichever read opened the Tool;
  Run Result is named by its Run. Metadata choices are one segmented group;
  hiding metadata leaves a compact strip beside the data. Rail facts read as
  the Document's fact lines: muted terms, values that wrap instead of eliding,
  one row rhythm and faint bands. Run Result shows its whole SQL after its
  facts and no longer draws an accent "Bounded result window" tag. Physical
  entries scroll to their last row, and their listing carries no column fills,
  as on the page. Narrow stacks size their context to its readings and scroll
  as one page, however short the Dock. Refused and failed windows use the
  page's typography. Properties shares the page's margins in the Panel, names
  its subject with a heading, and keeps the Side Bar's surface when docked
  there. Empty and ready pages keep their
  subject header, and loading stays inside the page; keyboard focus remains
  visible.
- Inspection pages omit Preview, Physical entries and Properties pointer
  sections and repeated native-decoder footers. A physical Page offers its
  Physical entries Tool from the subject bar. Preview and Physical entries
  share the Document's flat sections, banded tables and marked type labels.
- Breadcrumbs return through the producer's projected trail when an opening
  descriptor used a placeholder name. Selected stored bytes also highlight
  their ASCII character, and actionable overview figures keep a pointer cursor
  over their numbers.
- Quick Look hover readings use a bounded, nonactivating macOS child panel
  above the owning window, able to extend beyond its frame. Browser readings
  sit above content and flip at viewport edges. Native updates coalesce;
  dismissal, route disposal and owner focus loss clear the reading.

### Added

- Workspace-owned navigation history retains at most 50 exact Tab/page
  locations across its main and Editor Windows, preserving forward branches
  during close/layout fallback and resolving Opening identities explicitly.
  Query/Open completions no longer override a newer browsing intent. Titlebar
  arrows, Control+- / Control+Shift+- and mouse side buttons replay the same
  reachable targets, with shared bounded main-content scroll memory.
- Native programmatic focus now carries a bounded request ID captured at the
  synchronous AppKit notification, so delayed focus reports cannot become new
  user visits. The focus request/event types are generated from Rust; window
  ownership checks and Tauri permissions are unchanged. A new neutral
  `workbench.arrow-right` mark represents Forward, preserving the existing
  Arrow-batches mark's meaning. The copied native events are delivered on the
  main serial queue, preventing a close-time Wry re-entry panic. A moved page
  resumes scroll restoration when native reveal changes its focus intent.

- Connected editor Tabs keep the selected file attached to its page. Colliding
  titles show the shortest distinguishing source context in the Tab and overflow
  menu, while source names, revisions and duplicate-Session ordinals retain
  their meaning. Shell action glyphs and hit targets use consistent sizes, with
  keyboard focus visible inside the scrolling strip.

- A separately compiled, format-neutral Selected Worker host behind one
  `selected-worker` Cargo feature, while the existing application remained
  under the mutually exclusive `compatibility-all` feature (both features were
  later removed by the Application Worker Cutover). Its generic registry
  derives operation class, native owner, grants, claims, Session and Run
  identities; decodes private Open data before commit and compensates a failed
  Run decode; exposes Run/Generation release and Window-destruction cleanup;
  preserves process-wide Workspace path ownership, settings, Connection and
  Keychain authority; and gives the one frontend a strict private JSON
  transport. `format-host:check` rejects
  format leaves/providers, DataFusion, Query, Generator, capture, and worker
  runtime from the selected host graph. No production format had cut over at
  that point.
- A complete first-party Format Worker operation foundation: an exact
  platform-specific contract identity and private operation-catalog digest,
  fixed bounded dual-socket frames, host-derived operation classes and grants,
  a bounded worker scheduler, read-only fd and contained directory/remote
  source ports, staging-output/spill/helper ports, monotonic accounting,
  cancellation/drain, candidate commit/release, epoch fencing and clean
  shutdown. It is exercised through a private test adapter; production formats
  still used the Compatibility Cohort at that point.
- Format Plugin build orchestration for strict argument-only selection,
  deterministic coarse/private closure, worktree-local cache roles, closed
  source manifests, exact receipts and execution reports, selected helper
  preparation, streamed atomic staging, and a real non-shipping test worker.
  Production formats remained in the static Compatibility Cohort at that
  point.
- Query execution now has a File-Tab-owned loading page using the source Open
  page's visual grammar, with the submitted statement, source Revision,
  indeterminate activity and Window-observed elapsed time. Existing editor
  state and older Runs are retained; success opens a new Run and failure
  restores the Query editor with its error.
- Explorer **Query Current File / Query Current Table** executes
  `SELECT * FROM data` through the normal Open and Query workflow, then opens
  a new immutable Run. It preserves existing drafts and older Runs, carries
  its fixed query intent through Open Retry, and respects query admission,
  cancellation, target capability and result-capture bounds.
- VS Code-shaped context menus on the editor Tabs and their strip, the
  Structural Breadcrumb strip, the Activity Bar and the Bottom Panel's tabs,
  drawn in the 2026 themes' `menu.*` colours and offering only actions the
  Shell already owns; the WebView's own menu is suppressed everywhere but in
  editable text (ADR-0118). The Route strip offers Copy Path, Copy Name and
  Open Query, and no longer takes a text selection — including from the repeat
  click that used to reach past it and select the page beneath.
- Stable, lazy Paimon Preview split reads and off-thread source checks that
  retain the execution gate until completion; explicit Preview position
  evidence, short-window backtracking, persistent scope and shared notices
  follow the independent review (ADR-0113).
- Local Paimon logical Preview at table, Snapshot, bound Schema, Current
  Revision and exact partition/bucket scopes, without a Query Run (ADR-0110).
  Bounded paging distinguishes exact totals from lower bounds; physical file
  Preview retains its existing semantics.
- Revision-bound Inspection Sessions behind Pane-local File Tabs, recorded in
  ADR-0010. Picker-open adds rather than replaces; each Tab independently owns
  its Revision, route, SQL draft, cached metadata, and Latest successful Run.
- A recursive Split Tree with at most two visible Panes, three Session roots
  (File, Query, Latest Run), Structural Breadcrumbs, move-without-reread, Open
  Latest Revision to a new Session, close-driven native cleanup, and no implicit
  Comparison semantics.
- A native Session registry and session-scoped command contract. Old Sessions
  retain cached revision-scoped evidence, while later native I/O still validates
  size and modification time and may reject a changed path.
- Project-level agent instructions and Definition of Done.
- Canonical Product Map and runtime Architecture documentation.
- Contribution workflow, security policy, and formal Architecture Decision
  Records.
- Native DataFusion Plan Artifacts with authoritative bounded Raw evidence,
  versioned typed operator projections, and Map/Profile/Raw presentation.
- Same-Execution-Run Plan Phase Pair with an Evidence Overview and adjustable
  Twin Canvas for independent, non-aligned side-by-side Artifact inspection,
  including collapsible Artifact-local selected-operator evidence trays.
- Artifact-local Plan Map navigation with operator find, tree/forest branch
  folding, captured typed input-edge connectors, selected-path emphasis,
  a constant-size Captured Projection path navigator, keyboard traversal, Fit
  Width/scale controls, and viewport-derived virtualization backed by pure
  frontend model and view tests. The navigator uses only typed captured edges,
  labels truncated Projections, reuses Artifact-local reveal/selection, and
  explicitly withholds a canonical parent path for general graphs. A bounded
  Artifact-local overview rail aggregates visible search results into at most
  64 bins and adds constant viewport/selection indicators without encoding
  topology, hot path, cost, or cross-Artifact alignment. Node cards now preview
  one exact raw captured metric observation with scope/partition and bounded
  observation context, without JavaScript-number coercion or aggregation.
  Folded tree/forest branches now summarize captured Find matches hidden inside
  their nearest visible collapsed ancestor; direct node matches stay direct,
  and Next/Previous still reveals the typed captured path. General graphs do
  not expose the summary, truncated Projections never claim a native total,
  and narrow Panes retain a compact leading-edge search marker when the full
  badge lies beyond the horizontal viewport. The behavior adds neither Raw
  parsing nor a new adapter seam.
  Every selection route now shares vertical and horizontal reveal: nearest
  scrolling fully exposes fitting cards, overwide cards keep their logical
  leading edge at an approximately 14-pixel gutter, and manual horizontal
  scrolling does not continuously snap back. Scale, fold, and viewport changes
  may re-reveal the selection; Twin Canvas A/B positioning remains independent.
- Artifact-local Metric Profile sequences with qualified native identity,
  Plan-order and explicit integer-value ordering, evidence-safe relative bars,
  keyboard navigation, and viewport-derived virtualization.
- A single-Artifact Map/Profile Inspector disclosure that releases the trailing
  column or narrow-Pane row without remounting the active structured view;
  Raw and Phase Pair evidence layouts remain independent.
- Run-bound, Artifact-local selected-operator continuity across Map, Profile,
  Raw, and phase-tab round trips while the Plan surface remains mounted, with
  Projection ownership validation and no cross-Artifact node matching.
- Artifact-local Map/Profile/Raw representation memory within that mounted Plan
  surface, with capability revalidation and independent defaults for every
  Plan phase.
- A concrete Parquet Detail Inspector with destination-relevant Document, Row
  Group, and Column Chunk layers, raw statistics, physical layout, and distinct
  Column/Offset Index and Bloom availability.
- The reproducible 6,000-row canonical Parquet fixture, now explicitly allowed
  through the binary-artifact ignore rule and asserted by native tests.
- A repeatable local delivery gate covering frontend checks, Rust checks,
  disposable fixture generation, default SQL, and the stateful native query
  façade's bounded Plan/Result smoke, plus Tauri MockRuntime IPC coverage for
  metadata and query command serialization.
- A specimen catalog as a Semantic Mark Compiler target:
  `design/icon-system/specimens.html` draws every rendition of the 78 marks at
  the size its Render Profile is authored for, on both surfaces, in the colour
  its owner derives, beside the text it ships with; it is generated by
  `bun run marks:write`, drift-checked by `bun run marks:check`, and inert (no
  script, font or external reference). The compiler also refuses a registry
  `schemaVersion` it does not read.
- `docs/SEMANTIC_MARK_SYSTEM.md`, the specification of the Semantic Mark
  System with its implementation handoff (#216).
- A `workbench` namespace in the Semantic Mark Registry (ADR-0105): the 57
  Shell icon names that drew pinned Codicons become marks with provider
  renditions, the ten hand-drawn glyphs become authored renditions (four with
  named variants: disclosure, sort direction, null placement, appearance),
  and `bindings/workbench.json` binds all 84 `WorkbenchIcon` names, from
  which the adapter now derives its name type. The compiler learned named
  variants, carries each authored rendition's `viewBox` into the catalog, and
  refuses a provider it does not know or a Codicon the installed package does
  not ship.
- Data Type marks in the product. Every Format Adapter now reports the
  seven-way Data Type family as a typed fact beside the rendered label —
  `physicalTypeFamily` / `logicalTypeFamily` on Parquet schema fields, Column
  Chunks and Page Detail, `typeFamily` on ORC, Avro and Paimon schema nodes and
  fields and on every preview and result column — through
  `prisena_model::DataTypeFamily`, whose serialised names are tested against
  the registry's `bindings/storage.json`. The type tags draw the family's
  compiled mark in the Data Type namespace colour, and a family the payload
  does not state decodes as `other`.

### Changed

- Upgrade the published engine to DataFusion 55.1.0 / Arrow-Parquet 59.3.0,
  the tested Rust toolchain to 1.98.1 and Bun plus its types to 1.4.2
  ([ADR-0161](docs/decisions/0161-upgrade-the-published-engine-and-toolchains.md)).
  Raw Page headers now use an independently pinned, bounded format parser,
  retaining CRC, statistics and arbitrary forward binary fields after
  parquet-rs removed its public Thrift types. Metadata states the actual
  compression codec, writer Bloom filters use the maximum-NDV API and
  DataFusion's peak-memory metrics retain their byte unit. The tracked
  fixture and immutable SQLCipher adapter pin remain intact.
  Rust 1.98's Clippy checks also reduce Document scalar layout through an
  indirect deferred-page descriptor and shrink remote command errors through
  an indirect read summary, with unchanged JSON and generated wire types,
  and remove a JSON-object test's incidental key-order assumption.

- A physical Page reads its Page detail when it opens
  ([ADR-0160](docs/decisions/0160-read-a-pages-detail-when-it-opens.md),
  step 2 of 2), on its own for a local file and on the page's Read for a
  remote one. The owner asked for the Introspect button to go and for its
  read to run when a Page opens, with what it shows on the Page's own page.
  - **Adapter.** A Page's retained projection names `parquet.page-introspect`
    as its detail read, which returns the Page's page completed. The
    header's and storage's facts join the Page's properties, each stated
    once: Physical type and a dictionary's sort flag in Page identity, the
    declared CRC in Physical layout, and new Stored payload and Levels
    groups. The page gains the on-disk payload sample, the value provenance
    and the payload layout; the decoded entries stay in the Physical entries
    Tool, and the read's caveats are the page's boundary.
  - **Removed.** The Page detail page (`page-detail:*`, "Page #N detail"),
    its "Page detail" link and "Detail" crumb, and the Page's Introspect
    action.
  - **Browser Mock.** Re-recorded: each Page's detail read is recorded after
    its page. The Query recording, which this change does not touch and whose
    timings differ on every recording, was kept.
  - **Tools.** A page with decoded entries offers the Physical entries Tool
    without revealing it, so the Tool the reader had open, such as
    Properties, stays when a Page opens.
  - **Copy.** The Physical entries hint and the live-read concurrency
    setting no longer name Introspect.
- A page may complete itself with a detail read when it is shown
  ([ADR-0160](docs/decisions/0160-read-a-pages-detail-when-it-opens.md),
  step 1 of 2). No adapter names one yet: step 2 moves Parquet's Page
  detail onto the physical Page's page and removes the Introspect action.
  - **Wire.** `DocumentPage` gains an optional `detail` operation: a live
    read returning the same page whole, completed with what only the source
    holds. A deferred page that names one, and a detail read whose page names
    another, are refused. Schemas and generated types were regenerated.
  - **Reads.** Once a File Tab shows a projected page that names a detail
    read, the Workbench runs it: on its own for a local source, and on the
    page's Read for a remote one, so remote structure navigation still
    performs no network I/O. While the Session's Query runs it is refused
    before any call and runs when the page is next shown; a failed one waits
    for its Retry; a page the reader left before its projection landed reads
    nothing until it is shown again.
  - **Page.** The projection stays drawn, with its facts in the Properties
    Tool, while the detail read runs and if it fails. A "Detail from the
    source" card says it is reading, failed (with Retry), waits for the
    Query, or runs on Read. The page it returns replaces the projection.
  - **Browser Mock.** The recorder records a page's detail read with the
    page it completes.
- The Structure overview no longer draws its "As a table" twin under the
  picture
  ([ADR-0159](docs/decisions/0159-drop-the-structure-overviews-table-twin.md)).
  It restated the picture as a second table of up to 2,048 rows. A reader
  the palette fails turns on Numbers, which prints every cell's value, and
  assistive technology reads the grid's cells, which name their row, column
  and value.
- In the Properties tool, a gauged reading sits in a box of one width, so the
  gauges of a column end on one line. A bold lead reading, such as
  Compressed, had pushed its gauge left of the one under it.
- The Properties tool follows the page
  ([ADR-0158](docs/decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md),
  step 3 of [#544](https://github.com/prisena/prisena/issues/544)). It states
  the subject of the routed page: the file on its landing page, a Row Group
  on a Row Group page, and likewise a Column Chunk, a physical Page, its
  Introspect page or a schema field.
  - **Wire.** `DocumentBlockTool`'s `file` is replaced by `properties`, which
    any page's `keyValues`, `badges` and `warnings` blocks may name. A
    document or projection that names `file` is refused. Schemas and
    generated types were regenerated.
  - **Adapters.** The Parquet adapter leaves each page's own facts about its
    subject to the Tool: a Row Group's structure, physical layout and
    auxiliary structures; a Column Chunk's identity and encoding, statistics
    and indexes and physical layout; a physical Page's identity, physical
    layout, row evidence and inline preview; its Introspect page's identity
    and levels, header and stored payload; a schema field's declaration and
    storage summary. The CSV adapter's landing facts are `properties`.
  - **Pages.** A page no longer draws those facts. It keeps its figures,
    listings, pictures, byte samples, rows and pointers: Location, and a
    physical Page's Page detail. A page left with nothing of its own says its
    facts are in the Properties Tool. The Properties read takes the page's
    own colour.
  - **Tool.** Its subject line names the subject's kind and name in its
    level's colour and, below the file, the Tab's trail to it, each crumb a
    way there. A page that states no properties of its own (Schema, Row
    Groups, Revision, Query) shows the file's and says so. While the routed
    page is read, the Tool says that instead of another level's.
  - **Browser Mock.** The recordings were re-recorded. The Query recordings,
    which this change does not touch and whose timings differ on every
    recording, were kept.
- The Properties tool draws its groups as one list balanced across its
  width
  ([ADR-0158](docs/decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md),
  step 2 of [#544](https://github.com/prisena/prisena/issues/544)), where they
  stood side by side at 78–274 px of different heights.
  - **One list.** The groups are packed into as many columns as fit, so
    the columns end within a row or two of one another. The demo file's five
    groups pack into three columns in the bottom Panel.
  - **Separate groups.** Each group is its own listing, with a 12 px gap
    between it and the group above it in its column. Stacked edge to edge,
    a column's groups read as one long table.
  - **Breaks.** A group breaks across columns only where it must, under a
    "continued" head.
  - **Colour.** Each group is a listing in its level's colour: a tinted head
    with its words in the colour, rows alternating lighter bands of it, no
    rules.
  - **Subject line.** It uses the subject bar's grammar: the emblem sits in a
    box tinted with the level's colour.
  - **Shares.** A share of a declared whole is a small gauge in the group's
    colour before the reading, instead of a hairline across the row.
  - **Provenance.** One every group shares (`decoder native`) is said once,
    on the subject line, rather than on every group.
  - **Caveats.** The Open Attempt's caveats are a note under the list,
    instead of a group of numbered "Caveat" rows.
  - **Identifiers.** A path or other identifier still wraps rather than being
    clipped, and its row grows to hold it.
  - **Side bar.** Docked there, the Tool is one column.
- The File tool is now **Properties**
  ([ADR-0158](docs/decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md),
  step 1 of [#544](https://github.com/prisena/prisena/issues/544)). Its tab,
  its view id (`properties`) and the page read beside Query ("File details")
  are renamed, and the Tool has its own mark, `workbench.properties` (the
  Codicon `info`), where it borrowed the data file's. "Details" was not used
  because the Parquet adapter already names a Page's Introspect page "Page
  detail". The Tool still states the file's facts on every route; stating
  the routed page's subject, and balancing its groups into even columns,
  follow in the next steps.
- An account's coverage is a chip only where it falls short of the whole
  ([ADR-0157](docs/decisions/0157-state-coverage-only-where-it-falls-short.md)).
  A window, a sample, a reason, a wait, or a complete account drawn from a
  larger population (`12 of 20 retained`) keeps its chip. A plain complete
  account draws none: `complete · 888` on the Structure overview,
  `complete · 5` on each spec line and `complete · 6` on each File Tool
  group are gone, so the chips that remain are the ones that say something.
  Every account still declares its coverage, and the card honesty law is
  unchanged.
- The Structure overview drops its footer, the `account derived` chip and
  the reader question under the picture (ADR-0157). Beside Colour by and
  Range it offers **Numbers** (Off by default). On, every cell prints the
  chosen metric's value, and every column widens to the width a value
  needs (64px), so a picture of many columns scrolls sideways rather than
  printing an ellipsis per cell. Off, the colour is the reading and the
  picture fits its card, as before at the default width; a cell no longer
  prints its value on its own where a wide card left room for it.
- The Query page's title is a plain heading over the query box. It no
  longer folds, so it has no disclosure chevron, and the title starts on
  the query box's own edge.

- Every page's header actions share one design: a document page's reads
  (Preview data, Query, File details and a physical Page's Introspect), the
  Query page's Run & Observe, and a generation's Cancel generation, Reveal in
  Finder and New batch. They are one row at the end of the header of
  separate control buttons (`.control-row`), each drawn as the Structure
  overview's Expand all columns is (the page's surface inside a hairline)
  and set 6px apart, so every button reads on its own; a strip that joined
  them hid where one button ended and the next began. Every button in a row
  is as wide as the widest. Only its icon takes a tone: the tone of what it
  reads, or the generation's for New batch. Its words stay neutral, a busy
  Run is not drawn as an unavailable one, and nothing spends accent at rest.
  - **Reads.** The reads had been drawn as the figures under them are, each
    behind a 2px edge in its tone with its words underlined, in two columns.
    They read as one more row of figures, and their edges fell between the
    figures' edges below. One row instead of two leaves the header 15px
    shorter where the name and the reads share the bar. Where the bar cannot
    hold both, as in the minimum window with both side bars open, the reads
    wrap under the name and start on the page's text edge, under the emblem
    and on the first figure's edge, instead of hanging from the right. A
    read inside a section (Read into Preview, Read rows) keeps its link
    behind a tone edge.
  - **Run & Observe.** It had been a 30px data-tinted button with a frame of
    its own. It is now the Query page's one action in the row, and its box
    keeps the room of its idle words, so it does not shrink to "Running…".
  - **A generation's controls.** They had been framed card buttons, with New
    batch in accent. They sit on the name's line, and the Prepare → Generate
    → Finalize → Published rail runs the bar's width under them, so the
    wider row of equal buttons does not push the rail onto a second line.
  - **Narrow Panes.** Under a 500px Pane each action keeps its icon and
    clips its words, as the Run already did. The words stay its accessible
    name.

- A presentation pass for separation, alignment and controls on every
  Account Grid page, the Plan page and the title bar. Sections stay unframed
  (ADR-0156 removed each section's frame); what changed is the rule between
  them.
  - **Sections.** One rule opens every section, above its heading, and
    nothing underlines a heading, so each line stands between two sections
    and a heading reads with its own content. The rule is the stronger
    section hairline (`--border-section`) instead of the subtle one, which
    vanished against the page, and every section ends in the same 16px of
    space before the next, the figures included. A custom block's account is
    a section wherever its renderer wraps it: the Structure overview, which
    the Parquet renderer wraps in its own element, had kept a card's
    underlined heading and a ruled footer instead of the section rule, the
    one section whose line sat under its heading. Inside the Structure
    overview a subtle rule parts the file's layout from the matrix.
  - **Figures.** Every figure is three one-line rows, so the figures of a row
    share one height at any width. A caption no longer wraps: its words give
    way to an ellipsis, and the whole caption stays the tooltip and the
    accessible name. The Compressed and Stored figures draw their ratio as a
    badge after the number (`198 KiB 2.11×` over `of 419 KiB uncompressed`),
    or at the end of the caption where the figure is too narrow for both;
    in a figure the band is tinted without its outline. Figures sit 12px
    apart instead of 24px, so a `1.21 GiB` reading keeps its band on its
    line with both side bars open.
  - **Title bar.** The Command Center takes the title bar's 28px control box
    (`--titlebar-control-size`) beside the history arrows and the layout
    actions, and the centre row centres them, so the search box and the
    arrows share one height and centre line.
  - **Controls.** Choices and actions read as controls at rest, drawn as the
    connected editor Tabs are, through two shared classes. A choice
    (`.segmented-control`) sits on the Tabs' raised strip and its chosen
    option is the page's surface inside the selected Tab's hairline; a group
    of actions takes the same strip with nothing chosen; a lone action
    (`.control-button`) is that surface and hairline by itself. They draw the
    Structure overview's Colour by, Range and Expand all columns, the Schema
    tree-table's Expand all and Collapse all, and on the Plan page the phase
    Tabs (no longer underlined in accent), Map, Profile and Raw, the Profile's
    sort, the Map's branch and scale groups, Phase pair and the Twin Canvas
    toolbar. None of them spends accent at rest.

- The Structure overview draws the file's layout where the metadata lineage
  ribbon was
  ([ADR-0156](docs/decisions/0156-draw-inspection-documents-as-a-spec-sheet.md),
  step 5 of #525).
  - **Wire.** A target's `QuickLookAccount` carries `layout` instead of
    `ribbon`: the file's byte regions in order (the magic, each Row Group's
    pages then bloom filters, the column and offset indexes, the footer and
    its tail), each with its first byte, end, Row Groups and structure count,
    and each kind's totals. The Parquet leaf derives it from the retained
    footer with no source read.
  - **Honesty.** Bytes no declaration covers are an `undeclared` region. A
    bloom filter declared without a length is a point at its offset whose
    length is stated as not declared. A footer whose declarations overlap or
    pass the end of the file draws no layout, and the account's notes say
    why. The frontend decoder holds the regions to the file byte by byte.
  - **Bound.** At most 512 regions: a longer file folds its Row Groups'
    pages and bloom filters into ranges.
  - **Drawing.** A strip draws every region to scale in byte order. Below it
    a tree states the references a reader follows from the tail: tail →
    footer → Row Groups → Column chunks, which locate the pages, bloom
    filters, column index and offset index, each with its bytes and share of
    the file. The head says whether every byte is accounted for.
  - **Reading.** Every region and tree node has its own tip. A Row Group's
    pages or bloom filters open its page and light that Row Group in the
    matrix and the Outline. A Row Group pointed at anywhere lights its
    regions, and a tree node lights what it locates. A card whose crossing
    was not retained still draws the layout.
  - Browser Mock recordings were re-recorded.

- Listings draw related columns as compound rows
  ([ADR-0156](docs/decisions/0156-draw-inspection-documents-as-a-spec-sheet.md),
  step 4 of #525).
  - **Wire.** A `table` block may declare `groups` that partition its
    columns. Each group is a head over one to four parts, and each part is a
    column with optional words before and after it. The Rust model and the
    frontend decoder both hold the groups to the columns, each named once.
  - **Drawing.** A group is one two-line cell: the first value on the first
    line and the related values on a quieter second line with their words
    (`of 34 KiB · 2.11×`, `500 rows`, `min 1 max 3`). The words are left out
    beside an absent value. Rows keep a fixed 46px height, so the table stays
    virtualised. A group sorts by its first value and aligns to the end when
    that value is a magnitude.
  - **Parquet.** The Row Groups, Column Chunks, Physical Pages, Storage
    across Row Groups and payload layout tables declare their groups. A
    listing's identity link is drawn in its level's colour. Browser Mock
    recordings were re-recorded.

- Every Inspection Document page's subject bar offers the Workbench's own
  reads beside the page's
  ([ADR-0156](docs/decisions/0156-draw-inspection-documents-as-a-spec-sheet.md),
  step 3 of #525).
  - **Query** opens the Tab's Query page. It appears where the build
    includes Query and the producer's Query is requestable, as the
    navigation already offers it.
  - **File details** shows the File Tool wherever the reader docked it. It
    opens a hidden Panel and switches from another Tool through the Dock's
    own `view.reveal`.
  - The reads sit in at most two rows that fill down and then to the right:
    Preview data, Query, File details, then Introspect on a physical Page.

- The file's own facts moved into a **File** Tool View
  ([ADR-0156](docs/decisions/0156-draw-inspection-documents-as-a-spec-sheet.md),
  step 2 of #525).
  - **The File Tool.** It replaces the Evidence Tool in the bottom Panel,
    under the view id `file`. It states the file's identity line (the target
    kind, name, path, the bound Revision as the way into the Revision page,
    remote-access tags and the Session's state), then the landing page's
    Source, Format, Storage, Encoding and indexes, Open account and Open
    Attempt caveats. It uses ADR-0108's Panel form, side by side in the Panel
    and one column in a side bar, and states the same facts on every route of
    the Tab. It no longer restates the routed page's facts, the Session or
    the Latest successful Run.
  - **Wire and adapters.** `DocumentBlockTool` `evidence` is replaced by
    `file`, which only the landing page's `keyValues`, `badges` and
    `warnings` blocks may name. `keyValues` blocks now default to the page.
    The Parquet and CSV adapters place the file's facts there, and the
    landing page states its kind (`Parquet file`, `CSV file`).
  - **The landing page.** It opens with a subject bar naming the file instead
    of the Target header. Its Logical rows pointer is not drawn, since the
    bar's Preview data reads the same rows. The block stays, so the Preview
    Tool still offers the read and Query still knows the file's columns.
  - **Unserved reads.** A page read the producer cannot serve is drawn
    disabled with the reason instead of being offered.
  - **Browser Mock recordings.** They were re-recorded from the Worker. The
    recorder now stamps the fixture copy with a fixed modification time, so a
    recording's Revision no longer depends on when a checkout was made.

- Inspection Document pages are drawn as a spec sheet
  ([ADR-0156](docs/decisions/0156-draw-inspection-documents-as-a-spec-sheet.md),
  step 1 of #525). This applies to every Account Grid page, including the
  Run, Revision, Generate and Open pages.
  - Accounts sit in one column instead of a grid of framed cards.
  - A facts account is one line: its title and coverage, its facts as
    name–value pairs across the width, then its provenance. Below 820px of
    page width the line stacks, head over facts.
  - One rule opens each section, and lines alternate a faint band.
  - A metric strip is drawn as figures: the label under its level's icon, the
    number at figure size and the caption, behind a 2px edge in the level's
    colour. A figure that opens a page is underlined in that colour, with no
    tile and no chevron.
  - A page's reads (Preview data, Introspect) and a rows account's read are
    links in the colour of what they read, behind the same edge, in at most
    two rows.
  - A listing on a page is drawn in its level's colour: a tinted head and
    alternating bands, with no row or column rules. A band follows the row's
    index, so it no longer swaps when a table scrolls an odd number of rows.
  - Chips are tinted instead of outlined, and the Quick Look's controls,
    chips and ribbon lose their frames.
  - The Quick Look is titled "Structure overview": "Quick Look" is the macOS
    Finder's preview, and "Overview" is the landing route's own name.
  - ADR-0075's card grid and its four-row floor are superseded. Coverage,
    provenance, depth order and the honesty law are unchanged.

- The Parquet pages had a design pass for alignment and finish. The subject
  bar names the page and nothing the crumbs above already say: the crumb trail
  it repeated beside its buttons is gone, so a bar's emblem, title, tags and
  reads share one centre line; its eyebrow is tracked capitals on every bar
  and is left out when it only repeats the title (Schema, Row Groups); and a
  page's tags sit on the title's line. A physical Page reads
  `PHYSICAL PAGE` over `Page #1` and its kind's mark (the adapter no longer
  sets the Page kind as the page's `kind` too), and the stored payload's note
  names the codec-decoded layout card instead of pointing "below" at a card
  above it (Browser Mock recordings re-recorded). The metric strip ends every
  row it starts — five tiles are three and two, a lone last tile takes its
  row — with hairline gaps as separators, its drill chevron centred on the
  tile and its captions in the reading's face. Fact cards lay themselves out
  by their content and wrap a reading rather than elide it (a codec's level,
  "reported by 12 of 12 Column Chunks", the Introspect link), every row is
  the grid's 32px account row, a share bar ends where its value ends, an
  identifier breaks at its own seams, and a card in a one-column grid drops
  the four-row floor. A card that still draws a body, such as a rows block
  the Preview Tool reads, keeps a card's header, and a state body starts on
  the card's edge. Table headers read in one face, a listing a deeper account
  follows is drawn at its own length up to six rows, a column holds its
  links' drill chevron (`Row Group #10` is no longer cut), and the Preview's
  annotation header fits its sort mark. The Quick Look's column margin shares
  one set of tracks, so its header, each column's value and the subject's
  total end on one edge. The current crumb keeps its name while its ancestors
  give way. Byte counts under a kibibyte are whole (`4 B`, not `4.00 B`), and
  a boundary account with one caveat says so in the singular.
- The Parquet Schema page is a column catalog. A new `treeTable` Inspection
  Document block (nested rows under typed columns, with disclosure, keyboard
  `treegrid` navigation, a filter that keeps ancestors, subtree-preserving
  sort and a frozen tree column) and a `list` value (scalar items, each drawn
  with its own mark) carry one row per schema node: types, repetition, field
  id, def/rep levels and column ordinal, then codec, encodings, compressed and
  uncompressed bytes, ratio, values, nulls, Row Groups and index presence
  across every Row Group, with groups rolling up their leaves and a Stored
  tile above. Field pages add the field's storage tiles, declaration, storage
  summary, and a leaf's Column Chunk in every Row Group or a group's Members.
  The storage is folded once per Session from the retained footer
  (`prisena_parquet::leaf_column_storage`); nothing new reads the source. The
  CSV Schema page uses the same block, and document tables start their
  columns as wide as what they hold.
- Native development starts with `bun run dev` or `./run-dev.sh`; browser-only
  mock development uses `bun run dev:browser`. The local check runner is now
  `./verify-local.sh` and uses the Parquet leaf's current fixture example.
  Product titles and current documentation use Prisena without prototype
  branding, and the README no longer presents the retired brand artwork.
- The Application Worker Cutover (ADR-0144, #322, 2026-09-20): the
  application ships one featureless `prisena-core`/Tauri host and one Default
  Format Worker. `prisena-core` and `prisena` declare no Cargo features; the
  `compatibility-all` and `selected-worker` features, the static Workbench
  kernel with its per-format inspection, Query, Generator, DataFusion and
  helper dependencies, `crates/prisena-core/src/selected_worker.rs`,
  `src-tauri/src/window_runtime.rs`, every `embeddedMigration` provider,
  schema and path, and every per-format Tauri command are removed. The single
  host composition lives in `crates/prisena-core/src/host.rs`; the host graph
  is `prisena-model`, the Format Plugin contract/host crates and generic
  HTTP/signing/serialization dependencies, gated by
  `scripts/check-host-graph.sh` (`bun run format-host:check`) for both macOS
  targets. The fixed inventory names exactly one provider for each of the
  eight formats, the `prisena-default-worker` package staged with both helper
  closures. The
  registered command surface is the generic Job/Session/generation, Workspace,
  discovery, Settings/Connection and Window set, with Editor Windows served
  from `src-tauri/src/editor_windows.rs`; `src/api/nativeInspectorApi.ts` is
  the Worker Job protocol client behind `src/api/index.ts`, routing reads by
  capability class from the live Format Capability Directory. The host keeps
  only engine-free S3 discovery (`crates/prisena-core/src/remote_discovery.rs`)
  and object bodies are read only by the Worker under delegated source
  authority. The `tauri` package script and `@tauri-apps/cli` are removed:
  `bun run prisena:dev` (also `./run-prototype.sh`) runs and
  `bun run prisena:build` bundles the application; host regression is
  `cargo test --locked -p prisena-core --lib` and
  `cargo test --locked -p prisena --lib`, and the Silo lane runs the core
  discovery tests in `crates/prisena-core/tests/silo_remote_discovery.rs` plus
  the default Worker lanes in
  `crates/prisena-default-worker/tests/silo_workers.rs`.
  Rollback is an exact source revert plus a rebuilt prior artifact/receipt,
  never an in-process fallback.
- Every concept a Paimon Outline row names now draws its own mark, where
  fourteen of eighteen rows drew the Target Icon. Five Structure Glyphs are
  new — Bound Revision, Current state, Metadata lineage, Manifest list and
  Data file membership — and seven that the registry had drawn since ADR-0103
  became reachable for the first time, because a mark with no name in
  `bindings/workbench.json` cannot be asked for. The Paimon branch of the
  Outline's visual mapping is now total over its Route union, and the rows
  that carry no Route are placed by node id rather than by omission
  (ADR-0111). Iceberg, Delta Lake and Hudi keep the same fallback until their
  own pass.
- The Paimon Target Icon is a pictorial mark — the LSM tree of sorted runs a
  Paimon bucket keeps its data files in, the structure the format is built
  on, drawn on whole pixels: two 2×2 level-0 files above a 10×3 and a 14×3
  compacted run, widening by 2 units a side with 2-unit gaps at `standard`,
  the same three levels on a 12-unit box at `compact-12` — in place of the
  framed `PM` mnemonic. The mark depicts the format's structure, not the
  Apache Software Foundation's logo; ORC, Avro, CSV, Iceberg, Hudi and Delta
  Lake keep the framed mnemonic until their own pass (ADR-0106).
- The Parquet Target Icon is a pictorial mark — a herringbone parquet tile,
  the floor the word names, drawn on whole pixels: a rounded 4×4-cell window
  of 2×1 planks with 2-unit gaps at `standard`, a 3×3-cell window at
  `compact-12` — in place of the framed `PQ` mnemonic, on the owner's finding
  that two letters are too hard to tell apart in a tree. ADR-0106 amends
  ADR-0100 and migrates the targets one at a time: the others keep the
  framed mnemonic until their own pass.
  The mark depicts a floor, not the Apache Software Foundation's logo, and
  ADR-0106 makes that a rule for every target: no Target Icon derives from a
  project's logo without written approval on file.
- The last 23 literal characters standing for marks — sort direction, add,
  zoom, previous/next result, back, the Phase Pair pairing, the Tab drag
  overlay, absent readings and the arrows between a physical and a logical
  type, between encoding stages and between a query table and its file — now
  draw through `WorkbenchIcon` (`add`, `arrowUp`, `arrowDown`, `arrowLeft`,
  `sortable`, `zoomIn`, `zoomOut`, `compare`, `tabGroup`, `unavailable`,
  `flow`), each with a companion sizing rule; the visual contract's ledger of
  allowed characters is down to the one arrow inside an accessible name.
- The Shell's `--icon-parquet` … `--icon-delta` identity tokens alias the
  registry's `--mark-target-*` tokens instead of repeating their values in both
  theme blocks, so the compiled registry is the single source of identity
  colour.
- The type, codec and encoding tags take their colour from one class per
  storage sub-namespace reading the compiled token, instead of an inline
  declaration or the per-family rules, so a selected table row can recolour
  them again; the last regular expressions over a rendered type label and over
  the footer's codec summary are gone, the summary being placed by the
  registry's bindings instead.
- `WorkbenchIcon.tsx` and `Glyphs.tsx` hold no icon table and no geometry:
  every name and every path now comes from the compiled registry, so any icon
  the application draws is changed by editing `design/icon-system/` and
  running `bun run marks:write`.
- Quick Look pictures keep compact columns whose heads ellipsize and name the
  whole column on hover; a click on a head expands that one column to its
  full name (a nested name prints segment by segment) and a second click
  collapses it, with the column's page behind an open button inside the
  expanded head; the per-cell tally dots are gone; hover is the Shell's
  neutral fill instead of an accent ring, and the Outline hover mirror,
  ribbon chip, column-total lines and pinned heads follow the same tokens.
- The empty Explorer is a welcome pane (ADR-0097): a 28px "No Folder Opened"
  header over left-aligned paragraphs and full-width Open Folder and Open
  from Connection buttons in the 2026 themes' button colours; the Shell's
  cards stand 4px apart.
- Editor Tabs are sized to their labels and shrink evenly to 80px before the
  strip scrolls (ADR-0096), with the close button as a 24px overlay in a
  reserved trailing column, a 3px hover-visible strip scrollbar, vertical
  wheel to horizontal scrolling, and active-Tab reveal.
- The Activity rail, editor Tabs, Tool tabs and Explorer follow the Code-OSS
  1.136.1 Modern UI recorded in ADR-0095: the rail is a bordered card joined
  flush to the Primary Side Bar with 24px icons and a 32px rounded selected
  square; Explorer rows are 22px, inset and rounded; and every selected and
  hovered navigation state uses the theme's one neutral selection and hover
  fill instead of accent or a translucent tint.
- The Command Center trigger, Quick Access widget, Pane-local structural
  picker, and Welcome page follow the Code-OSS 1.132 Modern UI presentation
  recorded in ADR-0094: a transparent-at-rest trigger without a `⌘P` chip, a
  600px widget over the title bar with 22px rows, separator labels, an
  accent-filled focused row and highlighted matches, and a Getting
  Started-shaped Welcome with Start and Supported targets link rows. The
  Command Center's search bound is unchanged.
- The full local gate now passes with a frontend build, 151 frontend tests and
  945 assertions, Rust formatting, 27 Rust tests, and Clippy warnings denied.
  Browser Mock interaction checks also pass at both supported sizes in light and
  dark modes without console warnings or errors. Native compilation/startup
  passes; real native file selection and the full GUI workflow remain pending
  manual sign-off.
- Adopted Prisena as the product name and aligned the repository directory,
  frontend package, Rust crate, Tauri metadata, UI title, and canonical demo
  fixture with that identity. Historical naming research remains unchanged.
- README reorganized around reproducible setup, current capabilities, explicit
  limitations, and the documentation index.
- Rust now consumes the published crates.io DataFusion `54.1.0` release rather
  than a workspace path dependency; `Cargo.lock` fixes the resolved version.
- Rust tests now use the repository's tracked Parquet fixture, making builds
  and tests independent of a sibling DataFusion checkout.
- Parquet integration now uses the 58.4 Bloom-filter builder and compression
  metadata interfaces selected by DataFusion 54.1.
- Query planning, exact-plan execution, complete drain, and terminal-metric
  capture now live behind a focused Execution Run module.
- Phases P0–P3 of the [ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)
  simplification (2026-09-27) replaced the removed V1 format/receipt systems
  below with one format-generic plugin path: a single `prisena-default-worker`
  binary compiles every selected plugin behind a `plugin-<id>` Cargo feature,
  and the Host spawns one application-wide process per plugin with
  `--plugin <id>`. `plugins/formats/<id>/plugin.json` (schema
  `prisena-format-plugin-source-v3`) is now the only declaration of a plugin's
  identity, format, target kind/shape, capabilities and recognition rules; one
  Bun generator, `scripts/format-plugins.ts`, replaces the retired Rust assets
  binary, `plugin_source.rs`, `plugins/contracts/*` and the three `.mjs`
  identity scripts, and renders the frontend manifests, build-selection
  constants, Generator registration and the Worker factory table. A
  deterministic build identity (`BUILD_ID`, computed from the contract crate's
  own sources) exchanged in `--describe` and the startup Hello replaces
  receipts, `inventory.json` and per-file hashing; a mismatch fences the
  Worker with an actionable error instead of admitting mixed code. `bun run
  dev` and `bun run app:build` now run through the Tauri CLI, with a small
  script building the Worker binary and staging it as a sidecar; see
  [Building Prisena](docs/BUILD.md). Rust crates fell from about 159k to
  68.4k lines and the lockfile from 844 to 664 packages. A disposable
  `csv-probe` plugin (a manifest, an adapter and one `Cargo.toml` feature
  line, Open-only, a new format id and target kind) proved the generic path
  with exactly one hand-written shared edit; `docs/SIMPLIFICATION_PLAN.md`
  tracks the remaining P4–P8 phases (shared Query, generic presentation,
  generated types, transport, governance).
- Stage P5b-2 of ADR-0155 (2026-09-27) moved Parquet onto the generic
  Inspection Document path. The Parquet adapter now publishes an Overview,
  Schema and Row Groups document with links to Row Group, Column Chunk, Page,
  schema-field and Page detail pages, lazily listed outline nodes and Tool
  placement; the document model gained link values, page descriptors, outline
  continuations, table `previous` windows, a per-block `tool` and rows-window
  annotations and notes. The Parquet frontend module is now only its Quick
  Look block renderer and SQL defaults, registered through
  `defineDocumentPlugin(declaration, frontend?, generator?)`: every Parquet
  page, view, state slot, reducer action, route and type in shared Workbench
  code (`src/components/parquet/`, the Preview scope trail, the private File
  page and minimum-Open machinery, `completePlugin`) is gone, and the
  Workbench keeps one typed Document state for every plugin. Navigation
  projects only retained pages; rows windows and the Page detail read run only
  on the reader's explicit action; a read the producer cannot serve is
  explained, not offered. The Browser Mock replays the recorded Parquet
  document, listings, Quick Look accounts, rows windows and Query Run, with
  each Function's recorded class. Query and Generate are unchanged.
- Phase P6 of ADR-0155 (2026-09-28) made Rust the only definition of every
  type that crosses the WebView boundary. The Tauri command and event types
  moved into `prisena-core` (`host_api`) and the Query result header and plan
  evidence into `prisena-model`; each derives `schemars::JsonSchema` with its
  bounds. The new `prisena-schemas` crate exports 67 root schemas to
  `schemas/`, and `scripts/generate-types.ts` renders readonly TypeScript types
  and standalone ajv validators into `src/generated/wire/` (`bun run
  wire:write`; `bun run wire:check` fails on drift). The hand-written mirrors
  in `src/types.ts` and the normalizers of `src/api/decode.ts`,
  `tabularPayload.ts` and `documentModel.ts` became generated-validator calls
  plus the checks a schema cannot state, and generation removed drift such as
  a Quick Look `nestedCount` Rust never sent. The Browser Mock recordings are
  served only by Vite's dev server under `/__prisena-mock/` and no longer ship:
  `bun run build` fails when `dist/` holds one.
- Phase P7 of ADR-0155 (2026-09-28) replaced Job polling with push. The three
  dispatch commands take a Tauri Channel on which the Host, watching each
  Worker connection's Jobs itself (at once, then one batched `PollJobs` per
  Window every 150 ms, answering credential requests and resolving an
  uncertain dispatch by its submission sequence), pushes `submitted`,
  `progress` and one terminal `completed`, `failed` or `canceled` event.
  `fetch_format_job_result` and `project_retained_format_evidence` return one
  framed raw response (`[u32 BE envelope length][JSON envelope][payload]`), so
  JSON payloads stay UTF-8 bytes and Arrow frames stay bytes, and requests
  carry private payloads as nested objects: no JSON text inside JSON remains.
  `poll_format_job`, `lookup_format_submission`,
  `fetch_format_job_result_payload`, the frontend's 150 ms loop and twelve
  commands no WebView path called are gone (64 → 49 commands); the
  plugin-performance stages `jobRead` and `nativePoll` became `jobEvents` and
  `nativeWatch`.
- Phase P8 of ADR-0155 (2026-09-28) fixed submission retirement and
  consolidated governance. The Host now retires what has settled: the Job
  watch at every tick, and the acknowledge and discard commands once they
  settle a result, call `Workbench::retire_settled_submissions`, which advances
  each Worker connection's contiguous watermark through a Window's settled
  submissions (an unclaimed result settles once its frozen
  `unclaimedResultSeconds` have passed, and a timed-out submission the Worker
  never saw is fenced), so a long session no longer exhausts the 4,096
  unretired submissions a connection admits. `docs/PLUGINS.md` replaces the
  five `FORMAT_PLUGIN_*` guides, now archived under `docs/research/`;
  `DESIGN_DECISION.md` indexes ADR-0155 with the records it supersedes and
  retires, and `docs/agents/domain.md` reserves new decision records for
  irreversible choices (dependency pins, security boundaries, product scope,
  cross-cutting contracts). The 33 Semantic Marks no product surface drew any
  more are tombstoned with their nine generated storage colour tokens, the 19
  hand-written storage-era tokens no rule read left `src/styles/tokens.css`,
  and the uncalled core `Workbench` methods and the unsettable Session
  presentation fields are gone; the plugin generator now refuses a
  declaration without a recognition extension, which the Host refused only at
  startup. The Bun suite shrank from 34,681 to 30,103 lines (1,215 → 1,158
  tests) by dropping assertions that pinned CSS classes, DOM nesting, pixel
  geometry or colour literals where a layout, reducer or contract test covers
  the behavior, and by sharing fixtures.

### Removed

- Phase P4 of ADR-0155 (2026-09-27) made Query a runtime service: a plugin
  supplies a DataFusion `TableProvider` for its Session through
  `DefaultFormatAdapter::table_provider`, and the Worker's shared executor owns
  the `SessionContext`, the read-only guard, frozen settings, row and byte
  bounds, cancellation and result encoding. Query results and Data Preview
  rows now travel as one framed payload (a JSON header followed by an Arrow
  IPC stream) through a raw-bytes Tauri command, decoded once by the frontend
  and rendered by one virtualized `ArrowGrid` and one shared Run presentation;
  the per-plugin private Run result types and `definePluginQuery` are gone.
  The verifier/auditor SQL-comment test directives became runtime controls
  behind the `query-test-controls` feature (`testControls` in a build
  configuration). The Browser Mock replays frames recorded from the real
  Worker (`test-data/mock/`). An end-to-end test drives the real Parquet plugin
  through the Host API and asserts Arrow rows.
- Phase P5a of ADR-0155 (2026-09-27) added the format-neutral Inspection
  Document (`prisena-model::document`: outline, pages and typed blocks with
  explicit bounds), the generic Open envelope and page projections, and one
  Workbench renderer for them, so a plugin can offer Open, Preview and Query
  with no frontend code. CSV returned as exactly such a plugin
  (`plugins/formats/csv`, `csv_adapter.rs` over `prisena-csv`): Overview,
  Schema and Sample-rows pages, an Arrow-framed preview and SQL through the
  shared executor, selected only by `build-configs/csv-development.json`; it
  needed no CSV-specific edit in the Workbench, the shared types, the API
  layer or the Host. Parquet's own pages stay bespoke until P5b.
- Removed the integration tests and CI for rapid development. The GitHub
  Actions Silo workflow, the Silo controller and its script contract
  (`bun run test:silo`), the Parquet plugin package conformance lane
  (`bun run plugin-conformance`) with its plugin-owned drivers and Preview
  package check, and the SDK insertion/removal harness are gone. So is every
  Rust integration-test target under `crates/*/tests/` and `src-tauri/tests/`,
  together with the test-only format-plugin sidecar binary, its
  `lifecycle-test-worker` feature and the dev-dependencies only they used.
  `default-worker:check` keeps its feature, graph, unit-test and Clippy
  matrix. In-crate unit tests and the Bun suite remain; the ADR-0090 Avro
  sync-fragment/budget regressions and the Paimon adversarial-fixture
  containment tests moved into in-crate unit tests. The release audit
  still reads `tests/silo/pin.toml` and the core credential sentinels. Remote
  and release claims still need their real S3-compatible and delivered-artifact
  gates.

- Removed the Rust test-support hooks that only those integration tests used:
  the default Worker's `*_for_tests` adapter-runtime builders and `AdapterTest`
  catalog mode, the Host's hidden timeout/probe/counter/staged-input methods,
  the availability-verification and gRPC reply delay/nonce-override knobs, the
  shell's test-executable dead-code allowances and the generated
  `primary_parquet` alias.

- Retired all remaining design prototype pages, their shared harness and index,
  standalone HTML and desktop-preview entries, package scripts, separate
  TypeScript check, and README-only records. Fixed Git references preserve
  their design evidence; product Browser Mock, shipped design assets and
  outstanding native acceptance gates remain in place.

- The icon line's prototypes — the concept board, the Target Mark, mark-scheme,
  mnemonic, target-colour, Render Profile and Data Page choosers, the mark
  sheet, and the Structure Role, storage-glyph, product/document-icon and
  state-grammar routes — with their entry pages, `prototype:*` scripts and the
  seeding scripts that imported them, on the owner's instruction once every
  mark lived in `design/icon-system/`. They are archived on the throwaway
  branch `archive/icon-prototypes`; the registry, the ADRs and
  `docs/SEMANTIC_MARK_SYSTEM.md` carry the decisions.

- [ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)
  (2026-09-27) removed every V1 development-format integration — the ORC,
  Avro, CSV, Paimon, Iceberg, Delta Lake and Hudi crates, adapters, frontend
  modules, components, decoders, fixtures, Browser Mock fixtures, vendored
  `third_party/arrow-avro` and `third_party/hudi-rs`, and their tooling —
  together with their adoption decisions (ADR-0022, ADR-0066, ADR-0082 through
  ADR-0086, ADR-0090). Their source is preserved on the Git branch
  `archive/v1-formats-20260926`. The same phases removed the receipt/package
  admission system (`crates/prisena-format-plugin-build`, host `admission.rs`/
  `secure_fs.rs`, `ApplicationBuildReceiptV4`, source manifests, atomic
  staging, `inventory.json`, per-plugin packages and target directories, and
  the three contract identities `frontend.parquet.v2` fingerprint,
  `.schema2` wire profiles and build receipts), every `prisena:*` script and
  `docs/APPLICATION_BUILD_PLAN.md`.

- Stage P5b-1 of ADR-0155 (2026-09-27) removed the three non-shipping Parquet
  verification plugins, `parquet-basic` (Open only), `parquet-verifier` (Open,
  Query, Generate) and `parquet-auditor` (all five capabilities): their
  declarations, Worker adapters and `plugin-<id>` features, frontend modules,
  component, message catalog, the three development build configurations that
  selected them and their tests. The CSV document plugin and the `csv-probe`
  procedure now serve their purpose; `plugins/formats/` declares only `parquet`
  and `csv`, and the single-consumer `format-parquet` Worker feature folded
  into `plugin-parquet`. `build-configs/parquet-development.json` (the default
  selection plus `testControls`) keeps the Query hold/fail controls
  exercisable, and the multi-plugin rules (several providers of one target,
  the whole-plugin default, refusal of undeclared plugins, private File pages,
  minimum-Open presentation) are unit-tested with synthetic declarations.

### Fixed

- A generation canceled after some of its outputs ends Canceled instead of
  staying Canceling until the application quits (#532).
  - **Cause.** The Worker and the Host ended the Job. But the WebView read the
    terminal `canceled` event as a bare state, so the canceled snapshot
    counted no outputs or rows. The Window refused it as a regression of the
    progress it held, and the monitor, which stops at the first terminal
    phase it reads, never read again. A generation that failed part way
    through stuck the same way.
  - **Fix.** A failed or canceled Job's terminal reading now keeps its last
    progress, as a completed Job's already did, so a canceled batch still
    states what it had written (`7 of 8`, nothing published). The Window
    also never refuses its batch's own terminal snapshot.
  - **Coverage chip.** The canceled page's reason-only coverage,
    `not applicable · No output batch was published.`, now wraps inside its
    spec line's label column instead of running into the line's facts.

- Three File view defects that native acceptance found at `357c58b5`
  ([report](docs/research/file-view-redesign-native-acceptance-20260929.md)):
  - Pointing at a Row Group's region of the file's layout now rings that Row
    Group's row in the matrix, as it already did in the Outline.
  - A narrow editor no longer squeezes a page's name to one letter beside its
    reads. The subject keeps an 11rem floor, and the reads wrap under it.
  - A card too narrow for the column chunks and their four branches hangs
    the branches under the node instead of clipping their bars and shares.

- The rest of the presentation the Inspection Document migration flattened is
  back, stated by the adapters as typed Document facts and drawn by the one
  renderer. Facts carry `lead`/`trace` ranks; a count or byte size that names
  its whole draws its share (stored bytes against the uncompressed bytes, a
  null count against the values); index and Bloom filter coverage is a bar;
  an index the Session holds is a positive `Loaded` tag, a reached bound a
  warning tag; statistics, checksums and writers are verbatim literals; a
  data type is a tag after its family's mark, square when physical and
  rounded when logical, and the Column Chunks table's physical type flows into
  its logical type again. Table columns take their level's tint, cards their
  tone and provenance chip, and an Open or Introspect read's caveats are the
  page's boundary account. Each page names its kind as its subject bar's
  eyebrow and offers its reads there (Preview data, Introspect); a link into
  another page ends in the drill chevron. The Preview Tool names the Row Groups
  a window's rows fall in (each, like a Row Group cell in the grid, a way into
  its page), states a byte-bounded capture as a tag and its warnings behind a
  disclosure, adds a Column Chunk row column to a Column Chunk's values, and
  draws a scope with no rows as a tile stating why (a new `unavailable` on the
  rows header, which the adapter no longer spells as a note). Page detail
  draws its stored payload as a byte viewer (a new `bytes` block): rows of
  sixteen in hexadecimal and ASCII, each byte tinted by the codec-decoded
  section it belongs to under a legend, one byte selectable and read as
  offset, hexadecimal, decimal, binary and range; each section's first bytes
  are tinted `hex` values, the value's decoding path is a `flow` of stages,
  and the decoded entries state their capture's reached bounds. Resting on a
  Quick Look node rings the Outline row of the page it opens, and a pointer on
  an Outline row lights its node, through one presentational pointer per Tab.
  The Open page reads a local capture's count as "Row groups" again, from a
  new optional `open.progress` unit in `plugin.json`, and its activity line
  wears the file tone.

- The Semantic Mark drawings the Inspection Document migration still left
  undrawn are back. A Row Group's declared sort order is a typed `sortOrder`
  value (each key's column, `ascending` or `descending`, nulls `first` or
  `last`), drawn as the column beside the `workbench.sort-direction` and
  `workbench.null-placement` marks in `--sort-ascending`/`--sort-descending`,
  in the Row Groups table and the Row Group's Structure facts; the leaf crate
  reports `RowGroup::sorting` as typed keys instead of a joined string. Every
  compression ratio is a typed `compressionRatio` value (and detail part),
  drawn as its factor beside its observational band (`--ratio-*`), in tables,
  facts and the Compressed tile. Crumbs are `{label, icon}`, so a trail names
  each level's icon even for a page the Session has not opened (the Quick Look
  drill descriptors name the same icons); a page may state subject-bar `tags`,
  and the physical Page and Page detail show their kind after its Structure
  mark there. A `rows` window states its `scope` as crumbs and heads each
  annotation with its level's icon: the Preview Tool's rail draws the window's
  title over a scope trail and, for one column, its type after its Data Type
  family mark; the Physical entries rail draws its page's trail; the Row
  Group, Page and Page row columns are headed by `rowGroup`, `page` and `range`
  in their level's tone. Read and Retry buttons carry the `preview`, page and
  `refresh` icons, and a codec or encoding the vocabulary does not name is
  drawn subdued with a tooltip saying so.
- Parquet pages state compressed lengths again, live reads explain why they
  wait for a running Query, and the Host names no format for plugin defaults.
  The Overview's and Row Groups page's Compressed tile reads "of
  {uncompressed} uncompressed · {ratio}×" from a new typed `detailParts` line
  on key-value rows (words plus byte counts and numbers the Workbench formats),
  and the Row Group page's Column Chunks table gains Uncompressed. While a
  Session's own Query runs, Read rows, Read into Preview, a live page's Read and
  links such as Introspect are drawn disabled with "Waits for the running Query
  on this Session" in the page and the Preview Tool, and a read that still
  arrives is refused with a typed reason in its block instead of being dropped
  silently. `pluginDefaults` is a map keyed by format identity: a format's
  default is its stored choice when that names a described plugin, else its
  described plugin with the lowest `open.order` (now stated by `--describe`);
  a schema-V5 document with `pluginDefaults.parquet` decodes unchanged.
- Inspection Document pages draw their icons again. Moving Parquet onto the
  generic Document (ADR-0155 phase P5b-2) carried no icon information, so the
  Overview lost its metric strip, every card drew the same evidence icon,
  tables lost their Page-kind, repetition and type-family glyphs and the
  Outline its level icons; phase P8 then tombstoned the 33 marks nothing drew
  any more. The Document model gains optional drawn slots — an `icon` (a
  Workbench icon name) on every block, page, page descriptor, outline node,
  key-value row, tree node and link, a `mark` (a Semantic Mark ID) on text
  values and links, a `detail` line on key-value rows and a `metrics` layout
  for `keyValues` blocks — held to their patterns and lengths in Rust and in
  the regenerated wire validators. The Parquet adapter reproduces the grammar
  its pages had before (the file's metric strip on the Overview and Row
  Groups pages; per-level icons on pages, crumbs, subject bars, cards, links
  and Outline rows; Data Type family, codec, encoding, Page-kind, stored
  payload and cardinality marks) and CSV names its own. The renderer draws
  each glyph `aria-hidden` in its level's tone and falls back to the kind's
  default for a name or id it does not bind. The 33 marks (20 storage, eight
  structure, five Workbench), their bindings, `storageMarkAdapter`,
  `Glyphs.tsx`'s `StorageMark`, the nine generated storage colour tokens and
  the 19 storage-era tokens of `src/styles/tokens.css` are restored with
  identical meaning and their ids leave `tombstones.json`: a same-day reversal
  of a mistaken removal, not a reuse, so the never-reuse rule stands. The
  registry is back to 102 marks (graph `3e42c447f293b9cb`), the prefaces P8
  added to ADR-0104, ADR-0107 and ADR-0111 are withdrawn, and the Browser
  Mock Documents are re-recorded.
- Native development startup now synchronizes dependencies with `bun.lock`
  even when `node_modules` already exists, so newly locked packages such as
  Arrow are installed after updating the checkout. Failed installs stop
  startup with Bun's original diagnostic instead of assuming lockfile drift.
- The app icon's front-plate outline again clears the 0.10 separation gate in
  the Clear and Tinted renditions that Xcode 27 derives (worst 0.139 at 256 and
  32 px). The icon artwork was unchanged; Xcode 27's rendition change caused the
  regression. Plate 3's Default fill is now `#1D968A` and its translucency 0.52;
  `docs/APP_ICON_SPEC.md` records the recalibration.

- Native builds accept protoc versions that reproduce the exact Worker
  descriptor generated by the reference 33.4 compiler, including verified
  protoc 36.2. A SHA-256 check rejects changed descriptors while the canonical
  Worker SDK and protocol identities stay unchanged.
- Development and application builds compile the current Icon Composer source
  before Tauri codegen. Explicit `AppIcon.icns`/`AppIcon.png` paths prevent
  fallback to an old `icon.png`; generation removes retired outputs and keeps
  unchanged ICNS/PNG mtimes so repeated builds can reuse the host cache.
- Explorer file rows, directories, Root headers and empty space now open
  context menus instead of silently swallowing right-click. The menus use
  existing opaque-reference Open/discovery actions, disable unavailable reads,
  and keep right-click separate from source activation. Sidebar Tool headers
  also expose their existing collapse and layout actions through the menu.
- Right-clicking Shell text no longer selects a word in macOS WKWebView.
  The Window suppresses the secondary gesture's separate `selectstart`;
  breadcrumbs and menu labels also use WebKit's selection property. Left-button
  text selection and editable fields' native menus remain available, and a
  secondary press no longer activates another Editor Pane.
- The fused macOS title surface now authorizes Tauri's main-window
  `start_dragging` command and marks the whole non-interactive AppChrome subtree
  as draggable, instead of leaving only the thin native title-bar edge usable.
- Inspection routes now derive height from their Pane instead of retaining a
  fixed table, editor, or Plan viewport. Flow pages keep natural document
  scrolling, data and Plan routes own one bounded inner viewport, and Row Group
  detail uses a stacked fallback at the minimum window size.
- Focusing a Profile observation list whose current metric does not report the
  selected operator now exposes a separate non-selecting active cursor instead
  of replacing the Artifact-local anchor; only explicit navigation changes
  selection.
- Phase Pair Map panels now report derived Projection completeness instead of
  reusing authoritative Raw capture completeness. Evidence Overview, panel
  badges, and accessible surface names keep both evidence states explicit, and
  unavailable Maps fail closed to Raw.

## Initial import - 2026-07-29

The manifests already said 0.1.0 at the initial import; no release was made
until 0.1.0 above.

### Added

- macOS Tauri 2 shell with React and strict TypeScript UI.
- Real local Parquet footer, schema, Row Group, and Column Chunk inspection.
- Read-only DataFusion query execution against the fixed table `data`.
- Logical, physical, and terminal-metrics plan views.
- Bounded result preview with true total row count.
- Bounded Arrow output batch summaries with true total batch count.
- Paged metadata and virtualized tables/plan text.
- System, light, and dark themes with four accent choices.
- Typed English catalog and locale-aware number/byte/duration formatting.
- Reproducible complex Parquet fixture and Rust verification tests.
- Independent local Git repository on `main`.

### Fixed

- Column Chunk navigation no longer silently truncates schemas wider than the
  first frontend page.
- Result UI no longer claims the limited JSON result window is Arrow IPC.
- Result and Arrow summaries distinguish retained items from true totals.

- Iceberg source preparation adds a finite stable scalar Identity partition route through original Manifest normalization, actual planner tasks and official transformation, with distinct original C/P/W invoices and real ordinary SQL/NULL/empty/Unicode/physical-precedence/COUNT/last-alias/source-mutation test source. All new runtime/native qualification remains pending; normal Rows stays unavailable and wider partition/deletion/evolution combinations remain required.

- Iceberg source preparation composes finite data evolution with position/EQ/mixed deletion and stable Identity with actual scoped indexes. Add distinct original P key/map and W delete-evolution/scalar-cast terms plus real ordinary tuple/set/sequence/ordinal/alias/recovery fixture source. New tests remain UNRUN; physical-domain literal normalization and nonNULL missing Identity EQ keys remain required follow-ups, and normal Rows stays unavailable.

- Iceberg checked equality composition now has a source-only paid physical-domain binder view: logical Long keys stored as Int32 use the original Datum/binder AboveMax/BelowMin normalization. New ordinary boundary fixtures and exact original-W builder probes remain uncompiled/unrun; production Rows stays disabled.

- Iceberg checked equality source now folds physically missing nonNULL Identity keys from the actual typed Task partition via original Transform::project, binder and partition evaluator. The evaluator adds only a borrowed crate-only facade; stock DataFile evaluation delegates to the same visitor. Exact original-W schema/leaf/tree fees and real NULL/empty/required/last-Buffer-alias source tests are uncompiled/unrun; normal Rows remains None.

- Source preparation adds a distinct fixed-bound local LiveRead encoded-result receiver and direct Rows/Arrow IPC sink so detached Preview bytes can outlive original source-account cleanup. It preserves actual Job/phase, original P/W/final fences and Open/Query behavior; all new tests remain uncompiled/unrun and no production profile is enabled (proposed ADR-0217).

- The source-only local-result receiver v2 closes independent SP1: actual compiled-local callbacks must return their current issuer's direct minted carrier; opaque Shared/Vec wrappers refuse. Actual cross-Job wrapper/last-alias tests and explicit test-only fixture migrations remain uncompiled/unrun; legacy no-local-core/Open/Query/Generate paths keep their carriers.
