# Application Settings contract

This is the current non-secret settings contract as of 2026-10-31. The native
writer uses local schema **V8** and portable schema **V7**. Settings ownership,
validation, commit and effect timing are implemented; the native full engine-option
inventory remains unavailable, as distinguished below. Historical schema-v2/v3
execution steps, window acceptance and the earlier plan are preserved in the
[pre-consolidation archive](research/application-settings-pre-contract-consolidation-20260926.md).

[ADR-0102](decisions/0102-adopt-application-settings-across-three-domains.md)
owns the settings model; [ADR-0142](decisions/0142-run-worker-operations-as-asynchronous-jobs.md)
owns Worker Job policy; [ADR-0143](decisions/0143-route-query-by-target-kind-and-capability.md)
owns engine-specific handoff; the current [plugin guide](PLUGINS.md), under
[ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md), owns
plugin-default resolution. [ADR-0152](decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
replaces legacy credential sources while preserving non-secret configuration.

## Implemented protocol-qualified settings

[ADR-0227](decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md)
and [HDFS Connections](HDFS_CONNECTIONS.md) now have a non-secret settings slice.
Each Connection has an `access` value and each Mount has a `root` value. Both
closed unions carry explicit `protocol` (`s3`, `hdfs`, `sftp` or `ftps`) and `config` fields. S3 keeps its
endpoint/addressing/transport and bucket/prefix/region fields inside its own
variant. HDFS uses validated explicit realm/principal/endpoint mappings and a
literal absolute path; no S3 field is reinterpreted as an HDFS path. SFTP
(V7/V6, [SFTP Connections](SFTP_CONNECTIONS.md)) stores host, port, user name
and authentication method, and one literal absolute path per Mount; a local
SFTP Connection may also carry one host-key trust record (endpoint, algorithm,
SHA-256 pin, trust epoch and confirmation time). Only the opt-in Storage
Browser creates or edits SFTP; the legacy path preserves and displays it
read-only and refuses every change to it (owner-accepted 2026-10-31, #912).
FTPS (V8/V7, [FTPS Connections](FTPS_CONNECTIONS.md)) stores host, port, TLS
mode (`explicit` or `implicit`) and user name, and one literal absolute path per
Mount; a local FTPS Connection may also carry one certificate trust record
(endpoint, SHA-256 pin of the end-entity certificate, the certificate's own
display facts, trust epoch and confirmation time). Since the WP11b review
those facts are admitted only in the reader's safe text form (printable
ASCII, single interior spaces, `\u{…}` and RFC 4514 escapes); no released
build wrote another form. SFTP and FTPS Connection names also refuse spaces
other than U+0020 and default-ignorable code points. There is no plaintext mode
and no anonymous profile (owner D7). FTPS follows the SFTP rule: only the
opt-in Storage Browser creates or edits it, and the legacy path keeps it
read-only.

Local V5 and portable V4 S3 data migrate structurally to these variants. Local
restore preserves valid vault Bindings; portable import mints fresh local
identities and requires native credential re-entry. Neither starts remote access.
Stored HDFS projects `unchecked`; current access commands refuse it before AWS
credential acquisition or S3 operations. The inline HDFS editor now submits
non-secret create/replace intents; native keytab import supplies the separate
vault Binding. Every access replacement requires a fresh native import and
creates a new Binding and Connection Revision. HDFS mount create/update intents
change only a literal configured path, retaining Mount ID when edited. These
settings writes do not authenticate or access HDFS. Authentication Check,
directory browsing and application Parquet reads remain disabled. Native
credential acceptance is separate from the earlier settings migration evidence.

## Scope, domains and timing

One application-wide native document supplies all Windows. There are no source-,
Session- or Query-scoped overrides. ADR-0176 adds `nextLaunch` for the native
high-refresh choice; other Appearance settings remain immediate. Connections keeps
its own inline surface; Settings links to it rather than absorbing its forms.

| Settings Domain | Document section | Effect |
| --- | --- | --- |
| Appearance | `appearance` | `immediate`; high refresh uses `nextLaunch` |
| Query Engine | `queryEngine` | `nextRun` |
| Opening & Resources | `openBudget`, `workerJobs` | `nextOpen`, `nextJob`, `nextAdmission`, `nextCall` according to the registered setting |
| Evidence | `evidence` | `nextOpen` |
| Plugin defaults | `pluginDefaults` | New independent Open/Generate acceptance |

| Effect timing | Contract |
| --- | --- |
| `immediate` | Apply a durably committed theme change to all Windows and native AppKit appearance. |
| `nextLaunch` | Freeze the saved native high-refresh choice at application startup; all Windows in that process share it. |
| `nextRun` / `nextOpen` | Freeze the engine/Open policy for a newly accepted operation, without rewriting an existing Run or Session. |
| `nextJob` | Freeze execution, credential wait, cancel drain, result-window and TTL policies at native request acceptance, including readiness/queue waiting. |
| `nextAdmission` | Apply shared concurrency, queue and result-pool limits by acknowledged revision. Reductions drain down; accepted work/results are not canceled, evicted or resized. |
| `nextCall` | Freeze a control/transfer timeout when that exchange starts; do not shorten an outstanding call or receipt allowance. |

The Tool Dock layout and remembered presentation choices (a picture's colour,
a map's zoom, a rail's visibility) are Workbench state, not settings: they live
in the separate Workbench State Document (ADR-0173), outside this document's
revision, optimistic concurrency, broadcast, Settings surface and portable
export.

Fixed parser/wire ceilings, read-only SQL guards and evidence semantics are not
settings. Every configurable value is admitted within the verified catalog range;
invalid or contradictory input is rejected, never clamped. The scope and effect
of each admitted combination are disclosed.
Accent remains fixed and no language preference is introduced.

A build without public Query omits Query Engine, its inventory surface and
Query-only Job controls. A build with no writer omits Generate-only Job controls.
Their values remain in the durable document. Internal DataFusion used by Open
does not make public Query settings into Open settings.

## Preference catalog

Missing `executorThreads` in an existing document resolves to 1 without a
migration write. Committing 1 removes the stored override. Each Query freezes
it against its declared v2 settings profile; changing Settings never rewrites
a prior Run. The range is an engineering bound, aligned with the existing
Query-slot maximum, not an automatic CPU policy. The other Query defaults
are unchanged.

Keys are Prisena-owned, not arbitrary DataFusion dotted keys. An absent section
or key means the registered default. Modified means the key is stored. A
plugin switch is stored under `queryEngine` beside the engine's own keys and
is kept, type-checked only, while a build describes no plugin that declares it.

| Key | Type | Default | Validation and effect |
| --- | --- | --- | --- |
| `appearance.mode` | `system` / `light` / `dark` | `system` | Closed enum; immediate |
| `appearance.codeTheme` | `workbench` / `github` / `gruvbox` / `solarized` | `workbench` | Each has light/dark renditions; immediate |
| `appearance.highRefreshRate` | Boolean | `false` (WebKit system policy) | Prefer high refresh when supported; next application launch, including release builds |
| `queryEngine.memoryLimitMib` | Nullable integer | `null` (Unlimited) | At least 256 when set; next Run |
| `queryEngine.diskSpill` | Boolean | `true` | Can spill under either per-Query or shared reservation pressure; next Run |
| `queryEngine.executorThreads` | Integer | `1` | 1..=16; async workers per Query (1 uses the calling thread); caller, nested blocking and finalization are additional; next Run |
| `queryEngine.targetPartitions` | Integer | `0` (Automatic) | 0..=64; partitions share the executor threads; 0 keeps DataFusion’s CPU-count choice; next Run |
| `queryEngine.batchSize` | Integer | `8192` | 512..=65536; smaller batches consume the configured retained-batch summary allowance earlier; next Run |
| `queryEngine.<key>` (plugin switch) | Boolean | The declaring plugin's `querySettings[].default` | Declared by a plugin (`querySettings` in its `plugin.json`); the Host admits only a key an admitted plugin's Query declares, and the Worker assigns the declared DataFusion keys; next Run |
| `queryEngine.parquetPushdownFilters` | Boolean | `false` | The Parquet plugin's switch (`datafusion.execution.parquet.pushdown_filters` and `reorder_filters`); disclose local Parquet applicability; not a promise of provider-wide applicability; next Run |
| `openBudget.sessionRetainedMib` | Integer | `256` | 192..=512 MiB; next Open |
| `openBudget.processRetainedMib` | Integer | `1024` | 192..=4096 MiB and at least the Session limit; next Open |
| `openBudget.processSessions` | Integer | Registered Worker default | 1..=64; next Open |
| `openBudget.openDeadlineSeconds` | Integer | `60` | 25..=120 seconds; next Open |
| `evidence.windowRows` | Integer | `50` | 10..=500; next Open |
| `pluginDefaults.<formatId>` | Plugin ID, one key per format | The format's described plugin with the lowest `open.order` | Valid format and Plugin IDs, at most 32 keys; a new explicit choice must be a described plugin that opens that format; new independent request |

Open retention ranges follow the actual policy invariants: the Parquet
plugin's fixed 192 MiB subject cap must fit in its Session, which must fit
below the fixed 512 MiB attempt high-water mark. The 25-second Open deadline
floor is the admitted range of the persisted settings document and is kept
unchanged so existing documents keep their meaning. Format-specific capture
caps remain fixed; each is its plugin's own (`prisena_parquet::ParquetOpenBudget`,
`prisena_csv::CsvOpenBudget`), and an adapter narrows its subject cap to the
Session's retained bytes.
These retention accounts measure admitted structures, not allocator RSS.

