# Architecture Decision Records

[ADR-0293](docs/decisions/0293-maintain-local-filesystem-on-main.md) sets the
default product's local filesystem scope. The paused implementation remains
recorded on `remote-storage-development`.

[ADR-0297](docs/decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md),
[ADR-0298](docs/decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)
and [ADR-0299](docs/decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)
record the owner's 2026-11-19 direction for restarting remote storage on
`main`: unmodified HDFS clusters whose protection the client follows, one
Storage Access Layer in the Host with a per-Job Range Channel to Format
Workers, and operation envelopes with process limits. They supersede the
controlled DataNode, Reader and per-allocation accounting records. Where an
HDFS row or record below conflicts with them, they govern. The SIMPLE profile
is implemented in the opt-in remote development selection.
[HDFS Connections](docs/HDFS_CONNECTIONS.md) ·
[HDFS reading](docs/HDFS_REMOTE_READING.md) ·
[Restart plan](docs/research/remote-storage-restart-plan-20261119.md)

[ADR-0294](docs/decisions/0294-own-local-worker-failure-diagnostics.md) selects
local Worker failure diagnostics. Track delivery and evidence in the
[diagnosability and plugin autonomy plan](docs/DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md).
[ADR-0295](docs/decisions/0295-admit-unclassified-local-development-diagnostics.md)
refines local development disclosure and adds two public Query planning
diagnostics. See the [format extension and development diagnostics
plan](docs/FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md) for delivery status.

Start with the current contract for the area being changed, then read the
retained decisions that explain its constraints. Historical implementation
progress, test totals and acceptance statements inside an ADR describe its
recorded revision; current behavior and open gates belong to the owning guide.

The 2026-10-02 audit retained 100 records and archived 61 obsolete records.
The [archive catalog](docs/decisions-archive/README.md) gives each archive reason
and its current successor. Archival does not revoke surviving constraints:
where an old composition was replaced, the successor and current guide own them.
Numbered navigation notices are not decision bodies.

In the paused implementation, HD-10's token-free Host observation storage is governed by
[ADR-0248](docs/decisions/0248-borrow-token-free-host-observations-under-requested-layout-funding.md):
the leaf borrows caller-paid slices; the Host retains exact requested-layout
metadata under the existing D-H2 residual, without weakening Reader Storage or
adding mapped-storage/DataNode dependencies. The scope is preserved in the
[historical HDFS reading guide](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_REMOTE_READING.md).

The historical HD-12 private source/predebit and separate service-only Reader configuration
are governed by [ADR-0249](docs/decisions/0249-bind-reader-service-only-source-and-predebited-private-supply.md).
The Host orchestration, final receipt and application activation remain HD-13–HD-16.

The earlier NN application receive policy uses [ADR-0250](docs/decisions/0250-bound-namenode-application-receive-records.md)'s fixed 1 MiB plaintext profile and original payments. DN, handshake/send profiles, algorithms and total budgets remain unchanged.

## Current contract entry points

