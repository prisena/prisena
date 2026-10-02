# Security policy migration history, archived 2026-09-26

These excerpts preserve the former SECURITY.md migration narrative. They are
historical text, including superseded Keychain, one-Worker and all-format-default
statements; they are not current controls or instructions. Current policy is
[SECURITY.md](../../SECURITY.md). Credential storage is governed by
[ADR-0152](../decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
and [the vault contract](../CREDENTIAL_VAULT.md). Complete Parquet plugin ownership
is governed by [ADR-0151](../decisions-archive/0151-select-complete-format-plugins-with-isolated-processes.md)
and the [native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md).

This archive does not change a security decision, close a release gate or
reclassify historical test evidence. Local vault and plugin acceptance remain
separate from signed/notarized distribution and remote-release acceptance.

## Former Worker cutover narrative


[ADR-0140](../decisions/0140-delegate-session-source-authority-to-format-workers.md)
defines the implemented source interface for trusted first-party Workers receiving
explicit local paths or resolved remote scope and job-bound credentials. The
host keeps Connection/vault authority and resolves each job through the
Session's original binding; the Worker enforces read-only scope, expiry,
revocation and format-native object/Revision checks.

The host immediately rejects new reading jobs and their late results after revocation and
requires the Worker to confirm its read fence. Missing confirmation fails that
Worker's epoch, including its other Sessions. Retained zero-I/O structure stays
accessible in an acknowledging Worker. An ordinary Session/Window close
instead removes host authority immediately and requests background release,
without waiting for drain or killing a shared Worker solely for slow release.

This contract cannot retract copied credentials, path knowledge or requests
already sent to a service. Secret transport is bounded and private to the
native host/Worker channel; it remains forbidden in WebView messages,
settings, logs and diagnostics. Zeroization is best effort, not proof that
library copies are erased. Worker verification and process supervision do not
provide an OS sandbox or cloud-side credential revocation.

The common contract, host and Worker runtime enforce this delegation seam,
including post-capacity credential delivery and correlated Revision-revocation
acknowledgement. The Application Worker Cutover
([#322](https://github.com/prisena/prisena/issues/322), 2026-09-20) wired the
production format adapters and Worker-owned Session publication into the
application: the host keeps only engine-free S3 discovery
(`crates/prisena-core/src/remote_discovery.rs`) with its own SigV4 signer,
object bodies are read only by the Default Format Worker under a delegated
`SessionSourceAuthority`, and remote Worker Sessions publish no in-process host
read ledger. No remote or release acceptance follows from the cutover itself.
The [native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md) is the
implementation reference; later sections preserve current controls and risks.

[ADR-0141](../decisions/0141-own-inspection-sessions-in-format-workers.md)
also moves native Session identity/publication and supported resource-limit
enforcement into the Worker. The host still validates Window ownership,
Worker epochs and bounded payloads, but does not independently audit Worker
retention or enforce a cross-Worker structure-account ledger. Reported use is
not RSS or verified total memory. Delivered bounded Run evidence may remain
after epoch loss; it cannot authorize new reads or recover Worker state. The
cut-over host follows these rules; resource-admission descriptions below that
name the retired static kernel are historical evidence only.

[ADR-0142](../decisions/0142-run-worker-operations-as-asynchronous-jobs.md)
accepts separate private gRPC control/bulk connections with explicit Protobuf
validation and bounded private JSON. A method deadline never implies Job
cancellation; explicit cancel/revoke acknowledgement or enforced drain failure
fences the Worker epoch. Settings may adjust the declared Job/result limits,
while fixed wire/parser bounds and read-only SQL remain mandatory. Secrets are
absent from policy snapshots and result reports. Duplicate submission,
receipt/expiry and owner-loss rules must prevent repeated execution and orphan
Session retention. The cut-over application dispatches every format
operation through this Job protocol; release acceptance of these enforcement
rules is not claimed.

[ADR-0143](../decisions/0143-route-query-by-target-kind-and-capability.md)
keeps read-only SQL admission and exact source/Revision enforcement in the
executing Worker. The host authorizes a Session-bound Query route and checks
common ownership/schema/bounds without an engine parser. A second Query
provider cannot inherit another Worker's Session or receive source authority
through fallback. Reserved future compute-channel credentials are distinct from
storage credentials; source names and local picker grants do not authorize
uploads or prove cluster access. Killing a wrapper does not prove remote work
stopped. The external compute-channel design remains reserved; the implemented
S3-compatible storage reading is a separate read-only path and is not
release-accepted.

[ADR-0144](../decisions-archive/0144-build-one-default-format-worker-with-the-application.md)
requires the packaged application to contain one exact platform-matched Worker
Package. A phase-complete build receipt binds current
closed source to the assembled host/frontend/Worker/resource tree but does not
replace runtime artifact/Hello checks, code signing, notarization or Gatekeeper.
`format-host:check` must reject engine, format, Worker-runtime and helper
dependencies through normal and build edges for both supported macOS target
graphs. The cutover removed static fallback and mixed-provider paths, and
`bun run prisena:build` is the only application build; signing, notarization
and release acceptance remain unclaimed. ADR-0148 selects public formats,
Query and Rust Generate capabilities at build time; the Host accepts no
runtime plugin directory or fallback implementation.

[ADR-0145](../decisions/0145-derive-frontend-capability-availability-from-live-worker-state.md)
exposes only bounded trusted Worker entry/function/profile identities, safe
diagnostic codes and opaque retry references through the Format Capability
Directory. It never sends paths, raw native failures, credentials, endpoints,
process IDs or build state. Renderer Callability and Retry controls are
presentation: native code rechecks Entry State Revision, Worker epoch, catalog,
owner and source on every action. Invalid/stale directory state disables calls
without erasing last-delivered evidence or falling back to compiled Functions.
The cut-over frontend routes every native read through this directory; native
and visual acceptance evidence is distinguished in
[#323](https://github.com/prisena/prisena/issues/323) from the still-unpassed
current native WKWebView matrix.

[ADR-0146](../decisions/0146-own-generation-publication-and-helpers-in-the-worker.md)
delegates one canonical local parent identity and create-only child name to the
trusted Worker. It is cooperative path scope, not descriptor confinement; no
Session, remote credential or existing-table write authority accompanies it.
Host result receipt never authorizes publication/deletion, and
ambiguous Worker loss never triggers automatic cleanup or overwrite. The
cut-over Worker owns the six retained Rust writer implementations under
ADR-0147, of which a build may select a subset under ADR-0148;
release acceptance of these controls is not claimed.


## Former trust-model summary


The application is intended for one trusted local macOS user. A native
Window owns zero or one user-authorized local-directory or S3 Mount discovery
Root and several revision-bound Inspection Sessions. The native Window
directory derives ownership from the trusted WebviewWindow label and isolates
Root, opaque handle and Open-attempt state between Windows. The Host owns
Window/Connection/vault authority, engine-free discovery and bounded
presentation records; one first-party Rust Worker owns selected format
Sessions, source-body reads and Jobs. The default build selects eight
Inspection formats, public Query and six Rust Generate writers; a strict
build configuration may omit public formats or capabilities. The implemented
S3-compatible data plane is not release-accepted. The application has no
multi-user isolation, inbound server, telemetry or update channel.


## Former remote settings and credential implementation summary

A Tauri-composed `prisena-core::application_settings` owner opens an owner-only
application-config directory descriptor, accesses fixed children relative to
that descriptor, creates an owner-only lifetime lock, rejects lock/mirror
symlinks and non-regular mirrors, enforces the 8 MiB bound before parsing,
exposes second-process contention, and strictly classifies typed V1 mirrors as
ready, recovery-required, unsupported-version, or damaged. It retains validated
non-secret Connection, Mount, and tombstone records in the native snapshot;
checks exact discriminators, field grammars, identities, cross-record
references, and the 256/32/1,024/256 limits; and runs no cleanup or remote
operation. One internal cleanup-reconciliation transition now uses exact
document-revision concurrency and an atomic backup-then-primary mirror commit;
an indeterminate post-commit failure freezes that settings owner. Explicit
backup recovery preserves the same revision, verifies the classified primary
identity, and quarantines its unreadable bytes before replacement. Typed
Connection/Mount/cleanup mutations are validated as whole candidate documents
before the same commit boundary. `ConnectionAuthority` owns native identities,
revision gates, safe projections, and non-serializable leases. The macOS shell
composes an owner-Window secure AppKit Sheet and exact device-local Keychain
stage/read/update/delete operations. The Host's `remote_discovery` performs
engine-free, read-only S3 candidate discovery; the Worker alone reads object
bodies through delegated source authority, freezes format-native positive and
negative observations, retains structure arenas and serves guarded live reads
and private provider readers. Its remote adapters use revision-guarded
HEAD/range requests and validated revision-keyed cache blocks. Paimon's
injected Operator admits no write/delete/rename/create-dir or unknown
post-Open object operation.
The deterministic unit and loopback suites cover its current adversary
contract. Remote Open Latest
reacquires a fresh Generation only through the retained Session's exact
still-live Connection Revision and Mount binding. The Connections Activity,
bounded Bucket Discovery/manual Mount, remote Root, safe summaries, and typed
remote Session failures are composed through Tauri. The broader remote Paimon
fixture/adversarial matrix, signed native, and signed/notarized delivery gates
are not complete.

The Host mediates Connection and Keychain authority, resolves fresh credentials
for each reading Job and delegates only its accepted scope. The Worker holds
those job-bound credentials and performs the object-body network reads.

## Former local and remote acceptance summaries


Native pickers, canonicalization, bounded Workspace discovery, read-only SQL
when Query is compiled, evidence limits, revision/object guards, opaque
reference routing, Open Latest, Root removal and Session release are
implemented across Host and Worker. Their automated and Browser Mock checks
cover distinct scopes. The 2026-08-04 picker/GUI manual acceptance predates
the Worker Cutover and does not accept the current native
picker/Open/Query/Generate/cancel/close/retry/quit workflow.


- Connection-based S3 remote file and contained Paimon/Iceberg/Delta/Hudi
  adapters, Object Revision guards, native multi-Window one-path ownership and
  Keychain credential handoff are implemented with deterministic coverage.
  The pinned Silo compatible subset passes, including remote Open/Query and
  restart paths; deterministic PK/DV/schema-evolution/ORC Query also passes.
  Signed native interaction, broader provider/adversarial coverage,
  signing/notarization and exact delivered-artifact acceptance still block a
  supported remote data-plane claim.

## Retired credential-backend distribution gate

The old gate below named Keychain. It is superseded by ADR-0152's vault-native
setup/unlock, protection changes/restart/recovery, multi-window status and
no-secret WebView/log checks. Signing, remote-unavailability and exact delivered
artifact gates remain independent current requirements.

- signed native macOS acceptance for owner-Window AppKit Sheet, Keychain lock/
  replacement/cleanup, several native Windows, revocation, remote unavailability,
  and WKWebView secret/network absence;