### High-refresh policy

Appearance's **Prefer high refresh rate** is stored in the native document and
portable export (ADR-0176). Old local V5 and portable V4 documents omit it and
resolve to false without a migration write. Null and false normalize to absence;
a commit stores only a true override. Reset Appearance, reset all, import and
recovery change the saved choice with the same next-launch effect. The old
development environment variable no longer overrides Settings.

The application reads and freezes this choice before creating any WebView.
Existing and future Workspace/Editor Windows in that process use the same
startup policy. A saved choice different from it is `restartRequired`; saving
the startup value again cancels that requirement. Prisena does not automatically
restart, reload an open document or close the user's work. This boundary is
necessary because live WebKit preference readback does not reliably update its
cached rendering schedule. Other Appearance settings remain immediate.

Settings separates the saved choice from its **Latest policy check**:
`pending`, `applied`, `restartRequired`, `unavailable` or `failed`. This status
is transient, not a continuous monitor or an FPS reading. A native monotonic
sequence orders same-revision observations independently of delivery order.
Read/Refresh checks or retries the process's startup policy with one five-second
overall wait; it does not make a saved next-launch change take effect early.
Unsupported interfaces and failed readback preserve the saved choice and do
not block startup. An unconfirmed rollback is failed. Off uses the default read
from unmodified WebKit preferences rather than imposing 60 Hz.