| Area | Current contract | Governing decisions |
| --- | --- | --- |
| Remote storage restart and Stage 1 SIMPLE HDFS (opt-in) | [HDFS Connections](docs/HDFS_CONNECTIONS.md), [HDFS remote reading](docs/HDFS_REMOTE_READING.md), [Native run-sheet](docs/LOCAL_ACCEPTANCE.md#stock-simple-hdfs-native-acceptance) | [ADR-0297](docs/decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md), [ADR-0298](docs/decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md), [ADR-0299](docs/decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md); supersede ADR-0225, ADR-0228, ADR-0230, ADR-0231, ADR-0248, ADR-0249 and ADR-0252 and parts of ADR-0140, ADR-0220, ADR-0224, ADR-0226, ADR-0227, ADR-0232, ADR-0235, ADR-0245, ADR-0250 and ADR-0293; the HDFS rows below describe the paused design |
| HDFS keytab ownership and exact service credentials (policy only; the service-credential set is superseded by ADR-0297) | [Credential Vault](docs/CREDENTIAL_VAULT.md), [Security](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/SECURITY.md#hdfs-keytab-input-and-planned-service-credential-boundary), [HDFS implementation plan](docs/research/HDFS_IMPLEMENTATION_PLAN.md) | [ADR-0224](docs/decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md) partially supersedes [ADR-0221](docs/decisions/0221-own-hdfs-keytabs-and-delegate-job-tokens.md); keytab/vault, original Binding, fixed Generation and lock constraints survive; implementation and native acceptance remain gated. ADR-0297 and ADR-0298 (2026-11-19) replace the service-credential set, the per-operation Generation and the lock rule |
| HDFS Reader and private completion (superseded by ADR-0298) | [HDFS Reader](docs/research/HDFS_READER.md), [HDFS implementation plan](docs/research/HDFS_IMPLEMENTATION_PLAN.md) | [ADR-0228](docs/decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md); same-binary single-Job credential role, post-confinement supply, shared funding and actual exit/reap receipt; ordinary Format Worker contracts survive |
| Historical HDFS Connection and activation policy (partly superseded by ADR-0297) | [Historical HDFS Connections](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_CONNECTIONS.md), [HDFS implementation plan](docs/research/HDFS_IMPLEMENTATION_PLAN.md) | [ADR-0227](docs/decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md); protocol-qualified native configuration, keytab input, scoped checks, explicit Open As and fresh witness before focus reuse |
| Historical HDFS source and Revision policy (partly superseded by ADR-0297 to ADR-0299) | [Historical HDFS reading](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_REMOTE_READING.md), [HDFS implementation plan](docs/research/HDFS_IMPLEMENTATION_PLAN.md) | [ADR-0226](docs/decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md); ordinary closed-file observed witness, private range validation, finite funding and actual drain/final publication fences; no atomic-read claim |
| HDFS cipher admission (superseded by ADR-0297) | [Security](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/SECURITY.md#hdfs-keytab-input-and-planned-service-credential-boundary), [HDFS implementation plan](docs/research/HDFS_IMPLEMENTATION_PLAN.md) | [ADR-0225](docs/decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md); 20-only standard Kerberos GSSAPI/auth-conf, phase-specific control/data checks and HmacSHA256 block-token policy; coherent native qualification remains required |
| HDFS pure Rust client and controlled server cohort (pure Rust client kept; controlled server cohort retired by ADR-0297) | [Product Map](docs/PRODUCT_MAP.md), [Build](docs/BUILD.md), [HDFS decision map](https://github.com/prisena/prisena/issues/752) | [ADR-0232](docs/decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md), [ADR-0224](docs/decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md); handoff decision, Connection/source/cipher qualification, dependencies, shared-client compatibility and native acceptance remain gated |
| HDFS role activation, finite gates and the browse/Open path (superseded in part by ADR-0297 to ADR-0299; not implemented) | [HDFS implementation plan](docs/research/HDFS_IMPLEMENTATION_PLAN.md), [Execution plan](docs/research/storage-browser-execution-plan-20261029.md), [Design research](docs/research/hdfs-browse-and-open-path-20261031.md) | [ADR-0245](docs/decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md) (D-H1 to D-H16 under the owner's 2026-10-31 delegation: Stage C split into Host C1 and Reader C2 with activation by role, finite gate criteria, Host-only `getFileInfo`, token-free Host observations, one Host-level KDC budget per Binding, `readerRange` in declaration schema v12 via HD-14, and no file-source storage in the Host graph (decision 17); refines ADR-0225 to ADR-0228, applies ADR-0224's checklist per role, and cannot override ADR-0224, ADR-0230, ADR-0231, ADR-0232 or the #752 scope), [ADR-0224](docs/decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md), [ADR-0232](docs/decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md) |
| HDFS ordinary/GSS DataNode coexistence (retired by ADR-0297) | [Controlled DataNode](docs/research/HDFS_CONTROLLED_DATANODE.md), [HDFS implementation plan](docs/research/HDFS_IMPLEMENTATION_PLAN.md) | [ADR-0230](docs/decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md); separate listeners, server-only ordinary legacy permission, GSS READ_BLOCK-only, explicit mapping and shared lifecycle; no Prisena downgrade |
| HDFS controlled Java maintenance (retired by ADR-0297) | [Controlled DataNode](docs/research/HDFS_CONTROLLED_DATANODE.md), [Build](docs/BUILD.md), [HDFS implementation plan](docs/research/HDFS_IMPLEMENTATION_PLAN.md) | [ADR-0231](docs/decisions/0231-maintain-controlled-java-cohorts-for-hdfs.md); immutable Java base/paired module overlays/Hadoop unit, non-exporting metadata, operator updates/requalification and qualified whole-unit rollback; no shipping baseline or application activation |
| Product, build selection and dependencies | [Product Map](docs/PRODUCT_MAP.md), [Build](docs/BUILD.md) | [ADR-0149](docs/decisions/0149-focus-the-default-product-on-parquet.md), [ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md), [ADR-0161](docs/decisions/0161-upgrade-the-published-engine-and-toolchains.md), [ADR-0301](docs/decisions/0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md), [ADR-0184](docs/decisions/0184-reintroduce-orc-and-avro-through-generic-plugins.md), [ADR-0188](docs/decisions/0188-reintroduce-local-delta-and-iceberg-generic-plugins.md), [ADR-0194](docs/decisions/0194-inventory-delta-provider-read-context-source.md) |
| Development Worker Memory Ceiling (accepted for the Delta trial) | [Delivery plan](docs/FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md#delivery-stages), [M0 evidence](docs/research/worker-memory-m0-measurements-20261121.md) | [ADR-0296](docs/decisions/0296-pilot-a-development-worker-memory-ceiling.md); explicit Delta pilot, measured backstop and per-profile gates. Current funding contracts apply. |
| Plugin declaration, admission and generated wire types | [Plugin guide](docs/PLUGINS.md) | [ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md), [ADR-0153](docs/decisions/0153-keep-frontend-plugin-state-in-workbench-owned-slots.md), [ADR-0190](docs/decisions/0190-recognize-directory-targets-and-select-explicit-metadata.md) |
| Worker availability, authority and Sessions | [Plugin lifecycle](docs/PLUGINS.md), [Architecture](docs/ARCHITECTURE.md) | [ADR-0139](docs/decisions/0139-track-format-worker-availability-independently.md), [ADR-0140](docs/decisions/0140-delegate-session-source-authority-to-format-workers.md), [ADR-0165](docs/decisions/0165-deliver-local-sources-to-workers-as-opened-descriptors.md), [ADR-0167](docs/decisions/0167-confine-each-worker-process-with-a-seatbelt-profile.md), [ADR-0189](docs/decisions/0189-grant-local-table-roots-read-only-worker-extensions.md), [ADR-0141](docs/decisions/0141-own-inspection-sessions-in-format-workers.md), [ADR-0145](docs/decisions/0145-derive-frontend-capability-availability-from-live-worker-state.md) |
| Jobs, Query and generation | [Plugin operations](docs/PLUGINS.md), [Generator](docs/DATA_GENERATOR.md) | [ADR-0142](docs/decisions/0142-run-worker-operations-as-asynchronous-jobs.md), [ADR-0143](docs/decisions/0143-route-query-by-target-kind-and-capability.md), [ADR-0146](docs/decisions/0146-own-generation-publication-and-helpers-in-the-worker.md), [ADR-0166](docs/decisions/0166-deliver-generation-output-parents-as-opened-descriptors.md), [ADR-0162](docs/decisions/0162-recover-known-job-observation-timeouts.md), [ADR-0163](docs/decisions/0163-transfer-claimed-result-ownership-to-the-workbench.md), [ADR-0164](docs/decisions/0164-preserve-bounded-operation-diagnostics.md), [ADR-0168](docs/decisions/0168-carry-each-connections-jobs-on-one-ordered-channel.md), [ADR-0180](docs/decisions/0180-give-every-accepted-query-run-its-own-run-tab.md), [ADR-0181](docs/decisions/0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md), [ADR-0183](docs/decisions/0183-hold-a-runs-staged-evidence-to-its-limit.md), [ADR-0234](docs/decisions/0234-fund-table-plugin-metadata-tables-from-the-querys-planning-p.md) |
| Credentials, settings and S3 access | [Credential Vault](docs/CREDENTIAL_VAULT.md), [S3 remote reading](docs/S3_REMOTE_READING.md), [Application Settings](docs/APPLICATION_SETTINGS.md) | [ADR-0152](docs/decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md), [ADR-0053](docs/decisions/0053-persist-connections-and-issue-native-access-capabilities.md), [ADR-0054](docs/decisions/0054-guard-remote-objects-at-one-native-capability-boundary.md), [ADR-0102](docs/decisions/0102-adopt-application-settings-across-three-domains.md), [ADR-0176](docs/decisions/0176-support-a-persisted-high-refresh-preference-on-macos.md), [ADR-0183](docs/decisions/0183-hold-a-runs-staged-evidence-to-its-limit.md) |
| Storage Browser observation (v2 contract accepted; native integration pending) | [Storage Browser guide](docs/STORAGE_BROWSER.md), [Execution plan](docs/research/storage-browser-execution-plan-20261029.md), [Build](docs/BUILD.md#sftp-transport-dependency-wp10a) | [ADR-0247](docs/decisions/0247-carry-passive-layout-hints-in-browser-status.md) (CR-5: passive layout-hint status contract), [ADR-0246](docs/decisions/0246-retain-prepared-work-through-storage-browser-rejection.md) (CR-4: prepared rejection ownership), [ADR-0238](docs/decisions/0238-revise-storage-browser-contract-v2.md), [ADR-0235](docs/decisions/0235-freeze-storage-browser-observation-contract.md), [ADR-0243](docs/decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md) (D9: window-only directories until measured demand, memory before disk; decided, not implemented), [ADR-0244](docs/decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md) (D11: zero-request remote layout hints only; no remote table Open, copies or Catalogs; decided, not implemented), [ADR-0237](docs/decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md) (SFTP transport pin and authentication/trust boundary), [ADR-0014](docs/decisions/0014-use-workspace-roots-and-tab-local-navigation.md) |
| SFTP Connections, credentials and host-key trust (implemented on the opt-in Storage Browser; native acceptance pending) | [SFTP Connections](docs/SFTP_CONNECTIONS.md), [Credential Vault](docs/CREDENTIAL_VAULT.md#sftp-native-credential-input--implemented-native-acceptance-pending), [Security](SECURITY.md#sftp-host-key-trust-and-credential-boundary-adr-0240) | [ADR-0240](docs/decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md) (owner D6: vault-static only, explicit first confirmation, changed key stops), [ADR-0237](docs/decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md), [ADR-0239](docs/decisions/0239-complete-storage-browser-native-integration-seams.md) |
| FTPS Connections, password and certificate trust (implemented on the opt-in Storage Browser; native acceptance pending) | [FTPS Connections](docs/FTPS_CONNECTIONS.md), [Credential Vault](docs/CREDENTIAL_VAULT.md#ftps-native-password-input--implemented-native-acceptance-pending), [Security](SECURITY.md#ftps-certificate-trust-and-credential-boundary-adr-0241) | [ADR-0241](docs/decisions/0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md) (owner D7: TLS only, no downgrade, no plaintext or anonymous; leaf pin only, a recommended default adopted under the owner's delegation of 2026-10-31), [ADR-0239](docs/decisions/0239-complete-storage-browser-native-integration-seams.md) |
| FTPS browsing Driver (implemented; installed on the opt-in path by WP11b) | [Storage Browser guide](docs/STORAGE_BROWSER.md#ftp), [Security](SECURITY.md#ftps-browsing-boundary-adr-0236), [FTP spike harness](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/storage-browser-ftp/README.md) | [ADR-0236](docs/decisions/0236-browse-ftps-through-a-hand-written-tls-only-client.md) (supplemented by ADR-0241), [ADR-0235](docs/decisions/0235-freeze-storage-browser-observation-contract.md), [ADR-0152](docs/decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md); TLS-only, no downgrade or LIST fallback |
| SFTP/FTPS file reading through Host-captured copies (implemented on the opt-in Storage Browser; native acceptance pending) | [Execution plan](docs/research/storage-browser-execution-plan-20261029.md), [Design research](docs/research/storage-browser-sftp-ftps-reading-20261031.md) | [ADR-0242](docs/decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md) (D10: one explicit captured-copy profile read by the Host, no Reader role; SFTP live reading deferred, FTPS live reading not qualified; refines ADR-0140 for this profile only), [ADR-0240](docs/decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md), [ADR-0241](docs/decisions/0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md), [ADR-0140](docs/decisions/0140-delegate-session-source-authority-to-format-workers.md) |
| Capture, budgets and evidence | [Inspection contracts](docs/agents/inspection-contracts.md), [Architecture](docs/ARCHITECTURE.md) | [ADR-0041](docs/decisions/0041-add-bounded-parquet-page-detail-evidence.md), [ADR-0178](docs/decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md), [ADR-0193](docs/decisions/0193-allow-retained-byte-window-projections.md), [ADR-0050](docs/decisions/0050-publish-structure-snapshots-at-one-validated-boundary.md), [ADR-0051](docs/decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md), [ADR-0052](docs/decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md), [ADR-0191](docs/decisions/0191-share-bounded-json-allocation-admission.md), [ADR-0192](docs/decisions/0192-share-bounded-parquet-protocol-primitives.md), [ADR-0223](docs/decisions/0223-admit-explicit-flat-signed-int8-range-reading.md) |
| Workbench, Tabs, Tools and Windows | [Inspection contracts](docs/agents/inspection-contracts.md), [Architecture](docs/ARCHITECTURE.md) | [ADR-0018](docs/decisions/0018-bind-tabs-to-files-and-runs.md), [ADR-0034](docs/decisions/0034-adopt-a-presentation-only-tool-dock-layout.md), [ADR-0035](docs/decisions/0035-refine-tool-regions-and-active-context-projections.md), [ADR-0040](docs/decisions/0040-split-preview-and-run-result-tool-views.md), [ADR-0119](docs/decisions/0119-detach-tabs-into-workspace-owned-editor-windows.md), [ADR-0124](docs/decisions/0124-manage-workspace-editor-windows-as-independent-native-windows.md), [ADR-0172](docs/decisions/0172-close-an-editor-windows-tabs-with-the-window.md), [ADR-0173](docs/decisions/0173-remember-the-workbench-layout-and-presentation-choices.md), [ADR-0174](docs/decisions/0174-let-every-workbench-boundary-follow-the-pointer.md), [ADR-0178](docs/decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md), [ADR-0179](docs/decisions/0179-read-a-pages-rows-while-the-preview-tool-is-shown.md), [ADR-0180](docs/decisions/0180-give-every-accepted-query-run-its-own-run-tab.md), [ADR-0182](docs/decisions/0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md) |
| Document pages, Properties and detail reads | [Plugin Document contract](docs/PLUGINS.md), [Architecture](docs/ARCHITECTURE.md) | [ADR-0156](docs/decisions/0156-draw-inspection-documents-as-a-spec-sheet.md), [ADR-0157](docs/decisions/0157-state-coverage-only-where-it-falls-short.md), [ADR-0158](docs/decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md), [ADR-0159](docs/decisions/0159-drop-the-structure-overviews-table-twin.md), [ADR-0160](docs/decisions/0160-read-a-pages-detail-when-it-opens.md), [ADR-0175](docs/decisions/0175-state-each-reading-once-and-rule-one-line-listings.md), [ADR-0177](docs/decisions/0177-open-every-layer-page-with-figures-a-picture-then-details.md), [ADR-0178](docs/decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md), [ADR-0179](docs/decisions/0179-read-a-pages-rows-while-the-preview-tool-is-shown.md), [ADR-0182](docs/decisions/0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md), [ADR-0190](docs/decisions/0190-recognize-directory-targets-and-select-explicit-metadata.md), [ADR-0233](docs/decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md) |
| Semantic marks and application icon source | [Semantic Mark System](docs/SEMANTIC_MARK_SYSTEM.md), [App Icon Specification](docs/APP_ICON_SPEC.md) | [ADR-0047](docs/decisions/0047-realign-the-app-icon-with-the-macos-icon-contract.md), [ADR-0058](docs/decisions/0058-replace-the-beam-mark-with-a-fanned-glass-stack.md), [ADR-0098](docs/decisions/0098-own-semantic-marks-through-a-compiled-source-graph.md), [ADR-0105](docs/decisions/0105-admit-the-workbench-marks-into-the-registry.md), [ADR-0111](docs/decisions/0111-give-every-outline-concept-its-own-structure-glyph.md) |

## DuckDB development stages

[ADR-0210](docs/decisions/0210-add-local-readonly-duckdb-plugin.md) accepts local
DuckDB inspection and read-only Query through the generic path. The
[execution plan](docs/DUCKDB_PLUGIN_PLAN.md) separates source/locking and
dependency prerequisites, implementation and native acceptance. It adopts no
dependency or source-authority exception; the default product remains Parquet.

[ADR-0216](docs/decisions/0216-own-prepared-descriptors-and-worker-scratch.md)
records the P2a prerequisite: connection-bound one-shot descriptor delivery,
early rejection ownership and Host-owned Worker scratch cleanup after actual
reap. Its implementation and native acceptance are tracked separately in the
same plan; it grants no DuckDB reader or row capability.

[ADR-0217](docs/decisions/0217-admit-declared-standalone-file-read-leases.md)
records the generic declared standalone-file lease mechanism. Its synthetic
tests cover exact policy/path binding, OFD lifetime and selected-namespace
negative observations. Eight existing plugin policies remain absent; DuckDB
metadata is the first declared policy, with source-bound
[native verification](docs/research/duckdb-metadata-native-verification-20261027.md)
at `b99d1001`. That intermediate workflow grants no row or complete native
resource acceptance.
[ADR-0218](docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts only the qualified local-development native C++ funding exception at
`cf2f1997b94702d893e80ba73150305c37620d65`, with source-bound gates in the [verification record](docs/research/duckdb-local-readonly-development-verification-20261027.md).
ADR-0198's partial-exception preface preserves its original body; ADR-0219's
neutral catalog/source/managed ownership bounds remain unchanged.

[ADR-0219](docs/decisions/0219-bind-session-query-catalogs-with-qualified-relations.md)
records neutral bounded Session Query catalogs: a compatible SDK binding hook,
declaration-selected layouts before the actual TaskContext, owned identifier
components, plan-derived Table Bindings and Rust-owned completion/default
hints. Current integrated automated gates, scoped browser presentation and fresh
existing-caller native Query/retention/Quit regression qualify the neutral
component; [the record](docs/research/session-query-catalog-verification-20261026.md)
preserves exact scopes and earlier failures. This accepts no DuckDB reader or
row capability.

## Partially superseded records that still carry constraints

- [ADR-0297](docs/decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md),
  [ADR-0298](docs/decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)
  and [ADR-0299](docs/decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)
  (2026-11-19) supersede parts of the remote records. Still in force:
  - ADR-0220's native protocol route, first-cohort platform and Hadoop 3.5.0
    first acceptance claim, and ADR-0232's pure Rust client, Kerberos
    provider and `getLocatedFileInfo` observation;
  - ADR-0221 clauses 1 and 2 and ADR-0224's keytab, explicit principal,
    original Binding and rule that a Generation is never extended in place;
  - ADR-0226's closed-file observed witness (items 2 and 5), now compared at
    Job start and end;
  - ADR-0227 items 3, 5 and 6;
  - ADR-0245 D-H4, D-H6, D-H7, D-H16 and the rest of D-H3, D-H5, D-H9 and
    D-H15;
  - ADR-0250's 1 MiB NameNode receive profile;
  - ADR-0140 for local sources, and ADR-0242's captured copy;
  - ADR-0235's observation contract, wire protocol and HDFS listing rule;
  - ADR-0236, ADR-0237, ADR-0240 and ADR-0241 in full until the SFTP and FTPS
    stage meets ADR-0298's condition for connection reuse; their pins, trust
    rules and rule that no secret is retained stay after it.

  Superseded or retired: ADR-0225, ADR-0228, ADR-0230, ADR-0231, ADR-0248,
  ADR-0249 and ADR-0252.

- [ADR-0214](docs/decisions/0214-reintroduce-local-read-only-paimon-plugin.md)
  authorizes a new local read-only Paimon development plugin through the generic
  path. [The Paimon plan](docs/PAIMON_PLUGIN_PLAN.md) separates scope, staged
  implementation and native evidence. P0 grants no implementation support.

- [ADR-0213](docs/decisions/0213-reintroduce-local-read-only-hudi-plugin.md)
  authorizes a new local read-only Hudi development plugin through the generic
  path. The [Hudi plan](docs/HUDI_PLUGIN_PLAN.md) separates implementation and
  acceptance; no new dependency or application capability is adopted by H0.
  ADR-0155's architecture and default Parquet product remain in force.

- [ADR-0188](docs/decisions/0188-reintroduce-local-delta-and-iceberg-generic-plugins.md)
  authorizes local read-only Delta Lake and Iceberg development plugins;
  [the migration plan](docs/TABLE_FORMAT_PLUGIN_PLAN.md) records implementation
  and new acceptance. ADR-0155's generic architecture and default Parquet
  product remain unchanged.

- ADR-0003 retains the published-source policy; ADR-0161 owns the engine and
  toolchain pins. ADR-0039 retains the root workspace, lockfile and shell-free
  leaves; ADR-0155 owns current composition.
- ADR-0009–0011 retain revision and ownership history; ADR-0013/0018 and the
  Workbench guide own current File/Run Tab and Query lifetime. ADR-0019 still
  defers Tab/Session/Run/Root persistence; ADR-0173 keeps the Tool Dock layout,
  the main window frame and presentation choices across restarts in their own
  native document, which ADR-0174 extends with stacked View sizes as schema 2
  and ADR-0178 with the Selected bytes Tool as schema 3, and from which
  ADR-0182 drops the Run Result Tool as schema 4. The owner's 2026-10-21
  presentation update restores Results to the Panel, adds Plan operator to
  the right Side Bar and uses schema 5; the owning Workbench guides state
  current placement and migration. Settings and credentials
  follow ADR-0053/0102/0152.
- ADR-0050–0052 retain complete capture, immutable projections and bounded
  accounting. ADR-0141/0142 move publication, admission and Job policy into the
  Worker. Their retired Paimon clauses do not authorize that format's return.
- ADR-0053 retains non-secret settings, native secret input and Binding/Revision
  lifecycle. **ADR-0152 exclusively governs current credential storage and
  sources**; the earlier Keychain/environment/profile clauses are historical.
- ADR-0070 retains the Session-shaped seam; ADR-0141/0143/0145/0155 own current
  registration and availability. ADR-0089/0091/0092 retain Parquet generation
  options and presentation; ADR-0146 owns execution and output publication,
  and ADR-0166 how the Worker reaches the output parent: only through the
  descriptor the Host delivers.
- ADR-0102 and ADR-0117 retain settings and accepted-source-grant invariants;
  ADR-0142 owns Job scheduling, policy capture and effect timing; ADR-0169 adds
  shared Query reservation capacity, weighted units and cohort transitions. ADR-0168
  carries each connection's Jobs on one ordered Job channel, which the Host
  submits and steers them on. It supersedes ADR-0142's unary Job calls and
  submission ledger, ADR-0162's observation recovery and ADR-0163's
  submission retirement; ADR-0163's ownership transfer and settlement
  receipts stand.
- ADR-0041/0045 and ADR-0075/0087/0131 retain bounded evidence, account identity
  and honest pictures. ADR-0156–0160 own the spec-sheet presentation, shortfall
  coverage, Properties Tool and Page detail reads; ADR-0175 states each
  reading once and draws every listing one line a row between column rules,
  and ADR-0177 opens every layer page with its figures and one picture of its
  parts before its details, the Row Groups listing's figures among them.
  ADR-0178 replaces ADR-0041's 64-byte stored sample with a Page's complete
  bytes, as stored and decompressed, read in fixed windows the WebView names
  by ordinal beside the Worker's request, never by offset: previewed on the
  Page, browsed whole on its Bytes page, with the header's fields where the
  decoder read them. The Bytes page fills its pane as the Query editor does, a
  third surface exempt from ADR-0075's grid and from ADR-0079's cap. The
  reader selects one byte or a span there, and a seventh Tool, Selected bytes,
  in the bottom Panel, reads it as the numbers exactly its length holds.
- ADR-0040 retains the File Tab's one page-local Preview slot and its reveal;
  ADR-0179 reads a page's rows into the Preview Tool while the reader sees
  it, on its own for a local source and on its Read for a remote one, and
  drops the Tool's Close. It takes up ADR-0160's rejected alternative in part,
  and a Preview Tool shown in the window an ADR-0123 move lands in reads too.
- ADR-0140 retains source forms, Session-bound authority, remote scope,
  credentials and revocation; ADR-0165 owns local delivery: the Host opens the
  source and the Worker reads only the descriptor it delivers.
  ADR-0189 adds source-lifetime read-only extensions for confined table-root
  member discovery, preserving descriptor-relative traversal and defining
  process-scope/release limits.
- ADR-0139–0143 and ADR-0145–0146 retain Worker authority and lifetime contracts;
  ADR-0155 removes their historical package/build assumptions and owns the
  Document/Arrow/Channel path. Current implementation and acceptance are
  documented in the guides; the completed simplification ledger is not a
  pending migration instruction.
- ADR-0018 keeps File Tabs, Pane-local Tab groups and the final-reference
  release of a Session; ADR-0180 owns the Run Tab lifecycle (a Run Tab from
  acceptance, the Current Run, Run Records, the Capture Profile and the Capture
  Outcome) and supersedes ADR-0018's success-only clauses and ADR-0145's
  Query-loss and Reopen clauses; ADR-0172 stands with ADR-0180's wording for a
  queued or running Run's Tab. ADR-0181 extends ADR-0163's ownership transfer
  and ADR-0168's `FetchResult` to a Run's evidence, and supersedes ADR-0163's
  receipt clause for a Query whose Worker is lost after its Results were
  decoded. Both are implemented (map #649, merged 2026-10-18); the owning
  guides describe that behavior.
- ADR-0183 holds a Run's evidence to its bounds where ADR-0181 decisions 2–4
  and ADR-0180 decision 9 kept every plan phase: staged evidence is never
  passed, and a Run it cannot hold whole gives up its metrics, then each plan
  phase that does not fit, then its segment, never its Results; plan phases
  together are held to 16 MiB; and the staged pool stays 16 MiB above the
  per-Run budget, a pair saved without that headroom still reading, with
  Runs using the pool less 16 MiB.
- ADR-0035, ADR-0040, ADR-0045 and ADR-0075 keep their Tool, region and
  page rules except where ADR-0182 gives a Run its Results/Plan/Profile
  addresses: the Outline's Plan inspector and the Run Summary and Arrow pages
  retire, and the Properties Tool View (ADR-0158) also states the Run. It was
  implemented in map #649 (merged 2026-10-18); the owner's 2026-10-21
  presentation update puts Results in the bottom Panel and the selected
  operator in the dedicated Plan operator Tool in the right Side Bar, keeping
  Plan or Profile central. Current behavior is in the owning Workbench guides
  and [Changelog](CHANGELOG.md#unreleased); ADR-0182's body is preserved.

## Retained decision bodies

This is the complete retained-record catalog. Grouping is navigation, not a
claim that every historical clause remains implemented or in force. Read the
successor notes above and the owning contract before applying an older clause.

### Foundation, scope, dependencies and build

- [ADR-0297: Target stock HDFS clusters and follow their protection](docs/decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md)
  — owner decision of 2026-11-19: unmodified Hadoop 3.x; SIMPLE or Kerberos
  with enctypes 17 to 20; NameNode and DataNode protection as the cluster
  offers it; a per-Connection Minimum Protection Requirement; tickets reused
  within a Storage Session; DataNode addresses from the NameNode; the witness
  compared at Job start and end; NameNode high availability; a read-only RPC
  allow-list. Supersedes ADR-0225, ADR-0230, ADR-0231 and parts of ADR-0220,
  ADR-0224, ADR-0226, ADR-0227, ADR-0232, ADR-0245 and ADR-0250; not
  implemented.

- [ADR-0237: Adopt russh 0.65.0 as the SSH transport of the read-only SFTP Driver](docs/decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md)
  — owner D6 route B (2026-10-29): exact `russh =0.65.0` with only `ring`,
  Prisena's bounded SFTP v3 codec, Ed25519/ECDSA keys or a password only,
  pinned host keys that stop on first contact or change, rekey ends the
  session, russh R1–R7 handled in the Driver; the prerelease
  `ssh-key 0.7.0-rc.11` pinned by russh is a recorded risk and upgrade check.
  The WP10a Driver stays crate-private; ADR-0240 wires it on the opt-in path.
- [ADR-0240: Configure SFTP Connections with vault credentials and pinned host keys](docs/decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md)
  — owner D6 (2026-10-29) as implemented by WP10b: local V7 / portable V6
  SFTP variants, native password/OpenSSH-key sheets and a PSSH vault envelope,
  a local-only trust record with a trust epoch, native opaque host-key
  observations confirmed only in a native sheet, per-operation acquisition,
  opt-in only; recommended defaults and D8 numbers adopted under the owner's
  delegation (2026-10-31), and WP-P measurement may revise the numbers.
- [ADR-0244: Hint remote table layouts from observed listings; defer remote table Open, copies and Catalogs](docs/decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md)
  — D11 under the owner's 2026-10-31 delegation: zero-request passive layout
  hints on S3, SFTP and FTPS listings, never a recognition candidate or Open
  input; no remote table Open, remote marker probes, directory or table copies
  or Catalogs; any future Catalog record must satisfy C1–C6; not implemented.

- [ADR-0234: Fund table plugins' metadata tables from the Query's planning P](docs/decisions/0234-fund-table-plugin-metadata-tables-from-the-querys-planning-p.md)
  — owner-accepted D12 of the table-format alignment plan: a table plugin's
  SQL metadata tables are built from retained Session rows when a plan scans
  them, every buffer paid from the Query's original P; schemas stay paid
  through Results encoding. Parquet keeps its unfunded `RetainedTable`.

- [ADR-0245: Activate HDFS roles separately and gate them on finite evidence](docs/decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)
  — HDFS track D-H1 to D-H16 under the owner's 2026-10-31 delegation: Stage C
  split into Host C1 and Reader C2 with activation by role, finite criteria
  for gates without constructors, Host-only `getFileInfo`, one Host-level KDC
  budget per Binding, new defensive tests instead of rerunning the stopped
  validation, token-free Host observations, `readerRange` in declaration
  schema v12 (HD-14) and no file-source storage in the Host graph (decision
  17); cannot override ADR-0224/0230/0231/0232 or the #752 scope; status
  prefaces on ADR-0224 to ADR-0228; not implemented.
  ADR-0297 to ADR-0299 (2026-11-19) supersede D-H1, D-H2, D-H8, D-H12, D-H13,
  D-H14, decision 17 and parts of D-H3, D-H5, D-H9 and D-H15.

- [ADR-0232: Implement native HDFS with a controlled pure Rust client](docs/decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md)
  — owner-directed pure Rust client/authentication and staged application delivery;
  replaces the hdfs-native/MIT dependency direction while preserving scope,
  vault/Host/Reader/protection/source/funding/native gates.
  ADR-0297 to ADR-0299 (2026-11-19) supersede items 5 and 6 and item 4's
  Reader, funding and post-range rules; the pure Rust client and Kerberos
  provider stay.

- [ADR-0230: Separate ordinary and GSS HDFS DataNode listeners](docs/decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md)
  — owner accepted independent ports and legacy algorithms only for ordinary
  Hadoop participants. Prisena keeps20-only dual privacy and no fallback; the
  GSS role is READ_BLOCK-only with immutable dispatch and shared resources.
  Implementation, source/cohort and native coexistence qualification remain open.
  Retired by ADR-0297 (2026-11-19).

- [ADR-0228: Isolate HDFS credentials in a Job Reader role](docs/decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md)
  — selected recommendation under standing delegation: a Host-supervised role
  of the same binary for one reading Job, endpoint confinement before private
  supply, one shared aggregate and actual exit/reap receipt before publication.
  Partially refines ADR-0155/0167/0224/0226; implementation/native gates remain.
  ADR-0245 (2026-10-31) refines its activation and gates (D-H1, D-H2).
  Superseded by ADR-0298 and ADR-0299 (2026-11-19).

- [ADR-0227: Configure explicit HDFS Connections and file activation](docs/decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md)
  — selected recommendation under standing delegation: distinct configuration
  and mount variants, native keytab confirmation, scoped Check proofs, explicit
  extensionless Open As and fresh witness before Session reuse. Implementation,
  native configuration/UI and actual confinement handoff remain unfinished.
  ADR-0245 (2026-10-31) refines its discovery, budget and Open choices.
  ADR-0297 (2026-11-19) supersedes parts of items 1, 2 and 4; items 3, 5 and
  6 stay.

- [ADR-0226: Validate closed HDFS file witnesses before publication](docs/decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md)
  — selected recommendation under standing delegation: ordinary closed files,
  complete observed witnesses, private post-range validation and real drain/final
  fences under finite source authority. No atomic read/lease or all-mutation claim;
  source and native qualification remain unfinished. ADR-0245 (2026-10-31)
  takes Host observations without block tokens (D-H12). ADR-0297 to ADR-0299
  (2026-11-19) supersede parts of items 1, 3 and 4 and keep the witness.

- [ADR-0225: Require AES256-SHA2 GSSAPI for the first HDFS cohort](docs/decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md)
  — selected recommendation under standing owner delegation: 20-only on each
  used network key role, standard Kerberos GSSAPI/auth-conf on both legs,
  phase-specific control/data checks and HmacSHA256/256-bit block-token keys.
  Exact implementation/cohort and native qualification remain unfinished.
  ADR-0245 (2026-10-31) defines the pure Rust protection evidence (D-H8).
  Superseded by ADR-0297 (2026-11-19).

- [ADR-0224: Use service-only GSSAPI for controlled HDFS](docs/decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md)
  — owner-accepted through the live 2026-10-27 reply for exact Host-acquired
  NN/DN service credentials and an operator-installed controlled DataNode
  cohort. Current proof is GSS-only; shared-client/upgrade validation, exact
  handoff decision, Connection/source/cipher qualification and native adoption remain open.
  ADR-0245 (2026-10-31) applies its activation checklist per role, removing no item.
  ADR-0297 and ADR-0298 (2026-11-19) supersede the controlled DataNode cohort,
  the service-credential set, clause 2's rule against credential reuse and
  clauses 4 to 6.

- [ADR-0223: Admit explicit flat signed INT8 range reading](docs/decisions/0223-admit-explicit-flat-signed-int8-range-reading.md)
  — one named checked range-reader addition; ordinary/captured/borrowed policies
  and numerical ceilings stay unchanged. Native Paimon PK adoption is separate.

- [ADR-0221: Own HDFS keytabs in the vault and delegate per-Job tokens](docs/decisions/0221-own-hdfs-keytabs-and-delegate-job-tokens.md)
  — partially superseded by ADR-0224. Native keytab/vault and explicit principal,
  original Binding, fixed non-refreshing Generation, lock/revocation and
  retained-evidence constraints survive. Its earlier TOKEN-only delivery,
  token cancellation and proof route are historical; the canonical bytes remain
  verbatim below the later status preface.

- [ADR-0220: Choose a checked native HDFS client and bundled Kerberos route](docs/decisions/0220-choose-checked-native-hdfs-and-bundled-kerberos.md)
  — historical client/MIT direction partially superseded by ADR-0232; preserves
  arm64/Hadoop 3.5.0/single-NameNode/replicated-file first acceptance and
  dual privacy policy. Dependencies, credential sources, sandbox grants,
  cipher qualification and native support remain unadopted; ADR-0225 now selects
  the narrow first algorithm policy.
  ADR-0297 (2026-11-19) supersedes item 4's privacy on both links and item 3's
  single-NameNode limit.

- [ADR-0215: Use bounded Paimon metadata protocols and caller-owned static Zstandard](docs/decisions/0215-use-bounded-paimon-metadata-protocols-and-static-zstd.md)
  — selects the pure metadata leaf and a direct optional edge to the existing
  registry codec cohort. Component tests do not grant native metadata or rows.

- [ADR-0214: Reintroduce local read-only Paimon through the generic plugin path](docs/decisions/0214-reintroduce-local-read-only-paimon-plugin.md)
  — owner-authorized scope on 2026-10-26; dependency selection, implementation
  and source-bound native acceptance remain staged in the Paimon plan.

- [ADR-0213: Reintroduce local read-only Hudi through the generic plugin path](docs/decisions/0213-reintroduce-local-read-only-hudi-plugin.md)
  — accepted scope on 2026-10-26; implementation, dependency decisions and
  fresh native acceptance remain separate in the Hudi execution plan.


- [ADR-0212: Adopt inventoried official Iceberg core and provider](docs/decisions/0212-adopt-inventoried-iceberg-core-and-provider.md)
  — owner-accepted on 2026-10-25: exact official core/provider inventories and
  the reviewed 810-record root graph. Frozen `e44b5a73` dependency compiler,
  cohort and fresh scoped native compatibility pass; format constructor/source/
  P-C/W and row admission remain separate. The [selection record](docs/research/iceberg-application-dependency-selection-20261025.md)
  owns exact executed scope and evidence.
- [ADR-0211: Permit the upstream Delta allocator pin exception](docs/decisions/0211-permit-upstream-delta-allocator-pin-exception.md)
  — owner-accepted policy only: alloc-stdlib 0.2.4→0.2.2, preserving the other 659
  old registry identities; lock/SDK/selected-cohort results are source-bound,
  fresh core and scoped native compatibility checks pass. Final review and
  publication are tracked in [#724](https://github.com/prisena/prisena/pull/724).
- [ADR-0209: Adopt the inventoried Delta provider for a local NoDV row profile](docs/decisions/0209-adopt-inventoried-delta-provider-for-local-nodv-rows.md)
  — owner-accepted dependency/SDK/floor policy; selection and scoped automated
  results and scoped native compatibility are recorded. Final review/publication
  are tracked in [#724](https://github.com/prisena/prisena/pull/724); provider rows remain unadmitted.

- [ADR-0208: Normalize checked Iceberg records through inventoried official sources](docs/decisions/0208-normalize-checked-iceberg-records-through-inventoried-sources.md)
  — accepted finite excluded normalization/reader-injection source contract; fresh main-based source gates pass; independent review/publication remain pending.

- [ADR-0207: Import a complete reconciled Delta seed through the official core](docs/decisions/0207-import-reconciled-delta-seed-through-official-core.md)
  — finite excluded typed-seed proof merged in #716; native adoption remains separate.

- [ADR-0206: Lend one actual local LiveRead engine context](docs/decisions/0206-lend-one-actual-local-live-read-engine-context.md)
  — Proposed; optional mechanism/Snapshot tests and five-format existing-caller
  native compatibility are source-bound; Some-profile/production admission
  and complete native budgeting remain separate.

- [ADR-0205: Bind a gated Delta active-data source closure at Open](docs/decisions/0205-bind-gated-delta-active-data-source-closure-at-open.md)

- [ADR-0222: Retain original Query value owners through result encoding](docs/decisions/0222-retain-original-query-value-owners-through-result-encoding.md)
  — accepted shared value-lifetime contract; implementation remains in
  [draft #772](https://github.com/prisena/prisena/pull/772). This documentation-only
  identity allocation admits no production Some profile or native rows.

- [ADR-0204: Retire local LiveRead accounts before terminal capacity](docs/decisions/0204-retire-local-live-read-accounts-before-terminal-capacity.md)

- [ADR-0203: Retain original Session admission through source cleanup](docs/decisions/0203-retain-original-session-admission-through-source-cleanup.md)

- [ADR-0202: Prepare one actual Query context before provider binding](docs/decisions/0202-prepare-one-actual-query-context-before-provider-binding.md)

- [ADR-0201: Fence Query table source activity before final verification](docs/decisions/0201-fence-query-table-source-activity-before-final-verification.md)

- [ADR-0200: Fund classified held-member reads from original Query owners](docs/decisions/0200-fund-classified-held-member-reads-from-original-query-owners.md)
- [ADR-0199: Admit complete OCF records through a neutral guarded path](docs/decisions/0199-admit-complete-ocf-records-through-a-neutral-guarded-path.md)

- [ADR-0198: Fund current Query source planning and execution separately](docs/decisions/0198-fund-current-query-source-planning-and-execution.md)

- [ADR-0197: Admit an explicit checked column-range source profile](docs/decisions/0197-admit-explicit-checked-column-range-source-profile.md)

- [ADR-0196: Share the bounded OCF reader](docs/decisions/0196-share-bounded-ocf-reader.md)

- [ADR-0195: Admit an owned checked data handoff](docs/decisions/0195-admit-owned-checked-data-handoff.md)

- [ADR-0194: Inventory Delta provider read-context source](docs/decisions/0194-inventory-delta-provider-read-context-source.md)

- [ADR-0191: Share bounded JSON allocation admission](docs/decisions/0191-share-bounded-json-allocation-admission.md)
- [ADR-0193: Allow retained byte-window projections](docs/decisions/0193-allow-retained-byte-window-projections.md)
- [ADR-0192: Share bounded Parquet protocol primitives](docs/decisions/0192-share-bounded-parquet-protocol-primitives.md)
- [ADR-0190: Recognize directory targets and select explicit metadata](docs/decisions/0190-recognize-directory-targets-and-select-explicit-metadata.md)
- [ADR-0189: Grant local table roots read-only Worker extensions](docs/decisions/0189-grant-local-table-roots-read-only-worker-extensions.md)
- [ADR-0188: Reintroduce local read-only Delta Lake and Iceberg through generic plugins](docs/decisions/0188-reintroduce-local-delta-and-iceberg-generic-plugins.md)
- [ADR-0187: Adopt an inventoried checked Avro reader](docs/decisions/0187-adopt-an-inventoried-checked-avro-reader.md)
- [ADR-0186: Adopt an inventoried checked ORC reader](docs/decisions/0186-adopt-an-inventoried-checked-orc-reader.md)
- [ADR-0185: Use published ORC declarations behind bounded capture](docs/decisions/0185-use-published-orc-declarations-behind-bounded-capture.md)
- [ADR-0184: Reintroduce local read-only ORC and Avro through generic plugins](docs/decisions/0184-reintroduce-orc-and-avro-through-generic-plugins.md)
- [ADR-0001: Use Tauri with a Rust-native data implementation](docs/decisions/0001-tauri-rust-react.md)
- [ADR-0003: Depend on published DataFusion releases](docs/decisions/0003-published-datafusion-release.md)
- [ADR-0004: Use Prisena as the product name](docs/decisions/0004-prisena-product-name.md)
- [ADR-0005: Align the technical identity with Prisena](docs/decisions/0005-prisena-technical-identity.md)
- [ADR-0006: Keep brand exploration in GitHub Issues](docs/decisions/0006-brand-exploration-in-github-issues.md)
- [ADR-0019: Defer Workspace and source persistence](docs/decisions/0019-defer-workspace-persistence.md)
- [ADR-0020: Keep the current prototype English-only](docs/decisions/0020-keep-the-prototype-english-only.md)
- [ADR-0038: Park the GPUI-native Workbench route](docs/decisions/0038-park-the-gpui-native-workbench-route.md)
- [ADR-0039: Split the Rust kernel by concern](docs/decisions/0039-split-the-rust-kernel-by-concern.md)
- [ADR-0071: Separate prototype format exposure from release admission](docs/decisions/0071-separate-prototype-format-exposure-from-release-admission.md)
- [ADR-0147: Retire non-Rust ORC and Hudi generation](docs/decisions/0147-retire-non-rust-orc-and-hudi-generation.md)
- [ADR-0149: Focus the default data engineering product on Parquet](docs/decisions/0149-focus-the-default-product-on-parquet.md)
- [ADR-0155: Simplify to one format-generic plugin path, a single Worker binary and build-identity admission](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)
- [ADR-0161: Upgrade the published engine and toolchains](docs/decisions/0161-upgrade-the-published-engine-and-toolchains.md)
- [ADR-0301: Upgrade the engine to DataFusion 56 and Arrow/Parquet 60](docs/decisions/0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)
  — accepted with the merged upgrade series; supersedes in part ADR-0161's
  selected releases, ADR-0215's Zstandard identities, ADR-0186/0187's ORC and
  Avro sources and ADR-0208/0212's Iceberg revisions, and pauses Delta.

### Workspace, Tab, Run and native Window lifetime

- [ADR-0002: Use the Inspector Workbench interaction model](docs/decisions/0002-inspector-workbench.md)
- [ADR-0007: Preserve native Plan Artifacts and derive versioned projections](docs/decisions/0007-native-plan-artifacts-and-derived-projections.md)
- [ADR-0008: Use a same-Run Plan Phase Pair for side-by-side inspection](docs/decisions/0008-same-run-plan-phase-pair.md)
- [ADR-0009: Use a tabs-first Workspace and make Comparison explicit](docs/decisions/0009-tabs-first-workspace-and-explicit-comparison.md)
- [ADR-0010: Bind each File Tab to a revision-scoped Inspection Session](docs/decisions/0010-revision-bound-inspection-sessions.md)
- [ADR-0011: Separate structure inspection from query analysis](docs/decisions/0011-separate-structure-inspection-and-query-analysis.md)
- [ADR-0013: Use pane-local Tabs for independent inspection and query work](docs/decisions/0013-use-pane-local-tabs-for-inspection-and-query.md)
- [ADR-0014: Use Workspace Roots for discovery and Tab-local navigation for depth](docs/decisions/0014-use-workspace-roots-and-tab-local-navigation.md)
- [ADR-0235: Freeze the Storage Browser observation contract](docs/decisions/0235-freeze-storage-browser-observation-contract.md)
  — owner-accepted D1: the native Driver/observation contract and the bounded
  observation wire protocol that later work packages implement.
  ADR-0298 (2026-11-19) replaces decision 2's per-operation HDFS credentials
  and, within one Connection Revision, the exclusion of cross-owner pooling.
- [ADR-0300: Preserve HDFS file layout refusals in Storage Browser](docs/decisions/0300-preserve-hdfs-file-layout-refusals-in-storage-browser.md)
  — coordinator CR-7 adds two closed v2 entry kinds and matching terminal Open
  refusal codes. [#1220](https://github.com/prisena/prisena/issues/1220) owns
  the source and presentation integration.
- [ADR-0246: Retain prepared work through Storage Browser rejection](docs/decisions/0246-retain-prepared-work-through-storage-browser-rejection.md)
  — coordinator CR-4: explicit rejection returns actual unfinished ownership
  and original payment to quarantine; idle release and raw Drop stay distinct.
  Native lifecycle only, with no wire, resource-limit or authority change.
- [ADR-0247: Carry passive layout hints in Storage Browser status](docs/decisions/0247-carry-passive-layout-hints-in-browser-status.md)
  — coordinator CR-5: optional bounded passive layout hints follow the existing
  committed-view status transaction. Current producers omit the field;
  matching, presentation and native acceptance remain separate, with no new
  recognition or Open authority.
- [ADR-0243: Keep Storage Browser directories window-only until measured demand; index memory before disk](docs/decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md)
  — D9 under the owner's 2026-10-31 delegation: no index in v1; gates by
  remedy (ordered paging and streaming passes: T1 and T4; memory index: T1 to
  T4; disk spill: T5, an existing memory index and a new record); the
  coordinator's parity override for paging and the memory index; boundaries
  for any index; not implemented.
- [ADR-0018: Bind Tabs to Files and Execution Runs](docs/decisions/0018-bind-tabs-to-files-and-runs.md)
- [ADR-0033: Use recursive directional Editor Groups](docs/decisions/0033-use-recursive-directional-editor-groups.md)
- [ADR-0116: Open the Tab before reading its source](docs/decisions/0116-open-the-tab-before-reading-its-source.md)
- [ADR-0117: Queue source requests behind two concurrent Opens](docs/decisions/0117-queue-source-requests-behind-two-concurrent-opens.md)
- [ADR-0119: Detach Tabs into Workspace-owned Editor Windows](docs/decisions/0119-detach-tabs-into-workspace-owned-editor-windows.md)
- [ADR-0120: Use native title bars for Editor Windows](docs/decisions/0120-use-native-title-bars-for-editor-windows.md)
- [ADR-0121: Open new Tabs in the focused window, and move Tabs between existing ones](docs/decisions/0121-open-new-tabs-in-the-focused-window-and-move-tabs-between-existing-ones.md)
- [ADR-0122: Create the main Window once and deny Editor Windows a Workbench](docs/decisions/0122-create-the-main-window-once-and-deny-editor-windows-a-workbench.md)
- [ADR-0123: Keep Tab drag a single Workspace-owned move](docs/decisions/0123-keep-tab-drag-a-single-workspace-owned-move.md)
- [ADR-0124: Manage Workspace Editor Windows as independent native windows](docs/decisions/0124-manage-workspace-editor-windows-as-independent-native-windows.md)
- [ADR-0125: Reveal a torn-off Editor Window under the released Tab](docs/decisions/0125-reveal-a-torn-off-editor-window-under-the-released-tab.md)
- [ADR-0126: Give an Editor Window the Workspace window's chrome](docs/decisions/0126-give-an-editor-window-the-workspace-windows-chrome.md)
- [ADR-0127: Name the window a chrome drag moves](docs/decisions/0127-name-the-window-a-chrome-drag-moves.md)
- [ADR-0172: Close an Editor Window's Tabs with the window](docs/decisions/0172-close-an-editor-windows-tabs-with-the-window.md)
- [ADR-0180: Give every accepted Query Run its own Run Tab and report its metrics capture apart from it](docs/decisions/0180-give-every-accepted-query-run-its-own-run-tab.md)

### Workbench shell and Tool layout

- [ADR-0029: Adopt a VS Code-shaped Workbench Shell on macOS-native chrome](docs/decisions/0029-adopt-a-vs-code-shaped-shell-on-macos-native-chrome.md)
- [ADR-0031: Adopt the locked VS Code 2026 Workbench direction](docs/decisions/0031-adopt-the-vs-code-2026-workbench-direction.md)
- [ADR-0032: Reuse bounded Code-OSS visual primitives through Prisena adapters](docs/decisions/0032-reuse-bounded-code-oss-visual-primitives.md)
- [ADR-0034: Adopt a presentation-only Tool Dock Layout](docs/decisions/0034-adopt-a-presentation-only-tool-dock-layout.md)
- [ADR-0035: Refine Tool regions and active-context projections](docs/decisions/0035-refine-tool-regions-and-active-context-projections.md)
- [ADR-0037: Move the Panel and Editor Groups by drag, on corrected Modern UI metrics](docs/decisions/0037-move-the-panel-and-editor-groups-by-drag.md)
- [ADR-0040: Split Preview and Run Result into contextual Tool Views](docs/decisions/0040-split-preview-and-run-result-tool-views.md)
- [ADR-0045: Keep Page Detail inline and restore Physical entries](docs/decisions/0045-keep-page-detail-inline-and-restore-physical-entries.md)
- [ADR-0046: Let the Bottom Panel use the viewport](docs/decisions/0046-let-the-bottom-panel-use-the-viewport.md)
- [ADR-0094: Align the Command Center, Quick Access, and Welcome with the 1.132 Modern UI](docs/decisions/0094-align-the-command-center-quick-access-and-welcome-with-the-1132-modern-ui.md)
- [ADR-0095: Align the Activity rail, side bar, and tab selection with the 1.136.1 Modern UI](docs/decisions/0095-align-the-activity-rail-side-bar-and-tab-selection-with-the-1136-modern-ui.md)
- [ADR-0096: Size editor Tabs to their labels and shrink before scrolling](docs/decisions/0096-size-editor-tabs-to-their-labels-and-shrink-before-scrolling.md)
- [ADR-0097: Make the empty Explorer a welcome pane and close the card seam to 4px](docs/decisions/0097-make-the-empty-explorer-a-welcome-pane-and-close-the-card-seam.md)
- [ADR-0118: Open VS Code-shaped context menus on Tabs, the Activity Bar and the Panel](docs/decisions/0118-open-vs-code-shaped-context-menus-on-tabs-the-activity-bar-and-the-panel.md)
- [ADR-0173: Remember the Workbench layout and presentation choices across restarts](docs/decisions/0173-remember-the-workbench-layout-and-presentation-choices.md)
- [ADR-0174: Let every Workbench boundary follow the pointer](docs/decisions/0174-let-every-workbench-boundary-follow-the-pointer.md)
- [ADR-0182: Read a Run's evidence on its page and retire the Run Result Tool](docs/decisions/0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md)

### Parquet capture and bounded evidence

- [ADR-0015: Add Parquet Page inspection and inline current-data preview](docs/decisions/0015-add-parquet-page-inspection-and-inline-data-preview.md)
- [ADR-0041: Add bounded Parquet Page Detail evidence](docs/decisions/0041-add-bounded-parquet-page-detail-evidence.md)
- [ADR-0050: Publish structure snapshots at one validated boundary](docs/decisions/0050-publish-structure-snapshots-at-one-validated-boundary.md)
- [ADR-0051: Freeze format-native structure arenas behind a capture runtime](docs/decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md)
- [ADR-0052: Admit structure snapshots through a versioned budget policy](docs/decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md)

### Remote authority, settings and credentials

- [ADR-0298: Read remote sources through a Host storage access layer](docs/decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)
  — owner decision of 2026-11-19: one engine-free layer in the Host with
  list, stat and read-range per protocol; a Storage Session per Connection
  Revision, Credential Binding and trust epoch, retaining credentials only
  for HDFS tickets; a per-Job Range Channel to Format Workers, which hold no
  remote credential and need no network; browsing and read authority kept
  apart; remote work resumed on `main` from `71f2d41a1`. Supersedes ADR-0228
  and parts of ADR-0140, ADR-0224, ADR-0226, ADR-0232, ADR-0235, ADR-0245
  and ADR-0293; supersedes the per-operation connections of ADR-0236,
  ADR-0237, ADR-0240 and ADR-0241 only once their stage shows reuse is safe;
  refines ADR-0242 and ADR-0167; not implemented.
- [ADR-0299: Bound remote reads by operation envelopes and process limits](docs/decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)
  — owner decision of 2026-11-19: one Remote Read Budget Policy envelope per
  operation plus process limits on concurrency, queues and in-flight buffers,
  enforced by counters; no per-allocation prepayment, cross-process ledger or
  patched transport. Supersedes ADR-0248, ADR-0249, ADR-0252, ADR-0228
  clause 5, ADR-0250 items 3 and 4, ADR-0245 D-H2 and D-H5's counts, ADR-0232
  item 4's funding and the account-zero evidence of ADR-0220 and ADR-0224;
  not implemented.
- [ADR-0053: Persist Connections and issue native access capabilities](docs/decisions/0053-persist-connections-and-issue-native-access-capabilities.md)
- [ADR-0054: Guard remote objects at one native capability boundary](docs/decisions/0054-guard-remote-objects-at-one-native-capability-boundary.md)
- [ADR-0055: Bind one path to each native Window](docs/decisions/0055-bind-one-path-to-each-native-window.md)
- [ADR-0056: Preserve the Session seam for remote Targets](docs/decisions/0056-preserve-the-session-seam-for-remote-targets.md)
- [ADR-0057: Page structure before recognizing targets](docs/decisions/0057-page-structure-before-recognizing-targets.md)
- [ADR-0102: Adopt application settings across three domains](docs/decisions/0102-adopt-application-settings-across-three-domains.md)
- [ADR-0176: Support a persisted high-refresh preference on macOS](docs/decisions/0176-support-a-persisted-high-refresh-preference-on-macos.md)
- [ADR-0152: Own credentials in a user-controlled SQLCipher vault](docs/decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
- [ADR-0236: Browse FTPS through a hand-written TLS-only client](docs/decisions/0236-browse-ftps-through-a-hand-written-tls-only-client.md)
  — owner-selected D7 route: explicit/implicit FTPS only, root or leaf-pin
  trust, `PROT P` before credentials, control-peer data addresses,
  `close_notify`-plus-226 completion, MLSD only and retired connections.
  Supplemented by ADR-0241.
- [ADR-0241: Configure FTPS Connections with vault passwords and pinned leaf certificates](docs/decisions/0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md)
  — owner D7 (2026-10-29) as implemented by WP11b: local V8 / portable V7
  FTPS variants (explicit or implicit TLS, anonymous login names refused), a
  native password sheet and a PFTP vault envelope, a local-only leaf-pin trust
  record with the certificate's display facts and a trust epoch, an unpinned
  first-contact Driver mode with native opaque observations confirmed only in
  a native sheet, per-operation acquisition with a pin check, the Mounted Root
  Check (one MLSD batch) and the owner's three SFTP rules of 2026-10-31
  applied to FTPS; system roots and private CAs deferred.
- [ADR-0242: Read SFTP and FTPS files through bounded Host-captured copies](docs/decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)
  — D10 under the owner's 2026-10-31 delegation: one explicit captured-copy
  profile; the Host copies one regular file (at most 512 MiB, a D8 value)
  into an unlinked, Session-bound local copy and the Format Worker reads only
  its descriptor; no Reader role and no SFTP/FTPS credential in the Worker;
  SFTP live reading deferred, FTPS live reading not qualified; refines
  ADR-0140 for this profile only; implemented on the opt-in Storage Browser
  path by WP12 (through #960), owner native acceptance pending.
  ADR-0298 (2026-11-19) makes the Host range path primary and keeps the copy.

### Inspection Documents, revision pages and Quick Look

- [ADR-0075: Compose middle pages as an Account Grid of coverage-declared evidence cards](docs/decisions/0075-account-grid-middle-page-grammar.md)
- [ADR-0076: Order a middle page's accounts by how deep into the evidence they reach](docs/decisions/0076-order-account-cards-by-evidence-depth.md)
- [ADR-0077: Give each middle page one most-detailed account, and state it last](docs/decisions/0077-one-most-detailed-account-per-page.md)
- [ADR-0078: Make the evidence window one configurable length, defaulting to 50](docs/decisions/0078-configure-the-evidence-window-length.md)
- [ADR-0079: The deepest account renders its window whole, and a window with nowhere to go draws no control](docs/decisions/0079-the-deepest-account-renders-its-window-whole.md)
- [ADR-0087: Adopt the Quick Look Account and the picture body kind](docs/decisions/0087-adopt-the-quick-look-account-and-picture-body.md)
- [ADR-0109: Give the Source Revision its own page](docs/decisions/0109-give-the-source-revision-its-own-page.md)
- [ADR-0131: Give every Quick Look picture one grid](docs/decisions/0131-give-every-quick-look-picture-one-grid.md)
- [ADR-0132: Filter a picture's rows as a subject, on the target's scale](docs/decisions/0132-filter-a-picture-s-rows-as-a-subject-on-the-target-s-scale.md)
- [ADR-0156: Draw Inspection Documents as a spec sheet, with a File tool, compound rows and the file's layout](docs/decisions/0156-draw-inspection-documents-as-a-spec-sheet.md)
- [ADR-0157: State an account's coverage only where it falls short, and draw the Structure overview without a footer](docs/decisions/0157-state-coverage-only-where-it-falls-short.md)
- [ADR-0158: State the routed subject's properties in a Properties tool, as one balanced list](docs/decisions/0158-state-the-routed-subjects-properties-in-a-balanced-list.md)
- [ADR-0159: Drop the Structure overview's table twin](docs/decisions/0159-drop-the-structure-overviews-table-twin.md)
- [ADR-0160: Read a page's detail when it opens](docs/decisions/0160-read-a-pages-detail-when-it-opens.md)
- [ADR-0175: State each reading once, and draw every listing one line a row between column rules](docs/decisions/0175-state-each-reading-once-and-rule-one-line-listings.md)
- [ADR-0177: Open every layer page with its figures, one picture of its parts, then its details](docs/decisions/0177-open-every-layer-page-with-figures-a-picture-then-details.md)
- [ADR-0178: Browse a Page's complete bytes in fixed windows](docs/decisions/0178-browse-a-pages-complete-bytes-in-fixed-windows.md)
- [ADR-0179: Read a page's rows while the Preview Tool is shown](docs/decisions/0179-read-a-pages-rows-while-the-preview-tool-is-shown.md)
- [ADR-0233: Build held Parquet footer pages in one shared leaf](docs/decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md)
  — table plugins draw a held data file's footer as Parquet's data file, Row
  Group and Column Chunk pages, every request paid from their own original P.

### Parquet generation

- [ADR-0089: Expose format-native generation options](docs/decisions/0089-expose-format-native-generation-options.md)
- [ADR-0091: Add an offline test-data Generator Activity](docs/decisions/0091-add-an-offline-test-data-generator.md)
- [ADR-0092: Show a generation as a Workbench Tab](docs/decisions/0092-show-a-generation-as-a-workbench-tab.md)

### Icon sources and semantic marks

- [ADR-0047: Realign the application icon with the macOS icon contract](docs/decisions/0047-realign-the-app-icon-with-the-macos-icon-contract.md)
- [ADR-0058: Replace the beam mark with a fanned glass stack](docs/decisions/0058-replace-the-beam-mark-with-a-fanned-glass-stack.md)
- [ADR-0072: Generate the app icon before every Tauri launch](docs/decisions/0072-generate-the-app-icon-before-every-tauri-launch.md)
- [ADR-0098: Own semantic marks through a compiled source graph](docs/decisions/0098-own-semantic-marks-through-a-compiled-source-graph.md)
- [ADR-0099: Give identity weight and keep structure quiet](docs/decisions/0099-give-identity-weight-and-keep-structure-quiet.md)
- [ADR-0100: Put the mnemonic inside the Target Icon](docs/decisions/0100-put-the-mnemonic-inside-the-target-icon.md)
- [ADR-0101: Give each namespace its own Render Profile set](docs/decisions/0101-give-each-namespace-its-own-render-profile-set.md)
- [ADR-0103: Share a structure silhouette wherever two formats share a concept](docs/decisions/0103-share-a-structure-silhouette-wherever-formats-share-a-concept.md)
- [ADR-0104: Settle what the Storage namespace spends](docs/decisions/0104-settle-the-storage-namespace-budget.md)
- [ADR-0105: Admit the Workbench's own marks into the registry](docs/decisions/0105-admit-the-workbench-marks-into-the-registry.md)
- [ADR-0106: Draw the Target Icon as a pictorial mark, one target at a time](docs/decisions/0106-draw-the-target-icon-as-a-pictorial-mark.md)
- [ADR-0107: Make schema and Preview metadata readable](docs/decisions/0107-make-schema-and-preview-metadata-readable.md)
- [ADR-0111: Give every Outline concept its own Structure Glyph](docs/decisions/0111-give-every-outline-concept-its-own-structure-glyph.md)

### Plugin seams and Worker lifecycle

- [ADR-0070: Keep format extension static and Session-shaped](docs/decisions/0070-keep-format-extension-static-and-session-shaped.md)
- [ADR-0139: Track Format Worker availability independently](docs/decisions/0139-track-format-worker-availability-independently.md)
- [ADR-0140: Delegate Session source authority to Format Workers](docs/decisions/0140-delegate-session-source-authority-to-format-workers.md)
  — partially refined by ADR-0242 for the SFTP/FTPS captured-copy profile
  (decided 2026-10-31; implemented on the opt-in path, native acceptance pending).
  ADR-0298 (2026-11-19) supersedes its Worker-side reads for remote sources.
- [ADR-0165: Deliver local sources to Workers as opened descriptors](docs/decisions/0165-deliver-local-sources-to-workers-as-opened-descriptors.md)
- [ADR-0167: Confine each Worker process with a Seatbelt profile](docs/decisions/0167-confine-each-worker-process-with-a-seatbelt-profile.md)
- [ADR-0141: Own Inspection Sessions in Format Workers](docs/decisions/0141-own-inspection-sessions-in-format-workers.md)
- [ADR-0142: Run Worker operations as asynchronous jobs](docs/decisions/0142-run-worker-operations-as-asynchronous-jobs.md)
- [ADR-0162: Recover known-Job observation timeouts before abandoning execution](docs/decisions/0162-recover-known-job-observation-timeouts.md)
- [ADR-0163: Transfer claimed result ownership to the Workbench](docs/decisions/0163-transfer-claimed-result-ownership-to-the-workbench.md)
- [ADR-0164: Preserve bounded operation diagnostics](docs/decisions/0164-preserve-bounded-operation-diagnostics.md)
- [ADR-0168: Carry each connection's Jobs on one ordered channel](docs/decisions/0168-carry-each-connections-jobs-on-one-ordered-channel.md)
- [ADR-0169: Share Query resource reservations by Worker cohort](docs/decisions/0169-share-query-resource-reservations-by-worker-cohort.md)
- [ADR-0181: Deliver a Run's complete metric evidence to the Workbench under a per-Run budget](docs/decisions/0181-deliver-a-runs-complete-metric-evidence-to-the-workbench.md)
- [ADR-0183: Hold a Run's staged evidence to its limit, giving up metrics before plan phases](docs/decisions/0183-hold-a-runs-staged-evidence-to-its-limit.md)
- [ADR-0143: Route Query by target kind and capability](docs/decisions/0143-route-query-by-target-kind-and-capability.md)
- [ADR-0145: Derive frontend capability availability from live Worker state](docs/decisions/0145-derive-frontend-capability-availability-from-live-worker-state.md)
- [ADR-0146: Own generation, publication and helpers in the Worker](docs/decisions/0146-own-generation-publication-and-helpers-in-the-worker.md)
- [ADR-0166: Deliver generation output parents as opened descriptors](docs/decisions/0166-deliver-generation-output-parents-as-opened-descriptors.md)
- [ADR-0153: Keep frontend plugin state in Workbench-owned lifetime slots](docs/decisions/0153-keep-frontend-plugin-state-in-workbench-owned-slots.md)

- [ADR-0170: Record data-free performance captures through the Host](docs/decisions/0170-record-data-free-performance-captures-through-the-host.md)

## Record policy

[ADR-0214](docs/decisions/0214-reintroduce-local-read-only-paimon-plugin.md)
owns Paimon read-only scope.
[ADR-0210](docs/decisions/0210-add-local-readonly-duckdb-plugin.md) accepts
DuckDB scope, merged in [#739](https://github.com/prisena/prisena/pull/739), and
[ADR-0213](docs/decisions/0213-reintroduce-local-read-only-hudi-plugin.md)
accepts Hudi scope, merged in [#741](https://github.com/prisena/prisena/pull/741).
ADR-0212 remains reserved for Iceberg [#731](https://github.com/prisena/prisena/pull/731).
[ADR-0215](docs/decisions/0215-use-bounded-paimon-metadata-protocols-and-static-zstd.md)
selects bounded Paimon metadata protocols and the existing-registry static-Zstandard
component; native capture and row acceptance remain separate gates.
[ADR-0222](docs/decisions/0222-retain-original-query-value-owners-through-result-encoding.md)
canonically identifies the accepted shared Query value-lifetime contract;
implementation remains in [draft #772](https://github.com/prisena/prisena/pull/772),
with production Some-profile and native adoption pending.
[ADR-0223](docs/decisions/0223-admit-explicit-flat-signed-int8-range-reading.md)
canonically identifies the checked signed INT8 helper in [PR #780](https://github.com/prisena/prisena/pull/780),
without native PK adoption.
ADR-0224 is allocated to the accepted HDFS service-credential/controlled-DN policy.
ADR-0225 selects the first HDFS algorithm policy under standing owner delegation.
ADR-0226 selects the first closed-file HDFS source/validation/budget contract.
ADR-0227 selects explicit HDFS Connection/mount/check/activation configuration.
ADR-0228 selects the same-binary per-Job HDFS Reader and final-receipt boundary.
ADR-0229 is reserved by the active [Integrate ordinary checked Delta and Iceberg query sources](https://github.com/prisena/prisena/pull/738) proposal.
ADR-0230 records the owner-approved separate ordinary/GSS DataNode listeners.
ADR-0231 records the owner-accepted controlled Java runtime/module maintenance
route for HDFS. ADR-0232 selects the current pure Rust HDFS client direction.
ADR-0233 builds held Parquet footer pages in one shared leaf. ADR-0234 funds
table plugins' metadata tables from the Query's planning P. ADR-0236
records the owner-selected FTPS browsing trust boundary (WP11a), and
[ADR-0237](docs/decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md)
pins the SFTP transport (russh 0.65.0) under the owner's D6 choice (WP10a).
[ADR-0238](docs/decisions/0238-revise-storage-browser-contract-v2.md) amends the Storage Browser native/wire contract through coordinator CR-1; its D8 values were adopted under the owner's delegation (2026-10-31), and WP-P measurement may revise them.
[ADR-0239](docs/decisions/0239-complete-storage-browser-native-integration-seams.md) records coordinator-approved CR-2: effective Slice narrowing, paid recognition, shared descriptor Open and deferred source preparation.
[ADR-0240](docs/decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md) records the WP10b SFTP Connection, credential and host-key trust contract under the owner's D6 decision.
[ADR-0241](docs/decisions/0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md) records the WP11b FTPS Connection, password and certificate trust contract under the owner's D7 decision.
[ADR-0242](docs/decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md) (D10, SFTP/FTPS reading through Host-captured copies), [ADR-0243](docs/decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md) (D9, window-only directories until measured demand, with the coordinator's parity override) and [ADR-0244](docs/decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md) (D11, passive remote layout hints; no remote table Open, copies or Catalogs) were decided by the coordinator under the owner's 2026-10-31 delegation. ADR-0242 is implemented on the opt-in Storage Browser path (WP12) and awaits owner native acceptance; ADR-0243 remains unimplemented; ADR-0244 has only the CR-5 wire contract, with passive matching, presentation and native acceptance still pending.
[ADR-0245](docs/decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md) records the HDFS track decisions D-H1 to D-H16 and the coordinator's Host dependency boundary (decision 17) under the same delegation; it refines ADR-0225 to ADR-0228 and applies ADR-0224's activation checklist per role without overriding the owner-accepted ADR-0224, ADR-0230, ADR-0231, ADR-0232 or the #752 scope. Status prefaces on ADR-0224 to ADR-0228 and on ADR-0140 (for ADR-0242) were added with these records, when none of them was implemented; the ADR-0140 preface now records WP12's implementation.
[ADR-0246](docs/decisions/0246-retain-prepared-work-through-storage-browser-rejection.md) records coordinator CR-4 under the existing HD-5 actor task: a required native rejection hook preserves actual unfinished ownership and original payment through Scheduler quarantine, partially amending ADR-0235 without changing wire, limits or authority.
ADR-0247 is accepted for the CR-5 layout-hint wire contract. **ADR-0248** governs
HD-10's borrowed Host observation storage; **ADR-0249** governs HD-12's Reader
source/predebit; **ADR-0250** governs the fixed NN application receive profile
merged in PR #975.
[ADR-0251](docs/decisions/0251-preserve-native-explicit-retry-origin-in-preparation.md)
records coordinator CR-6: native explicit-retry provenance stays in the original
preparation request. Its contract-only migration used neutral constructors;
current Core/HDFS behavior adoption is recorded in Architecture and retains
separate native acceptance.
[ADR-0252](docs/decisions/0252-qualify-reader-startup-with-finite-original-accounting.md)
records finite selected Reader-startup accounting criteria and explicit system
residuals accepted by the coordinator under the standing delegation. It changes
no authority or role-activation boundary and opens no startup qualification
constructor.
[ADR-0253](docs/decisions/0253-default-to-local-and-s3-storage-browser-with-explicit-protocol-opt-in.md)
records WP-F's Local/S3 default, explicit legacy fallback and retained HDFS/SFTP/FTPS
opt-in, refining ADR-0245 D-H11's HDFS activation timing. Its implementation
candidate does not close its merge/native gates.
[ADR-0296](docs/decisions/0296-pilot-a-development-worker-memory-ceiling.md) records the
owner-approved Delta development trial and its measured limits from
[#1068](https://github.com/prisena/prisena/issues/1068).
The next provisional unreserved record is **ADR-0302**. ADR-0254 to ADR-0292
exist only on `remote-storage-development`; ADR-0299 retires their accounting
model and they are not brought to `main`. Coordinate against current main and
active work before allocation. Archived numbers remain reserved.
[ADR-0235](docs/decisions/0235-freeze-storage-browser-observation-contract.md)
freezes Storage Browser's native/wire observation contract for downstream work
(owner-accepted D1 of the storage browser execution plan). It enables no
application path, dependency or source.
ADR-0216/0217 are existing Worker/source contracts; ADR-0218 accepts the local-development DuckDB native C++ funding boundary, and ADR-0219 accepts neutral database Query bindings
(merged in [#777](https://github.com/prisena/prisena/pull/777)).
ADR-0220/0221 canonically identify the original accepted HDFS route/cohort and
credential policies; their provisional 0210/0213 bodies remain verbatim behind
navigation notices. ADR-0224 partially supersedes ADR-0221's delivery/cleanup route
following the owner's direct 2026-10-27 acceptance. HDFS application dependencies,
handoff decision, Connection/source/crypto qualification, implementation, shared-client
compatibility and native acceptance remain gated in the
[decision map](https://github.com/prisena/prisena/issues/752).
ADR-0205 records the gated source-closure proposal in this checkout; ADR-0206 records the proposed optional actual local LiveRead context contract;
its compiled mechanism/component evidence grants no production profile or row
authority. The owner accepted ADR-0209 and ADR-0211's native Delta dependency/
SDK and single allocator exception policies on 2026-10-24. Their original bodies
remain verbatim; selection has source-bound automated/core and scoped native
results; final review/publication are tracked in [#724](https://github.com/prisena/prisena/pull/724).
ADR-0212 records the owner-approved Iceberg dependency policy; its selection
and verification remain distinct from native rows. ADR-0207 and ADR-0208 record only
their finite excluded source contracts. These statuses grant no row capability.
[The domain documentation policy](docs/agents/domain.md#when-to-write-a-decision-record)
owns the criteria for new records, immutable bodies and selective archival.
Current behavior belongs in its owning guide, with UI/copy/presentation changes
recorded in [CHANGELOG.md](CHANGELOG.md).

- [ADR-0171: Isolate bounded Worker diagnostic streams](docs/decisions/0171-isolate-bounded-worker-diagnostic-streams.md).


- [ADR-0229: Own local LiveRead encoded results outside source accounts](docs/decisions/0229-own-local-live-read-encoded-results.md)
  is the Proposed source-free result ownership parent; source integration and
  canonical ADR-0222 prerequisites do not enable a production table profile.

[ADR-0247](docs/decisions/0247-carry-passive-layout-hints-in-browser-status.md) records coordinator CR-5 for WP14-1: the optional, bounded positive layout-hint status follows the existing committed-view transaction. Current producers omit it; matching, presentation and native acceptance remain pending under ADR-0244. It adds no recognition or Open authority.
