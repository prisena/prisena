# ADR-0244: Hint remote table layouts from observed listings; defer remote table Open, copies and Catalogs

- **Date:** 2026-10-31
- **Status:** Accepted (owner delegation 2026-10-31).
  - On 2026-10-31 the owner wrote on the
    [Storage Browser map #912](https://github.com/prisena/prisena/issues/912):
    "全都排上，全都按你推荐的方式设计，有些任务可以并发去实行，直到做完".
  - The coordinator reads this as delegating the deferred gates D9–D11 to its
    recommendation. This record decides D11 under that delegation.
  - Native acceptance stays the owner's evidence. It is not part of this
    decision.
  - Nothing here is implemented or natively accepted.
- **Scope:** [WP14](../research/storage-browser-execution-plan-20261029.md).
  It covers four things:
  - remote lakehouse markers on S3, SFTP and FTPS Storage Browser Roots;
  - how a recognized remote table is presented and whether it can be opened;
  - an explicit "download a local copy, then Open" mode;
  - Catalog integration (Hive Metastore, Glue, Iceberg REST, Unity and the like).

  HDFS keeps its existing decision. No dependency, credential source, Tauri
  capability, CSP or network reach is added.
- **Related:**
  - [complete design §12, B19, §15](../research/storage-browser-complete-design-20261029.md)
    (declaration-driven candidates, interest/budget-bound probes, Catalog
    references re-admitted, no Catalog approval by that design);
  - [ADR-0190](0190-recognize-directory-targets-and-select-explicit-metadata.md)
    (directory markers; recognition eligibility follows Open source authority);
  - [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) (removed
    the remote table adapters and their multi-object closure);
  - [ADR-0188](0188-reintroduce-local-delta-and-iceberg-generic-plugins.md),
    [ADR-0213](0213-reintroduce-local-read-only-hudi-plugin.md),
    [ADR-0214](0214-reintroduce-local-read-only-paimon-plugin.md) (local-only
    table scope; remote stores and catalogs deferred);
  - [ADR-0152](0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
    (credential sources);
  - [ADR-0227](0227-configure-explicit-hdfs-connections-and-file-activation.md)
    (HDFS first cohort);
  - [ADR-0235](0235-freeze-storage-browser-observation-contract.md),
    [ADR-0238](0238-revise-storage-browser-contract-v2.md),
    [ADR-0239](0239-complete-storage-browser-native-integration-seams.md)
    (observation contract and recognition seam);
  - [ADR-0240](0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md)
    (SFTP per-operation login budget);
  - [ADR-0242](0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)
    (WP12: single SFTP/FTPS files read through Host-captured copies; no
    directory or multi-object capture).

## Context

**Table plugins are local-only.**
- The four table plugins declare only `localDirectory` sources. Their
  recognition rules are single literal directory markers: Delta `_delta_log`,
  Iceberg `metadata`, Paimon `schema`, Hudi `.hoodie`.
- Recognition eligibility follows Open authority (ADR-0190; `PLUGINS.md`
  Recognition). Local probes run only for rules with local Open authority.
  Object-store recognition uses only the extensions of formats whose Open
  accepts remote sources. Remote directories are therefore `NotTarget` today.
- Parquet is the only format with a remote reader. ADR-0155 removed the
  remote table adapters together with their closure logic.

**Probing remote markers costs more than it returns.**
- SFTP and FTPS open one connection and log in for every finite operation.
  The owner-accepted budget is four connection attempts per Connection per
  minute, with one kept for foreground work.
- The S3 and FTPS Drivers have no probe capability. Background S3 operations
  obtain a fresh lease each time.
- A marker probe in an unobserved child directory is not expressible as the
  contract's NameBinding probe.
- Without remote table Open, a probe result cannot be acted on.

**Copies and Catalogs are outside the plans.**
- The execution plan and complete design exclude user-managed downloads and
  synchronization. ADR-0242 later adds only single-file captured copies, not
  directory or table copies.
- The S3 contract excludes full-object staging, persistent data caches and
  catalogs.
- `AGENTS.md` and all four table plans keep remote stores and catalogs out of
  scope.

## Decision

1. **D11 outcome.**
   - WP14 adds one capability, **passive remote layout hints**.
   - It adds no remote table Open, no remote marker probe, no copy/download
     mode and no Catalog.
   - The source/profile boundaries of the Delta, Iceberg, Paimon and Hudi
     plans are unchanged.
2. **Layout hints.**
   - On S3 (general buckets and compatible endpoints), SFTP and FTPS Roots of
     the Storage Browser path, native may publish a **layout hint**. A hint is
     the observation that a directory's own currently observed listing
     contains every directory marker of an admitted plugin's rule.
   - Producing a hint requires no request, probe, credential acquisition,
     Slice, scheduler class or background task. It is computed only from rows
     the directory's own observation lease already holds.
   - A hint is not a recognition candidate, table Revision, source grant or
     Open input. It never changes `next_recognition`, row recognition or Open
     selection.
   - Local Roots keep descriptor-relative marker recognition with Open. HDFS
     Roots get no hints (ADR-0227 first cohort; HDFS recognition stays
     disabled) unless the HDFS track opts in later. The legacy path is
     unchanged.
3. **Eligibility is partitioned, not widened.**
   - For each endpoint kind, a rule is either recognition-eligible under the
     existing ADR-0190 rule (the plugin has Open authority for that source)
     or hint-only. One format is never both on the same endpoint kind.
   - Rules come only from the native compiled catalog of admitted plugins and
     share its rule version. The Browser keeps no format list.
   - Only rules whose markers are all single path components are evaluated
     passively. A multi-component marker would need a deeper listing, so that
     rule yields no hint.
4. **Matching and lifetime.**
   - **Matching:**
     - A marker matches an observed row by exact raw-byte name, with no case
       folding or normalization.
     - Kind must agree. A `directory` marker matches a directory row or an S3
       Prefix row; a `file` marker matches a File or Object row.
     - Symlink, Unknown and Unsupported rows never match.
     - The row must be visible, not uncertain, and in the current capability
       epoch.
   - **Evidence:** Each lease keeps bounded marker evidence (at most admitted
     directory rules × their markers), paid from its original observation
     reservation.
   - **Withdrawal:**
     - Window eviction and filtering do not withdraw evidence.
     - Observed removal does: server-reported withdrawal, absence in a
       qualified range or authorized view, or directory rebinding. This must
       be recorded when the core decides the removal.
     - A kind change, capability-epoch change, Rebinding, a Revoked or
       TrustChanged pause, or lease release withdraws it. A rule-version
       change recomputes the hint from retained rows.
   - **Scope and polarity:**
     - Hints never persist across leases or processes.
     - Only positives are published. Several matching formats are all listed.
     - Partial, limited, paused or unordered listings never yield a
       "not a table" statement.
5. **Wire (contract change request).**
   - `BrowserViewStatus` gains one optional field, `layoutHint`, holding
     1..=`MAX_BROWSER_CANDIDATES` unique, sorted `BrowserFormatCandidate`
     values (format id plus callability). Absent means no hint.
   - It travels under the existing Snapshot/Status rules (ADR-0235 decision 8).
   - The contract owner lands it as a contract-only PR under execution plan
     §5.2. Schemas and TypeScript are generated together.
6. **Callability is native truth.**
   - Each hinted format's callability comes from that plugin's admitted Open
     source modes, the endpoint kind and the target shape. Today every table
     format is `Unsupported` on S3, SFTP and FTPS. ADR-0242's `capturedCopy`
     source accepts only a file target, so it changes no directory
     callability.
   - The renderer neither infers nor upgrades it. It offers no Open action for
     a hint and states that remote table reading is unavailable.
7. **Not adopted: remote table Open, remote marker probes, copies.**
   - **Remote table reading** needs a format's own remote source authority,
     multi-object closure and per-member witnesses. Only that format's plan
     and ADR can adopt it.
   - **Active remote marker probes** are not added. Once a plugin gains remote
     directory Open authority for an endpoint kind, its markers become
     recognition-eligible there under the existing rule, and their probes are
     qualified by that plan. Its hints on that endpoint kind then stop.
   - **Download/copy-then-Open** of a directory or table is not added: no
     table- or directory-level local copy, staging area or capture.
     - Any future directory capture requires its own ADR after ADR-0242's file
       decision.
     - That ADR must address closure selection, metadata-first ordering, size,
       name mapping, disk/privacy cleanup and labelling.
     - It may claim only the captured local copy: the bytes received for each
       member with their server-reported witnesses. It may not claim the
       remote table's version at any instant.
8. **Not adopted: Catalog integration.** Prisena adds no Catalog Connection,
   protocol client, dependency, vault envelope, credential source or network
   endpoint. Any future Catalog record must satisfy these invariants:
   - **C1. Resolver, not authority.** Catalog outputs (table identity,
     metadata location, storage location) are untrusted references. They are
     admitted only through Source Admission against an existing user-configured
     Connection/Mount, whose endpoint, bucket and prefix scope must contain
     them. Catalog output never creates, widens or auto-mounts a Connection.
   - **C2. Delegated access is a new credential source.** Catalog-vended
     storage credentials, remote signing and token exchange are excluded until
     a record amends ADR-0152's source list. Catalog secrets are vault-static,
     entered through native sheets, and never reach WebView types.
   - **C3. Native network only.** Catalog I/O runs in the native Host or a
     confined role, under its own Connection variant, trust record and budget.
     It adds no Tauri capability and no WebView fetch. Server-supplied
     configuration (for example Iceberg `/v1/config` overrides, table `config`
     or redirects) cannot change endpoint authority, TLS policy or credential
     selection.
   - **C4. Separate projection.** Catalog namespaces and tables are their own
     observation projection under ADR-0235, not fabricated file paths.
   - **C5. Pointer authority is per Open.** A Catalog's current-metadata
     pointer is version authority only for the Open it feeds. It never
     advances an open Session, and a directory listing never substitutes for
     it.
   - **C6. One Catalog at a time.** Each Catalog type needs its own ADR,
     dependency adoption, callability qualification and native acceptance.
9. **No other boundary changes.** No dependency, Tauri capability, CSP,
   credential source or network reach changes. No table plan's
   source/profile boundary changes. Parquet remains the only default product.

## Consequences

**Users, once implemented.**
- Expanding an S3, SFTP or FTPS directory whose listing shows `_delta_log/`,
  `metadata/`, `schema/` or `.hoodie/` will show a quiet layout hint that says
  remote table reading is unavailable.
- Collapsed directories, partial listings and unmatched kinds will show
  nothing.

**Risks.**
- Generic markers (`metadata`, `schema`) will be able to produce visible false
  hints that the user cannot resolve by opening. The wording says "layout", not "table".
- Declaring stronger, multi-component markers would cut false hints but
  would disable passive evaluation for that rule.

**Unchanged behavior.**
- Parquet files inside an S3 table root stay individually openable as files,
  as today; that does not apply the table's log.
- SFTP and FTPS file Open will follow ADR-0242's captured copy (WP12) once
  implemented; it covers single files only.

**Implementation and acceptance.**
- Implementation changes:
  - the native compiled catalog (one accessor);
  - the construction of `RemoteRecognition`;
  - a core layout module with removal-time hooks;
  - one status field;
  - the Explorer presentation.
- Acceptance has four evidence categories:
  - design-correctness tests;
  - container fixtures for the listed marker kinds;
  - request-count equality (zero extra requests);
  - owner native acceptance.

  Browser Mock establishes presentation only.

**Documentation.**
- `PRODUCT_MAP.md` records the deferred remote table Open, directory capture
  and Catalogs.
- `PLUGINS.md` Recognition states that layout hints are not recognition.
- `ARCHITECTURE.md` documents the implemented hint rules.

## Alternatives considered

- **Do nothing (status quo).**
  - Viable and cheaper. Remote table roots stay plain folders.
  - Rejected because the passive hint costs no request or authority and
    answers B19's navigation need truthfully.
- **Active remote marker probes now** (S3 prefix LIST, SFTP LSTAT, FTPS MLST).
  - Rejected for three reasons:
    - SFTP and FTPS spend a connection and login per operation against a
      four-per-minute budget; FTPS MLST 550 is ambiguous.
    - Background S3 needs fresh acquisitions, and cross-directory probe
      batches need a contract change.
    - Without remote Open, the result is not actionable.
- **Row-level recognition candidates for remote directories.**
  - Rejected. They would contradict ADR-0190's eligibility rule.
  - The Explorer also treats any candidate row as openable.
- **Frontend-only marker matching from the generated manifest.**
  - Rejected. Rules must come from runtime-admitted native declarations, and
    exact raw names are native evidence.
- **Download/copy a remote table, then open it locally.**
  - Rejected for now:
    - it is a new local-write product capability outside the plan;
    - the correct closure needs format parsing in the engine-free Host, or a
      remote metadata reader;
    - a format-agnostic whole-directory copy is unbounded and can tear;
    - remote names may not map to local names.
  - The copy proves only itself.
- **Minimal Catalog slices** (Glue listing over the existing SigV4 path;
  Iceberg REST list/loadTable).
  - Rejected. Each adds endpoint authority, credential handling (OAuth,
    vended credentials) and a new Connection variant.
  - Each returns locations that no current plugin can open.
- **Restoring archived V1 remote table adapters.**
  - Rejected by ADR-0155 and the repository guide.

## Revisit when

- A table plugin's plan and ADR adopt remote directory Open authority for an
  endpoint kind. Its markers then become recognition-eligible there; design
  and qualify active probes with that plan, and retire its hints on that kind.
- ADR-0242's file captured copies pass native acceptance and the owner asks
  for directory download. Write a directory-capture ADR per decision 7.
- The owner asks for Catalog-based discovery, or a supported profile needs a
  Catalog pointer (Delta catalog-managed tables, REST-only Iceberg tables).
  Write a Catalog ADR satisfying C1–C6.
- The HDFS track wants passive hints on HDFS.
- Native acceptance finds false hints from generic markers harmful.