The private adapter and distribution limits are in
[Build](BUILD.md#native-high-refresh). Cadence depends on the display, power
policy, visibility and workload; higher cadence can consume more energy.
Browser Mock reports unavailable native policy. Applied does not establish
the number of frames delivered to the screen.

## Worker Job policies

All 24 `workerJobs` values remain durable independently of the selected formats.
The verified Rust catalog is authoritative for defaults and operation scopes.
[ADR-0142](decisions/0142-run-worker-operations-as-asynchronous-jobs.md#worker-scheduling-and-configurable-defaults)
records the original 20 settings; ADR-0169 adds the two shared Query settings
and [ADR-0181](decisions/0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md)
the two Run Evidence budgets, whose constraint
[ADR-0183](decisions/0183-hold-a-runs-staged-evidence-to-its-limit.md) tightens.
Nullable whole-Job execution
timeouts default to no timeout. No runtime Job/result state is persisted.

| Setting | Supported range |
| --- | --- |
| `openConcurrency` / `queryConcurrency` | 1..=16 |
| `generateConcurrency` | 1..=8 |
| `liveReadConcurrency` | 1..=32 |
| `queuedJobs` / `queuedJobsPerWindow` | 1..=1024; per-Window no greater than total |
| `queuedParametersMib` | 1..=512 MiB |
| `controlTimeoutSeconds` | 1..=60 s |
| `transferTimeoutSeconds` / `credentialWaitSeconds` / `cancelDrainSeconds` | 1..=300 s |
| `queryMemoryMib` | null or 256..=65536 MiB; default null, per-plugin Worker Query reservation capacity |
| `queryExecutionUnits` | null or 1..=256; default null, weighted by frozen executorThreads |
| `queryExecutionSeconds` / `generateExecutionSeconds` | null or 1..=86400 s |
| `resultRows` | 1..=100000 rows |
| `runMetricsMib` | 16..=512 MiB, default 64; frozen with each Query Job |
| `stagedEvidenceMib` | 64..=2048 MiB, default 256, and at least `runMetricsMib` + 16 MiB |
| `resultBatchSummaries` | 1..=4096 |
| `resultCellCharacters` | 64..=65536 Unicode scalar values |
| `resultPayloadMib` | 1..=64 MiB |
| `unclaimedResultSeconds` | 5..=86400 s |
| `unclaimedResults` | 1..=1024 |
| `unclaimedResultMib` | 1..=1024 MiB and at least `resultPayloadMib` |

A Job reserves and may return the smaller of its operation's fixed result maximum
and frozen `resultPayloadMib`. Query operations declare a 64 MiB contract ceiling;
other operations retain their 2 MiB maximum. The default complete result allowance
is 8 MiB, so it bounds the entire Query result, not each row or chunk separately.

The verified catalog binds every setting to applicable Job/call scope and the
queue-share/result-pool constraints. Stopped Workers provide verified declarations
without starting. Unresolved support remains visible and blocks dependent work.
Each plugin independently acknowledges the committed revision and applies its
own resource limits; there is no aggregate cross-plugin admission ledger.

A durable commit returns its committed view even if acknowledgement is pending
or fails. The view keeps catalog support separate from applied/pending policy
revision and its failure reason. Dispatch checks the particular producer's exact
epoch and acknowledged revision; a slow/failed plugin does not block another
plugin that has acknowledged the revision. Reading Settings retries the exact
committed revision. Existing jobs retain their accepted policies.

### Run Evidence budgets

"Metrics budget for one Run" (`runMetricsMib`, `nextJob`) is frozen with each
Query Job and bounds the operator, observation and summary records of that
Run's complete metric evidence (ADR-0181 decision 4). A capture past it keeps
nothing: the Run keeps its Results and plan phases and its Capture Outcome is
`notKept`, stating the budget and at least how many observations existed.
"Staged evidence" (`stagedEvidenceMib`, `nextAdmission`) bounds the Run
Evidence a Worker holds at once while it waits to be fetched
([ADR-0183](decisions/0183-hold-a-runs-staged-evidence-to-its-limit.md)). It
counts every byte of every pending segment — head, plan phases, metrics and
end — and is never passed: a Run it cannot hold whole keeps its plan phases
without its metrics (the same `notKept`), then fewer plan phases, then no
segment, and its envelope names each plan phase not kept. It never turns a
submission away and never fails a Run. Lowering it does not evict evidence
already staged; later Runs keep only what fits beneath it. The constraint
`run-metrics-fit-staged-evidence` keeps the pool at least 16 MiB above the
budget (`runMetricsMib + 16 ≤ stagedEvidenceMib`, the catalog constraint's
`margin`), so an empty pool always holds one Run at its full budget beside
the 16 MiB its plan phases are held to: the widest budget, 512 MiB, needs a
528 MiB pool, and the smallest pool, 64 MiB, holds a budget of at most
48 MiB. Both have `queryJobs` scope. A Job's frozen policy (and so its Query
Run envelope) restates `runMetricsMib`; the staged pool is Worker admission
state.

A local document or portable export saved under the earlier rule, which only
kept the budget within the pool, may store a budget less than 16 MiB below
the pool. It reads as before, never as damaged, and keeps both stored values
through every commit until one of them is changed. New Query Jobs freeze the
pool less 16 MiB as their budget, so the chosen pool is never passed; the
view states that budget (`workerJobs.runMetricsMibInEffect`, otherwise null)
and Settings shows it on the budget's row with the two ways out. Committing
either value, a restored default included, is new input: one that does not
meet the constraint is refused, never lowered.

### Shared Query resources

Both new values use [ADR-0169](decisions/0169-share-query-resource-reservations-by-worker-cohort.md)'s
cohort barrier for every actual change, including increases and null transitions.
The applied document revision means target was acknowledged, not that the two
resource values are effective yet. ACK confirms target promptly; effective
limits continue for every old queued,
credential-wait, running and canceling Query until cleanup/finalization finish.
New Queries are rejected during drain; other classes and old result claims
continue. Pure terminal results do not hold the barrier. Latest target activates
atomically at zero accounts/registrations/reservations/units; withdrawing target
to effective values removes the barrier. Unrelated settings do not trigger it.
An increase may wait behind a long Query because no timeout remains the default.

Settings opening and explicit Refresh request a current policy-ACK reading for
each exact producer/epoch/revision. Target/effective revisions and limits,
draining count, units used, memory reserved/peak and overcommit are displayed.
A Worker that cannot supply a current reading shows unknown, never an invented
zero. This is a reading at the stated ACK, not continuous monitoring or a Job
polling API. The Host rejects old ACKs by producer/connection/revision and
same-revision reading sequence. New/stopped/restarted Workers are separate.
The SettingsWindow routes its initial read, change events, mutation replies,
stale recovery and Refresh through one view source. Document revisions never
decrease; resource reading sequences are compared only for the exact Worker
group, entry and epoch. Each producer advances independently. An unavailable
reading remains unknown, including after a late older ACK. Opaque epochs have
no order: a conflicting event shows unknown until a later explicit read, while
an older in-flight request cannot replace a newer observed binding. Closing the
SettingsWindow retires that source's pending replies and listener.
Each Run freezes only its accepted cohort, revision, limits and actual weight;
changing Settings or Refresh never rewrites that Run.

Both resource settings have `queryJobs` scope and `nextAdmission` effect. Query
exclusion hides their controls and resource Refresh in inspection-only and
Generate-only builds. All 24 persisted settings and policy values remain valid;
scope describes applicable operations, rather than a second effect-timing flag.

A Query weight above target is rejected rather than clamped or queued forever.
Execution units only account validated executorThreads; k=1 uses the caller,
k>1 also has async workers, nested blocking has a separate maximum of 512, and
preparation/finalization are additional. Memory reservations compose the existing
per-Query limit with shared capacity: fallible growth obeys both, spill can retry,
and infallible growth may overcommit. Overcommit gates new Queries/starts until
shrink wakes the queue. Ordinary exhaustion affects only the requesting Query;
accounting faults fail its Worker epoch rather than falsely returning capacity.
Session retention, metadata arrays, decoder buffers, results, allocator overhead
and RSS are outside this account. Neither setting is a complete process budget.

The result pool remains separate. For homogeneous Jobs with no other occupancy,
`floor(resultPoolBytes / frozenResultReservationBytes)` is only a byte-dimension
upper bound. Actual eligibility also depends on unclaimed result count, existing
usage, operation class/permits, mixed Job sizes and the other admission limits;
64 MiB / 8 MiB does not promise eight concurrent Queries.

Missing resource keys in older local/portable documents resolve to null without
writing a migration; committing null removes their override. Those resource keys
did not change the then-current local V5/portable V4 envelope. Current V8/V7
protocol wrapping preserves their values. The Worker Job catalog and build identity change;
new/old Worker declarations do not interoperate merely because keys default.

## Whole-plugin default

`pluginDefaults` is one object keyed by format identity; each key selects one
whole plugin for that format, not one provider per capability. The Host names
no format: the formats and their candidates are the plugins the Worker described
at startup (`--describe` states each plugin's format and its declaration's
`open.order`), refused ones included, so a default never moves because a plugin
failed admission. A format's effective default is its stored choice when that
names a described plugin of the format, otherwise the format's registered
default, its described plugin with the lowest `open.order` (identity breaks a
tie). A stored choice this build does not describe stays in the document for a
later build and shows as modified, with the registered default in effect.

Native validation checks a newly selected value against the plugins described
for that format. The choice is resolved once before picker/startup work for a
new independent Open or Generate. Choosing a format's registered default, or
restoring it, unsets its key, following the ordinary default rule; the Settings
view carries one projection per described format (value, modified, default), and
a second application process reads every described format's effective default
through `read_local_plugin_default`. A schema-V5 document written before the key
was generalized stored only `pluginDefaults.parquet`; it decodes unchanged, and
the object now also admits other format keys (a document that names one is
refused by an older build as unknown fields).

Sessions, accepted Jobs, Reopen, Open Latest and immutable Runs retain their
producer. A default change does not rebind them. Settings shows one "Default
plugin for {format}" row per built format that the Worker described, offering
that format's compiled plugins, and its capability matrix shows Open, Metadata
Preview, Data Preview, Query and Generate for each; absent capability controls
stay explained.

## Local V8 document and storage

`prisena-core::application_settings::NativeSettings` owns the strict JSON document
in the application-config directory. Its envelope is `prisena.application-settings`
with `schemaVersion: 8`, monotonic `documentRevision`, `connections`,
`mountedRoots`, `connectionDeletionTombstones`, `credentialCleanupTombstones`
and optional `appearance`, `queryEngine`, `openBudget`, `evidence`, `workerJobs`
and `pluginDefaults` sections. Objects reject unknown fields, except
`pluginDefaults`, a map keyed by format identity. Connection/Mount
field grammars and tombstone referential constraints are specified in
[S3 remote reading](S3_REMOTE_READING.md#durable-connection-and-mount-records)
and [HDFS Connections](HDFS_CONNECTIONS.md#configuration-and-durable-identity)
and [SFTP Connections](SFTP_CONNECTIONS.md#configuration-and-durable-identity)
and [FTPS Connections](FTPS_CONNECTIONS.md#configuration-and-durable-identity).
The common Connection IDs/Revisions/Binding and Mount IDs stay outside the
protocol-specific `access`/`root` config. A Mount must use its Connection's protocol.
An SFTP Connection's optional `hostKeyTrust` must name its own endpoint; it
changes only through the native confirmation's OCC mutation (Connection
Revision, current epoch and endpoint unchanged, epoch + 1), and an access edit
to another host or port drops it. An SFTP Connection's name, shown in native
sheets, has no control, format or line/paragraph separator character, and its
user name is 1–128 ASCII letters, digits, `.`, `_`, `-`, `@` and `\`, not
starting with `-`; a local document breaking either is damaged and a portable
one invalid. An FTPS Connection's optional `certificateTrust` follows the same
rules (its own endpoint, native OCC confirmation with epoch + 1, dropped by an
access edit to another host or port; a TLS mode change keeps it), its facts are
bounded and hold no unsafe display character, and its name and user obey the
SFTP rules; the user names `anonymous` and `ftp` are refused.

The document has an 8 MiB serialized bound, at most 256 Connections, 32 Mounts per
Connection, 1024 total Mounts and 256 combined tombstones. Native storage owns:

- `application-settings.json` and `application-settings.backup.json` as committed
  mirrors, not historical snapshots, plus one process-lifetime
  `application-settings.lock`;
- owner-only filesystem permissions and descriptor-relative fixed-child access,
  rejection of symlinks/non-regular mirrors and the pre-parse size bound;
- optimistic concurrency, full candidate validation and serialized
  backup-then-primary atomic commit with same-directory temporary files;
- explicit first-run, second-process-lock, unsupported-version, damaged,
  recovery-required and commit-indeterminate states.

Two absent mirrors mean first run. A readable supported older schema is migrated
in memory; V8 is written at the next durable mutation, not automatically on read.
Recovery preserves the selected revision, verifies that the primary identity has
not changed, quarantines an unreadable primary and restores the verified backup.
An indeterminate post-commit failure freezes later writes and remote authority
until reload/reconciliation. No error silently resets configuration.

Write-default-unsets removes a key when its committed value equals the default;
an empty preference section is removed. Per-setting reset unsets one key;
per-domain reset is one typed mutation. Explicit whole-document reset uses
ConnectionAuthority's replacement/revocation/tombstone workflow, not deletion of
files or uncoordinated credential destruction.

## Migration and portable V7 exchange

| Read schema | Current migration behavior |
| --- | --- |
| Local V1 | Validate its strict registry-only shape, add preference sections through V2 and Worker Job fields through V3, retain the existing legacy-credential retirement and wrap S3 records into V8. |
| Local V2/V3 | Preserve non-secret configuration and preferences; convert retired credential sources through the vault migration. |
| Local V4 | Preserve vault/anonymous records, IDs, Bindings, preferences and cleanup obligations while wrapping S3 access/roots into V8. The explicit legacy debug-V4 shape retains its legacy-credential path and plugin default. |
| Local V5 | Wrap the strict flat S3 records into V8; preserve every ID, existing Binding, preference section and tombstone. Do not rerun credential retirement. |
| Local V6 | Lossless: V6 is V8's shape without SFTP or FTPS variants or trust records. A V6 mirror carrying any was written by no released build and is preserved as damaged, never read. |
| Local V7 | Lossless: V7 is V8's shape without FTPS variants or certificate trust records (SFTP and host-key trust are kept). A V7 mirror carrying either was written by no released build and is preserved as damaged, never read. |
| Local V8 | Read the current strict protocol-qualified shape. |
| Future/invalid local schema | Preserve bytes and report unsupported/damaged state. Never reinterpret as an older document. |
| Portable V1–V3 | Validate, retain the existing preference migration, and wrap S3 access/roots into portable V7. |
| Portable V4 | Structurally wrap flat S3 access/roots into V7, preserving desired configuration and preferences. |
| Portable V5 | Lossless: V5 is V7's shape without SFTP or FTPS; a V5 document carrying either is invalid. |
| Portable V6 | Lossless: V6 is V7's shape without FTPS; a V6 document carrying FTPS is invalid. |
| Portable V7 | Read current credential-free desired configuration; validate each Mount's protocol against its Connection. |

The pre-vault legacy Keychain/environment/profile Connections retain their non-secret settings
but receive new missing vault Bindings and require credential re-entry. Anonymous
remains anonymous. Old references and bounds are validated before retiring their
old cleanup/deletion obligations. Migration never reads, transfers or deletes
actual Keychain items or external AWS files. This is deliberately not a
byte-for-byte credential-record migration. [Credential Vault](CREDENTIAL_VAULT.md)
owns the replacement backend and its independent protection/recovery behavior.
The structural V5-to-V6, V6-to-V7 and V7-to-V8 migrations leave valid local vault Bindings intact.

Portable export uses `prisena.portable-connection-settings`, `schemaVersion: 7`.
It includes non-secret desired Connection/Mount configuration and preference
sections, but excludes local IDs/Revisions, credential sources/Bindings,
tombstones, SFTP host-key and FTPS certificate trust records and every
secret/runtime identity; a portable document has no trust field, so another
Mac confirms each SFTP host key and FTPS certificate again (recommended
default). Import is an atomic desired-state
replacement with expected document revision. It mints fresh Connection, Revision,
Binding and Mount IDs, gives imported Connections missing vault-static Bindings,
and requires explicit credential binding before remote use. Removed Connections
follow revocation and deferred vault cleanup. Import does not merge by display
name, contact remote services or overwrite a vault database.

Non-secret settings remain JSON; the separate credential vault is SQLCipher.
No localStorage, Tauri store plugin, append journal or generic settings-store
abstraction is added. The old prohibition on application-encrypted credentials
was explicitly superseded by ADR-0152, not applied to the new vault.

## Native commands and engine application

The Application Registry owns the document. The current shell entry points are
`read_application_settings` and `apply_application_settings_mutation`.
Read returns effective values, registered defaults, modified state, document
revision and Worker support/application status. Mutation accepts a closed typed
preference intent and expected document revision, validates before commit and
returns the durable view. Stale edits are rejected for refetch/reconciliation;
there is no arbitrary key/value passthrough or silent merge.

After a durable commit the Registry broadcasts the safe snapshot/revision to all
Windows. Each consumer follows the effect timing above; a newly created Window
reads the same current snapshot. Appearance also updates AppKit: Light/Dark set
an explicit override and System clears it, including for Editor Windows.

The five public Query Engine settings bind to the declared DataFusion schema.
The Host validates and carries the exact snapshot with the common Job revision;
only the selected Worker's `query_engine.rs` maps it into `SessionConfig` and
`RuntimeEnvBuilder` before Query registration/execution. It applies memory-pool
and spill policy, target partitions, batch size and Parquet filter/reorder
settings where applicable. Each successful Run reports its frozen settings and
engine provenance. Values never transfer to another engine by matching names.

Fixed engine policy keeps read-only SQL admission, `information_schema` enabled,
recursive CTEs disabled, and correctness-sensitive parser/coercion options fixed.
Implemented cancellation did not itself authorize enabling recursive CTEs. A
DataFusion upgrade updates its adapter while preserving public stored keys;
retiring a setting requires an explicit schema migration. No editable SQL dialect
or generic remote-engine configuration surface exists.

### Full engine-option inventory boundary

The full inventory is read-only information, distinct from the five working
editable settings. Its intended dispositions remain `editable`,
`unreachableUnderGuard`, `notConsulted`, `correctnessHazard` and `fixedPolicy`.
Descriptions/values must come from the owning engine, not translated/generated
copy or inferred defaults. Correctness hazards remain non-editable.

The current native Settings bridge returns an explicit unavailable error for
that full inventory, which the existing UI presents as unavailable. Worker Query output already records `observedEngineOptions` for its exact Run;
that does not constitute a current Settings inventory or a provider-neutral
classification. A future bridge must distinguish verified declaration,
last observation and current applied Job evidence, as ADR-0143 requires. Do not
start a Query just to populate Settings or present unavailable data as an engine
report of zero options. The Browser Mock's representative inventory is only
presentation data.

## Settings surface

Settings is a floating card over the Workbench, opened from Command Center,
⌘, the native menu or the Appearance menu. It starts at 80% of each viewport
axis, bounded by 1400×900 and 400×300, with an explicit maximize/restore action
and a 16px maximized gutter. Close, Esc or background click dismisses it; header
double-click toggles maximize. Like Code-OSS's modal editor (ADR-0174), every
edge and corner resizes it down to 400×300 and up to the area below the title
bar, its header moves it within that area and settles it back into the centre
within 20px of it, and a double-clicked edge restores the default; the size and
place last until the process exits. It is still a card, not a native Window.

One search/Modified-filter header sits above a category TOC and flat grouped
list. The TOC drops below 700px. Rows show a title, description, effect timing,
typed control, required applicability note, modified indicator, reset/copy
actions and validation messages. The existing list is not virtualized.
Plugin defaults include the capability matrix; Query/writer build selection
controls only relevant presentation, not document migration.

Controls auto-commit: discrete choices on change; typed fields after 1000 ms of
inactivity. Enter/blur flush sooner and closing flushes a pending edit rather
than discarding it. Failed commits stay visible. A modified setting shows its
registered default in the control's own wording with Restore; defaults are not
stored as redundant values. Advanced capacity settings retain their explicit
guarded disclosure, including hidden search-match counts. The Connections link
opens the existing Connection-scoped interface.

The Browser Mock follows the same typed read/mutate/broadcast shape, validation,
write-default-unsets and monotonic revision in memory. Reload resets it; its
single-window broadcast is not native persistence or cross-Window evidence.

## Validation, acceptance and rollback

Required automated coverage includes strict current/legacy/future documents,
real V1 migration, legacy credential retirement, V4/V5/V6/V7→V8 preservation, portable
V1–V7 exchange, SFTP and FTPS field bounds and trust-record OCC, protocol/root coherence, default/reset rules, OCC conflicts, mirror failure/recovery,
Connection/Mount/tombstone limits, every Worker setting boundary and cross-field
constraint, a saved Run Evidence pair the current constraint refuses,
per-producer acknowledgements and drain-down, frozen Job/call/Run
settings, whole-plugin selection and unchanged existing producer bindings.
Frontend coverage includes typed controls, modified/search/filter behavior,
guard disclosure, capability absence, unavailable inventory and multi-Window
safe projection. No credential values may enter these DTOs.

The [SDK native acceptance report](research/parquet-plugin-sdk-acceptance-20260926.md)
records the current plugin default/capability matrix, frozen producers and
representative appearance interactions on its exact receipts. It is not a new
exhaustive native test of every Worker Job control or full theme/alignment matrix.
The [archived baseline](research/application-settings-pre-contract-consolidation-20260926.md)
retains the separate 2026-08-25 settings-window pass. Vault acceptance is recorded
in its own guide; none of these establishes remote-release acceptance.

Rollback requires a compatible source/artifact and explicit schema handling.
Preserve newer/uncertain mirrors and vault data; never ignore a section, downgrade
a document, restore retired credential resolution or replace persisted settings
with per-session state as a compatibility shortcut. Runtime plugins, saved
Workspaces/Runs, cloud sync, scoped overrides, arbitrary engine keys and language
or accent customization remain outside this contract.
