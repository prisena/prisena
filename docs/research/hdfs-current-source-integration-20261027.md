# HDFS source integration at current main

Date: 2026-10-27. Read-only evidence for [Research bounded HDFS block-vector readers and current source integration](https://github.com/prisena/prisena/issues/787), supporting [Define HDFS source authority, revision checks and bounded reads](https://github.com/prisena/prisena/issues/758). Exact inspected commit: **`4ba666f055c4be41321dc9b07d97349639033490`**, branch `codex/hdfs-source-readiness`, initially clean. Every code link below binds this commit. Only this note is added by this audit; no branch change, services, credentials, application tests, implementation, policy, commit or GitHub mutation occurs.

The earlier [d9c source-seam audit](hdfs-source-contract-code-seams-20261026.md) remains historical. This note refreshes the integration points changed or rechecked since it, using AGENTS, the current index/glossary and owning [plugin](../PLUGINS.md), [architecture](../ARCHITECTURE.md), [vault](../CREDENTIAL_VAULT.md) and [S3](../S3_REMOTE_READING.md) contracts. It does not repeat HDFS consistency or cryptography research.

## Implemented seams and their limits

| Area | Current code fact | HDFS implication / qualification limit |
| --- | --- | --- |
| Settings and discovery | Local settings remain V5 and portable settings V4. [Version constants][S0] Connection endpoint/addressing/transport and Mounted Root fields are explicitly S3-shaped; credentials have only `VaultStatic` and `Anonymous`. Root's remote backend holds `Arc<S3DiscoveryClient>` and calls its `list_directory` through its retained runtime. [Settings][S1] [Root backend][S2] [List call][S3] | There is no native HDFS settings/location/backend variant. An S3 custom endpoint is not an HDFS Connection. Protocol-qualified settings, discovery and source authority require real changes; the reusable Window/Root/opaque-entry ownership already exists. |
| Directory pagination | Explorer pages clamp to 500; cursors are native, removed on consumption and matched to Root generation/parent. Existing retention caps are 5,000 visible entries/directory, 1,024 cursors, 256 cached directories and 20,000 cached entries/root. [Bounds][S4] [Cursor consumption][S5] [Publication][S6] | These are actual Explorer retention controls, not a bound on an HDFS RPC/protobuf allocation. Native table-evidence directory listing is a different, complete-or-fail local API, without a cursor; do not confuse it with Explorer pagination. [Directory contract][D1] |
| Host transport bounds | S3 discovery accepts response bodies up to 8 MiB, tokens up to 2,048 bytes and 20,000 list items, with three attempts. The code still collects `response.bytes()` before its body-length acceptance check. [Transport constants][S7] [Collection][S8] | Copying those limits does not establish pre-allocation NN frame, block-vector, location-array or directory-response bounds. A bounded HDFS reader must admit those structures before collection/decoding. |
| Activation | `focusOrOpen` still matches Root/Entry/Worker and calls `sessionIsLive`, which reads only Session presentation. The inspected branch has no fresh stat/HEAD or other Revision observation. [Liveness][S9] [Focus branch][S10] | The glossary's Activation Observation is not an implemented HDFS witness here. This is a scoped finding about that path, not a whole-repository absence claim. |
| Source and credential transport | Private `SourceAuthority` is local or S3-shaped remote. `CredentialMaterial` is Anonymous/AWS static with access key, secret, optional session token and optional expiry. Request/supply correlate Job, source, Connection Revision and readiness nonce; Worker rejects mismatches/revocation and reuse of a Generation by a peer Job. Host revalidates route epoch, Job and retained source on completion. [Source schema][S11] [Credential schema][S12] [Worker checks][S13] [Host completion][S14] | Lifecycle correlation is reusable; neither a keytab, HDFS delegation token nor service-ticket set has an implemented private payload/adapter. Do not overload AWS byte fields. Current vault policy and the separately authorized excluded GSS proof are not application integration. |
| Parquet range and Query binding | `WorkerParquetReader` still has only local and S3 remote backings. Remote Revision enforces ETag/version-conditioned exact ranges and final validation. The leaf consumes the small `ParquetRandomAccess` interface; Query's reader factory verifies the synthetic bound file identity before returning readers. [Backings][S15] [Remote witness/options][S16] [Range/final requests][S18] [Factory][S17] | The format/query seam is reusable without a new format plugin or unrestricted DataFusion HDFS store. A checked HDFS binding, owned block-vector witness, exact-range backend and typed source applicability are missing. S3 witness fields cannot be relabelled HDFS revisions. |

## Local read leases are implemented machinery, not an HDFS lease

The new Host `FileReadLease` is a move-only local regular-file capability: no-follow `openat`, byte/kind/link checks, nonblocking whole-file shared OFD lock, pinned parent FD, exact absent-sibling checks and repeated object/leaf observations before delivery. Deferred source preparation accepts the real typed lease only when the selected operation declares its policy; non-local scope plus a lease policy is refused. [Lease acquisition][L1] [Delivery recheck][L2] [Source preparation][L3] The descriptor send loop repeats its checkpoint around nonblocking attempts under the deadline. [Send loop][L4]

The declaration/catalog path exists, but **all eight generated plugin manifests examined set `local_file_read_lease: None`**: Avro:63, CSV:55, Delta:80, Hudi:44, Iceberg:64, ORC:75, Paimon:48 and Parquet:87 in their respective `plugins/formats/<id>/native/src/declaration.generated.rs`. [Parquet example][L5] Synthetic declarations exercise the mechanism; it does not enable leases for ordinary Parquet or authorize HDFS. The plugin guide's older “seven” count is not used as a current implementation count.

This lease is distinct from a Credential Access Lease and from an HDFS writer lease. Its local OS lock/namespace observations do not provide a remote server lock, immutable file image, conditional HDFS read or complete allocation bound. Host-owned scratch also now waits for actual process reap before removal; that lifecycle is not permission to use authentication files or a new credential persistence path. [Scratch cleanup][L6]

## Source stop, actual drain and final publication

`QueryTableGuard` still has a default no-op, nonblocking `request_stop`. The shared executor requests stop on planning failure/cancel and after execution, and admits success only after `validate_after_execution` following plan drain. It settles the actual planned owner/runtime rather than rebuilding the executed plan. [Guard][Q1] [Success boundary][Q2] This does not automatically join a client's independent runtime, sockets, caches or tasks.

There is real implemented drain machinery: `SourceDrain::request_close` fences/wakes without joining; `close_and_wait` waits until registered queued/running producers actually exit. `QueryTableReads` separately registers activity and owns a single close/wait path. [Producer drain][Q3] [Read activity][Q4] These APIs are not HDFS transports or file Revision checks. ORC and Avro Query guards concretely await producer drain before their source fence, so this is more than a declaration-only example. [ORC guard][Q5] [Avro guard][Q6]

Parquet's current guard implements final Revision validation and error explanation but no `request_stop` override. [Parquet guard][Q7] A future HDFS reader with background work must connect actual registration/stop/drain on every terminal path and retain all read-capable aliases through it; implementing `read_range` alone proves none of that. Producer/source quiescence, runtime shutdown, last buffer/error Drop and resource-account zero remain distinct claims.

The SDK and runtime defaults for optional local LiveRead profiles are `None`; the composition can forward an explicitly opted profile, while the examined CSV opt-in example is inside its test module. [Runtime default][Q8] [SDK default][Q10] [Test-only opt-in][Q11] Table/query component and fixture APIs must likewise be distinguished from current application entrypoints: for example Delta's logical component fixture is `test-support` gated. [Fixture gate][Q9] No declaration, fixture counter or retained row provider is evidence that HDFS body I/O or a bounded native HDFS Job has been implemented.

## Integration work implied by these facts, not selected changes

- Add explicit HDFS Connection/Mount/root-discovery and private source/credential variants while preserving native opaque selection, original Binding/Revision and epoch/readiness revalidation. Vault-lock semantics stay those of the owning vault guide.
- Introduce one checked HDFS Parquet reader behind the existing random-access/provider seam. Its complete block-vector capture, immutable expected values, bounded protocol decoding, source fence semantics and refresh/retry behavior need independent evidence; use neither an S3 disguise nor a full-file staging fallback.
- Connect the reader's real NN/DN work to stop, drain and final Query validation. An Explorer cursor, local OFD lease, generic guard method or runtime timeout is not that proof.
- Keep retained evidence separate from live source access and preserve failed/canceled Open's no-Session-publication rule. HDFS support remains unimplemented and natively unaccepted at this commit; this research adds no capability.

This audit ran no tests. Documentation/source references and new-file whitespace were checked; no current native, release, resource or security acceptance is inferred.

## Exact code references

[S1]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/application_settings.rs#L735-L813
[S2]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/workspace_root.rs#L161-L171
[S3]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/workspace_root.rs#L461-L482
[S4]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/workspace_root.rs#L17-L23
[S5]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/workspace_root.rs#L397-L422
[S6]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/workspace_root.rs#L522-L560
[S7]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/remote_discovery.rs#L27-L38
[S8]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/remote_discovery.rs#L805-L826
[S9]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/src/api/nativeInspectorApi.ts#L636-L646
[S10]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/src/api/nativeInspectorApi.ts#L1087-L1098
[S11]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-format-plugin-contract/proto/format_worker.proto#L186-L206
[S12]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-format-plugin-contract/proto/format_worker.proto#L338-L409
[S13]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-format-worker-runtime/src/job.rs#L2003-L2111
[S14]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/host.rs#L3187-L3208
[S15]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/plugins/formats/parquet/native/src/source.rs#L380-L419
[S16]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/plugins/formats/parquet/native/src/source.rs#L142-L211
[S17]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/plugins/formats/parquet/native/src/source.rs#L616-L634
[L1]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-format-plugin-host/src/file_read_lease.rs#L191-L257
[L2]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-format-plugin-host/src/file_read_lease.rs#L275-L333
[L3]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/source_authority.rs#L295-L342
[L4]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-format-plugin-host/src/descriptor_lane.rs#L173-L204
[L5]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/plugins/formats/parquet/native/src/declaration.generated.rs#L83-L89
[L6]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-format-plugin-host/src/scratch_directory.rs#L164-L187
[Q1]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-plugin-sdk/src/adapter.rs#L48-L62
[Q2]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-default-worker/src/query_engine.rs#L910-L968
[Q3]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-plugin-sdk/src/blocking_source.rs#L304-L331
[Q4]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-plugin-sdk/src/table_read_activity.rs#L121-L181
[Q5]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/plugins/formats/orc/native/src/rows.rs#L295-L314
[Q6]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/plugins/formats/avro/native/src/query.rs#L29-L52
[Q7]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/plugins/formats/parquet/native/src/source.rs#L509-L519
[Q8]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-format-worker-runtime/src/job.rs#L393-L405
[Q9]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/plugins/formats/delta/native/src/lib.rs#L32-L40
[D1]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/docs/PLUGINS.md#L767-L787
[S0]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-core/src/application_settings.rs#L33-L42
[S18]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/plugins/formats/parquet/native/src/source.rs#L299-L355
[Q10]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/crates/prisena-plugin-sdk/src/adapter.rs#L235-L246
[Q11]: https://github.com/prisena/prisena/blob/4ba666f055c4be41321dc9b07d97349639033490/plugins/formats/csv/native/src/lib.rs#L1053-L1064
