# Building Prisena

Prisena is one engine-free Host (`prisena-core` plus the Tauri package
`prisena`) and one Format Worker binary, `prisena-default-worker`, that
compiles every selected plugin ([ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)).
The Tauri CLI drives development and bundling; Cargo decides freshness. There
is no staging tree, inventory, package manifest, receipt or artifact hashing.

The tested tools are Bun 1.4.2 (`package.json`) and Rust 1.98.1
(`rust-toolchain.toml`). The root manifest and lockfile select published
DataFusion 55.1.0 with Arrow/Parquet 59.3.0. Whole-app builds and affected
engine-dependent packages require Rust 1.95: default Worker, Parquet leaf,
plugin SDK, Query, DuckDB leaf and the native plugin crates. Unaffected leaf/Host
packages retain their declared floors; checks use the pinned 1.98.1 toolchain.
Arrow/Parquet 60 is a separate, incompatible engine migration. See
[ADR-0161](decisions/0161-upgrade-the-published-engine-and-toolchains.md) and
[ADR-0209](decisions/0209-adopt-inventoried-delta-provider-for-local-nodv-rows.md).

### HDFS pure Rust client route — staged implementation

The root Cargo patches select the inventoried existing-version Tower and
Tauri/tauri-runtime/tauri-runtime-wry/Wry sources alongside the selected
transport and Tokio/cancellation sources (ADR-0284). Source selection and build
identity do not establish caller ownership or native Reader acceptance.
`build-configs/hdfs-development.json` explicitly enables the Parquet
`hdfs-funded-capture` source for finite metadata Open and retained evidence.
The actual App metadata and retained-input policies are registered; complete
source/caller and paired native qualification still gate activation. The strict
cold runtime selects only the source-qualified macOS 64-bit std synchronization
backend. The workspace's existing Delta dependency also enables Tokio
`parking_lot`; that artifact verifies actual early native refusal and ordinary
Check behavior. The explicit supported std artifact separately executes the
full native financial/physical component positives. A negative backend test is
not positive Reader or paired native acceptance. Normal
metadata does not require test barriers; the default-off
`hdfs-reader-test-barriers` feature is separate on App and Worker.
See [the current Reader boundary](HDFS_READER.md#current-implementation-boundary).

The explicit `PRISENA_HDFS_READER_ACCEPTANCE=1` frontend build flavor adds a
small native-only acceptance panel, with exactly the sole-Parquet HDFS
`query`/`generate`/`testControls`/`hdfsFundedCapture` selection required. Its
ordinary value is `0`; ordinary bundles exclude the panel and its copy.
Build the frontend with that variable and
`PRISENA_BUILD_CONFIG=build-configs/hdfs-development.json`, and pair it with
an App and same-binary Worker both compiled with the existing default-off
`hdfs-reader-test-barriers` feature. The panel itself enables no backend feature.
It arms only the next new HDFS Open on this Window, consumes the actual pushed
same-Job Reached echo once, and releases or aborts that exact echo on the existing
control lane. Finish the owned fixture mutation before pressing Release.
No polling, extra Submit, source authority, credential operation, acceptance or
publication proof follows from the panel; it displays actual terminal outcomes.
The ordinary metadata Open path remains available without this flavor.

[ADR-0259](decisions/0259-import-reader-pregrant-before-control-decoding.md) selects independently source-qualified expected Open profiles and the same-lane typed sealed metadata pregrant before HDFS-owned control decoding. Its pre-Job imported account creates no accepted Job or producer; the real Submit/ACK binds the actual Job once. Original bootstrap/IPC ownership, selected source hooks, complete qualification and native acceptance remain open; no Source or Some profile is enabled.

The staged service-only Reader capsule adds Core→Auth and Auth→FormatContract/
zeroize edges while preserving all 834 locked package identities/checksums.
The exact maintained provider v8 adds checked borrowed export/preflight and ten
equivalent production corrections preserving the declared Rust 1.85 floor; its
complete source inventory and exact patch are refrozen without a version or
feature change. Production checks and the exact full-provider strict driver pass
with Rust 1.98.1 and package MSRV retained; this is not a Rust 1.85 compiler build. Original archive/manifests/licenses/history remain preserved.
The historical Working bound remains exact old-source evidence. New complete
source/layout/artifact and native qualification precede any application caller;
[the verification record](research/hdfs-service-capsule-verification-20261029.md)
separates source/production checks from those gates. The Host/schema graph permits
only the named auth leaf in addition to its existing HDFS leaves; file-source,
Reader runtime, format and engine edges remain excluded. HD-10 adds only the
decision-17-authorized `prisena-core` → `prisena-hdfs-file-observation` edge:
that leaf is engine-free, allocation-free and metadata-only. Its additive Host
API borrows prepaid scratch; Core retains exact requested-layout witness storage
under [ADR-0248](decisions/0248-borrow-token-free-host-observations-under-requested-layout-funding.md).
The graph gate still refuses `prisena-hdfs-mapped-storage` and `prisena-hdfs-dn`
for Host and schema export. No package version, external pin or production
feature changes; the leaf's synthetic test-support feature is dev-only.

The root now selects exact controlled `krb5 =1.0.0` (defaults disabled) for
the engine-free `prisena-hdfs-auth` workspace leaf. Its [guide](../crates/prisena-hdfs-auth/README.md)
owns the strict current-key/subset interface and independent locked production
harness. All existing dependency identities remain pinned. Core selects the leaf
for its internal service-only export and, in the dependent NativeInput source
stack, native keytab admission. The Tauri owner-window picker and vault adapter
use that bounded input path. The existing exact Host allowance already names
auth and NN, while preserving engine/Worker/Reader boundaries. HD-3 connects
explicit Connection Check to Host acquisition and the NN handshake only when
`PRISENA_STORAGE_BROWSER=1`. Manual browsing and the finite development
metadata Open/retained callers are implemented, with their separate source/native
qualification still required; Check and credential acceptance remain scoped. Earlier Docker runtime/component
checks do not qualify the combined native input/vault transaction.

The dependent Host ownership increment explicitly enables Core Tokio `net`
without changing the locked package graph. It adds no client JVM/native Kerberos
linkage or app network action; its complete production/native qualification is
[tracked separately](research/hdfs-host-owned-acquisition-verification-20261029.md).

The internal `prisena-hdfs-nn` workspace leaf adds native Check/directory
transport using the same controlled provider and existing exact rand/Tokio
identities. Its initial installation added one local lock identity. The Core's
in-process HDFS account now selects NN funding types and the controlled provider's
Host funding contract, with exact Host/schema graph allowances; no business
transport/authentication caller or Worker edge is added. Run the leaf's
production-library-only locked check/Clippy commands in
[the leaf guide](../crates/prisena-hdfs-nn/README.md); no test/example or protocol
runtime result is implied. The [installation record](research/hdfs-nn-install-verification-20261029.md)
separates current compile/graph evidence from the older TMP candidate.

The `prisena_core::hdfs_account` foundation adds no package identity. Its
[verification record](research/hdfs-account-install-verification-20261029.md)
records locked production Core check/strict Clippy, formatting and the complete
Host/schema-export engine-free graph gates. No runtime or native account-zero
result is implied.

The original reading escrow makes two existing Reader policy accessors public,
without changing their values or wire shape. This changes the contract-source
BUILD_ID; actual Host/Worker artifacts must be rebuilt from the same source
before native use. Compile/schema checks are not a verified native executable
pair. [The reading source record](research/hdfs-reading-original-escrow-verification-20261029.md) retains that gate.

The matching reading transport addition exposes the existing class-ceilings
accessor without changing numeric policy. Its contract-source identity changes
again; [its verification record](research/hdfs-reading-matching-transport-verification-20261029.md) binds compiler output and separate
legacy/matching accounting. Previous identity54f016c3833627e3 remains historical;
actual same-source Host/Worker rebuild/native qualification is still required.

The additional `prisena-hdfs-file-observation` and `prisena-hdfs-mapped-storage`
workspace leaves use only the existing contract, zeroize and libc selections.
They add no app caller or source capability. Their production check/Clippy and
ordinary native-memory test commands are documented in their crate guides; the
[verification record](research/hdfs-file-observation-storage-verification-20261029.md)
binds actual source/checks separately from the pending HDFS runtime.

[ADR-0232](decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md) replaces ADR-0220's hdfs-native/MIT client direction with controlled pure Rust authentication and native read-only protocol modules. The complete earlier accepted record is preserved; its first-cohort and protection requirements survive. [ADR-0224](decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md), accepted through the owner's direct reply on 2026-10-27, selects Host-acquired exact service credentials and an operator-installed, inventoried controlled Hadoop 3.5.0 DataNode cohort. It replaces ADR-0221's TOKEN-only delivery/cleanup route while retaining its keytab/vault and fixed-Generation constraints. Initial macOS Apple Silicon/one-NameNode/ordinary replicated single-Parquet scope and actual dual privacy remain.

The engine-free `prisena-hdfs-contract` workspace leaf implements bounded non-secret identity, endpoint, configuration and literal-path contracts. It has no dependencies, network, credentials or activation authority. No application HDFS transport/crypto dependency or build selection is enabled by it. The exact Rust provider/server archives, complete source inventories, patches, locked checks, platform runtime closure, per-operation ownership and native artifacts remain application adoption gates. Existing engine and credential-vault pins are unchanged.

The core settings adapter now uses that leaf for local V6 / portable V5
protocol-qualified access/root records. Rust owns their schemas and generated
wire types. Legacy S3 records keep their fields, IDs, Bindings, preferences and
tombstones through read-only startup migration; an explicit next commit writes
V6. Stored HDFS stays unchecked and access refuses before AWS credential/S3
work. The inline HDFS editor and native keytab/vault path are implemented;
The opt-in Connection Check now reports NN authentication/protection facts;
legacy Check, directory browsing and application Parquet reads remain disabled. The
existing AppKit dependency enables its scroll/text container/view surfaces for
complete principal confirmation; no Tauri capability or network grant changes. See [Application Settings](APPLICATION_SETTINGS.md)
and [HDFS Connections](HDFS_CONNECTIONS.md).

The excluded [checked Host cohort](../spikes/hdfs-pure-rust-client/checked-host/VERIFICATION.md)
now includes the complete controlled `third_party/krb5` source, an independent
locked production-interface harness and actual external AS/TGS/native-read
Docker verification. Its [source guide](../third_party/krb5/README.prisena.md)
and [commands](../spikes/hdfs-pure-rust-client/checked-host/README.md) own that
component workflow. That executable remains excluded; the root now selects
its controlled provider for the auth leaf described above, with the later
service/MSRV derivative recorded above. The new
wrapper/dependency cohort and native caller integration require their own evidence.

[ADR-0228](decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md) and [HDFS Reader](HDFS_READER.md) select an explicit Reader role with internal startup/range foundations in the same selected `prisena-default-worker` executable: one process per reading Job, without plugin/Query assembly, receiving exact service credentials only after role-specific confinement/Hello. Normal Format Workers keep one process per plugin, the four lanes and one contract build identity; they receive no HDFS tickets/keys/block tokens. No second sidecar package, per-plugin artifact/receipt or caller library path is introduced. Qualify the exact Rust provider/source/feature and platform runtime closure; historical system Kerberos/MIT prototype linkage is outside the selected app client. The finite prototype does not qualify this new role or its actual app bundle. HD-12 preserves Hello/Stop/Stopped and adds Start, measured LayoutProfile, private Grant/source/capsule import, the internal NN/DN producer and separate Host terminal report. Its actual Host exporter/caller and final receipt path are implemented for finite metadata Open; complete HD-13 source and native resource/confinement acceptance remain pending. Contract-module changes require rebuilding Host and Worker together. Preserve empty environments and no Reader keytab/TGT/KDC/default resolver grants; the ordinary S3 network profile remains unchanged. [Reader](https://github.com/prisena/prisena/issues/813), [Host acquisition](https://github.com/prisena/prisena/issues/814) and coherent source/native qualification remain open; the pure contract leaf and excluded Docker proof do not qualify HD-3's application Check or activate browsing/reading.

The [standalone GSSAPI proof](../spikes/hdfs-service-ticket-gss-proof/README.md) exercised a controlled cohort outside the workspace. Its DN receive path is GSS-only; ordinary-client coexistence and shared-client/upgrade/rollback qualification are unrun. Rust-client-to-stock-DN control does not prove the reverse client/server combination, and one-DN evidence does not certify a wider topology. Operator-managed server delivery and distribution/signing need separate evidence; no real-production deployment or cluster-administration authority follows.

The [publication ledger](research/hdfs-foundation-publication-20261026.md) retains historical negative token-route evidence. The token-only task #769 is outside the selected route, not passed. [ADR-0225](decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md) selects 20-only standard Kerberos GSSAPI/auth-conf, phase-specific control/data checks and HmacSHA256/256-bit block-token keys. A new coherent 20-only matrix, exact actual key-role checks and scoped GSS ownership remain required; the earlier proof permitted 20 and 19. [ADR-0226](decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md) and [HDFS remote reading](HDFS_REMOTE_READING.md) select the ordinary closed-file observed-witness/finite-source contract; actual checked source/mutation/drain and confinement qualification remain mandatory. [ADR-0227](decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md) and [HDFS Connections](HDFS_CONNECTIONS.md) select non-secret configuration, native keytab/scoped checks and explicit activation; settings variants/migration and the opt-in Connection Check are implemented, while native keytab/Check acceptance, Mounted Root checks, activation and handoff [#760](https://github.com/prisena/prisena/issues/760) remain open in the [implementation plan](HDFS_IMPLEMENTATION_PLAN.md). The selected algorithm policy adds no application capability or root dependency pin.

[ADR-0230](decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md) selects an owner-approved dual-listener server derivative: retain stock SASL classes and ordinary legacy behavior on the stock endpoint; add distinct GSS-only READ_BLOCK classes/listener for Prisena. [Controlled DataNode](HDFS_CONTROLLED_DATANODE.md) requires a new complete source/mode/license/patch and actual class/JAR/config cohort, shared resources and all-listener startup/drain. The older replacement-class proof does not qualify this derivative. No new build command, root dependency, package or working HDFS path is introduced.

[ADR-0231](decisions/0231-maintain-controlled-java-cohorts-for-hdfs.md) records the
owner-accepted controlled Java runtime direction: one immutable exact Java base,
paired `java.security.jgss`/`jdk.security.jgss` overlays and controlled Hadoop
artifacts form the operator-maintained qualification/update unit. The
[reviewed model](research/hdfs-controlled-jdk-runtime-direction-proposal-20261027.md)
requires verified source/vendor/build/notices and release trust, transactional
enabled startup refusal, per-change requalification and whole-unit qualified
upgrade/rollback. Those requirements have no implemented installer, startup or
update gate yet. No shipping JDK/version or server package is selected; the cached
prototype runtime is historical evidence only. Root dependencies and current app
build prerequisites remain unchanged, and production deployment is not authorized.

### Delta dependency/SDK selection — scoped verification recorded

The native Delta manifest selects workspace `deltalake-core =1.1.2`, defaults
false, explicit datafusion/rustls, through one root crates.io patch to the
complete inventoried `third_party/deltalake-core`. Its original manifests,
licenses, source inventory and exact patch remain unchanged. Current Delta
metadata code does not invoke the provider. DataFusion 55.1/Arrow 59.3,
object_store 0.13.2 and credential/ORC/Avro source policies remain pinned.

Controlled resolution from the 693-package a42 lock produced 751 packages:
717 registry identities, 33 local and 1 Git. That adoption's lock SHA-256 is
`2773662fe18c27a290b39abe7ff818d8778d4ba5333048079c39e6cb7ce7c3e1`.
[ADR-0211](decisions/0211-permit-upstream-delta-allocator-pin-exception.md)
permits only old alloc-stdlib 0.2.4→exact 0.2.2; the other 659 registry identities
and both local Iceberg records are preserved. Lock identity/edge review and
SDK/selected Complete unit qualifications have exact recorded scopes. The
standard suite combines workspace/strict at b454be9d with the remaining eleven
gates at46d4f28a; only a test and its record differ between those sources.
Snapshot18, OCF20, reader9 and fresh core default43/checked-data82 tests, both
strict modes and both format gates pass at46d4 using tested1.98.1. This is not an
execution on the declared minimum1.95. A fresh debug-Host/release-Worker pair
builds in2451.825s and passes confined7/1/2 plus in-process conformance1 and
scoped native existing-caller/table-metadata/lifecycle checks. Its release SDK
unit is `[remote]`; earlier `[]`/`[test-support]` allocator witnesses retain their own
units. Final review/publication are tracked in [#724](https://github.com/prisena/prisena/pull/724).
Upstream TLS/cloud edges grant
no new remote/source authority.
Earlier #719/#721/#722/#723 artifacts and native results retain their own sources.
The [verification record](research/delta-provider-dependency-adoption-verification-20261024.md)
separates initial/repaired units, automated/core results, the exact new native
pair/GUI scope and the final review/publication route.

### Iceberg dependency selection — scoped compatibility verified

[ADR-0212](decisions/0212-adopt-inventoried-iceberg-core-and-provider.md), accepted
on 2026-10-25, selects official core 0.10.1 at
`5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3` and provider 0.12.0 at
`b641e5ebe9e92967499ae7e440ba10d7797712df` through exact root Git dependencies
and Git-source patches to their complete inventories. The core retains its
original sibling property macro. Native uses exact Apache Avro 0.22.0 and
neutral OCF Complete/native-Deflate; original upstream manifests stay intact.

The frozen `e44b5a73` reviewed root lock is 810 records (773 registry, 36 local, 1 Git),
SHA-256 `604bf1526dd667cf6aa54f5dca11ed0da97e8c7eef3c317c0ca023c46fa690cf`.
All 718 previous external identities/checksums remain; 56 registry and three
inventoried path packages are added. Allocator 0.2.2/0.3.0, existing source pins,
DF 55.1/Arrow-Parquet 59.3/object_store 0.13.2, affected Rust 1.95 minimum and
tested 1.98.1 remain unchanged. Both staged TMP graphs passed locked/offline
Darwin metadata; the initial unfiltered offline attempt failed on missing Wasm
cache and remains a non-pass. Exact source/application checks are recorded in
[the selection record](research/iceberg-application-dependency-selection-20261025.md).

Shared feature changes include Parquet encryption/ring, OCF Complete,
reqwest JSON, numeric serde, crypto RNG, Syn3 traits/visit and UUIDv7; Apache
Avro is new with snappy/zstandard. JSON/IndexMap/Tokio parking_lot and existing
ArrowAvro codec aggregate lists remain unchanged. The provider enables core's
empty `default` marker. Frozen `e44b5a73` passes the application compiler,
strict/selection and source-bound Complete/backend artifact gates, plus fresh
scoped compatibility on the qualified Host `27877ff8…` / Worker `d59e25dd…`
pair. The selection record owns exact commands, hashes, original stopped
attempts and native limits. Format constructor/source/P-C/W, complete capture
and row admission remain separate. At those qualified dependency sources the adapter still read selected JSON only;
no manifest/data/delete, Preview/SQL, remote or default-product authority is
granted by dependency qualification.

The later main synchronization at `8d80a574` retains both parents' identities
and edges, adding only three already selected main-local packages. Its root
lock is813 records (773 registry,39 local,1 Git), SHA
`37c8d213971c0ba1ec838442b7e6cc7cf744a5336d69e26d7d471d0de2dbc5ba`.
Fresh application/matrix/artifact/confined/native compatibility passes on the
new Host `5fc7c84d…` and the SHA-matched Worker `d59e25dd…`; closed unchanged
standalone harnesses retain explicit e44 evidence equivalence rather than a
new-run label. The selection record preserves exact gates, source scopes,
stopped attempts and both new native process cohorts. No table-row capability
is granted by this post-sync dependency qualification.

The subsequent main2e source `7c7d7f02`, root lock815/SHA `5d9093f8…`, now
passes newly executed application/selection, four independent modes and73-artifact
qualification. The new Saved Host `3db6a112…` / Worker `59f47251…` passes11
compatibility tests and scoped native checks, including source-FD zero and
normal Quit. A separate same-bundle Avro First rows Document supplement also
passes; minimum-window Raw scrolling remains excluded. [The current-source record](research/iceberg-application-dependency-selection-20261025.md#main2e-synchronization-verification--2026-10-27)
keeps exact commands, hashes and earlier partial results separate; this remains
dependency compatibility, with production table rows None.

### DuckDB read-only local development

`build-configs/duckdb-development.json` selects Parquet plus Host-leased DuckDB
Open/Metadata Preview, selected-table Preview and schema-qualified shared Query.
Generate is Parquet-only; Query-disabled selections filter the Query operation.
[ADR-0218](decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts the exact native dependency/private bridges and the narrow local native
C++ funding exception, with managed/source/Job contracts preserved. The
[verification record](research/duckdb-local-readonly-development-verification-20261027.md) binds the signed ARM row workflow to
`5f7b5c47` and integrated workspace/frontend results to `cf2f1997`; final
acceptance binds `cf2f1997b94702d893e80ba73150305c37620d65` and its actual gate records. Artifact minimum
26.0 is not execution on macOS 26. Intel evidence is compile/link+strict only.
Historical `b99d1001`, `005e7bb8` and `fe0bce50` results retain their own sources.
Native heap/RSS/read volume and hard-call deadlines remain unmeasured;
release/distribution and product promotion are separate. Real Browser Mock
recordings/consumers are an independent presentation change, not native proof.
DataFusion 55.1.0 / Arrow 59.3.0 remain unchanged.
The historical metadata and row App evidence is not relabelled as a build
from a later integration or documentation commit.

#### Current table source — scoped f985 native verification and passing matrix composition

Dependency#731 is merged asf81011db. Its exact23d9 compiler/release73/Saved-pair/
confined/native compatibility is recorded in the [dependency verification](research/iceberg-application-dependency-selection-20261025.md#mainca-synchronization-verification--2026-10-27).
These dependency results do not qualify ordinary Rows.

The661 table integration retains lock6153/815packages/774external/3320edges,
Rust1.95 minimum/tested1.98.1 and the existing engine pins. Its recorded Rust
component composition, source-static7/wire2/Host1, current frontend build,
2419 Bun tests and18 frontend selections are complete. The four byte-identical
marks mtime rewrites retain raw stat-false plus an independent content projection;
the actual post-Bun fullstat snapshot binds the next App build.

The original 661 Complete/backend/73-artifact proof is explicitly reused after
68 source hashes and the artifacts/fingerprints/markers match. Its fresh:false
remains an original compilation fact. The new f985 ordinary release-bin/App
chain compiles native Iceberg and binds the Saved Worker to that closure.
Affected native159/exact Host1, two actual confined tests and the
[finite native workflow](research/delta-iceberg-local-read-only-native-verification-20261027.md) pass with their actual sources.
The full 122-command matrix passes by explicit composition: commands0–59
actually passed at 4d6, then commands60–121 actually passed at 0bf72c90 after
the test-only Delta/no-query repair. The new62 calls exit0 in1136.133s; all
four guards pass. This is not a fresh whole-script execution, and earlier
failed/guard-stopped records remain unchanged. The final result SHA256 is
`1cdcf4e8b668aaf9bafcd7132de446438ee233c0e43e5c54450f48d881c6b571`.
App/native source remains f985; final PR review/publication is pending in the
[table plan](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27).
Worker tests may unify more codec features than the ordinary Iceberg-only
binary. Actual features/artifacts, not feature names or old dependency app
bytes, establish that cohort. Null/raw-Deflate is the finite admitted policy;
other compiled codecs gain no admission. No dependency/feature upgrade or new
remote/default-product authority is introduced by this status update.

### SFTP transport dependency (WP10a)

[ADR-0237](decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md) pins
this dependency. `prisena-core` depends on published `russh =0.65.0` with
default features disabled and only `ring`, which reuses the Host's existing
`ring 0.17.14`. Neither `rsa` (prerelease `rsa`/`pkcs1`, RUSTSEC-2023-0071) nor
`aws-lc-rs`/`flate2` is built. The lockfile adds 68 crates.io packages and
moves `ctutils` 0.4.2 → 0.4.7; no package is patched, so there is no
`third_party` inventory. The only prerelease, `ssh-key 0.7.0-rc.11`, is pinned
exactly by russh and is a recorded risk in the ADR. Licenses are permissive
(BSD-3-Clause notices in `THIRD_PARTY_NOTICES.md`). The SFTP codec is Prisena
code. The Driver is not wired into any application path; the Host graph gate
is unchanged. Choice of 0.65.0 over 0.64.1, the package list, the russh issue
handling and the harness evidence are in the
[WP10a verification](research/storage-browser-sftp-driver-verification-20261029.md).
Changing the pin follows the ADR's upgrade gate, including a complete passing
`spikes/storage-browser-sftp/run.sh --driver` (it exits non-zero on any failed
check) and an OSV query of every added or changed package.

## Commands

| Command | What it does |
| --- | --- |
| `bun run dev` / `npm run dev` / `./run-dev.sh` | One launcher: defaults to all nine current format plugins unless `PRISENA_BUILD_CONFIG` is set, checks native prerequisites, selects the pinned Bun and Rust toolchain, synchronizes locked frontend dependencies, builds the Worker, then `tauri dev` (app icon, Vite dev server and debug Host) |
| `bun run dev:browser` | Vite only; the Browser Mock proves presentation, never native behavior, and replays the recordings under `test-data/mock/` that only this dev server serves |
| `bun run build` | Frontend type check and Vite bundle into `dist/`, then `scripts/check-dist-assets.ts`: the bundle may hold no Browser Mock recording |
| `bun run app:build` | `tauri build --config src-tauri/tauri.bundle.conf.json`: release Worker sidecar, frontend, release Host and `Prisena.app` |
| `bun run worker:build` | `scripts/build-worker.ts`: the Worker alone (`--config <path>`, `--release`, `--sidecar`) |
| `bun run format-host:check` | `cargo tree` proof that the Host reaches no engine, format, Worker runtime or helper on both macOS targets, and the schema export nothing beyond the Host's packages and the plugins' wire crates |
| `bun run default-worker:check` | Worker feature surface, leaf closures and feature-selection tests/Clippy, alongside the standard workspace checks |
| `bun run orc-source:check` | Read-only verification of the maintained ORC snapshot, immutable published archive, complete inventory and exact patch; requires Python 3 and the original Cargo archive (cached or passed with `--archive`) |
| `bun run avro-source:check` | Read-only verification of the inventoried Arrow Avro source against its immutable published archive and exact patch |
| `bun run wire:write` | Export `schemas/*.schema.json` from the Rust wire types (`cargo run -p prisena-schemas -- write`), then render `src/generated/wire/` (`scripts/generate-types.ts write`) |
| `bun run wire:check` | Render both steps in memory and fail on any drift from the checked-in files |

### Local unwind payment controls

The runtime's optional unwind-payment slot adds a native control and a Weak
reference in the local handle. Prior component/control Layout witnesses do not
qualify those additions or their selected backend. Require their source/artifact
cohort and requested-Layout evidence before native P/W admission; test-profile
lifecycle success and fresh existing-caller compatibility do not substitute for
that proof. The historical existing-caller checks below used None profiles;
Hudi Preview selects Some. Current c0/f7 qualification is recorded in [the source record](research/hudi-mainf7-integration-verification-20261028.md); the finite local v6 COW/MOR scope has passed automated checks, native acceptance and final scoped review.
The [prior main66f checkpoint](research/hudi-cow-mor-integration-verification-20261028.md) retains its752c/83 execution, source and artifact labels.

The
[execution record](research/local-unwind-payment-proof-20261025.md) separates these gates.
The clean 122ef ordinary debug-Host/release-Worker build completes in 238.413 s;
its actual bundled Worker passes confined 7/1/2, with conformance 1 separately
in-process, followed by scoped existing-caller native compatibility. That build
and GUI evidence does not qualify the new optional controls or their allocator
backend for P/W admission.

### Optional local context Snapshot component

The [source-bound Snapshot record](research/local-live-read-context-snapshot-proof-20261024.md)
keeps the historical main638+22-path composition separate from fresh89f3befd
on main586a724a. Both explicitly run18 actual central-context component tests
and10 focused gates. From the ordinary WT5 checkout, using its existing target,
locked/offline graph and jobs1, the executed Snapshot command is:

```sh
cargo +1.98.1 test -p prisena-default-worker --lib --locked --offline -j 1 \
  --no-default-features --features plugin-parquet,query \
  --message-format=json-render-diagnostics snapshot_clone_candidate \
  -- --test-threads=1 --nocapture
```

The native-host units use Rust1.98.1 commit48a229cea, DataFusion55.1/Arrow59.3.
Historical Snapshot02 has417 artifact events/27 selected units; fresh89f
Snapshot01 has419 events/27 units/53 emitted files on the693-package a42 lock.
Its actual Tokio unit lacks parking_lot and DF-common lacks backtrace. Old53
artifact files are preserved before legitimate rebuilding; a workspace feature
union or another target cannot replace either unit's actual manifest. The first
compile failure and nonexistent SDK-feature command remain failures at their
original source. No profile/RUSTFLAGS/target-directory/MSRV workaround is used.
The historical standard13/workspace1,526/24 ignored record does not stand in for
fresh current-parent standards or the explicit Snapshot feature unit. Fresh
89f standard13 passes separately: workspace1556/24ignored/65suites and all26
Worker selections/strict; its complete record retains exact source/pair guards. A fresh
89f five-format pair builds in227.370s; confined Parquet7/Delta1/Iceberg2 and
separate operation conformance1 pass. Existing-caller native regression and
retained-Run/source-FD/normal-Quit cleanup pass. Those recorded production
adapters used None; their partial Snapshot evidence qualifies neither Hudi's
new Some candidate nor a complete Preview budget/provider. ADR-0206 remains
Proposed; Hudi's current source and pending gates are in the
[Hudi plan](HUDI_PLUGIN_PLAN.md).

The `bun run dev:browser` server also serves the
[design-system reference](../design/design-system/README.md) at
`/design/design-system/index.html`. It is never a build input;
`tsconfig.design-system.json` type-checks it with the frontend.

[ADR-0192](decisions/0192-share-bounded-parquet-protocol-primitives.md) shares
the unchanged published `polars-parquet-format =0.1.0` bounded Page-header
protocol through `prisena-parquet-admission`, while Parquet keeps its private
inspection facade and field recorder. Its footer preflight is a separate
protocol/count prerequisite; it enables no checkpoint or new row decoding.
The engine cohort, root lock and native permissions remain unchanged.

The helper's opt-in `physical` feature uses the same locked Parquet/Arrow
59.3 cohort and existing bytes/CRC/Snappy packages. It selects no experimental
feature or source patch. The development Delta plugin enables it for checkpoint
metadata; it is not the later streaming data-file row provider. Run
both helper feature modes when changing that interface; commands, exact
subset and resource contracts are in its
[guide](../crates/prisena-parquet-admission/README.md#physical-verification).
Pure-helper tests establish no native checkpoint acceptance.

The Delta leaf's optional checkpoints feature adds checkpoint/sidecar
state replay on that checked physical path. Its native plugin selects this
feature for complete metadata Open, with the same descriptor-backed input
and one existing semantic working reservation. The
[Delta guide](../crates/prisena-delta/README.md#optional-checkpoint-replay-p3b-3a)
owns the default/checkpoints and JSON-map feature test matrix. The native
Delta crate enables checkpoints in workspace checks; isolated leaf tests
must still explicitly select the feature. Verify both its default JSON-only
API and checkpoint mode.

[ADR-0186](decisions/0186-adopt-an-inventoried-checked-orc-reader.md) selects
the inventoried `third_party/orc-rust` snapshot through the root Cargo patch.
The application lock preserves the published DataFusion/Arrow cohort and all
other resolved packages. The snapshot retains published dependencies/features,
raises its declared Rust floor to 1.94 and has
an independent locked adversarial harness under `checks/`; the application
admits only its checked synchronous reader. Run source verification and that
harness when changing the snapshot or the metadata/row-reader handoff. The
original archive's checksum and complete reproduction commands are in its
[source guide](../third_party/orc-rust/README.prisena.md).

[ADR-0187](decisions/0187-adopt-an-inventoried-checked-avro-reader.md) selects
the inventoried `third_party/arrow-avro` 59.3.0 snapshot through the root Cargo
patch. It preserves the published manifests and all existing resolved package
versions. Only the synchronous OCF reader and five codec features are selected;
async/object-store and reader-schema resolution are outside this contract.
Run `bun run avro-source:check` and the independent locked `checks/` harness
when changing this source; its [source guide](../third_party/arrow-avro/README.prisena.md)
records archive identity, exact limits and commands.

[ADR-0196](decisions/0196-share-bounded-ocf-reader.md) shares the existing OCF
capture/schema/checked records in `prisena-ocf`, preserving Avro's public names
and selected Arrow Avro source. Its default features are empty; `checked-records`
and the five codec passthrough features are separate compilation gates. The
[shared guide](../crates/prisena-ocf/README.md#verification-on-real-integration)
lists light, checked, individual-codec and all-codec tests/strict Clippy. Run them
beside Avro/native-Worker regressions and the unchanged source/harness gates.
The lock change adds one local crate and preserves every registry identity and
dependency edge. Feature unification grants no caller codec/source authority.

[ADR-0194](decisions/0194-inventory-delta-provider-read-context-source.md)
inventories published deltalake-core 1.1.2 with a read-context source patch
selected only by its independent checks workspace.
[ADR-0207](decisions/0207-import-reconciled-delta-seed-through-official-core.md)
adds its process-only typed reconciled-seed import with NoStats/NoDV and actual
metadata activity. The root application graph
and Delta metadata-only capabilities are unchanged. Its
[source guide](../third_party/deltalake-core/README.prisena.md) records full
archive/patch identity, trusted-fixture limits and the independent Rust 1.95
floor; this does not change the application floor.

Run the independent gates from the repository root:

```sh
python3 third_party/deltalake-core/verify-source.py
python3 third_party/deltalake-core/checks/verify-cohort.py
cargo +1.98.1 test --manifest-path third_party/deltalake-core/checks/Cargo.toml --lib --locked --offline -j 1
cargo +1.98.1 test --manifest-path third_party/deltalake-core/checks/Cargo.toml --features checked-data --lib --locked --offline -j 1
cargo +1.98.1 fmt --manifest-path third_party/deltalake-core/checks/Cargo.toml -- --check
cargo +1.98.1 clippy --manifest-path third_party/deltalake-core/checks/Cargo.toml --all-targets --locked --offline -j 1 -- -D warnings
cargo +1.98.1 clippy --manifest-path third_party/deltalake-core/checks/Cargo.toml --features checked-data --all-targets --locked --offline -j 1 -- -D warnings
```

The optional `checked-data` proof (ADR-0195) also exercises the shared SDK and
owned physical helper; run their workspace tests and strict Clippy, including
both default and `--features physical` helper modes. Its 28 exact root proof
identities include the approved Delta/JSON leaf paths and three fixed
feature-edge expansions. The Delta leaf's optional checkpoint checks must
explicitly select `checkpoints`, as its [guide](../crates/prisena-delta/README.md)
requires. Historical source c0bfc520 on merged b6f56ed8 passed 42 default / 71
checked-data tests; multipart source 10352527 on the private 9f684e81 base passed
43/72 and both strict/source/cohort/format gates. The main-based source candidate
90e3cd56 preserves all21 final private source files. Fresh main-based99f539a5
passes default43/checked-data72, both strict modes and source/cohort/format gates.
Independent Standards and Spec reviews at 3b954a9b each report 0 actionable
findings. B1 merged in [#716](https://github.com/prisena/prisena/pull/716) as
60a5a67cd9b53ff80c13471d41f460734fb1433c, with the reviewed 56a0951b tree.
The [typed-seed proof](research/delta-typed-seed-proof-20261024.md) separates
those histories and the remaining production/native admission.

The later [execution-controls source proof](research/delta-execution-controls-proof-20261024.md)
binds f4724337 directly to actual main6fa21acf: default43/checked-data82
(zero ignored), both strict modes and all nine independent gates pass. It adds
excluded execution-Arc/rebuild/error ownership seams and pure requested-Layout
components, selected only by the same checks workspace. The broader native
Scalar/layout gate stays false; known-lock arithmetic is not a std allocator
witness or total native P/W. No root/SDK dependency, floor, capability or native
application change is included. Preserve the historical private42/81 traces and
current43/82 results as distinct evidence; the new record gives exact commands.

The separate [Delta JSON key-policy proof](research/delta-json-key-policy-proof-20261024.md)
records neutral18 and Delta64 tests in six explicit no-checkpoint serde feature
modes, with strict/format/diff gates at d6bc3c71. Actual serde_json library
`compiler-artifact` features and RawValue/Number reference behavior are checked
for each test unit; a broad workspace metadata feature union is not an executed
unit's feature proof. Feature-on command arguments select test cohorts only and
add no production dependency/feature. The six fix files remain byte-identical
at aligned088d2162 on actual main804761b2; the16 gates were not repeated for that
parent alignment. At owning-doc source00882673, 34 checkpoint/OCF/Avro/helper
checks and both actual Complete OCF cohorts pass. At2f33c38e, all13 standard
gates pass, including workspace tests/strict checks and the full22-selection
Worker matrix. A separate ordinary release-Worker/debug-Host build selects
Parquet/ORC/Avro/Delta with Query and existing Parquet generation; eight paired
Worker tests and native four-format regression pass. The proof pins both new
binaries and records retained Run evidence, zero source handles before Quit
and independent process retirement. The preserved #719 pair is unchanged. A later separate cohort completes its
native400×270 presentation gate; full native row budgeting remains outstanding.

[ADR-0208](decisions/0208-normalize-checked-iceberg-records-through-inventoried-sources.md)
inventories the complete official Iceberg core 0.10.1/property macro and
DataFusion provider 0.12.0 workspaces. Only their independent
`third_party/iceberg-rust/checks` workspace selects checked normalization and
actual execution-bound metadata-reader injection. Source 7f647ac4 is based on
merged B1 #716 at 60a5a67c; all 583 source files and modes equal the historical
4dc795c0 proof. Root dependencies, Rust floor and capabilities are unchanged.
The [source guide](../third_party/iceberg-rust/README.prisena.md) owns exact
archive arguments, source/cohort/format gates and independent commands:

```sh
env -u CARGO_TARGET_DIR cargo +1.98.1 test --manifest-path third_party/iceberg-rust/checks/Cargo.toml --lib --locked --offline -j 1
env -u CARGO_TARGET_DIR cargo +1.98.1 clippy --manifest-path third_party/iceberg-rust/checks/Cargo.toml --all-targets --locked --offline -j 1 -- -D warnings
env -u CARGO_TARGET_DIR cargo +1.98.1 metadata --manifest-path third_party/iceberg-rust/checks/Cargo.toml --locked --offline --format-version 1 --filter-platform aarch64-apple-darwin
```

The source guides' historical 22-test compiled proof remains distinct from
fresh verification on 7f647ac4. On actual merged parent 60a5a67c, the new-parent
22-test suite (zero ignored), strict checks, source/cohort, nine verifier refusal
cases, 16-source format and actual host metadata/artifact proof all pass. All
five gate records preserve equal 588-entry source pre/post snapshots and prove
46 exact engine units/features. Independent Standards and Spec reviews at
04232785 each report 0 actionable findings. Normalization merged in
[#717](https://github.com/prisena/prisena/pull/717) as
752d24d504de030c4713e9ad0a68a96e5ba50278 with the reviewed 75c643 tree.
The [normalization proof](research/iceberg-checked-normalization-proof-20261024.md)
records this status. Complete OCF bridging, production constructor/source/task
admission, physical/delete readers and native plugin adoption remain separate.

The independent harness also contains a private Complete OCF-to-Value consumer.
Main-based source 62c497aa is on actual merged normalization #717 at 752d24d5,
following merged B1 #716 at 60a5a67c. All 13 bridge source paths/modes equal final
private df218968. The frozen source guides record historical 40 null / 41
native-deflate tests, strict modes and 54/60 actual artifact acceptance; these
results remain separate from fresh verification at 9205ed81 on the new parent. Add
`--no-default-features --features native-deflate` to the independent commands
above for the second mode. Exact source/artifact gates and separate metadata/
compiled feature profiles remain owned by the source guide.

Fresh verification at 9205ed81 on this actual parent passes 40 null / 41 native
tests with zero ignored/filtered, both strict modes, source/full-lock cohort,
format and actual accepting-build/artifact/layout gates. All 29 commands exit 0
with equal whole-source/owning-doc pre/post; 46 engine units/features, seven
locals, 421 lock records and 32 controls pass. Each mode rebuilds the actual OCF
library and explicitly reuses the other 53/59 artifacts in the warm target.
Independent Standards and Spec reviews at 0fb5c684 each report 0 actionable
findings. The bridge merged in [#718](https://github.com/prisena/prisena/pull/718)
as 3c2b251f91480cd41e47f04689627993089d0835. The
[bridge proof](research/iceberg-complete-ocf-bridge-proof-20261024.md) keeps the
initial 37/38, matrix 40/41 and real writer-Drop RED/GREEN history separate.
Its 96 MiB constructor / 512 MiB original reservation are finite trusted-fixture
scopes with excluded warm bootstrap. Production bounds, application dependency/
SDK adoption, native source activity and physical/delete readers remain separate.

Offline runs require the locked packages to be cached. Each excluded harness
owns its normal target directory; its passing checks do not accept a native
Preview/Query workflow or a production checked reader.

`tauri.conf.json` runs `bun run icon && bun run scripts/build-worker.ts && bun run dev:browser`
before `tauri dev` and `bun run icon && bun run scripts/build-worker.ts --release --sidecar && bun run build`
before `tauri build`. `run-dev.sh` builds the
Worker before starting the CLI because `tauri dev` waits only about three
minutes for its development server and a cold Worker compile can take longer;
the hook's second build is then a Cargo no-op. When `PRISENA_BUILD_CONFIG` is
unset, the launcher exports `build-configs/all-formats-development.json` for
the Worker build, Tauri hook and Vite. An explicitly set configuration is
preserved. Direct Tauri, Worker, frontend and browser-preview commands retain
the product fallback described below.

The three native development entry points work without a prior `bun install`.
`run-dev.sh` reads the exact Bun version from `package.json`. It uses a matching
active Bun, or reuses/downloads the official macOS release into the ignored
`.scratch/dev-tools/bun-<version>/bin/`, verifies its version and prepends that
directory to the launch's PATH. It does not replace the global Bun or edit shell
profiles. Downloads require `curl` and `unzip`, included with macOS; a failed
download or version mismatch stops startup and removes its temporary files.
The Tauri CLI runs with `bun run --bun tauri`, so a separate Node installation
is needed only when choosing the `npm run dev` entry point.

Install Rust/Cargo through `rustup`, Xcode 26.4+ and a compatible `protoc` before
the first native launch ([requirements](../README.md#requirements)). The launcher
checks Cargo, `protoc` (or the executable selected by `PROTOC`) and Xcode's
`actool` before downloading Bun, then invokes Cargo so rustup prepares the
toolchain/components in `rust-toolchain.toml`
without changing the user's default toolchain. First-launch toolchain and
registry downloads need network access. A missing prerequisite or failed
preparation stops before the Worker or Host starts.

`run-dev.sh` runs `bun install --frozen-lockfile` on every launch, including
when `node_modules/` already exists. This picks up newly locked dependencies
after a pull or branch switch without changing `bun.lock`. An installation
failure stops startup before the Worker build and preserves Bun's diagnostic.
For direct frontend or bundle builds, run `bun install --frozen-lockfile`
after changing the checkout's dependencies as shown in the quick start.

## Selection

A build configuration is `build-configs/<name>.json` (`prisena-build-selection-v2`):
`plugins` (nonempty, each declared by `plugins/formats/<id>/plugin.json`),
`formats: []`, `query`, `generate` (a subset of `plugins` whose manifests
declare the `generate` capability) and an optional boolean `testControls`
(default false). `testControls: true` compiles the Worker's
`query-test-controls` feature, which makes the shared Query executor honor the
`/* prisena-test:hold */` and `/* prisena-test:fail */` comment directives used
for cancellation and failure checks; only the `*-development.json` configurations
set it, and `tests/build-selection.test.ts` asserts the product default never
does. The shared build tools fall back to `build-configs/default.json`:
the full `parquet` plugin with Query and Generate. The native development
launcher (`bun run dev`, `npm run dev` or `./run-dev.sh`) instead selects
`build-configs/all-formats-development.json` when `PRISENA_BUILD_CONFIG` is
unset: all nine current plugins, Query, Parquet Generate and `testControls`.
This combines existing development profiles; each plugin retains its documented
sources, limits and source-bound native acceptance. It does not qualify a new
combined native profile or promote development formats into the product.
Choose another configuration with
`PRISENA_BUILD_CONFIG=<path>`, which both Vite and `scripts/build-worker.ts`
read; the script also accepts `--config`. Both parse it with the one
`scripts/build-selection.ts`, so the halves cannot disagree.

| Configuration | Selection |
| --- | --- |
| `default.json` | `parquet` with Query and Generate: the shipping product |
| `all-formats-development.json` | Native development launcher's default: `parquet`, `csv`, `orc`, `avro`, `delta`, `iceberg`, `paimon`, `hudi` and `duckdb`, Query, Parquet Generate and `testControls`; existing per-plugin scope and acceptance apply |
| `parquet-development.json` | The default selection plus `testControls` |
| `hdfs-development.json` | Explicit `parquet` development source with `hdfsFundedCapture`, Query, Parquet Generate and `testControls`; the HDFS slice is metadata Open/retained evidence only and still requires explicit protocol opt-in plus complete source/native qualification. Query selection does not admit HDFS Preview/SQL; test barriers are a separate default-off Cargo feature |
| `parquet-preview-no-query-development.json` | `parquet` without Query or Generate, plus `testControls` (Query compiled out, so the controls are too) |
| `csv-development.json` | `parquet` and the `csv` document plugin, Query, Parquet Generate and `testControls` |
| `orc-development.json` | `parquet` and the read-only `orc` plugin, Query, Parquet Generate and `testControls` |
| `avro-development.json` | `parquet` and the read-only `avro` OCF plugin, Query, Parquet Generate and `testControls` |
| `delta-development.json` | `parquet` and finite local read-only `delta`: Document Rows, bounded logical Preview and held Parquet footer inspection; read-only SQL is advertised when Query is enabled. Scoped native workflow is verified at f985 and the full feature matrix passes by explicit source composition; final review/publication remains pending. Generate remains Parquet-only; `testControls` support development Query checks |
| `hudi-development.json` | `parquet` and finite local Hudi v6 COW/MOR Open/Preview/Query. Currentc0/f7 checks are [complete and reviewed](research/hudi-mainf7-integration-verification-20261028.md); prior752c/83 acceptance stays source-labelled. Held base-file footer pages (`hudi.physical`, 2026-10-28) came later and have Rust, Host and confined checks only. Generate is Parquet-only; development controls remain selected |
| `duckdb-development.json` | `parquet` and Host-leased local read-only DuckDB catalog/selected-table Preview/schema-qualified shared Query. Final qualified scope `cf2f1997b94702d893e80ba73150305c37620d65` and source-bound ARM/native + integrated automated records are in the [verification record](research/duckdb-local-readonly-development-verification-20261027.md); native C++ funding exception is local-development only. No native RSS/read-volume bound or Intel runtime/release claim. Generate stays Parquet-only. |
| `iceberg-development.json` | `parquet` and finite local read-only `iceberg`: current-Snapshot Complete metadata, labelled JSON compatibility, Document Rows, bounded logical Preview and held Parquet footer inspection; read-only SQL is advertised when Query is enabled. Scoped native workflow is verified at f985 and the full feature matrix passes by explicit source composition; final review/publication remains pending. Generate remains Parquet-only; `testControls` support development Query checks |
| `format-development.json` | `parquet`, `orc` and `avro`, Query, Parquet Generate and `testControls`; combined local acceptance |
| `paimon-development.json` | `parquet` and local `paimon` Open/Metadata Preview/finite logical Data Preview/Query through five Functions. The512 MiB/K1, thread1/partition1/batch256 local development profile has [finite native acceptance at4719](research/paimon-finite-local-read-only-native-acceptance-20261027.md), with separately labelled Rust/wire/confined evidence. A sixth Function, `paimon.physical` (held data-file footer pages, 2026-10-28), shares that profile and has Rust, Host and spawned confined checks but no native acceptance. Query-disabled selection keeps five Functions including Preview. Generate applies only to Parquet; controls remain development-only. Unlisted profiles, remote/write/catalog and release scope remain outside this acceptance. |

Iceberg raw projections keep at most 8 KiB of original source per UTF-8 window.
Representable windows display original JSON; legal DEL/C1 bytes that Code cannot
represent use explicitly labelled continuous hex, at most 16 KiB, with the same
source offsets/boundaries. The 22 automated gates at 267f430b remain historical
for that revision. The corrected raw follow-up passes all 23 listed commands:
workspace at 8dc8fbb6, and style/remaining checks at test-only a9ec61e9 as bound
in the migration ledger. The workspace suite was not rerun after the equivalent
test iterator change. Recorded checks on main6fa21acf at984db983 pass workspace1548
(24 existing ignored), strict Clippy, the26 Worker matrix, wire/registration and
format gates. A new paired build from305cd0f5 passes confined/functional native,
three-theme hex and normal cleanup. A later third process cohort at that same
pair passes native400×270 presentation and normal cleanup. A fresh ordinary
37454827/main638 build succeeds in206.375s and passes confined Parquet7/
Iceberg2 and scoped selected-member/raw/Parquet/retained-Run/normal-Quit smoke.
The source-bound record pins the two distinct pairs; this fresh smoke does not
replace the earlier305 minimum measurement or historical984 automated gates.
The [source-bound record](research/iceberg-json-native-verification-20261024.md)
keeps those identities and historical runs separate.

```sh
bun run dev # all current format plugins
PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run dev
bun run worker:build --config build-configs/csv-development.json
```

The two halves of one selection:

- **Vite** (`vite.config.ts`) reads the plugin declarations from the generated
  `src/formats/frontend/manifests.generated.ts` and defines
  `__PRISENA_PLUGIN_SELECTED_<ID>__` for every declared plugin plus
  `__PRISENA_QUERY__` and `__PRISENA_GENERATE__`; the generated
  `src/buildSelection.ts` turns them into the selected manifests, and
  unselected plugin frontends resolve to empty stubs.
- **Cargo** (`scripts/build-worker.ts`) builds
  `cargo build --locked -p prisena-default-worker --bin prisena-default-worker
  --no-default-features --features <list>`, where each selected plugin adds
  `plugin-<id>`, `query: true` adds `query` when a selected plugin declares
  Query, and a nonempty `generate` adds `generate`. Unknown plugins fail.
  Because the one binary compiles one `generate` feature, `generate` must list
  every selected plugin that declares Generate, or none of them.

The Worker's `default` feature is the non-shipping lifecycle adapter used by
workspace unit tests. Each plugin feature enables only what its adapter needs
(`plugin-parquet` also adds the Parquet writer when `generate` is on).
`bun run format-plugins:write` (`scripts/format-plugins.ts`)
generates `crates/prisena-default-worker/src/plugin_factories.generated.rs`,
which compiles each adapter behind its `plugin-<id>` feature with the manifest
facts it describes and the trait of its declared Functions it implements; the
generator refuses a declaration without its feature
line, and `default-worker:check` keeps the feature set equal to the declared
plugins.

## Generated wire types

Every type that crosses the WebView boundary is defined once, in Rust, and
derives `schemars::JsonSchema`
([architecture](ARCHITECTURE.md#types-across-the-webview-boundary)).
`crates/prisena-schemas` lists the root types (`src/registry.rs`) and writes
one draft-07 schema per root under `schemas/`; `scripts/generate-types.ts`
turns them into `src/generated/wire/types.ts` and the standalone ajv 8
validators in `src/generated/wire/validators.ts`. The generator's two tools,
`json-schema-to-typescript` and `ajv`, are pinned development dependencies;
the validators need no runtime package and compile nothing at runtime. All
three outputs are checked in and never edited by hand. After changing a Rust
wire type run `bun run wire:write` and commit `schemas/` and
`src/generated/wire/` with it; `bun run wire:check` and the
`prisena-schemas` unit tests fail on drift.

## Browser Mock recordings

`test-data/mock/documents/<plugin>/` holds real Worker replies recorded by the
Worker crate's ignored `record_browser_mock_payloads` test, named by an
`index.json` of the Rust type `BrowserMockDocumentIndexV1`. Vite's dev server
alone serves them, read-only, under `/__prisena-mock/` (the
`prisena-browser-mock-recordings` plugin in `vite.config.ts`); `bun test`
serves them the same way through its preload (`bunfig.toml`,
`tests/browserMockRealm.ts`). Every build defines `__PRISENA_BROWSER_MOCK__`
false, which removes the loader, and `scripts/check-dist-assets.ts` fails a
build output that holds a recording's name or bytes, any `.bin` file or the
recordings' path. `bun run build:bundle` runs it on `dist/`, and
`bun run frontend-selection:check` on every profile it builds.

## Development performance line

Vite's dev server (`bun run dev`, `bun run dev:browser`) defines
`__PRISENA_DIAGNOSTICS__` true (`vite.config.ts`), so each Workbench
Window's Status Bar shows one performance line: the last Open, Preview or
Query attempt's measured stages and the Worker's own timing, and the last
second of that Window's rAF callbacks ([diagnostics](PLUGINS.md#shutdown-and-diagnostics)).
`rAF/s` counts callback opportunities, not compositor frames or screen refreshes.
The line keeps timestamp precision (displayed to two decimal places) for p95/max
intervals and retains the absolute >16.7, >33 and >50 ms counts. `ref` is the
median of at least 20 positive callback intervals from at most the
last ten seconds / 1,024 intervals; `>1.5×ref` counts longer intervals in the
latest second, not dropped display frames. This observed reference is not a
display's advertised refresh rate. Visibility, focus and resize events reset
it; otherwise old intervals age out, including after a cross-screen move that
produces no such event.
The median resists both short-interval timing jitter and isolated stalls;
using a low percentile can classify ordinary 5-ms intervals as relatively
long when a 240-Hz trace also contains 3-ms intervals. A sustained cadence
change eventually changes this reference, so it remains an observation rather
than a fixed frame budget.
Clicking the line or pressing ⌥⌘P hides or shows it for the session; a
hidden line runs no animation-frame loop, and nothing is persisted.
`PRISENA_DEV_STATUS=0` defines it false for a dev server, for a native
acceptance or a baseline that must not run it:

```sh
PRISENA_DEV_STATUS=0 bun run dev
```

Every build (`bun run build`, `bun run app:build`, `tauri build --debug`)
defines it false. Rollup then removes everything under `src/diagnostics/`
from the bundle; `bun run frontend-selection:check` fails a profile that
renders any of it. Only the line's message catalog entries and its few CSS
rules remain. Browser Mock numbers measure presentation only.

<a id="experimental-native-high-refresh"></a>
### Native high refresh

Both macOS development and release builds expose **Settings → Appearance →
Prefer high refresh rate**. The native Application Settings Document persists
this choice. Restart Prisena to apply a change: every Workspace and Editor
Window created in that process uses the same frozen startup choice, including
warm Editors. The default is off, preserving WebKit's system policy. Turning
it off and restarting restores that policy. The retired
`PRISENA_EXPERIMENTAL_HIGH_REFRESH` variable has no effect.

`src-tauri/src/webview_frame_policy.rs` detects WebKit's private feature API and
only changes `PreferPageRenderingUpdatesNear60FPSEnabled`. Startup freezes the
choice before page creation; each WebView applies it on the main thread with
readback and verified rollback on failure. A fresh, unmodified `WKPreferences`
supplies the system baseline. View identity/attempt fences reject stale work.
Missing support and failed applications do not block startup or discard the
saved choice.

Settings separates the saved choice from the latest native policy check.
Changing it shows **restart required**; returning to the startup value cancels
that requirement. Refresh rechecks the startup policy, not the future saved
choice. Native testing established that live flag readback alone is insufficient:
an existing page can keep its earlier cadence in either direction. The app
therefore does not reload documents, spoof display/visibility state or insert
animations to try to force live scheduling. Applied confirms the requested
startup preference, not a delivered frame rate.

This private API is available in release builds under
[ADR-0176](decisions/0176-support-a-persisted-high-refresh-preference-on-macos.md).
Its compatibility must be rechecked on macOS updates. It does not satisfy
Apple's public-API-only App Store rule; local release-build acceptance is
separate from signing, notarization and distribution. No display setting,
Safari preference, background-throttling policy, Tauri permission or Worker
contract changes. Higher callback cadence can use more energy.

Compare off and on after separate launches of the same build, on the same
display and power mode.
Measure idle callback cadence, Document/Preview/Query scrolling and
splitter/column dragging. Repeat in an Editor, at minimum size, after
hide/restore and display moves. Freeze source/build and diagnostics state;
collect no accessibility or DOM snapshots during a timing arm. Browser Mock
cannot verify this native policy. An 8.33-ms rAF interval is approximately
120 callback opportunities/second, not a promise that every frame reaches the
screen. The normal release build still excludes the development status line;
its Performance capture provides bounded callback-interval evidence.

See [Application Settings](APPLICATION_SETTINGS.md#high-refresh-policy),
[recorded acceptance](LOCAL_ACCEPTANCE.md), the
[WebKit interface request](https://bugs.webkit.org/show_bug.cgi?id=294338),
[private preferences header](https://github.com/WebKit/WebKit/blob/main/Source/WebKit/UIProcess/API/Cocoa/WKPreferencesPrivate.h)
and [Apple's rule 2.5.1](https://developer.apple.com/app-store/review/guidelines/#software-requirements).

## Where the Worker lives

The Host resolves its own executable (following symlinks) and uses the
sibling `prisena-default-worker`:

- development: `target/debug/prisena` beside `target/debug/prisena-default-worker`;
- bundle: `Prisena.app/Contents/MacOS/prisena` beside
  `Contents/MacOS/prisena-default-worker`.

`--sidecar` copies the release Worker to
`src-tauri/binaries/prisena-default-worker-<target triple>` (gitignored), and
`src-tauri/tauri.bundle.conf.json` declares it as `bundle.externalBin`. The
sidecar is declared only in that overlay because Tauri's build script requires
and copies every declared sidecar on every Cargo build; a base declaration
would break `cargo check`/`test` on a fresh checkout and overwrite the debug
Worker. The PATH, a plugin directory and renderer input are never searched.

## Build identity

`crates/prisena-format-plugin-contract/build.rs` computes `PRISENA_BUILD_ID`:
the first 16 hex digits of a SHA-256 over the relative paths and contents of
that crate's `Cargo.toml`, `build.rs`, `src/`, `proto/` and `build_support/`, plus ADR-0249's
explicit Reader quote source closure, in sorted order,
never times or absolute paths. Host and Worker both compile it as `BUILD_ID`,
beside `WORKER_PROTOCOL_VERSION`.

Operation diagnostics ([ADR-0164](decisions/0164-preserve-bounded-operation-diagnostics.md))
extend the protobuf failure message and generated WebView error types. A proto
change must preserve the descriptor check in this build script: regenerate with
the reference protoc 33.4, review its updated `EXPECTED_DESCRIPTOR_SHA256`, then
run `bun run wire:write`. The native-only Reader range grant/supply adds no
WebView DTO or secret field: its private protobuf descriptor is regenerated
through that same pinned procedure, and both processes require rebuilding.
The Reader quote closure is enumerated in the shared build-time
`build_support/source_identity.rs` helper: non-secret HDFS
configuration, NN, file-observation and mapped-storage sources/manifests, and the
Reader startup/serve/funding sources (including source tests), and the auth
leaf's private Reader-supply payment contract. It binds the
actual measured payment/NN-controller/result/partition layouts to the same
selected source/pin interpretation on Host and Reader, without adding a Host
Cargo dependency on the Worker runtime, mapped-storage or DN. It does not attest
an executable or an executing compiler override. Runtime internals/allocator
residual and native source/artifact qualification remain separate. The Proto
file and its expected descriptor hash are unchanged by HD-12.

HD-13 CP1 adds the actual Core connection wrapper, ControlArc/runner/closed
runtime, original reading/native startup accounting, source/capsule owners and
closed native qualification module to that source closure. Required selected
files must exist; directory watches include newly added implementation files.
The same helper is used by build.rs and in-crate source-mirror unit tests for
missing files and content changes. It reads source without adding a Contract or
Host Cargo dependency on Core, Worker runtime, DN or mapped storage. The native
qualification remains closed; this identity change requires fresh paired
artifacts and does not supply new platform, source, payment or C1/C2 evidence.

The subsequent paid-lanes checkpoint requires the actual lanes/platform source
files and also hashes the repository-root `Cargo.lock`, `Cargo.toml` and
`rust-toolchain.toml`. Thus changing the locked Tokio graph or its declared pins
changes this source identity. This is not proof of the executing compiler,
features, SDK or installed kernel, and it grants no platform qualification.

The native Session checkpoint includes the full selected Host, Worker runtime
and DefaultWorker source directories, plus Core's HDFS funding, access and
browser-activation directories. This covers the actual native base owners,
owned outcomes, generated adapter composition and original Open caller rather
than only their entry facades. Newly added modules change the identity; required
owner implementations cannot disappear or be replaced by symlinks. Overlapping
required-file and directory selections are sorted and hashed once. Source-mirror
regressions exercise missing implementations, changed contents and new modules.
This closes a source-identity omission; it supplies no payment, positive Source
profile or native acceptance.

The original Host-base integration also watches the complete Core HDFS-account
implementation directory and requires both the actual original-payer adapter and
the Host connection-body keeper. Their contents and newly added account modules
change the identity; removing either selected implementation refuses the build.
The same source-mirror tests cover these owners without granting native authority.
The complete Core Host implementation and Tauri command sources are also watched,
including their manifest/build facade, so future current-response modules cannot
be omitted from the same caller identity. This binds source only; current-response
payment and native ownership require their independent gates.
The actual Core `source_authority.rs` facade and captured-copy implementation
directory are selected too: their shallow Reader-alias classification and sealed
metadata backing determine the original native payment. The facade and
`captured_copy/store.rs` are mandatory; changed contents, missing files and new
implementation modules are covered by the same source-mirror regressions.

The independent source exports additionally include Core's `retained.core`
controls and the actual App's `retained.ui` response recipe, beside
`reader.ui.metadata`. Type and direct-construction rows are descriptive;
only named future destinations enter the same original future envelope. The
App compares the complete actual metadata and retained recipes before native
entry. Normal and barrier artifacts remain independently generated and checked;
the source-only CLI initializes no App, Window, credential or Source authority.
Matching quantities and fourteen operation/kind profiles do not establish native
acceptance.

The HDFS development quantity collector reuses `parseBuildSelection` and
`workerFeatures` from the production build scripts. Its default is
`build-configs/hdfs-development.json`, including that configuration's
`query-test-controls`; it does not maintain another feature list. The explicit
barrier variant adds only `hdfs-reader-test-barriers` and has its own generated
table and source-data hash:

```sh
python3 scripts/native-source-layouts.py --write
python3 scripts/native-source-layouts.py --write --barriers
python3 scripts/native-source-layouts.py
python3 scripts/native-source-layouts.py --barriers
```

The actual Worker `--native-source-layouts` and independent Core example export
quantities, not peer-supplied prices. Their source-feature report/hash includes
Query, Generate, funded capture, Query test controls and the barrier bit. Source
implementation closure is limited to the actual sole-Parquet development
selection. The production Core example's `--verify-source-selection` and the
same built Worker's `--verify-native-source-profiles` call the real private
selectors; the latter checks all fourteen operation/kind profiles and rejects
foreign digests. These tools issue no original, account, task, credential or
source authority and establish no paired native acceptance. Instrumented
libtest layouts and mixed dependency-feature cohorts remain strict refusals.

Contract-source changes update `BUILD_ID`; rebuild the Host and Worker together. The additive diagnostic fields retained protocol v2.
The descriptor lane ([ADR-0165](decisions/0165-deliver-local-sources-to-workers-as-opened-descriptors.md))
changed what a local grant means, so it is `prisena-worker-protocol-v3`; the
output grant's descriptor ticket ([ADR-0166](decisions/0166-deliver-generation-output-parents-as-opened-descriptors.md))
and sandbox extension ([ADR-0167](decisions/0167-confine-each-worker-process-with-a-seatbelt-profile.md))
joined v3 before any release. The control-message budget of 2026-10-04
([plugin guide](PLUGINS.md#the-job-channel)) changed contract bounds and the
operation contract's semantic revisions, not the descriptor, so it stayed v3.

Optional native Open `localFileReadLease` policy changes the Rust operation
catalog and adds the `declared-local-file-read-lease-admission` semantic revision.
The native source declaration's optional `native.fileReadLease` is generated
into the SDK manifest; the eight existing plugins emit `None`, while the
DuckDB local development plugin declares its exact lease policy. Regenerate with
`bun run format-plugins:write` and `bun run wire:write`. No protobuf source grant,
WebView request or sandbox profile is widened; protocol stays v3. The exact
contract/build identity changes, so native acceptance requires a fresh paired
Host/Worker build. Synthetic lease tests and the excluded descriptor-path
experiment do not qualify a production DuckDB selection.

Local table-root read-only extensions
([ADR-0189](decisions/0189-grant-local-table-roots-read-only-worker-extensions.md))
add the private `LocalSourceAuthority.sandbox_extension` token and re-pin the
protobuf descriptor. The exact build identity changes and paired Host/Worker
rebuilds are required; protocol remains v3. Standalone file grants still carry
only their delivered descriptor and must not carry a source-tree token.
The subsequent executor/scheduling implementation upgrades the existing
scheduling semantic revision to v2 (Window rotation within each class), and
the SDK's Query settings profile to `settings.datafusion.<format>.v2` for the
required `executorThreads` snapshot value. No protobuf shape or lifetime rule
changes: protocol stays v3. Rebuild the Host and Worker together for these
catalog and contract changes. The development CSV selection declares the same
five engine settings as Parquet.

Shared Query resources add the 22-setting catalog, typed policy-ACK status and
Run envelope `prisena-query-run-envelope-v2` (ADR-0169); the Run Evidence
budgets grow the catalog to 24 settings and the envelope to
`prisena-query-run-envelope-v3` (ADR-0181). The locked descriptor
and operation semantic revisions change the exact build identity. Protocol
remains v3 because build/descriptor admission already requires exact equality;
rebuild paired Host/Worker together. New resource keys default null in existing
local V6/portable V5 documents; supported legacy V5/V4 inputs preserve those
defaults through the read-only migration. The Query engine's v2 settings profile
is unchanged.
The Query-only resource controls use `queryJobs` scope even though their effect
is `nextAdmission`. Correcting this scope changes the verified catalog hash and
build identity, requiring another paired build; it changes no protobuf shape,
settings ranges, engine profile or resource-enforcement behavior.

Source-v10 adds bounded directory markers to the Worker description and
separates `tableWithMetadata` picker intent from directory target shape.
Document file size/source time may be omitted, and native chooser requests and
cancellation use regenerated Rust wire contracts (ADR-0190). Rebuild paired
Host/Worker for this contract change; protocol v3 remains unchanged.

Source-v11 adds the `capturedCopy` source kind
([ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)):
the private `SourceAuthority.captured_copy` scope re-pins the protobuf
descriptor, the operation catalog gains `capturedCopyRead` (regenerated
`worker-description-v1` schema and WebView wire types) and the operation
contract adds the `captured-copy-read-only-unnamed-descriptor-source` semantic
revision. Every declaration states the new version; none declares the new
source yet. Rebuild paired Host/Worker; protocol v3 remains unchanged.

There is still no separate plugin version negotiation.

This is the identity of the enumerated contract/Reader sources, not of the whole
application or Worker executable. Root lockfile/manifest/toolchain declarations
and the selected Reader implementations are included; other implementation files
and feature flags such as `query-test-controls` do not by themselves change it.
Development commands build the Worker for the selected configuration
before launching the Host; Cargo freshness and paired bundle construction own
implementation freshness. Directly running old artifacts does not gain that
guarantee merely because their contract identities match.

At application start the Host runs `prisena-default-worker --describe` once
(empty environment, `/` as working directory, 1 MiB output, 10 s). It prints
`{buildId, protocolVersion, plugins: [{id, formatId, providerId, targetKind,
targetShape, recognition, functions, operationCatalog}]}`; the Host logs one
`prisena format worker:` line naming
the binary, the build and the admitted plugins. Outcomes:

- binary missing or not describable: the capability-directory root fails
  (`missingWorkerArtifact`, `workerLaunchFailed` or `workerProtocolFailure`)
  and the log names the expected path and the rebuild command;
- another build or protocol: every described plugin is published as
  `failed`/`repairRequired` with `workerIdentityMismatch` and subject
  `worker-<worker id>-host-<host id>`; the log says to rebuild;
- an invalid identity or derived provider, a Function outside the plugin's
  format, a missing Open or recognition Function, an invalid operation catalog
  or invalid recognition refuses only that plugin, also as `repairRequired`.

Each process later proves the same identity, the plugin, the fresh nonce and
epoch, and exactly the described catalog in its startup Hello; see
[Start, Hello and epochs](PLUGINS.md#start-hello-and-epochs). The Host describes only
once, so restart the application after rebuilding the Worker; a changed
catalog is refused with a restart instruction instead of being adopted.

## Not verified

The build identity detects mixed Host/Worker builds; it is not tamper
resistance. Code signing, notarization, Gatekeeper acceptance, an x86_64 or
universal bundle and distribution remain separate, unpassed gates.

## Runtime experiments

`scripts/probe-plugin-runtime.py` runs ignored in-crate library probes with an
isolated Cargo target, using only existing dependencies. Only its opt-in
`spawned` stage builds a product executable (below), and never in place of
`target/release`, the Tauri sidecar or an installed app. Use `--quick` to check
the harness and write output to a new temporary file; full samples and their
limitations are in the
[2026-10-02 runtime report](research/plugin-runtime-probes-20261002.md).
The report's build-flavor matrix measures in-process lane admission with two
compiled catalogs, not spawned mixed binaries or release-bundle acceptance.

```sh
python3 scripts/probe-plugin-runtime.py --quick --output /tmp/prisena-runtime-check.json
```

`--profile` selects the build, each in its own target with two Cargo jobs:
`unoptimized` (the default, opt-level 0) or `optimized` (opt-level 3 without
debug assertions, overflow checks or incremental compilation). Both apply to
dependencies; `optimized` is still the test profile, not the release profile.
The workspace sets no release profile, so neither build has cross-crate LTO;
with the current toolchain both pass rustc the same codegen options for every
runtime crate (`-C opt-level=3 -C embed-bitcode=no -C strip=debuginfo`). The
default stages are the 2026-10-02 ones. The metadata-table, Job channel
pressure, state lock and JobEventHub stages run only when named; their results
are in the
[2026-10-04 measurements](research/plugin-followup-runtime-measurements-20261004.md).

```sh
python3 scripts/probe-plugin-runtime.py --profile optimized \
  --stages metadata pressure lock hub --output target/runtime-probes-optimized.json
```

The `spawned` stage, also run only when named, compares the Worker in-process
with the Worker the Host spawns. It builds the Worker with
`scripts/build-worker.ts --config build-configs/default.json --release` into
`--release-target-dir` (default `target/runtime-probes-release`), then runs the
same bounded Queries through the Host API twice: served in the test process,
and as that binary under the Host's supervision and Seatbelt profile. It
reuses the metadata stage's fixtures (`--fixture-dir`), and cleans the Worker
crate in both targets first so that the output records the rustc options that
actually compiled the binary and the harness. Results and designs are in the
[2026-10-05 runtime policy record](research/plugin-followup-runtime-policy-20261005.md).

```sh
python3 scripts/probe-plugin-runtime.py --profile optimized \
  --stages spawned query --output target/runtime-probes-policy.json
```

The recorded historical baseline and source digest stay immutable when later
changes integrate these probes. A new run reports its own checkout revision
and harness digest. Never share a Cargo target between different checkouts.

The opt-in `resources` probe stage uses the same spawned release Worker harness
and requires `--resource-pressure-fixture <disposable.parquet>`. It records
per-Worker reservations/peak/overcommit/weighted units by explicit ACK readings,
legal multi-Session/owning-Window Queries, real memory pressure/spill, cancellation
and cohort transitions. Keep output JSON and synthetic fixtures under a new
ignored target directory; never overwrite historical samples or the canonical
fixture. Process samples and fallible reservation capacity do not prove a hard
RSS or thread limit.

## Local performance captures

Debug and release builds offer Performance in the Status Bar and Help menu.
Manual recording/export and explicitly enabled Watching are ordinary product
features, initially Off and memory-only; `PRISENA_DEV_STATUS=0` hides the separate
development line without removing these controls. `PRISENA_TRACE_PLUGIN_PERF`
retains opt-in V1 stderr. Runtime capture gates control Host/lane/WebView collection;
fixed Worker terminal timing still runs. No tracing subscriber or permission was
added. See the [capture contract](research/observability-phase2-contract-20261006.md).
Native WKWebView, menu and save-panel acceptance passed on 2026-10-07; see the
[native record](research/observability-native-acceptance-20261007.md).

### Explicit React profiling build

Normal `bun run build` / `app:build` keep the ordinary production renderer. They
report React render measurements unavailable; neither recording nor Watching switches
the renderer. `bun run build:profiling` (equivalently `PRISENA_REACT_PROFILING=1 bun run build`)
uses the existing locked `react-dom/profiling` entry for `react-dom/client` only. Native
experiments may use `PRISENA_REACT_PROFILING=1 bun run app:build`; no package, version,
permission or tracing subscriber changes. Only `0` and `1` are accepted.

Five fixed Profiler regions report actual/base render elapsed/estimate and phase,
never CPU or commit duration. Capture remains initially Off in this explicit flavor.
The manifest records the normal/profiling/mixed/unavailable flavor and per-realm facts;
never mix profiling with normal acceptance or performance baselines. The bundle-selection
gate audits six selections and their actual production renderer. See the
[phase 3b contract](research/observability-phase3b-contract-20261006.md).
Native GUI acceptance passed for both flavors on 2026-10-07 ([record](research/observability-native-acceptance-20261007.md)).

## Worker diagnostic verification

The optional FD202 and real confined native clock proof are covered by ignored
unit tests on the normal Worker binary (no integration target):

```bash
cargo test -p prisena-default-worker --locked --lib spawned_worker_diagnostics_are_confined_and_optional -- --ignored --nocapture
PRISENA_RESOURCE_PRESSURE_FIXTURE=/absolute/disposable/reservation-pressure.parquet cargo test -p prisena-default-worker --locked --lib spawned_worker_capture_maps_streams_resources_and_spill -- --ignored --nocapture
```

Build the selected Worker first, or set `PRISENA_SMOKE_WORKER` to that exact binary.
The second test uses the real resource-probe Sort workload and a disposable id/payload
pressure fixture; never overwrite canonical data. These tests prove Seatbelt/FD,
Host mapping, exact Arc spill and cleanup, not Tauri GUI/NSSavePanel acceptance.
Normal and explicit React profiling frontend builds remain separate baselines.

## Bounded local baseline analysis

`bun scripts/perf/analyze.ts summary <single-json>` validates a capture or a
`prisena-performance-baseline-v1` observation file against Rust-generated schemas.
`compare <a> <b>` checks source/artifact hashes, build identity, fixture/configuration,
features, runtime, profile and frontend flavor before reporting differences.
Inputs are regular UTF-8 files ≤16 MiB; parsing depth, string lengths, record counts
and output rows are bounded. Median uses eligible observations; nearest-rank p95
is unavailable below 20 samples. Loss, cancellation, partial scopes, placement,
clock uncertainty and report omissions remain separate fields.

`bun scripts/perf/build-proof.ts <new-disposable-wide-fixture>` builds the selected
release Worker and five native probes in this worktree's private target after cleaning only
workspace release packages. It checks actual verbose rustc features/codegen, records
hash-bound source/artifact/compiler proof and audits transitive `.d` source inputs.
It also compiles the production JS probe and invokes the existing create-only wide
fixture generator. Raw build logs and executable paths remain in ignored target.

Explicit ignored unit probes run through `scripts/perf/run.ts`; they never run in
the ordinary application. Its arguments are probe kind, this worktree's release
Worker, matching release unit-test executable (or compiled production JS probe),
a disposable fixture and a new output directory, plus `recording|watching` for
`warm|cold`. It requires clean committed source, audits actual `.d` inputs, hashes
binaries and fixture before/after, and proves the selected Worker via `--describe`.
Never share Cargo targets between worktrees or mix normal/profiling baselines.

The native probe build uses `--release --locked --no-default-features --features
plugin-parquet,query,generate`, debug=0 and incremental=false. Warm Query reuses one
Worker/Session; cold Open creates a new formally confined Worker for each sample.
Each condition has 24 measured samples and two warmups per block in A1/B1/B2/A2
order. Process-cold does not imply OS cache-cold. The WebView gate probe compiles
production modules into Bun with development diagnostics disabled; it is not a
WKWebView or GUI baseline. Timer-pair minimum and unknown nominal resolution are
reported separately. Keep fixed always-on Worker terminal timing separate from new
Off gate cost, and opt-in stderr serialization/pipe I/O separate from capture cost.
Cold On observations end after proved complete Open/Finalize scopes and a healthy,
acknowledged Host receiver park; queued tail is ingested and the endpoint retained
through freeze before cleanup. This excludes subsequent Worker shutdown from the
per-Job capture interval without suppressing closure/loss inside it. Warm Query
also waits for its authoritative Query/cohort reservation summaries outside timing.
The summary CLI exposes a same-file balanced Off/On contrast only with complete
coverage facts, one capture mode, identical iteration policy and ≥20 eligible samples.
Its process helper rejects expired work even after exit 0 and bounds output/reaping;
separate native Worker process groups remain owned by the formal Host lifecycle.
Existing terminal timers and Query-account peak bookkeeping remain always-on;
isolated new-gate probes cannot establish a zero total Off cost.
The [phase5 verification record](research/observability-phase5-verification-20261006.md)
preserves the actual samples, compiler/input/artifact proof and comparison limits.
Warm Watching and both process-cold conditions qualified; both warm Recording
attempts reported diagnostic loss and retain an unavailable A/B comparison.
Native GUI acceptance remains separate and pending.

## Caller-local Value-key verification

PR #723 completes scoped automated and fresh native verification at source
`2cd0093c5627d80d50a2da157a27274286298c31` on main `b52258ec`.
Iceberg RED has two semantic failures/seven controls; GREEN has six actual serde
cohorts, 23 tests each plus strict Clippy. OCF RED has four semantic failures/seven
controls; GREEN has 15 test/strict configurations (12 legacy × nine tests,
Complete null 38/native 41/all-features 41), zero ignored. Actual library artifacts identify flags.
Three root and two consumer Complete builds pass fresh source-stamp, ordinary
rebuild, exact fingerprint and unchanged accepting-cohort gates. Both consumer
policies pass tests (null 5/native 6), strict Clippy and requested-Layout probes.
Six reserved-key probe outputs report zero violations with existing last-Drop
checks intact. The 68-byte message/204-byte growth source bound belongs to
Header.errors; this is not an isolated String allocation trace or a Schema payment.
Nine source/reader gates pass, including independent ArrowAvro 26 and Avro 20 tests.

All 13 standard gates pass: workspace 1568 passed/0 failed/24 existing ignored across 65
summaries, strict Clippy, complete 26-selection Worker matrix, Host/registration/
wire/import/selection, Bun 2398 passed/0 failed, frontend build, marks, format and diff.
The matrix finishes in 298.109 seconds without interruption. Three confined filters
using the exact new Worker pass Parquet 7/Delta 1/Iceberg 2, all zero ignored;
separate in-process operation conformance passes 1 test. The fresh
151.255-second five-format app build and native refusal/recovery, Preview/SQL,
retained-Run/source-FD/normal-Quit observations are separately source/binary bound.

Base ordinary work increases Iceberg 278→318 and OCF 62→70; checkpoints stay56/12,
Iceberg quotes 39424/45764 and OCF `before_schema=1` stay unchanged. No ordered-RED
or full Read/Seek trace equality is inferred. The [verification record](research/value-key-guards-verification-20261024.md)
retains all stage identities, original historical native bindings and explicit
limits. Complete still excludes raw/AP; table-row/dependency migration remains separate.

ADR-0264 selects the inventoried transport source patches for build integration.
The shared identity now binds each selected Bytes/h2/Hyper/Tonic source directory,
original manifest, immutable archive, full inventory and exact maintained patch.
This selection and identity bind source only; complete caller/physical ownership
and paired native Reader qualification still gate every positive Source profile.
