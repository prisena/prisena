# Security Policy

> The default product admits native filesystem sources. The remote
> development selection keeps HDFS, S3, SFTP and FTPS network authority and the
> Credential Vault in the Host. Format Workers use the local confinement
> profile. The earlier protocol records below document the paused branch.


The current product is a macOS data engineering application supporting local
Parquet inspection, read-only SQL and Parquet test-data generation. Parquet is
the only product format; the development-only `csv` plugin reads local CSV/TSV
files through the generic Inspection Document path. The controls and known
risks below also cover remote-access development work; the narrow default
product does not close their release gates.
[ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)
records the 2026-09-26 removal of every other format and of the receipt/package
admission system; see `docs/SIMPLIFICATION_PLAN.md` for what P4–P8 still change.

The development ORC plugin is local and read-only. Its parser admits checked
source extents, codec output and protobuf dimensions before materialization;
it uses the dependency's public declarations, not its unbounded reader.
It rejects encrypted files and unsupported codecs, retains a complete bounded
capture or fails Open, and reads Stream Bytes only through the delivered
descriptor with Revision checks. [The plugin guide](docs/PLUGINS.md#what-a-plugin-is)
states the separate component allowances; they do not claim a process RSS
limit. Preview and Query use only the inventoried checked reader of
[ADR-0186](docs/decisions/0186-adopt-an-inventoried-checked-orc-reader.md), with
explicit stream/Stripe/dictionary/array/value bounds and first-error termination.
Query working admission precedes reader construction; producer registration
closes and all scheduled/running readers drain before the final Revision fence.
The legacy/async/predicate/index readers are outside application authority.
Row Index/Bloom inspection instead uses the leaf's own bounded metadata
codecs and shared protobuf preflight, including lossless signed/unsigned field
width checks. Its per-LiveRead 72 MiB reader component policy is separate from
Query memory admission and Session retention; it claims no RSS or aggregate
process cap. Page results remain within the Job's frozen payload limit.
Default-product promotion and native acceptance remain separately tracked by the
[reintroduction plan](docs/FORMAT_REINTRODUCTION_PLAN.md).

The development Avro plugin accepts local OCF only. Open bounds Header JSON,
schema expansion and all Block framing before retaining a complete capture;
it skips stored record payloads and labels totals as declared. Row reads use
only the inventoried synchronous reader of ADR-0187, with cumulative Block,
collection/value/work/batch ceilings, codec workspace limits and one-error
termination. Complete scans cannot silently truncate at a row/source ceiling.
The delivered descriptor and source authority are fenced before and after live
reads. Query reserves working components before construction and drains producers
before its final Revision check. Stored and codec-decoded byte coordinates stay
separate; no per-record offset or decoded evidence is fabricated. Async,
object-store, non-OCF and reader-schema-resolution paths remain outside the
selected contract. These are logical component budgets, not process RSS caps;
no Tauri permission, credential source or network reach is broadened.

## Native high-refresh compatibility (ADR-0176)

Development and release builds include an opt-in adapter to private WebKit
preferences for faster page updates. It detects the exact feature and selectors,
verifies readback and attempts rollback on failure; unavailable support never
blocks startup. It changes no Tauri permission, entitlement, display preference,
network reach or credential boundary. The default preserves WebKit's policy.

The private API can change between macOS releases and is incompatible with
Apple's App Store rule requiring public APIs. A release build passing local
acceptance does not establish App Store eligibility, signing, notarization or
distribution acceptance. The adapter must be replaced or excluded before
claiming public-API-only distribution. See
[ADR-0176](docs/decisions/0176-support-a-persisted-high-refresh-preference-on-macos.md)
and [Apple's rule 2.5.1](https://developer.apple.com/app-store/review/guidelines/#software-requirements).

## User-controlled credential vault (ADR-0152)

The opt-in macOS Host owns one SQLCipher 4.19.0 credential Vault shared across
Workbench Windows. Master-password protection is the default. An explicitly confirmed
fixed public default key is available: anyone obtaining that database can decrypt
it with the key published in the source. This is weak protection, despite the
ciphertext file format. No per-install key file or OS Keychain authorization is
required. The protection mode remains visible; cleanup of old weak copies must
finish before the interface reports full master-password protection.

Native AppKit sheets collect master passwords and confirmations for the
requesting Workbench Window. WebView commands and events carry management
intents and safe status. Later stages connect native service credential
input and protocol acquisition. Manual lock ends new Vault reads and Storage
Session admission. It closes idle connections and lets admitted Jobs retire
their connections. Already acquired copies retain their original lifetimes.
Forgotten-password reset
archives the old ciphertext for re-entry. Old backups retain their original
protection. Mode changes use a verified staged database and durable manifest
publication. File ownership, bounds, no-follow checks and the process lock are
implemented for macOS/Unix; do not infer Windows filesystem acceptance.

The current local settings schema admits only vault-static and anonymous
credential sources. Earlier non-secret Connections and Mounts are preserved,
saved credentials require re-entry, and missing vault Bindings are minted.
Existing Keychain items and external AWS files are neither read, imported nor
deleted; no legacy resolver or default credential chain remains.

The immutable root Cargo patch pins the public `prisena/rusqlite` native adapter
source. Preserve its local source-build, runtime engine/schema/integrity checks
and no-system-SQLite fallback policy; dependency-pin changes require the vault
and native integration gates. The vault protects stored credentials, not an
already-compromised native process. See [current behavior and validation](docs/CREDENTIAL_VAULT.md)
and [ADR-0152](docs/decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md).
Application distribution and signed-artifact acceptance remain separate.

## HDFS SIMPLE and Host network authority

The opt-in remote development selection connects the Host to the configured
NameNode. That NameNode supplies the DataNodes for the file's blocks. The
Host selects the advertised IP address or hostname, applies any endpoint
mapping and enforces the Connection's optional allowlist on the effective
endpoint before resolution. With no allowlist, the NameNode may direct the
Host to network endpoints reachable by the Host. Directory discovery
authorizes listing, and a separate native Open grants live reads of the
selected file.

The Hadoop XML picker reads only the two selected, bounded regular files.
The local parser refuses DTDs and XML includes and returns the supported
Connection draft fields. Check and browsing use the normal Host network
authority after a Connection is saved.
[Hadoop XML import](docs/HDFS_CONNECTIONS.md#import-hadoop-client-configuration)

Prisena follows the cluster's protection subject to the Connection's minimum.
For stock SIMPLE, the user name, RPC and block bytes travel in cleartext.
The checksum detects transfer corruption. Peers and traffic on an
unprotected network can be impersonated or modified. Connection Check reports
observed NameNode protection. The Session adds DataNode protection after the
Host successfully reads and verifies block bytes. Both surfaces mark observed
unencrypted links. Requiring integrity or privacy refuses plaintext.
[Connection controls](docs/HDFS_CONNECTIONS.md#check-and-browse-hdfs)

The Host owns sockets, protocol state, the admitted file observation and
block token material. One operation envelope bounds time, RPCs, physical
attempts and bytes across the Job. The Format Worker receives a file extent,
display facts and the per-Job Range Channel descriptor with the local
sandbox profile. It can ask for bounded offset/length reads of the admitted
file. Remote credentials, cluster access and network descriptors stay in
the Host. The Host compares fresh Job-start and final file observations
before publishing successful live results.
[Host read authority](docs/HDFS_REMOTE_READING.md#range-channel-and-file-revisions) ·
[ADR-0298](docs/decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md) ·
[ADR-0299](docs/decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)

The Kerberos stage restores Host-only Vault keytab input and Storage Session
ticket reuse. The opt-in DataNode leaf implements Hadoop's block-token
DIGEST-MD5 exchange and authenticated records. Authentication alone leaves
block requests and payloads in cleartext. Integrity uses truncated HMAC-MD5.
The admitted SASL privacy cipher is two-key 3DES-CBC alongside HMAC-MD5.
The approved `md-5 =0.11.0` and `des =0.9.0` crates.io sources are scoped to
these DataNode protocol operations. The client checks the server proof and
the Connection minimum before issuing a block request. The selected offer
sets the floor for replica retries as soon as the response is selected.
The HDFS client's owned RPC reply and decoded token buffers use zeroizing
storage. The DataNode request is sized before copying token bytes into its
zeroizing buffer.

For a cluster using the transfer-key mode, the opt-in client obtains the
scoped key from the original NameNode operation. The transfer-key expiry
bounds waits during connection and handshake, and the client checks it again
after socket readiness before writing a handshake message. The stock
DIGEST-MD5 record layer protects the two directional AES/CTR keys.
The AES/CTR payload stream supplies confidentiality. Its HDFS CRC is a
corruption check. The DataNode integrity minimum requires keyed payload
integrity, so it admits the HMAC-MD5 record modes. The DataNode privacy
minimum admits the 3DES and AES/CTR privacy modes.
The privileged-port rule follows the NameNode's advertised port for a
DataNode, including a configured mapping. Each connection uses its mapped,
allowed endpoint and a plaintext transfer must meet the Connection minimum.
The development app reports observed link categories and their cipher when
minimum protection refuses a file read. That diagnostic uses only the
bounded protection and cipher values.
[ADR-0297](docs/decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md) ·
[Protocol dependency approval](https://github.com/prisena/prisena/issues/1093#issuecomment-7073914761) ·
[Historical HDFS security policy](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/SECURITY.md#hdfs-keytab-input-and-planned-service-credential-boundary)

## Worker delegation and plugin boundaries

Every selected plugin compiles into one Worker binary, `prisena-default-worker`,
behind its own Cargo feature; the Host spawns one application-wide process per
plugin with `--plugin <id>` and Windows share that plugin's process. Scheduling,
resource limits and failure stay scoped to that plugin and its current epoch.
Frontend plugins share the Workbench WebView, so this composition is not
frontend isolation. The default selects only the `parquet` plugin; the
development `csv` plugin requires an explicit development configuration. See
the [plugin guide](docs/PLUGINS.md), in particular its
[native lifecycle](docs/PLUGINS.md#native-lifecycle).

Each Worker process confines itself with a Seatbelt profile before it reads
its first request
([ADR-0167](docs/decisions/0167-confine-each-worker-process-with-a-seatbelt-profile.md)),
and one that cannot exits instead of serving. The profile denies by default
beyond Apple's base `system.sb` rules.
- Files: a confined Worker reads delivered standalone descriptors and the
  subtrees of accepted table roots while holding their source-lifetime
  read-only extensions ([ADR-0189](docs/decisions/0189-grant-local-table-roots-read-only-worker-extensions.md)).
  Adapters traverse table members relative to the delivered root descriptor,
  without links. It writes only a private scratch directory, where Queries spill,
  and a Generate Job's output directory, under a
  per-Job sandbox extension the Host issues.
  The Host creates and owns scratch through Worker reap. After reaping the
  leader and proving its process group empty, it performs bounded,
  descriptor-relative no-follow cleanup, including after failed startup or a
  crashed Worker. Native final Exit joins shutdown before returning; it cannot
  rely on a preventable exit request or Rust owner Drop. See
  [ADR-0216](docs/decisions/0216-own-prepared-descriptors-and-worker-scratch.md).
- Network: the current Worker profile denies outbound network access. HDFS
  uses the Range Channel to the Host's Storage Access Layer.

A compromised decoder cannot read outside the descriptors and source subtrees
currently granted to that Worker, write outside its scratch/granted outputs,
or connect to the cluster directly. A table extension covers its
whole subtree at process scope, not only the format's captured member inventory.
Individual source and Session gates remain cooperative within that process.

At startup the Host runs the Worker binary with `--describe`, admits its
plugins only against the Host's own compiled `BUILD_ID` and protocol version,
and repeats that check in every process's startup Hello (`docs/BUILD.md`,
`docs/PLUGINS.md`). A build or protocol mismatch fences the
Worker with an actionable error instead of running mixed code. This build
identity detects a stale or mismatched binary; it is not tamper resistance,
code signing, or Gatekeeper acceptance, and it is unrelated to the receipt and
per-plugin package system that ADR-0155 removed. There is no declaration
fingerprint or per-plugin wire-profile digest; private payloads carry the
`schemaVersion` strings their own producer's decoder checks.

The Host owns Window and Connection authority and engine-free discovery.
It supplies opened descriptors to Workers for local sources and serves a
Range Channel for remote HDFS files.
[Local descriptor authority](docs/decisions/0165-deliver-local-sources-to-workers-as-opened-descriptors.md)

The Host opens the canonical path component by component without following a
link; the Worker reads only that descriptor, opens a table member below the
root's descriptor without links, and never uses a display path as source
authority. For a table root, the Host prepares its descriptor and read-only
token together, checking the path and descriptor device/inode before and after
token issue. Path-based platform token issuance is not an atomic filesystem
snapshot. Tokens remain private native capabilities and are redacted in Debug.
Source release drops the consumed extension and fences new reads/publication;
it cannot recall opened descriptors or copied bytes. Overlapping grants can
keep the same subtree readable to the process after one Session releases it.
The optional native Open file-lease policy is enabled by the DuckDB metadata
declaration; eight existing declarations omit it. Its scoped local ARM native
[verification](docs/research/duckdb-metadata-native-verification-20261027.md)
binds source `b99d1001`. The Host acquires a real shared OFD lease on a read-only,
nlink-one regular file, checks the frozen byte cap and finite no-follow exact
suffix observations, and revalidates before any right is sent. The original
admission deadline cannot be renewed. Its pinned parent FD remains Host-only;
the Worker receives the original source OFD and checks kind/access mode/cap.
The policy covers its selected parent/basename namespace and cooperating writers,
not object-global WAL absence or historical/out-of-namespace recovery. It is
neither an atomic filesystem snapshot nor a defense against uncooperative
in-place writes. Accepted
[ADR-0217](docs/decisions/0217-admit-declared-standalone-file-read-leases.md)
owns this source mechanism. The metadata workflow grants no DuckDB row authority.
[ADR-0218](docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts only the qualified local-development native C++ funding exception at
`cf2f1997b94702d893e80ba73150305c37620d65`. C++ heap/RSS/read volume and hard native-call deadlines remain
unmeasured; the buffer-manager setting is not a hard memory ceiling. Managed
Rust/Arrow/control/alias/error payments, actual Job zero, source/FD/final fences
and stop/drain/reap remain mandatory. The [verification record](docs/research/duckdb-local-readonly-development-verification-20261027.md)
separates old `b99d1001` metadata, `5f7b5c47` signed ARM rows and current integrated
automation; no Intel runtime, native macOS 26 execution or release/product
promotion is claimed. The exception applies to no other reader.
For HDFS, Storage Access reads the file's bytes under the original Connection
Revision and operation envelope. The Worker owns format parsing and its
retained Session. Accepted Jobs, Sessions, Reopen, Open Latest and immutable
Runs retain their producer when the default plugin changes.
[HDFS reading authority](docs/HDFS_REMOTE_READING.md#range-channel-and-file-revisions)

Deleting an HDFS Connection fences its range sources in the Host and revokes
all its Storage Sessions, including older revisions. The Host stops affected
range work, rejects later reads and withholds late success. Retained evidence
remains accessible in the Inspection Session. Closing a Session or Window
removes its authority and requests background release.

The historical S3 and SFTP/FTPS sections retain their earlier credential and
transfer contracts. [Historical S3 trust extension](#historical-s3-trust-extension) ·
[Historical SFTP/FTPS copies](#sftpftps-captured-copies-adr-0242)

Private inherited Unix streams carry separate gRPC control and bulk lanes
(64 KiB control messages, 256 KiB bulk chunks, at most 64 MiB / 4,096 chunks
per transferred object). A fourth inherited descriptor, a Unix datagram
socket, carries local source descriptors and the per-Job Range Channel
endpoint. Each descriptor has a random 128-bit ticket named by the associated
grant or range supply. The Worker discards any
other datagram and holds at most 64 unclaimed descriptors. The lanes have
exact build/catalog/epoch correlation, explicit
Protobuf validation and bounded private JSON. A method deadline does not
cancel a Job. A missing cancellation acknowledgement or a failed enforced
cancel drain fences that Worker's epoch. Each prepared Job is
submitted once, on its connection's ordered Job channel, and receipt/expiry
and owner-loss rules release unclaimed orphan Sessions. Fixed wire/parser bounds remain mandatory even when
Settings change the admitted Job/result policy. Policy snapshots and reports
contain no secrets.

Operation diagnostics follow an explicit producer whitelist
([ADR-0164](docs/decisions/0164-preserve-bounded-operation-diagnostics.md)).
Typed SQL-parser and schema leaves may name submitted SQL tokens or fields
of the selected source. The public planning categories in
[ADR-0295](docs/decisions/0295-admit-unclassified-local-development-diagnostics.md)
use first-party text from submitted table references, the Session's registered
tables or the read-only admission verdict. Context prose, backtraces and
arbitrary Plan, Execution, Internal, IO, object-store and External strings
are excluded. Diagnostic text meets the existing 2 KiB UTF-8 bound, remains
untranslated and is excluded from opt-in performance records. Invalid marked
projection envelopes or Job diagnostics fence the actual connection; legitimate
domain refusals do not. No structured SQL span is exposed.

[ADR-0294](docs/decisions/0294-own-local-worker-failure-diagnostics.md) selects
separate local failure evidence and a Host-owned Worker Log. The approved
producer, operation's authority and application configuration govern
Developer Detail. The plan records when those additions are implemented
and verified. The product Host removes Developer Detail even if a paired
development Worker offers it. Worker logs use validated first-party
metadata and the known Window's accepted Job or Session; the native
save action exports a single bounded attempt. Application supervision opens
the Worker's standard streams on `/dev/null`.

[ADR-0295](docs/decisions/0295-admit-unclassified-local-development-diagnostics.md)
governs Unclassified Detail in local development Query failures and panic
observations, and first-party Development Notes. Error and panic text can
contain source values, paths or SQL contributed by a file or dependency.
The Worker feature,
development selection, local-only admitted catalog and positively known
local or source-free operation must all authorize disclosure. The Host permits
production on the authenticated control lane after build identity admission.
It verifies each Job's grant before retaining detail from snapshots.
On the diagnostic pipe it checks the exact local Submit and its Job
acknowledgement, or the local Session and projection transfer, in the
attempt that received the frame. Text uses bounded escaping and truncation.
Window and attempt ownership and explicit user export govern disclosure.
Provider and credential
errors, product logs, automatic files and performance captures exclude this
content.

The standalone harness CLI implements explicit stderr inheritance. Raw stderr
can carry source data and can block on the caller's destination. The CLI
requires an existing writable, blocking fd 2 and preserves its flags. Raw
bytes go directly to the caller's destination. Application launch opens all
standard streams on `/dev/null`. The Host graph gate rejects the harness-only
feature on both macOS application targets.
[ADR-0295](docs/decisions/0295-admit-unclassified-local-development-diagnostics.md)

The Host checks native Window ownership, exact epochs and bounded results. It
does not independently audit Worker retention or enforce a cross-Worker
structure-account ledger. Reported retained use is not RSS or verified total
memory. Delivered immutable Runs can survive Worker loss but cannot authorize
new reads. Successful acknowledgement releases the Host's raw result copy;
only bounded receipt metadata remains for reconciliation. A Query's Run
Evidence segment never collects in the Host: each 1 MiB chunk is held to its
exact length and handed on, and the last only once the whole segment's length
and SHA-256 match what the Worker stated; the Worker stages segments under a
per-Run budget and a Worker-wide staged evidence limit
([ADR-0181](docs/decisions/0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md)).
Active/unclaimed
work and native Session authority still own resources, and zero Workbench
references do not establish zero native bytes or a constant-memory guarantee
for a long-lived Window.

Read-only SQL admission and exact source/Revision enforcement belong to the
executing Worker; DataFusion's `SQLOptions` rejects DDL, DML and non-query
statements. The Host validates the Session-bound Query route without an engine
parser. Query results travel to the WebView as a bounded, count-limited
projection today; phase P4 of `docs/SIMPLIFICATION_PLAN.md` is moving tabular
results (Query, Preview, other row pages) to Arrow IPC bytes behind one shared
grid, with the runtime still owning the read-only guard, execution bounds and
cancellation. External compute-channel credentials remain reserved and distinct
from storage credentials; source names and local picker grants authorize
neither uploads nor cluster access. Killing a wrapper cannot prove remote work
stopped. Implemented S3 storage reading remains a separate read-only path
without release acceptance.

`bun run format-host:check` rejects engine, format, Worker-runtime and helper
dependencies from the Host's own dependency graph through normal/build edges
on both macOS targets. These controls do not replace Developer ID signing,
entitlements, notarization or Gatekeeper acceptance.

The Format Capability Directory exposes only bounded trusted entry/Function/
profile identities, safe diagnostic codes and opaque Retry references. It
excludes paths, raw native failures, credentials, endpoints, PIDs and build
state. Renderer Callability/Retry are presentation: native code rechecks Entry
State Revision, epoch, catalog, owner and source on every action. Invalid/stale
directory state disables new calls without erasing delivered evidence or
falling back to compiled Functions.

Generate delegates one local parent and create-only child name to the trusted
Worker, the parent as the directory descriptor the Host holds
([ADR-0166](docs/decisions/0166-deliver-generation-output-parents-as-opened-descriptors.md)).
The Worker creates, validates, publishes and cleans up only relative to that
descriptor and its staging directory, never through a path or a link; writers
receive the staging directory, not a path. The confined Worker can write there
only under the sandbox extension the Host issued for that Job, so the grant is
enforced by the OS as well as by the Worker. It conveys no existing-table
write, Session or remote credential authority. Worker-local cancellation/publication, complete output validation
and validation of the result envelope against its budget precede no-replace
publication. Host receipt does not authorize publication or
deletion. Ambiguous Worker loss cannot trigger automatic adoption, retry,
overwrite or cleanup. The selected Rust writer (Parquet only in the default
build) runs in its owning Worker. Distribution acceptance remains separate.

## Workspace-owned Editor Windows

ADR-0119 permits only the owning application's exact URL with a fixed Editor
Window fragment to create a linked popup. The native shell denies other popup
destinations and navigation away, records the owner/child relationship, and
closes children when the Workspace owner closes. The exact opened child must
connect before the frontend moves any Tab. Its UI reads projections and calls
the opener's existing actions; native Session registries, source permissions,
Open budgets and query serialization remain owned by the original Workbench.
This same-origin UI relationship is not an isolation boundary or a sandbox.

ADR-0124 makes each presentation an independent top-level macOS window. The
owner/Editor relationship is recorded in the application directory, never as
an AppKit parent that couples native movement or Spaces. Native geometry,
focus/restore and Editor close commands still derive the Workspace owner from
the invoking Window and validate the requested native label against that
directory. They grant no new source authority and cannot manage another
Workspace's windows. Native focus/closed events are directed to that owner;
Open menu actions target only the focused window's owner, and Settings targets
only the focused presentation. A Query menu command is emitted (`emit_to`) to
the focused window's owner only, which hands it to that window's own Tab
actions; `update_query_menu` reports only which of the calling owner's Query
menu entries are greyed, refuses an Editor Window label, and carries no
source, Session or window authority (#658).

ADR-0120 gives each popup a fresh WebKit user-content controller before Wry
installs its scripts and message handler. WebKit's supplied opener configuration,
data store and immutable URL-scheme handlers remain shared; this does not claim
independent native IPC authority. Editor Window movement uses AppKit's system
title bar, so its capability now contains only `core:default`, with no dialog
or `allow-start-dragging` permission. Source operations still use the owner's
existing actions.

ADR-0122 makes that ownership rule enforced rather than merely intended. The
command extractor that derives a Workbench from the invoking native Window
refuses the fixed Editor Window label namespace instead of resolving it, so a
child cannot obtain a native Workbench, Root, Session registry or Open budget
of its own. Every Workbench-deriving command path takes that extractor, the
directory offers no Window-shaped lookup at all, and the remaining label lookup
is Workspace-owner-only by contract and assertion. Closing a child only removes
registry entries.

A native Open picker may be presented on an Editor Window, because the child's
Command Center runs action closures the owner holds and the sheet would
otherwise appear on a Window the reader is not looking at. The requested Window
is honoured only when the shell's own Editor Window registry maps it to exactly
the calling Window; any other label falls back to the owner rather than failing
the Open. Presentation is all that moves: the Workbench, Open budget, Open
Attempt registry and resulting Session stay with the caller, and the Editor
Window capability still carries no dialog permission, so a child cannot open a
picker itself. All of this is a consistency rule inside one trusted same-origin
relationship, not an isolation boundary.

## Offline generated-output authority — implemented baseline

ADR-0091 adds local creation only through the Generator Activity. The native
caller resolves its exact local Root or a separate native-picker directory
reference; the WebView cannot submit an arbitrary destination path. Output
names are constrained and only a new child directory may publish. A retained
directory handle and exclusive rename protect existing names; complete results
are addressed by Window-owned opaque references before normal fresh Open.

Cancellation and publication share a terminal claim. Close/quit fence delayed
admission and drain workers before exit. Cleanup traverses held directory
handles with no-follow child opens, refuses changed root identity, and reports
failure instead of walking a substituted pathname. Existing SQL, Session
providers, opened tables and remote Connections remain read-only.

The default build compiles only the Parquet writer; five other Rust writers
(Avro, CSV, Paimon, Iceberg, Delta) existed under earlier development
configurations and were removed with their formats under ADR-0155. The Worker
writes only beneath the delivered parent descriptor, so a path changed during
a generation cannot redirect its writes. The sandbox extension that permits
them names the selected path, so if that directory is moved during a
generation the confined Worker's writes fail and nothing is published.
Forced termination can leave unpublished staging. See [the generator contract](docs/DATA_GENERATOR.md) for
verification and limits.

ADR-0089's advanced controls are closed typed values, never a free-form writer
property map. Unknown keys/enums, invalid values and incompatible settings are
rejected before output creation. Conservative layout limits bound projected
Parquet Row Groups/pages and table-file counts.

## Supported versions

Prisena has no supported production release.

| Version | Status |
| --- | --- |
| `main` / `0.1.x` | Development build; best-effort fixes only |

This policy documents the current trust model and known limitations. It is not
a security guarantee.

## Trust model

The application is intended for one trusted local macOS user. A native
Window owns zero or one user-authorized discovery Root and several
revision-bound Inspection Sessions. Roots come from the filesystem picker
or a saved HDFS Mount in the opt-in development selection. The native
Window directory derives ownership from the trusted WebView window label
and isolates Root, opaque handle and Open-attempt state between Windows.
The Host owns Window and Connection authority, engine-free discovery and
bounded presentation records. Each selected plugin's Worker owns its
Sessions, parsing and Jobs. The Host supplies local descriptors and serves
the HDFS Range Channel for the selected remote file. The default build
selects local Parquet inspection, Query and test-data generation. The
application has no multi-user isolation, inbound server, telemetry or
update channel.

These trusted native modules can:

- accept local file selections only through native picker or Root authority,
  recognize Parquet from the compiled recognition rules, and enumerate bounded
  lazy pages through opaque references;
- focus the existing owner of a canonical Root, bind a blank Window or create
  a new owned Window without appending a second Root to one Window;
- accept a discovered candidate under its current Root authority and carry an
  exact source grant into Worker Open, even if Root discovery state later
  refreshes or closes; an already accepted request is not re-admitted through
  the Root's later generation;
- delegate the descriptor the Host opened for a local file or the per-Job
  Range Channel for an admitted HDFS file to the selected Worker. The Host
  fences remote results to the bound file witness, and the Worker validates
  format-native content before a Session is published;
- run read-only DataFusion SQL as a Worker Query Job; the default policy admits
  one active Query per Worker and at most one unfinished Query per Session,
  with configurable bounded scheduling;
- return bounded private evidence through gRPC to the Host and only decoded,
  bounded presentation projections to the local WebView.

The WebView receives display paths as local inspection context, but it cannot
submit an arbitrary filesystem path to a native read command or select another
Window's Workbench. Enumeration and activation accept only opaque Root, Entry,
Cursor, and Session references retained by the invoking Window's native owner.
The WebView receives tabular results only as framed Arrow IPC bytes bounded by
the Job's frozen row and payload limits, never a complete unbounded dataset. The Tauri
capability is scoped to the exact `main` label and native-minted
`prisena-window-*` labels; its declared permissions are `core:default` and
`core:window:allow-start-dragging` for the fused title bar. Native picker commands
validate their own Window/source authority; the renderer has no generic dialog
permission. The separate `prisena-editor-*` capability contains only
`core:default`. Neither capability uses an unrestricted `*` Window pattern.

## S3 Host range access

The remote development selection uses native Settings to bind an explicit
Parquet Open to a saved Connection Revision, Credential Binding, trust epoch
and literal object key. Explorer receives bounded listing metadata. A
reading operation borrows its credential from the native Vault and holds
the original opened Revision. Binding revocation or Connection deletion
fences affected Jobs and their late results.

The Host uses HTTPS with system trust by default. Cleartext HTTP requires
explicit selection and stays labeled in Explorer. The HTTP client refuses
redirects. The Host observes length, Last-Modified, a strong ETag and any
version ID, then conditions each GET with the retained ETag and version
selector. Response ranges, lengths and validators must agree before bytes
are delivered. The Host observes the witness again before publishing success.

The confined Format Worker receives a Job-scoped Range Channel and bounded
source facts. Its sandbox uses the same profile without network rules.
[Storage Access Layer](docs/ARCHITECTURE.md#storage-access-layer) ·
[Range Channel](docs/PLUGIN_NATIVE_LIFECYCLE.md#remote-range-sources)

## Historical S3 trust extension

In the paused remote branch, ADR-0053 through ADR-0056 and
[`docs/S3_REMOTE_READING.md`](docs/S3_REMOTE_READING.md) define the security
contract for the Connection-based S3-compatible slice. Settings, credential,
Window ownership, guarded transport, remote Root and a complete remote Parquet
Session are implemented. Deterministic unit-level coverage exists; the digest-pinned
Silo integration lane that drove real Workers against a real S3-compatible
service was removed on 2026-09-26 and must be re-established before a remote
release claim. Broader provider/adversarial, native and release gates are not
complete. The supported application claim remains local-only until those gates
pass.

A Tauri-composed `prisena-core::application_settings` owner opens an owner-only
application-config directory descriptor, accesses fixed children relative to
that descriptor, creates an owner-only lifetime lock, rejects lock/mirror
symlinks and non-regular mirrors, enforces an 8 MiB bound before parsing,
exposes second-process contention, and strictly classifies the current settings
mirror as ready, recovery-required, unsupported-version, or damaged. It retains
validated non-secret Connection, Mount, and tombstone records in the native
snapshot; checks exact discriminators, field grammars, identities, cross-record
references, and declared limits; and runs no cleanup or remote operation merely
by parsing the document. Settings mutations use exact document-revision
concurrency and an atomic backup-then-primary mirror commit; an indeterminate
post-commit failure freezes that settings owner. `ConnectionAuthority` owns
native identities, revision gates, safe projections, and non-serializable
leases. The macOS shell composes owner-Window secure AppKit sheets and the
process-wide vault adapter. The Host's `remote_discovery` performs engine-free,
read-only S3 candidate discovery; the Worker alone reads object bodies through
delegated source authority, freezes format-native positive and negative
observations, retains structure arenas and serves guarded live reads. Its
remote adapters use revision-guarded HEAD/range requests and validated
revision-keyed cache blocks. Remote Open Latest reacquires a fresh Generation
only through the retained Session's exact still-live Connection Revision and
Mount binding. The Connections Activity, bounded Bucket Discovery/manual Mount,
remote Root, safe summaries, and typed remote Session failures are composed
through Tauri.

The Host mediates Connection and vault authority, resolves fresh credentials
for each reading Job and delegates only its accepted scope. The Worker holds
those job-bound credentials and performs the object-body network reads:

- The WebView receives only sanitized Connection/Mount/status/evidence
  projections. It cannot receive or submit a Credential Secret, provider,
  signed request, raw object URL/key, service continuation token, Version ID,
  ETag, native capability, byte offset, or range.
- Static credentials enter through owner-Window AppKit secure sheets and are
  stored in the selected master-password or explicitly warned public-default-key
  vault. Settings retain only opaque Binding IDs and non-secret configuration.
  Current sources are vault-static or anonymous. No environment/profile/Keychain
  fallback or default credential chain is admitted.
- A vault lock prevents subsequent acquisition but leaves already issued
  credential copies usable by their accepted operations. It does not assert
  erasure from arbitrary memory, swap, crash dumps or remote service requests.
- Host discovery and Root operations require an opaque Access Lease bound to
  one exact Connection Revision, independently resolved Credential Generation,
  target scope, transport policy and revocation gate. Worker reading Jobs
  receive a delegated source authority and fresh job-bound credentials through
  that retained binding. Connection edit never rebinds an existing Session;
  Prior-Revision revocation and deletion reject new work and late results
  without erasing retained evidence.
- HTTPS with system trust is the default. Cleartext HTTP is permitted only when
  explicitly selected by that Connection Revision and remains continuously
  warned. The choice does not permit invalid certificates, HTTPS-to-HTTP
  redirect downgrade, or cross-origin signed redirect replay.
- A remote object is readable only through a Version-ID-qualified or
  ETag-conditioned Object Revision. The weaker tier also validates size,
  Last-Modified, range, and response identity and fails closed when a condition
  is missing, ignored, or inconsistent. ETag is an opaque entity tag, not a
  digest. A malicious/nonconforming service that ignores conditions or reuses
  ETag, size, and time remains a documented residual risk.
- Parquet data and query paths use guarded ranges. Ignored Range or a returned
  full object is an error, not permission to stage it. Host discovery and
  Worker reading each apply their own purpose-bound retry/cache/request
  budgets; there is no cross-process aggregate byte ledger that proves a total
  RSS or network-use limit.
- Successful remote Open must consume ADR-0050 through ADR-0052's complete
  Structure Snapshot and atomic Session Publication Point. Later structure
  navigation performs no network I/O: a remote Page reads its Page Detail
  only on the page's Read, while a local Page reads it when shown
  (ADR-0160), and its Bytes page reads further byte windows only as the
  reader browses that read's bytes (ADR-0178). The Preview Tool likewise
  reads a remote page's rows only on its Read, while it reads a local page's
  as the reader sees it (ADR-0179). Preview, Page Detail, byte windows,
  query, and separate-target Open remain Live Source Reads and can become
  unavailable without invalidating retained evidence.
- The native settings document uses strict limits, optimistic concurrency,
  owner-only files, a lifetime OS lock, atomic committed mirrors, explicit
  recovery, and non-authorizing cleanup/deletion tombstones. Corrupt,
  unsupported, second-process, or commit-indeterminate state never silently
  resets or widens authority.

The compatibility claim is limited to operations Prisena uses and tests; it is
not complete S3 support. Deterministic HTTP adversaries remain authoritative.
Final artifacts must pass a clean-job exclusion audit before any release claim.
Browser Mock evidence never proves this trust boundary.

## FTPS on the remote development selection

A native sheet collects the FTPS password under its owning Window and
stores the admitted PFTP envelope. The WebView can present settings and
request a local credential Check or a mounted Path Check. First contact
observes an end-entity certificate after the control handshake signature is
verified. A native sheet confirms the specific observation and the current
endpoint, Binding, Revision and trust epoch. The configured leaf's
fingerprint is checked on each pinned control connection before
authentication. Credentials travel over the verified control connection
after data protection is accepted.

A pinned operation needs the original Vault Binding. Vault Lock refuses
new borrows, and replacing credentials or trust fences old sessions. For
first contact, native Settings supply the endpoint and an unpinned
certificate observation can proceed while the Vault is locked. TLS data
connections use the control peer and the same leaf policy. An Open Copy
requires a confirmed pin before Vault unlock and a resumed data connection
under the original control leaf. The Host checks the current Root and
Binding at descriptor delivery.
[FTPS Connections and Path Checks](docs/STORAGE_BROWSER.md#ftps-connections-and-path-checks)

## FTPS browsing boundary (ADR-0236)

[ADR-0236](docs/decisions/0236-browse-ftps-through-a-hand-written-tls-only-client.md)
selects the trust boundary of the read-only FTPS Namespace Driver. WP11b
installs it on the opt-in Storage Browser path only; its Connection, vault,
trust-record and command boundary is the
[next section](#ftps-certificate-trust-and-credential-boundary-adr-0241). The
browsing Driver grants no FTP reading authority, and nothing reaches it on the
default path; the separate capture transport that copies one file for Open
Copy is covered in [SFTP/FTPS captured copies](#sftpftps-captured-copies-adr-0242).

- Threats it addresses: an on-path party stripping `AUTH TLS` to harvest
  credentials, injecting plaintext replies after the 234 upgrade, truncating
  or extending a listing (FTP data ends with a bare FIN), redirecting the data
  connection through a PASV address, or replacing the server certificate; a
  hostile server sending unbounded replies or listing lines.
- Credentials travel only after a verified TLS control connection and a
  successful `PBSZ 0`/`PROT P`. A refused `AUTH TLS`, bytes after the 234
  reply or a refused `PROT P` end the operation with nothing else sent. There
  is no plaintext FTP mode, anonymous profile, `CCC` or `PROT C` path.
- The server certificate is verified against explicit roots with the
  configured host name (never a name from DNS, PASV or the certificate), or
  against an exact SHA-256 leaf pin. Refusals are `TrustChanged` and need
  explicit repair; automatic calibration never accepts a changed certificate.
- Data connections dial only the control peer's IP address, negotiate TLS
  with the same configuration and name, and resume the control session.
  A listing completes only on the data connection's TLS `close_notify` plus a
  226/250 reply; the result is server-reported, never a verified complete
  directory, and a recognized truncation lowers it.
- Reply lines, multi-line replies and MLSD lines, facts and names are bounded
  before allocation. Credential command buffers are zeroized; Debug output
  and failure details carry only steps, reply codes and I/O kinds.
- Cancellation closes the data connection before ABOR, settles replies with
  a NOOP sentinel within a separate cleanup allowance (commands and reply
  bytes per ticket and in total) and retires the control connection. No
  connection is pooled or reused across operations, and nothing is published
  after a stop or the Slice wall. A window whose transfer failed publishes
  nothing; one cut by a Slice entry or byte limit publishes only what was
  read within that limit before failing.

Known limits: vault-static material and copies inside rustls or the kernel
are not erased on demand; the server binary is not attested; a malicious
server can still omit entries or report a false 226, which the basis states
as server-reported; host names resolve through the uninterruptible system
resolver, whose unfinished task stays quarantined and holds the connection
permit until it exits, then releases it itself.
The container harness is protocol-library evidence for vsftpd, Pure-FTPd and
ProFTPD only. Native acceptance of the WP11b trust UI and its change notices
is a release gate.

## FTPS certificate trust and credential boundary (ADR-0241)

[ADR-0241](docs/decisions/0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md)
implements the owner's D7 decision (credentials only over verified TLS, no
downgrade, no plaintext FTP, no anonymous profile) on the opt-in Storage
Browser path only (`PRISENA_STORAGE_BROWSER=1`). On the default path, under the
SFTP rule the owner accepted on 2026-10-31
([#912](https://github.com/prisena/prisena/issues/912)), existing and imported
FTPS rows stay read-only, non-secret settings without trust; every mutation
touching an FTPS Connection or Mount and every FTPS command is refused with
`unsupportedConnectionProtocol`, and opening an FTPS Mount with
`{"code":"unsupportedProtocol","subject":"ftps"}`. Native acceptance is
pending: everything below is source behavior with in-crate tests over fakes
and a scripted loopback FTPS server ([FTPS Connections](docs/FTPS_CONNECTIONS.md)).

- Threats it addresses: an on-path party presenting its own certificate to
  harvest the password; a renderer (or injected script) supplying a
  fingerprint, certificate, endpoint or secret; retries, refreshes or
  background calibration silently passing a changed or renewed certificate; a
  stale confirmation sheet trusting a certificate that no longer belongs to
  the Connection; a hostile certificate whose subject or names try to forge
  lines in the native sheet; a password that would inject a control-line
  command; secrets outliving their operation.
- The password enters only through an owner-Window native sheet with one
  secure field; one holding CR, LF or NUL is refused before the vault. The
  PFTP envelope is distinct from PSKC, PSHK and PSSH. No Keychain item or
  environment variable is read, and the anonymous login names are refused as
  user names. No password, certificate DER, provider handle or native cursor
  enters a WebView type, log or error text.
- v1 trusts only an explicitly confirmed SHA-256 pin of the end-entity
  certificate; names and validity dates are shown, not checked, so a renewal
  is a change. Each operation has its own leaf verifier, which decides only
  after the handshake signature verified with the presented certificate's key
  (rustls checks the certificate and the signature in one handshake step,
  before the client sends anything more; a test locks that no full TLS 1.2 or
  1.3 handshake completes without the signature callback accepting). On the
  control connection it decides Matched, FirstContact (no pin yet) or Changed
  and accepts only Matched, so every observation proves the server holds the
  certificate's private key. A signature that does not verify, or a
  certificate that cannot verify a handshake at all (an X.509 v1 certificate,
  an unsupported or too weak key), stops the connection with no observation,
  no Last match and nothing to confirm. Data connections never report: they
  must present the pinned certificate the control connection matched, or the
  endpoint is NotQualified (`dataCertificateMismatch`), never a trust change;
  `USER`/`PASS` had gone over the verified control connection and nothing
  received on the data connection is used.
- Before the control certificate is checked, explicit FTPS has sent `AUTH TLS`
  and the TLS ClientHello, implicit FTPS the ClientHello, and with TLS 1.3
  possibly a compatibility ChangeCipherSpec; after refusing, Prisena closes
  the connection without guaranteeing a TLS alert. `USER` and `PASS` are never
  sent before trust, and a first contact reads no password at all (no vault
  access, no unlock sheet).
- First contacts and changes become native observations under opaque random
  references, one per Connection's current Binding, with the SFTP store's
  rules: a change is cleared only by confirmation or Dismiss; when the
  Connection's access settings change, or it is deleted, imported or reset,
  the observation no longer applies and is cleared; no later match, first
  contact or stale report replaces a change; a full store refuses new
  acquisitions rather than evicting one under review; while one is
  unresolved, acquisition refuses before connecting. The WebView can only name
  a reference, and a confirmation reply must name the Connection asked about;
  the native sheet shows frozen native facts, defaults to cancel (Return and
  Escape), and the commit rechecks the document revision, observation,
  Connection Revision, endpoint and trust epoch. No certificate is ever
  re-trusted automatically; a new trust epoch rebinds Roots (D4), and
  acquisition refuses unless the registry's pin of the epoch equals the
  Driver's.
- Renderer- and server-supplied text cannot forge a native fact. The sheet
  shows the configured server, TLS mode and fingerprint (trusted and
  presented for a change) first in fixed rows; the certificate's own fields
  follow, labelled as server-chosen; the Connection name and user come last
  under "From this Connection's settings (not verified)". Server-chosen
  certificate text is remote attacker input next to the only trust signal, so
  the bounded display-only DER reader turns it into one safe form that the
  observation, the trust record, the panel and the sheet all show: printable
  ASCII and single interior spaces only, every other character (a leading,
  trailing or repeated space, U+00A0, invisible, combining or non-ASCII
  characters) as `\u{…}`, a literal backslash as `\\`, and RFC 4514 escapes
  inside distinguished names, so one value cannot pass for more names;
  certificate names are ASCII or punycode, so nothing readable is lost.
  Renderer text (Connection names) is refused at every entry when it holds a
  control, format or separator character, a space other than U+0020 or a
  default-ignorable code point (combining marks of real scripts stay
  allowed), and native display escapes those and any leading, trailing or
  repeated space; user names follow the SFTP rule. Every wrapped value in the
  sheet continues at column 17, right of the value column, so no text can
  begin a row where a label or value begins (an AppKit probe measured it).
- Each finite operation with a trusted certificate acquires its password from
  the original Binding and opens its own control connection; nothing is kept
  for a Mount's lifetime, and a locked vault refuses later pinned FTPS
  operations while an issued password finishes its operation. Each Connection makes at most 4 connection attempts
  per minute (the owner's SFTP rule of 2026-10-31; account-lockout
  protection), debited at the Authenticate admission before DNS, TCP or TLS,
  so a first contact, a changed certificate and a failed connection count;
  background work cannot take the last attempt of a minute. Failed operations
  back off exponentially from the calibration floor up to 30 minutes.
- Trust records are local, non-secret settings; portable export never carries
  them, so another Mac re-verifies. Observations are memory-only and are
  dropped with the Binding they belong to (delete, access edit, import,
  reset).

Known limits: one pinned certificate per endpoint, with no system roots,
private CA or renewal tolerance (system roots need a separate dependency and
policy decision); a first-contact confirmation is only as good as the user's
out-of-band fingerprint comparison; FTP string paths cannot prove
intermediate directories are not replaced, listings are at most
server-reported, and FTP has no cross-connection object identity; Pure-FTPd's
English truncation notice is the only recognized one; the Explorer's paused
reason cannot tell refused TLS, refused data protection and a data
certificate mismatch apart (Check Path can; separating them is a contract
change request); an observation proves possession of the certificate's key,
not the server's identity; an operation that acquired its password before
the user replaced the pin still connects with its Driver's earlier pin;
password copies inside rustls, ring or the kernel are not erased on demand.
The calibration floors, the one-attempt reserve, the Mounted Root Check's
20 s, two batch steps and 500 + 1 names, two operations per Binding, the
256-Connection observation capacity, the 60 s match-hint throttle, the
certificate display bounds, the 4096-byte password and Mount path, the
256-component Mount path and the trust epoch range are D8 values adopted
under the owner's delegated authorization (2026-10-31), revisable by
measurement. Native interaction, vault and trust acceptance are release
gates.

## SFTP on the remote development selection

The native password and OpenSSH-key sheets own secret entry. The key picker
uses a bounded read of a stable regular-file descriptor without following
symlinks. The Vault uses a method-specific PSSH payload. The local Connection
Check validates that payload, and the remote Path Check and Explorer borrow
the exact saved Binding for one Storage Operation.

A new connection checks the saved Revision, Binding, trust epoch and any
pending first-contact, changed-key or certificate observation after it
acquires the sign-in slot. A key outside the pin ends the exchange before
authentication. The owner Window confirms a native observation with the
same saved endpoint and document revision. The native sheet defaults to
Cancel. Portable export contains connection settings and mounted paths.
Local trust and Vault rows require separate acquisition after import.

SSH uses one socket and one SFTP channel per operation. Replacing the
Binding or pin and deleting the Connection revokes old work. Vault Lock
fences fresh authentication and credential acquisition. The shared four
attempts per Connection leave the last slot for foreground work.
File reads remain outside this browsing scope.
[SFTP browsing](docs/STORAGE_BROWSER.md#sftp-on-the-remote-development-selection)

## SFTP host-key trust and credential boundary (ADR-0240)

[ADR-0240](docs/decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md)
describes the owner's D6 decision on the paused branch's opt-in Storage Browser path
(`PRISENA_STORAGE_BROWSER=1`). On the default path (owner-accepted 2026-10-31,
[#912](https://github.com/prisena/prisena/issues/912)) existing and imported
SFTP rows stay read-only, non-secret settings without trust; every mutation
touching an SFTP Connection or Mount and every SFTP command is refused with
`unsupportedConnectionProtocol`, and opening an SFTP Mount with
`{"code":"unsupportedProtocol","subject":"sftp"}`.
Native acceptance is pending: everything below is source behavior with
in-crate tests over fakes ([SFTP Connections](docs/SFTP_CONNECTIONS.md)).

- Threats it addresses: an on-path party presenting its own host key to
  harvest a password or a key signature; a renderer (or injected script)
  supplying a fingerprint, key, endpoint or secret; retries, refreshes or
  background calibration silently passing a changed key; a stale confirmation
  sheet trusting a key that no longer belongs to the Connection; secrets
  outliving their operation; a hostile key file (symlink swap, growth, RSA or
  an unbounded key derivation).
- Secrets enter only through owner-Window native sheets: a secure password
  field, or a native file picker with one bounded no-follow read of a regular
  file whose metadata stays unchanged, plus an optional passphrase sheet. The
  Driver's admission (Ed25519/ECDSA only, bounded bcrypt-pbkdf, trial
  decryption) runs before the vault. The PSSH envelope is distinct from PSKC
  and PSHK. No ssh-agent, `~/.ssh/config`, default key, Keychain item or
  environment variable is read. No secret, key path, key text, passphrase,
  provider handle or native cursor enters a WebView type, log or error text.
- The server's key is compared with the Connection's pinned SHA-256 key
  before authentication. First contact, a changed key and certificates stop
  after the SSH identification string, KEXINIT and the key-exchange
  initialization, before any user name or credential is sent, and become
  native observations under opaque random references, one per Connection's
  current Binding. A changed key or certificate is cleared only by the user's
  confirmation or Dismiss; a later match, a first contact or a report of an
  older Revision or epoch never replaces it, and a full store refuses new
  acquisitions rather than evicting one. While one is unresolved, acquisition
  refuses before connecting. The WebView can only name a reference, and a
  confirmation reply must name the Connection asked about; the native sheet
  shows frozen native facts (for a change, the trusted and the presented key),
  defaults to cancel, and the commit rechecks the document revision,
  observation, Connection Revision, endpoint and trust epoch. A certificate is
  never confirmable; no key is ever re-trusted automatically. A new trust
  epoch rebinds Roots (D4).
- Renderer-supplied text cannot forge a native fact. The trust sheet shows
  what Prisena observed (server host:port; trusted and presented keys, or the
  key type and fingerprint) first, in an always-visible area; the Connection
  name and user follow under "From this Connection's settings (not
  verified)", escaped. The credential sheet names `Server: host:port` before
  the user. Every entry refuses control, format (bidi, zero-width) and line or
  paragraph separator characters in SFTP Connection names and user names, and
  since the WP11b review (shared code) also spaces other than U+0020 and
  default-ignorable code points; user names are ASCII `[A-Za-z0-9._@\-]`, at
  most 128 bytes, not starting with `-`. A local document already holding one
  is preserved as damaged, a portable file is invalid, and the sheets escape
  such characters and any leading, trailing or repeated space anyway. Every
  wrapped value in the host-key sheet continues right of the value column,
  and Return and Escape both cancel (WP11b review).
- Each finite operation acquires its material from the original Binding, and
  nothing is kept for a Mount's lifetime; a locked vault refuses later SFTP
  operations while issued material finishes its operation. Each Connection
  makes at most 4 connection attempts per minute (owner-accepted 2026-10-31,
  #912; account-lockout protection): the attempt is debited when the
  Authenticate step is admitted, before DNS, TCP or the SSH handshake, so a
  first contact, a changed key and a failed connection count. Background work
  cannot take the last attempt of a minute, enforced at that debit. Failed
  operations back off exponentially from the calibration floor up to 30
  minutes (owner-accepted 2026-10-31, #912).
- Trust records are local, non-secret settings; portable export never carries
  them, so another Mac re-verifies. Observations are memory-only and are
  dropped with the Binding they belong to (delete, access edit, import,
  reset).

Known limits: the trust record pins one key per endpoint, with no CA,
known_hosts import or key rotation announcement; a first-contact confirmation
is only as good as the user's out-of-band fingerprint comparison; SFTP v3
has no object identity, so same-name replacement is undetectable and a
client-side LSTAT cannot prove intermediate directories are not replaced;
listings are at most server-reported; secret copies inside russh, ring or
the kernel are not erased on demand; `ssh-key 0.7.0-rc.11` is a prerelease
(ADR-0237); an operation that acquired its material before the user replaced
the pin still authenticates against the earlier pin. The 256-Connection
observation capacity, the 60 s match-hint throttle and the 64 B key-file floor
are D8 values adopted under the owner's delegated authorization (2026-10-31),
revisable by measurement. Native interaction, vault and trust
acceptance are release gates.

## SFTP/FTPS captured copies (ADR-0242)

[ADR-0242](docs/decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)
selects explicit **Open Copy**. The remote development selection uses it
for SFTP and FTPS through Host Storage Access. The earlier WP12
implementation has a separate source-bound record.
[WP12 verification](docs/research/storage-browser-sftp-ftps-reading-verification-20261101.md)
The guides are [SFTP Connections](docs/SFTP_CONNECTIONS.md#opening-files) and
[FTPS Connections](docs/FTPS_CONNECTIONS.md#opening-files).

**Host source transfer.** The Host delivers the captured descriptor for
format reads in the Worker. Live S3 and HDFS file reads use the Host Range
Channel under ADR-0298.
[Host Storage Access](docs/ARCHITECTURE.md#storage-access-layer)

- The Host copies one regular file, once and sequentially, with the protocol
  clients, pins and per-operation credential acquisition it already uses for
  browsing. It moves the bytes and computes their SHA-256; it parses none of
  them, brokers no range and keeps nothing beyond the Session-bound copy. The
  only new inputs it handles are SFTP `DATA` payloads, whose length is checked
  against the request before use, and FTPS data-connection bytes, which are
  only TLS-decrypted.
- The Format Worker receives one unnamed, read-only descriptor of exactly the
  stated length and bounded non-secret provenance (protocol, `sftp://` or
  `ftps://` endpoint display, server path, size, SHA-256, server modification
  time and precision, capture times, checks, length basis). It refuses a
  named, writable or wrongly sized descriptor. No credential, pin, user name or
  endpoint authority reaches it, and its network and Seatbelt profile are
  unchanged.
- Only a plugin that declares the `capturedCopy` source (Parquet alone)
  accepts a copy; the Host checks the declaration at acceptance, dispatch and
  Copy Again.

**Credentials and trust.**

- A copy requires a confirmed host key or certificate and never performs
  first contact; one awaiting review refuses before any vault read.
- Each copy acquires the original Binding's material once, makes one new
  connection for itself and is debited one of the Connection's 4 connection
  attempts per minute before DNS or TCP. Open Copy is an explicit gesture and
  may present the native unlock sheet; a vault lock stops later acquisitions
  only.
- Delivery to the Worker requires the Connection, Revision, Binding and trust
  epoch to be current and unrevoked. An access edit or trust change refuses
  delivery (`connectionChanged`), revoking or deleting the Connection stops
  the copy (`revoked`), and late completions are refused, so bytes read under
  a superseded trust decision are never published.
- A published copy holds no credential or remote authority. It stays readable
  after a lock, revocation, edit or deletion until its Session closes; Copy
  Again needs current authority and a currently mounted Root.

**Data on disk.**

- The copies live in `prisena-captured-copies` under the process's canonical
  per-user temporary directory, reached without following links. The parent
  must belong to the user and have no group or other mode bits, so a shared
  `/tmp` is refused and Open Copy stays unavailable; the store directory must
  belong to the user and is kept at mode 0700. Ownership is proven by uid,
  never by a successful `fchmod`; ACLs are not parsed, and only the owner or
  root can set one on the user's own directory.
- Each copy is created with `O_CREAT|O_EXCL|O_NOFOLLOW|O_CLOEXEC` and mode
  0600; a read-only twin is opened without blocking and matched by identity;
  the name is unlinked before any byte is written and `nlink == 0` is
  required. A crash therefore leaves no named file holding data; a start with
  no other store open removes leftover `copy-*` names. The Host closes its only
  writable descriptor before delivery.
- Bounds (D8 values adopted under the owner's delegated authorization,
  2026-10-31, revisable by measurement): 512 MiB per copy, 2 GiB of live
  copies, two copies in progress per process and one per Binding, and at
  least 2 GiB of free space left after the reservation, measured with
  `fstatvfs`. Every refusal happens before any data byte is read; `ENOSPC`
  while writing fails the copy as `captureDiskSpace`. The quota is released on
  the Worker's source-release acknowledgement or when its Worker epoch ends;
  the blocks are freed at the last descriptor close.
- There is no persistence, cache or reuse across Sessions, and no encryption
  beyond the volume's own (FileVault); Query spills to Worker scratch are
  already plaintext. Whether Time Machine or Spotlight can see a copy, and
  disk reclamation after a crash, are not measured yet (M5 in the
  verification record).
- No copy path, descriptor, credential, pin or user name enters WebView
  types, logs or diagnostics. The WebView sees only `sourceAccess`
  (protocol, size, `sha256:` Revision, length basis) and fixed
  `OpenCopyFailureCode` values; a failed store initialization prints only
  `captured-copy-initialization-unavailable`.

| Threat | Handling |
| --- | --- |
| A malicious or compromised server sends malformed SSH, SFTP, FTP or TLS data | The protocol clients that already run in the Host for browsing parse it; SFTP `DATA` lengths are checked before use, FTPS bytes are bounded by `SIZE` or the cap and ciphertext by an allowance; the Host never parses the body; Parquet decoding runs in the confined Worker |
| A hostile Parquet file compromises the Worker's decoder | It reaches the copy's bytes, which that Worker already holds, but no SFTP/FTPS credential, pin or endpoint authority |
| Another local process reads a copy | 0700 store, 0600 file, unlinked before any data: only descriptor holders can read it; a same-user debugger or root is inside the single-user trust model |
| Data at rest | Temporary, unnamed and Session-bound; plaintext on a volume without FileVault; the Explorer and Opening Tab say it is a temporary copy on this Mac |
| Disk exhaustion | Per-copy cap, process quota and free-space floor, reserved before the transfer |
| Downgrade | Browsing's rules unchanged: no plaintext FTP, `PROT C`, LIST or weaker SSH algorithms; the FTPS data connection must resume the control session and present the pinned certificate |
| Trust bypass | A confirmed pin is required, there is no first contact, and the trust epoch is checked again before delivery |
| Account lockout or server load | One attempt per copy within the 4 per minute, background work never takes the last one, one copy per Binding and two per process, no automatic retry |
| The server file changes during the transfer | SFTP `LSTAT`/`FSTAT` agreement, a revalidation every 64 MiB and EOF at the size; FTPS `MLST`/`SIZE`/`unique` agreement and an authenticated end; a mismatch fails the copy. Same-size rewrites within the time precision, non-POSIX handle semantics and same-size, same-time replacements can go undetected, and the labels say so |
| Path escapes | Neither protocol proves containment, as for browsing; the selected name must observe as a regular file (SFTP `LSTAT`, FTPS `MLST type=file`) |
| Secrets in logs or the WebView | The browsing Drivers' zeroizing owners and redaction; no wire type carries a secret, pin or local path |
| Effects visible on the server | A copy updates the file's access time and appears in transfer logs; browsing still opens no file |
| Cleanup that does not finish | A stop takes effect locally at once; cleanup runs under its tickets; work that has not exited stays paid and quarantined |

Known limits: the Host's attack surface during a transfer is that of
browsing plus body bytes, with no process isolation of the transfer; a copy
proves only the bytes received, never that the server file was unchanged
during the transfer or still equals the copy; copies are plaintext without
FileVault. Native acceptance of Open Copy, the unlock sheet, lock and
revocation behavior and crash cleanup is a release gate.

## Existing controls

Native pickers, canonicalization, bounded Workspace discovery, read-only SQL,
evidence limits, revision/object guards, opaque reference routing, Open Latest,
Root removal and Session release are implemented across Host and Worker. Their
automated and Browser Mock checks cover distinct scopes.

- Native file, folder and output pickers plus an authorized Workspace Root are
  the interfaces that introduce local filesystem authority. Open Latest uses
  the Session's exact retained source binding; Workspace listing and
  activation accept only opaque native references. The WebView cannot submit
  an arbitrary replacement path.
- A path selected by the direct file picker is canonicalized and must identify
  a regular file. A selected local Workspace Root must be a canonical regular
  directory and not a symlink. Scans revalidate the Root and requested
  directory, skip symlinks and special entries, and recognize only compiled
  Parquet candidates within the selected Root. Activation validates the
  candidate and its grant at acceptance; a queued request carries that grant
  into capture rather than rechecking the Root's later discovery generation.
- Workspace enumeration is count-bounded per Window-owned Root: 100 entries by
  default and 500 per page; 10,000 raw entries inspected and 5,000 retained per
  directory; 256 cached directories, 20,000 cached entries, and 1,024 active
  Cursors per Root. Root refresh invalidates old Entry and Cursor references.
- Removing a Workspace Root releases discovery state only. Existing Sessions
  and their revision-bound evidence remain open and independently closable.
- The Worker uses DataFusion `SQLOptions` to reject DDL, DML and non-query
  statements.
- Local Worker live reads and Query read the descriptor the Session opened
  and check its `fstat` Revision: a file renamed over the path is not read,
  and the object changed in place fails `sourceChanged`. Remote reads use
  conditional Object Revisions and the frozen
  validated closure. Already retained evidence may remain visible with its
  old Revision label, but it cannot authorize a fresh read or be treated as a
  byte snapshot.
- Closing the final File/Run Tab reference releases its Host Session handle
  immediately and asks the Worker to release its native Session in the
  background. Session IDs are routing identifiers, not authorization secrets.
- Result rows, batch descriptors, metadata pages, inline-preview rows and leaf
  columns, and cell strings have count or length limits before reaching the
  WebView. Worker gRPC control/bulk messages and result transfers have their
  own fixed encoded bounds. Physical Page scans additionally cap Pages per
  Column Chunk and bytes per header; inline preview applies an approximate
  response-accounting budget and retains at most 16 warnings.
- Schema-field preview accepts a Parquet `fieldPath`, not a filesystem path, and
  rejects it above 4,096 characters before matching it against the
  Session-retained schema.
- Offset Index locations may be retained only when their declared aggregate
  size is no more than 16 MiB for one Session. They support Page-row mapping;
  the WebView does not receive arbitrary file offsets to drive native reads.
- A Page's byte windows (ADR-0178) are addressed by the view's Worker-minted
  request and a window ordinal of a fixed 16 KiB grid, never by a file offset
  or byte range. The Worker resolves the Page from its retained inventory,
  refuses a window the view does not have before reading, reads only inside
  that Page with the Session's Revision checked on both sides, and decodes a
  payload only within the 8 MiB Page Detail limit. A failed read closes the
  Session's later live reads only when it established that the source
  changed or went away, so a canceled or budget-limited read cannot pass for
  a changed file.
- Inline current-data Preview is a cancellable, bounded Worker live-read Job,
  not SQL execution. It creates no Run or Plan and touches no Run Record.
  Dictionary and Index Pages, and Data Pages without a trustworthy logical row
  range, return an explicit unavailable result rather than exposing encoded
  values as rows.
- Plan Artifacts and Plan Projections have explicit per-Artifact text, node,
  edge, attribute and warning limits. Any truncation or partial coverage is
  reported in the evidence payload. A Run's metrics are never truncated: its
  per-Run budget either keeps every observation or keeps none and says so.
- The application has no arbitrary WebView shell command or inbound server.
  Its supervised Worker process and the opt-in HDFS Host's discovery and
  reads are deliberate native process and network interfaces.
- Workspace Roots, listings, and Explorer state are Window-owned and
  process-local. There is no filesystem watcher or Workspace persistence
  interface.
- The Workbench State Document (ADR-0173) persists only the Tool Dock layout,
  with at most one height per stacked View (ADR-0174), and at most 64 bounded
  presentation tokens, in an owner-only, no-follow,
  64 KiB-bounded file beside the settings mirrors. It carries no path, Root,
  Session, evidence or secret, grants no authority, and a damaged document is
  discarded rather than repaired. AppKit keeps the main window's frame in the
  application's defaults; it never crosses the WebView.
- Generated and secret-bearing paths are excluded from Git.

These controls reduce accidental capability, and Worker confinement limits what
a compromised decoder can reach. They do not make the application as a whole a
sandbox for hostile files or hostile SQL.

## Known limitations

- The paused S3 implementation's file reading, Object Revision guards, native
  multi-Window one-path ownership and delegated credential handoff have
  deterministic unit-level coverage. Signed native interaction, broader
  provider/adversarial coverage, signing/notarization and exact
  delivered-artifact acceptance still block a supported remote data-plane
  claim.
- The ETag-conditioned Object Revision tier is observational rather than
  cryptographic or provider-versioned. A hostile or nonconforming compatible
  service may defeat it by ignoring conditions or reusing all observed
  identity fields.
- The paused S3 remote-reading Worker used an outbound network profile.
  The current HDFS Worker uses the local sandbox profile and reads through
  the Host.
- SFTP and FTPS Open Copy transfer the file into an unlinked temporary descriptor.
  The copy is plaintext on volumes without FileVault. Its SHA-256
  identifies the bytes the Host received.
  [Captured copies](#sftpftps-captured-copies-adr-0242)
- Worker confinement
  ([ADR-0167](docs/decisions/0167-confine-each-worker-process-with-a-seatbelt-profile.md))
  has limits:
  - It uses the deprecated `sandbox_init` and the private sandbox-extension
    interfaces, which an OS update could change; the confinement tests and the
    spawned-Worker smoke would show such a change.
  - It inherits whatever Apple's `system.sb` allows, base system services
    included.
  - It does not confine the Host or the WebView.
  - It does not stop a decoder from exhausting memory or CPU.
  - Scratch cleanup has explicit work/depth/cooperative-deadline bounds and
    refuses replaced/moved roots. Cleanup failures can leave a reported
    directory. Host-crash orphan recovery is not implemented; such leftovers
    remain subject to system temporary-file cleanup. Worker crash alone does
    not remove the Host's reap and cleanup obligation.
- Explicit cleartext HTTP will expose object names, credentials/signatures, and
  data to network observers and modifiers. Continuous UI warnings reduce
  accidental use but do not make cleartext safe.
- Tauri Content Security Policy is currently disabled with `csp: null`.
- The build identity (`docs/BUILD.md`) detects a mismatched Host/Worker binary;
  it is not Developer ID signing, entitlement, notarization or Gatekeeper
  acceptance, and the delivered `Prisena.app` is not yet signed, notarized or
  distributed through a trusted channel.
- Query is an explicitly cancellable Worker Job with bounded queue, result
  rows/cells/encoded payload and source-specific read budgets. Its optional
  whole-Query execution timeout defaults to `null`; a long local scan can
  therefore continue until cancellation or another applicable budget stops
  it. There is no complete Worker RSS, disk-use or universal local scan-byte
  limit. A bounded WebView result does not bound DataFusion execution memory.
- Optional per-plugin Worker Query memory reservation capacity and execution
  units default to unlimited. Fallible allocations must satisfy per-Query and
  shared limits; DataFusion's infallible grow can overcommit, which pauses new
  Query admission/starts until drain. Accounting faults fail the epoch before
  normal terminal/capacity release. These accounts exclude retained Sessions,
  metadata arrays, decode buffers, results, allocator overhead and RSS. Units
  weight frozen executorThreads and are not CPU quota or total process threads;
  caller, nested blocking and preparation/finalization remain additional.
  Cohort policy changes preserve accepted work and may wait indefinitely behind
  a Query with the unchanged default of no execution timeout (ADR-0169).
- Inline Preview and physical Introspect are cancellable Worker live-read Jobs
  with separate class capacity, source budgets and bounded results. They do
  not create a Query Run, but share neither a single global Query mutex nor a
  general native RSS limit. A physical Page request may still inspect many
  bounded headers under its accepted operation policy.
- The gRPC protocol fixes 64 KiB control messages, 256 KiB bulk messages,
  bounded concurrent buffers, and at most 64 MiB/4,096 chunks per transferred
  object. Query Run results also have a configurable finite encoded-payload
  limit (8 MiB by default). These scoped limits do not form one aggregate
  Host-plus-Workers-plus-WebView memory ceiling. Acknowledged payloads belong
  to the Workbench; the Host's receipt cache is bounded separately by count,
  accounted bytes and age. Retained Sessions, unclaimed results, decoded Runs,
  caches, rendered views and allocator behavior still contribute memory.
- The explicit Delta development trial under
  [ADR-0296](docs/decisions/0296-pilot-a-development-worker-memory-ceiling.md)
  caps outstanding Rust allocator requests in that Worker at 64 MiB.
  The Host observes its physical footprint every requested 2 ms and
  requests termination above 96 MiB. Native allocation outside Rust,
  scheduling, sampling gaps and growth before reap can exceed the trigger.
  The fixed refusal record uses one unlinked inode and contains only the
  epoch's Rust allocation marker and peak count. The Worker receives no
  additional file or network authority. Existing prepayment and sandbox
  rules apply to the trial.
- Diagnostic omission enforces the 64 KiB control-message ceiling on each Job
  channel snapshot. A successful result's snapshot fits because its envelope
  is held to a 60 KiB budget that leaves a reserve for the rest of the
  snapshot at its widest, which tests encode; a Generation checks it before
  its publication claim, so an envelope too large fails that Job with
  nothing published. The Host refuses a submit too large for one message
  before sending it. If a snapshot still cannot fit after all detail is
  removed, a broken invariant, the Worker ends the channel with
  `ResourceExhausted`. A result envelope larger than one control message
  would need a separate transport design.
- Twin Canvas can render two bounded Raw Artifacts or Projections at once. It
  does not increase IPC data, but WebView memory and rendering work remain
  dependent on both captured Artifacts.
- Worker policy defaults to one active Query slot and at most one unfinished
  Query per Session; other Sessions can queue within the configured finite
  queue rather than being rejected immediately. Settings may alter the active
  slot count within the admitted catalog range.
- The Worker enforces per-Session and per-process retained-byte limits and a
  process Session-count limit. Those are accounted retention, not measured
  RSS; reader/provider allocations, source caches, in-flight Jobs, delivered
  Runs and WebView copies may raise actual memory beyond the reported account.
- Source reads are descriptor-bound
  ([ADR-0165](docs/decisions/0165-deliver-local-sources-to-workers-as-opened-descriptors.md)):
  the Host opens an Open's source component by component with `O_NOFOLLOW`,
  table members open below the root's descriptor the same way, and every
  Worker read, Page inventory and inline preview included, uses those
  descriptors with a Revision from their own `fstat`. Workspace discovery is
  still path-based: a concurrent mutation between canonicalization or metadata
  checks and `read_dir` can change what is listed or accepted, and an Open
  reads whatever regular file its canonical path names when the Host opens
  it. The application assumes a trusted local user who is not racing those
  paths; descriptor-relative Workspace listing remains a release blocker.
  Generation writes are descriptor-bound too
  ([ADR-0166](docs/decisions/0166-deliver-generation-output-parents-as-opened-descriptors.md));
  the Host's later binding, Open and Reveal of published output use its path.
- A malformed or adversarial Parquet file still exercises the Rust Parquet and
  DataFusion dependency stack. Seeded mutation tests cover Open, Page detail
  and Preview of Parquet and the CSV Open (see the
  [plugin guide](docs/PLUGINS.md#checks)). They found parquet-rs and arrow-rs
  panicking on some malformed bytes. Those decoders now run contained: such a
  file fails its read with a typed failure, and a Query fails
  `queryExecutionFailed`. This is deterministic mutation over one fixture per
  format, not coverage-guided fuzzing. A decoder that aborts (an allocation
  failure, a stack overflow) still ends its Worker process.
- The local Revision guard is the opened descriptor's device, inode, size and
  modification time. It is not a cryptographic integrity check and can miss an
  in-place rewrite that restores the same size and timestamp.
- Non-null query and inline-preview values are formatted to strings before
  transport. Both previews are for inspection, not lossless export.
- Browser development mode uses mock data and provides no native security
  evidence.
- Dependency installation and the first Rust build may access package
  registries. At runtime, the opt-in HDFS Host contacts the configured
  NameNode and the effective DataNode endpoints permitted by the Connection.
  Native authority checks scope the WebView's requests to its saved
  Connection, Root, entry or Session.
- The selected application identifier is `app.prisena.desktop`. The vault does
  not require a developer signing identity. Distribution identity and notarization
  remain separate gates; changing the application identifier still requires an
  explicit settings/container migration.

## Safe use

- Run the application as a normal, unprivileged user.
- Prefer copies of valuable Parquet files while the Session, revision, and
  failure model is still experimental. An old Tab is cached evidence, not a
  durable snapshot of bytes that can always be queried later.
- Authorize only local directories whose visible names and paths are appropriate
  to expose in this single-user development WebView, and remove a Root when its
  discovery scope is no longer needed. Removing it does not close open Tabs.
- Do not open untrusted files on a sensitive workstation.
- Do not execute untrusted or unexpectedly expensive SQL.
- Monitor disk and memory use for large files or full scans.
- Do not expose the development WebView or Tauri commands to remote content.
- Do not redistribute a development binary as a trusted application.

## Reporting a vulnerability

Report a suspected vulnerability privately through GitHub's private
vulnerability reporting: open the repository's **Security** tab and choose
**Report a vulnerability**
([direct link](https://github.com/prisena/prisena/security/advisories/new)).
Only the repository maintainers can read the report. Do not place credentials,
private data, exploit code or an unpatched vulnerability in a public issue,
pull request or discussion.

Include the affected version or commit, the build selection, macOS version and
architecture, steps or a file that reproduces the problem, and its impact.

Prisena is maintained on a best-effort basis: there is no guaranteed
acknowledgement or fix time, and only the latest release and `main` receive
fixes (see [Supported versions](#supported-versions)). Maintainers discuss and
fix a confirmed report in its private advisory, then publish the advisory with
the fix and credit the reporter unless they ask otherwise.

The repository also runs GitHub secret scanning with push protection.

## Security gates before distribution

At minimum, a distributable build requires explicit decisions and verification
for:

- application identity, ownership, and license;
- a restrictive CSP and audited Tauri capabilities;
- native acceptance of Query cancellation and the configured Job/transfer
  bounds, plus a decision on default whole-Query timeout and aggregate
  RSS/disk/local-scan limits that current scoped budgets do not provide;
- dependency and supply-chain scanning;
- hostile/corrupt Parquet tests and fuzzing strategy;
- exact delivered `.app` inventory, required entitlements, Developer ID
  signing, notarization, Gatekeeper behavior and update integrity;
- if Connection/remote access is present: the complete deterministic protocol,
  credential, Object Revision, range, retry/cache/budget, Session/query, and
  secret-sentinel matrix;
- if SFTP/FTPS access is present: native acceptance of browsing and of Open
  Copy ([Local Acceptance](docs/LOCAL_ACCEPTANCE.md#sftpftps-open-copy-wp12--owner-smoke-pending)),
  including the unlock sheet, lock, revocation, crash cleanup and copy labels;
- vault-native acceptance required by [ADR-0152](docs/decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md#acceptance-boundary):
  owner-Window secure credential/password entry; explicit public-key warnings;
  setup/unlock, protection changes, restart and recovery; multi-Window status;
  and no secrets in WebView commands/events or logs. Verify soft lock preserves
  issued Generations while blocking later acquisition, reset requires re-entry,
  and failed old-copy cleanup cannot report complete stronger protection;
- the vault storage and authority integration gates in
  [the vault contract](docs/CREDENTIAL_VAULT.md#acceptance-evidence), including the
  exact pinned engine/native source, authenticated schema and cleanup policy,
  interrupted publication, private-file ownership and failed-unlock preservation;
- signed native macOS acceptance of the integrated release candidate: native
  vault sheets and lifecycle, multiple Windows, Connection revocation, remote
  unavailability, and WKWebView secret/network absence. Local synthetic vault
  acceptance does not substitute for this remote/distribution matrix;
- re-establish and run a real S3-compatible integration lane (the digest-pinned
  Silo lane was removed on 2026-09-26) for the release candidate's assigned
  compatible subset, with hermetic cleanup and no silent skip/fallback;
- a separate clean macOS build and exact `.app`/archive inventory, signature,
  sentinel, dependency, resource, sidecar, and delivered-hash audit proving no
  test harness/binary, credential, fixture, data, or log is shipped;
- a private vulnerability-reporting channel (GitHub private vulnerability
  reporting, enabled 2026-11-30; see [Reporting a vulnerability](#reporting-a-vulnerability));
- privacy and telemetry policy, even if the policy remains "no telemetry."

## Local performance capture privacy

Ordinary builds offer opt-in local recording/export/Watching; default is Off, no
persistence or upload. Under [ADR-0170](docs/decisions/0170-record-data-free-performance-captures-through-the-host.md),
the exported JSON contains closed stage/code vocabulary, numeric settings and build/
declared-plugin identity, dense ordinals and relative time. It excludes paths, SQL,
values, raw errors/IDs, labels, real PIDs and calendar timestamps. Unit sentinels scan
the full serialized file and summary; widest export is bounded at 16 MiB.

The native caller owner authenticates generation/realm and Editor ownership. Actual
raw body bytes, custom retained-string/list limits, rates, source/global quotas and
bounded identity/dedup maps protect the ingress; a schema annotation alone does not
limit allocations. Unsupported Tauri JSON bodies are rejected after framework
parsing, without claiming to cap that framework allocation. Malformed capture input
closes a specific diagnostic realm or caller's diagnostic endpoint, never a Job or
connection. If the bounded 64-owner closure registry saturates, diagnostic ingress
fails closed globally until a new capture generation. Controls and business operations
remain available. State/token and flush messages use explicit native targets with
matching JS listeners; Editor callbacks live in the authenticated owner's IPC realm
and forwarding retires with its child connection. Unproved alleged relative offsets
are checked against actual generation elapsed time, and each original local clock
axis is rebased in all export modes, including after later calibration. Calendar
numeric sentinels are scanned across the full JSON and summary. Checked probe
subtraction and generation-locked control timestamps prevent diagnostic races from
poisoning recorder state.

Only NSSavePanel selects the destination; no WebView path is accepted. The native
saver uses an exclusive no-follow 0600 candidate in the retained selected directory,
syncs and atomically renames it, cleaning candidates on failure. Cancel preserves
Frozen; ownership/token are rechecked after the panel. No new Tauri permission or
network authority is added. Native GUI/panel acceptance passed on 2026-10-07, including
0600 mode, failure cleanup and full-byte sentinel scans of real exports
([record](docs/research/observability-native-acceptance-20261007.md)); browser and
serialization checks cannot sign it off.

Phase 3b collects only closed interaction categories/actions/regions/phases and bounded
numbers. It never reads event targets, selectors, keys, button text or input values into
observations. The same-realm timestamp fallback rejects foreign/epoch-valued clocks;
per-realm rates and immediate Off/background cancellation bound observers and callbacks.
Editor tokens are generated generation/connection/sequence correlations, not child
native authority, and exact retained snapshot/window matching guards acknowledgements.
Diagnostic failures cannot suppress the first-Tab business acknowledgement. The native
start snapshot exports only closed chip/architecture/thermal/low-power enums and bounded
core/memory counts; exact chip model, AC/battery source, physical WebContent memory and
occlusion are unavailable. No OS sampling per record, free system description, machine
name or actual PID is added. Profiling is an explicit renderer flavor, not a new permission.
See the [phase 3b contract](docs/research/observability-phase3b-contract-20261006.md).

UI action correlation uses lazy private random incarnations, never calendar time,
window labels or device identity; only dense Host ordinals reach captures. Failure
to obtain randomness suppresses diagnostic observation and preserves handler
results. New numeric entry/omission coverage adds no authority, arbitrary text or
upload. Invalid/regressing realm counters close diagnostics only and cannot fence
a Worker or change a Job result.

### Optional Worker diagnostic isolation

[ADR-0171](docs/decisions/0171-isolate-bounded-worker-diagnostic-streams.md) adds
separate optional FD202 without broadening Seatbelt, file authority or Tauri
permissions. Closed fixed packets have 2048-byte actual ingress and parser bounds.
Ancillary data, including SCM_RIGHTS/CTRUNC, malformed shapes, replay and floods
retire that socket only; no Job fence, abort, shutdown or kill follows. Darwin
preflights rights without installing them and drops the socket to release queued
references. Native startup proofs and generation-ticket clocks are private; only
relative time/dense IDs reach export. Default Off parks Host reads; Worker receives
Begin/Stop, with 610-second lease fallback. No upload or persistence is introduced.


Worker diagnostic authority handoffs never wait for the registry on a business
path. Accepted Ready canonicalization is endpoint-owned and subject to the same
attempt/stale guard as business publication; a retired cell cannot rewrite a
replacement. Queued Jobs retain the accepted endpoint and capture generation.
Pending/registered bindings together cap 32, with per-endpoint 1,024 queued and
1,024 installed mappings. Failed authority handoff closes diagnostics only and
never invents record loss. Record loss is an incarnation-tagged saturating atomic
count; overflow/association expiry preserve trusted capture coverage independently
of the packet's first owner. Revision validation, receiver park/drain and Off
transition share protection. These repairs add no Tauri/Seatbelt/file authority,
raw identifiers, calendar time, value text or upload behavior.

Offline performance analysis uses Rust-generated closed schemas, bounded reads and
no untrusted value echo. Optional comparison provenance contains hashes, closed
runtime/profile/features and numeric hardware/load facts, never source paths,
SQL, raw Job/epoch/PID/window labels or calendar timestamps. Local probes retain
private identities only for assertions and strip them before output. V1 stderr
write failure is best-effort diagnostics and cannot alter a Job. No upload, new
Tauri authority or runtime auto-enabling accompanies the analysis tools.
Preserved [phase5 evidence](docs/research/observability-phase5-verification-20261006.md)
is scanned across its complete serialized bytes and contains only closed types,
relative measurements, dense identities, artifact hashes and bounded numeric
environment facts. Private compiler paths, source fixture/SQL and real process
identities remain outside exported evidence. Lossy runs stay explicit and cannot
qualify as A/B; this does not change business behavior or native GUI acceptance.
