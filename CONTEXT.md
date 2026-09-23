# Prisena Data Engineering Workbench

Prisena is a desktop data engineering application for examining data-storage structure and query evidence. Parquet is the currently supported format; other formats are under development. This glossary names concepts across the current product and its development work, including its evolving multi-Window, multi-Session Workspace.

> **Scope note:** The default product offers Parquet inspection, read-only SQL,
> and Parquet test-data generation. Terms for other formats describe ongoing
> development, not additional supported formats. See the
> [Product Map](docs/PRODUCT_MAP.md) for current scope and the
> [Application Build Plan](docs/APPLICATION_BUILD_PLAN.md) for build composition.

## Language

**Workspace**:
The active environment owned by one Prisena Window, containing zero or one bound Workspace Root, open Tabs, Inspection Sessions, and their arrangement across its main window and Editor Windows. Application-wide Connections and Mounted Root Specifications are visible to it but are not owned by it.
_Avoid_: application registry, Session, project, canvas

**Prisena Window**:
The main native window that owns a Workspace, its Activity selection, Root binding, Tabs, Sessions, configuration draft/task state, discovery generation, and focus memory. It owns zero or one local or remote path; its Editor Windows present the same Workspace, while several paths use several owning Windows.
_Avoid_: Pane, WebView route, Connection, application registry

**Application Registry**:
The native application-wide owner of current Connections, Mounted Root Specifications, durable settings state, revocation/cleanup obligations, and the directory of Prisena Windows. It routes safe changes to Windows but owns no Window's Tabs, Routes, presentation draft, or retained Session evidence.
_Avoid_: Workspace, Connection list component, persisted Window state

**Workspace Root**:
A typed discovery scope from which the Workspace Explorer may enumerate or resolve Inspection Targets. It owns no Tab, Inspection Session, Query Context, Target Revision, Run, route, or evidence, and browsing a Root does not make it one logical dataset.
_Avoid_: Inspection Session, dataset, source Revision

**Editor Window**:
A separate, independently managed native window presenting Editor Groups from one existing Workspace. Its Tabs retain their Inspection Sessions and Runs in that Workspace; it owns no Workspace Root or independent source authority. Workspace ownership ties its data and lifetime to that Workspace, while its position, size, minimized state and full-screen state remain independent of the other windows.
_Avoid_: new Workspace, copied Session, Open Latest Revision

**Workspace Entry**:
One opaque, process-local immediate child retained by a Workspace Root's live discovery generation. Its structural kind determines whether it can disclose children, while its separate Entry Recognition determines whether it is a candidate Inspection Target; neither property is Session evidence.
_Avoid_: file path, object key, Inspection Target, Structure Node

**Directory Page**:
One bounded append-only slice of a Workspace Root directory's immediate structural children in a live listing epoch. It may carry an opaque Discovery Cursor, but it does not wait for Entry Recognition and is neither a complete directory snapshot nor retained Session structure.
_Avoid_: directory snapshot, target page, Structure page

**Discovery Cursor**:
A native-only continuation for one exact Workspace Root generation, directory listing epoch, parent Entry, and page policy. Successful continuation consumes it; retryable failure may re-arm it, and it never exposes a filesystem iterator or object-store continuation token.
_Avoid_: page number, object key marker, Structure Cursor

**Entry Recognition**:
The process-local discovery hint that refines one Workspace Entry from `checking` to a format candidate such as Parquet, Paimon, ORC, Avro, or CSV, a `notTarget` outcome, or a typed `unavailable` outcome. It never proves that Open will succeed, never becomes Session evidence, and is discarded with its Root generation or directory listing epoch.
_Avoid_: Open Attempt, Structure Availability, Live Read Availability, file validation

**Activation Observation**:
The Root-bound, non-authoritative current-Revision observation used only by ordinary `focusOrOpen`: one temporary local descriptor/witness or one guarded remote HEAD under the Root's exact discovery Access Lease. An exact match may focus an existing Inspection Session; otherwise the observation is discarded before a new authoritative Open acquires its own source binding.
_Avoid_: Entry Recognition, Open Attempt, Inspection Session source binding

**ORC Entry Recognition**:
The bounded process-local discovery hint for a `.orc` Workspace Entry, based only on the suffix and fixed leading-magic, Postscript-length, and Postscript evidence. Either legal ORC magic position may identify a coherent candidate. It grants no source authority, Target Revision, source binding, Session evidence, or promise that Open succeeds.
_Avoid_: ORC validation, ORC Open, recognized Revision

**Connection**:
A named, reusable access context for one remote service. It binds that service's location and security policy to a Credential Binding, but owns no mounted discovery scope, Inspection Target, Inspection Session, Target Revision, or evidence.
_Avoid_: Workspace Root, dataset, source, credential, Inspection Session

**Connection Revision**:
The immutable identity of the exact access-affecting Connection configuration used for one access decision. Changing endpoint, security policy, or Credential Binding creates a new Revision; renaming does not, and an existing Inspection Session never silently adopts it.
_Avoid_: Target Revision, mutable connection settings, credential version

**Transport Security Policy**:
The explicit access-affecting choice on one Connection Revision between HTTPS with system trust and cleartext HTTP. Cleartext HTTP is a supported policy for any endpoint rather than a test-only exception, but remains visibly marked; it neither permits invalid-certificate bypass nor authorizes scheme-downgrade or cross-origin signed redirects.
_Avoid_: test mode, certificate exception, remembered warning acknowledgment

**Bucket Discovery**:
An explicit, optional Connection capability that asks an S3-compatible service for bounded pages of bucket candidates. Its results, service continuation state, and capability status are process-local and bound to one Connection Revision; lacking permission or protocol support never prevents a manually specified bucket and prefix from becoming a Mounted Root Specification.
_Avoid_: Connection validation, persisted bucket inventory, mandatory mount prerequisite

**Object-store Workspace Root**:
A Workspace Root mounted at one bucket and optional prefix through a Connection. It is a discovery scope rather than the Connection itself or a directory-backed dataset.
_Avoid_: Connection, bucket dataset, Inspection Target

**Mounted Root Specification**:
The durable, non-secret bucket, optional prefix, and bucket-region binding from which one Object-store Workspace Root can be recreated in a later process. Restoration performs no remote access, mints fresh process-local references, and leaves the Root unchecked until an explicit operation needs access. It is not the process-local Root or one of that Root's opaque references.
_Avoid_: Workspace Root, Root ID, recent source, dataset

**Mount ID**:
The durable opaque identity of one Mounted Root Specification across application launches. Editing its bucket, prefix, or bucket-region binding preserves the Mount ID but replaces every process-local Root ID, generation, Entry, Cursor, and discovery cache derived from the old specification.
_Avoid_: Root ID, bucket, prefix, bucket region, Inspection Target

**Application Settings Document**:
The single versioned durable record for Prisena's non-secret application configuration. Mutations become visible only after a durable serialized commit, and startup preserves rather than silently replaces an unreadable or unsupported document. It owns no runtime Root, Entry, Cursor, Inspection Session, Target Revision, Tab, or evidence identity.
_Avoid_: Workspace snapshot, localStorage, Connection database

**Settings Document Revision**:
The monotonic optimistic-concurrency token of one durably committed Application Settings Document. A stale mutation is rejected rather than merged implicitly; this token is neither the document's schema version nor a Connection Revision.
_Avoid_: schema version, Connection Revision, Root generation

**Settings Domain**:
A named group of typed, non-secret application-wide settings in the Application Settings Document, such as Appearance, Query Engine, Opening & Resources or Evidence. Worker Job capacities, deadlines and retained-result limits belong to Opening & Resources under ADR-0142; fixed parser/wire safety and the read-only SQL guard remain outside configurable policy.
_Avoid_: preference category, fixed policy, Connection settings, theme pack

**Effect Timing Class**:
The declared boundary at which a committed setting applies: `immediate`, `nextRun`, `nextOpen`, or ADR-0142’s `nextJob`, `nextAdmission` and `nextCall`. Job policies freeze at native request acceptance, shared admission changes drain down without rewriting existing work, and calls keep their starting deadlines; no restart class exists.
_Avoid_: restart required, hot reload, eventual consistency, debounce

**Connection Revocation**:
The native decision that denies new reads and late reading-job results through selected Connection Revisions and requires affected Workers to confirm their read fences. Retained evidence can remain accessible in an acknowledging Worker, but missing confirmation fails that Worker's epoch; neither outcome recalls an already-sent request or copied secret.
_Avoid_: Session close, Connection edit, credential expiry

**Connection Deletion Tombstone**:
A durable, non-secret transitional record containing only a deleted Connection ID, keeping that identity revoked until every associated Credential Cleanup Tombstone is gone and reconciliation durably removes it. It recreates no Workspace Root and authorizes no access.
_Avoid_: deleted Connection, recoverable Connection, credential secret

**Credential Cleanup Tombstone**:
A durable, non-secret obligation identifying one owning Connection and one superseded vault Binding to remove after no live Session authority, job or host access needs that Binding. It grants no access and may refer only to a current Connection or that Connection's Deletion Tombstone.
_Avoid_: Credential Binding, Connection Revision, retained credential, authorization grant

**Credential Source**:
The explicitly selected origin of a Connection's authorization: a saved static credential in the application Credential Vault, or anonymous access. A source never silently falls back to another source. Secret material is not Connection metadata.
_Avoid_: Connection, Credential Binding, access context

**Credential Binding**:
The opaque association from a Connection Revision to its exact Credential Source. Replacing saved authorization creates a fresh Binding and Revision; existing Sessions retain their original Binding. A missing Binding requires explicit credential entry.
_Avoid_: credential, secret, access key

**Credential Vault**:
The application-wide owner of saved Credential Secrets, shared across Windows and governed by one Protection Mode. It is separate from non-secret Connection configuration and from credentials already issued to a task.
_Avoid_: Workspace Root, Connection, settings document

**Protection Mode**:
The vault's selected protection: a user master password, or an explicitly acknowledged public default key. Default-key mode is weak protection because anyone with the stored vault can decrypt it. Ciphertext alone does not imply master-password protection.
_Avoid_: credential source, anonymous access, plaintext

**Vault Lock**:
The process-local stop on new vault credential acquisition. It leaves already acquired task credentials and permanent Connection revocation unchanged. Unlock permits later acquisition against the original Binding; it does not restore a revoked Revision.
_Avoid_: Connection Revocation, task cancellation, credential deletion

**Credential Generation**:
One resolution of authorization material from an exact Credential Binding, with observed availability and explicit known or unknown expiry, frozen for one consuming job or host access operation. Each new reading job resolves a fresh Generation without changing its Session's source binding; a Generation is never persisted or exposed to the WebView.
_Avoid_: Connection Revision, Credential Binding, persisted credential version

**Credential Availability**:
The sanitized process-local observation of whether a Credential Binding can currently be used: unchecked, ready, missing, locked, expired, unavailable, misconfigured, or revoked. It is neither persisted nor evidence that a remote service accepted the credential, and it exposes no secret, access-key identifier, provider path, or raw native error.
_Avoid_: Connection Check, remote authentication result, persisted status

**Credential Secret**:
The complete authorization material obtained from a Credential Source, such as an access-key identifier, secret key, optional session token and declared expiry. A delegated copy belongs only to its native host/Worker job, remains excluded from settings, WebView messages and diagnostics, and has no claim of technically retractable bytes or complete erasure.
_Avoid_: Credential Binding, Connection metadata, persisted settings field

**Access Lease**:
A non-serializable, host-local capability binding one native access scope to an exact Connection Revision, resolved location, Credential Binding, Credential Generation and revocation state. It serves host access and credential ownership, and does not cross into a Worker or substitute for Delegated Source Authority.
_Avoid_: Connection Revision, persisted authorization grant, shared credential cache, Inspection Session

**Remote Read Budget Policy**:
The versioned finite resource envelope frozen by one remote operation, covering its requests, attempts, admitted source bytes, received HTTP body bytes, concurrency, deadline, listing, and cache participation. It limits work without granting source authority, changing a Target Revision, or claiming to bound total process memory.
_Avoid_: Connection security policy, Target Revision, process RSS guarantee, telemetry configuration

**Remote Read Summary**:
The bounded evidence derived from one remote operation's exact request ledger: completed request and retry counts, admitted source and received HTTP body bytes, cache use, list progress, limiting outcome, and policy version. It is neither process-wide telemetry nor a request log and contains no URL, header, continuation token, credential, or raw provider error.
_Avoid_: access log, performance trace, monitoring dashboard, credential diagnostic

**Connection Check**:
An explicit, process-local check of one exact Connection Revision's configuration, Credential Source resolution, signer construction, and transport construction. It makes no claim that the remote service accepted the credential and never substitutes Bucket Discovery for a generic authentication probe.
_Avoid_: remote credential validation, Bucket Discovery, persisted health

**Mounted Root Check**:
An explicit, process-local check against the exact bucket named by one Mounted Root Specification, using a bucket-scoped operation and reporting only what that operation proves. It is separate from Connection Check and Bucket Discovery.
_Avoid_: Connection Check, ListBuckets, account-wide validation

**Connections Activity**:
The application-registry management projection selected from one Prisena Window's Activity Bar. It replaces that Window's Primary Sidebar view with inline Connection, Check, Bucket Discovery, and Mount routes; it is neither an Editor Tab nor a Workspace Root and does not change the active Target Tab.
_Avoid_: Connections Editor, modal settings page, Workspace Explorer node

**Data Generator Activity**:
The test-data creation surface selected from a Prisena Window's Activity Bar and presented in its Primary Sidebar, alongside Explorer and Connections. It configures one or more selected dataset tables in one output format per generation, showing that format's controls immediately and retaining drafts when switching formats, without becoming an Inspection Session or an Execution Run.
_Avoid_: Query Run, Connections Activity, Generator Editor Tab, Tool View

**Generation Profile**:
A named output-format configuration used to materialize generated logical tables as inspectable files or complete table targets. Its admitted format-specific controls define output shape and value/type mapping and freeze with the accepted Generation Request, separately from dataset, scale, selected tables, and destination.
_Avoid_: Capture Profile, Inspection Session, dataset scale, universal table format

**Generation Request**:
One Window-owned intent to create selected tables with one Generation Profile under a newly named local child, from host acceptance and Worker waiting through a bound Generate Job or terminal pre-dispatch outcome. It can own a Tab before a Worker Job ID exists but owns no published filesystem result.
_Avoid_: Generation Attempt, Worker Job, output directory, saved job history

**Generation Attempt**:
The Worker-owned Generate Job execution for one accepted Generation Request, including writers, helper processes, staging, validation, publication and cleanup. It publishes the complete set together or reaches a drained terminal outcome and owns no Inspection Session or Execution Run.
_Avoid_: Open Attempt, Query Run, saved job history, dataset Revision

**Delegated Output Authority**:
The host's job-bound permission for a Format Worker to create one named child under an explicitly authorized local parent, write only its new staging tree and publish it with no replacement. It is cooperative path scope, carries no opened-Session write or remote credential authority, and cannot retract path knowledge already sent.
_Avoid_: arbitrary directory path, Output Port, Access Lease, table write permission

**Generator Helper**:
One private one-shot ORC or Hudi writer process launched and reaped by the owning Format Worker for a single generated table output. It owns no Generation Attempt, publication, directory grant or reusable runtime Session.
_Avoid_: host helper proxy, daemon, installed JVM, Format Worker, shell command

**Generation Publication Claim**:
The Worker-local atomic winner between cancellation/owner release and the final no-replace rename of a completely validated staging tree. It is independent of host Job Result Receipt; once rename succeeds, the directory is user-owned and never subject to automatic cleanup.
_Avoid_: candidate commit, Result Receipt, partial output, host publication permission

**Generation Output Disposition**:
The terminal evidence that a Generation Attempt's final child is `notPublished`, `published`, or `unknown` after an interrupted publication race. An unknown disposition authorizes no retry, adoption, deletion or overwrite.
_Avoid_: Job phase, output binding availability, filesystem existence guess

**Published Generation Binding**:
The host-owned current Window record created after accepting a bounded successful Generate result, mapping opaque output references to paths derived inside the original delegated parent. It supports Finder Reveal and ordinary fresh Open without owning or deleting the published files.
_Avoid_: Worker Job Result, durable generation history, filesystem ownership, Inspection Session

**Generated Output Reference**:
An opaque member of one Published Generation Binding naming a file or complete table target from that batch. It permits explicit fresh inspection while the binding remains current and carries no Session, Revision, renderer path or deletion authority.
_Avoid_: file path, File Reference, Workspace Entry, Inspection Session

**Workspace Explorer**:
The Window-level projection of its zero or one bound Workspace Root and discoverable targets. It dispatches open or focus actions but is neither the list of open Tabs, the Connection registry, nor a lifecycle or evidence owner.
_Avoid_: Open Tabs, Session registry, dataset browser

**Split Tree**:
The recursive Workspace layout whose leaves are Panes and whose branches express resizable horizontal or vertical arrangement. It creates no evidence or Comparison relationship.
_Avoid_: Comparison tree, source hierarchy

**Pane**:
A Split Tree leaf that owns one local Workbench Tab Group, focus, and layout position inside its Prisena Window but no Inspection Session, Query Context, Revision, Route, Run, or evidence.
_Avoid_: Inspection Session, Query Context, comparison participant, detached window

**Workbench Tab Group**:
One Pane's ordered collection of File, Run, generation, and Opening Tabs together with its active Tab. It has no Pinned/Preview partition.
_Avoid_: Open Sessions, source list, Pane Assignment, Page Tab Group

**Opening Tab**:
The Pane-local work item for one source Open before an Inspection Session exists. It names and addresses the requested source when known, presents that attempt's progress and cancellation, and becomes its File Tab in the same position on success. Cancellation is offered from the moment the attempt starts, not from its first progress reading. An unsuccessful Open owns no Session; cancellation removes the Tab after work drains, while failure leaves its source-specific error until closed, and offers Retry when the source can be asked for again.
_Avoid_: Inspection Session, partial File Tab, Query Run, global loading overlay

**File Tab**:
The stable Pane-local work item for one revision-bound Inspection Session. It owns one mutable format-native File-or-Query Route and one replaceable, route-local Preview; navigating within that Target's native Structure changes this Route in place and never creates another Tab.
_Avoid_: structure Page Tab, route Tab, Inspection Session

**Preview**:
The single replaceable, bounded current-data inspection state owned by one File Tab for its current structural scope. It is distinct from Results and has no Run identity or result history. Its navigation addresses can remember previously visited windows without retaining their data.
_Avoid_: Run result, Preview Tab, Results fallback, Query current data

**Page Preview**:
The Page-scoped form of Preview: a bounded decoded logical-row window shown only when native evidence proves that one physical Data Page has a trustworthy row range. Its row offset is Page-relative; it is not a payload byte offset, physical value position, or Page Detail.
_Avoid_: Page dump, encoded values, Page Detail, file offset

**Paimon Logical Preview**:
A Preview of the logical rows belonging to one bound Paimon table, Partition Identity or Bucket Coordinate after primary-key merge, deletion handling and schema mapping. It describes that logical population, while Physical File Rows describe the records stored by an individual file.
_Avoid_: Manifest rows, Physical File Rows, Query Run, Snapshot row count

**Page Detail**:
A fixed-budget structural evidence snapshot bound to one exact revision-scoped physical Parquet Page and rendered inline beneath that Page after Introspect. It describes the Page header, retained on-disk payload sample, encoded stream layout, and bounded Page-local level/value positions; it is neither Preview nor logical rows.
_Avoid_: Preview, raw file access, complete Page export, logical rows

**Introspect**:
The explicit action on one exact format-native physical subject that admits its matching bounded Detail, expands structural evidence inline on the current Route, and may reveal matching Physical entries beside Preview. Parquet Pages, ORC Streams, and Avro Data Blocks remain distinct Introspect subject kinds; CSV has no Introspect subject. The action does not change the File-or-Query Route and is neither a destination nor a Preview mode.
_Avoid_: Introspect Route, Detail Tab, eager physical load

**Physical entries**:
The contextual presentation identity for bounded format-native physical entries committed by the active subject's matching Detail. Its content is a discriminated native variant: Parquet presents decoded Page positions, while ORC presents stored Stream chunks or an uncompressed extent; Avro and CSV have no first-version variant and are `notApplicable`. It has a lifecycle separate from Preview and introduces no shared entry evidence model.
_Avoid_: Preview mode, universal physical entry, logical rows

**Stored payload**:
The typed Editor child directly beneath one exact physical subject that renders its matching Detail's already-retained bounded on-disk prefix as read-only Hex + ASCII. Parquet Page, ORC Stream, and Avro Data Block samples keep their own provenance; CSV has no Stored payload subject. Entering the child creates no additional native read and never accepts or claims a caller-supplied file offset, codec-decoded section, or complete-subject coverage.
_Avoid_: child of Introspect, hex editor, complete payload dump, arbitrary file range, raw file access

**ORC Stripe**:
One native row-containing ORC storage unit with its own index and data Streams plus one Stripe Footer. It is not a Parquet Row Group.
_Avoid_: Row Group, partition, generic data unit

**ORC Column**:
One Stripe-local physical evidence group for an ORC column ID, relating its Encoding, ordered Streams, Statistics, and optional index evidence. It is not a Parquet Column Chunk and need not occupy one contiguous byte extent.
_Avoid_: Column Chunk, logical field, contiguous column range

**ORC Stream**:
One physically ordered Stripe-Footer descriptor and its checked stored extent, owned by an ORC Stripe and associated with one ORC column ID when the format declares one. It is not a Parquet Page or a transport Range.
_Avoid_: Page, decoded column, S3 Range

**ORC Stream Detail**:
The bounded, revision-admitted result of Introspect on one exact ORC Stream, containing an on-disk sample and storage-framing evidence but no logical rows or decoded values.
_Avoid_: Page Detail, Stream dump, decoded Stream

**ORC Storage Chunk**:
One retained compression-framing entry, or the single uncompressed extent, within an ORC Stream. It is addressed relative to that Stream and is neither a Page, decoded value group, nor transport Range.
_Avoid_: ORC Page, value block, S3 Range

**ORC Wire Evidence**:
The separately retained exact stored bytes and exact post-decompression protobuf payload for one bounded ORC metadata or index section, together with their source-relative structural provenance. Re-encoded protobuf and normalized evidence are not ORC Wire Evidence.
_Avoid_: raw metadata, reconstructed bytes, byte snapshot

**ORC Structure Parser**:
The format-owned validation and normalization that turns bounded ORC Wire Evidence into one coherent Open-time Structure Snapshot and private ORC Decode Preflight. It performs no data-Stream or logical-row decoding and owns no source authority.
_Avoid_: row decoder, universal format parser, source reader

**ORC Decode Preflight**:
The format-native, fail-closed validation of one exact ORC subject's raw enums, type graph, codec or encryption mode, and checked Stripe and Stream ranges required before any row decoder may start. It grants no source authority and is not evidence that decoder allocation is bounded.
_Avoid_: Access Lease, decoder budget, Structure Availability

**Avro Header Wire Evidence**:
The exact retained Object Container File Header framing and provenance: magic, encoded metadata-map blocks and ordered entries, zero terminator, and sync marker. It is not a decoded map or reconstructed Header.
_Avoid_: Avro metadata map, normalized Header, re-encoded metadata

**Avro Writer Schema**:
The exact Schema declared by one OCF `avro.schema` entry together with its validated named graph. It is distinct from a user- or Paimon-supplied reader Schema.
_Avoid_: reader Schema, Arrow Schema, table Schema

**Avro Field Occurrence**:
One concrete field position in an Avro Writer Schema occurrence graph and the addressable subject of Field Preview. It is distinct from the named type definition the occurrence may reference.
_Avoid_: Schema definition, field name, JSON path

**Avro Data Block**:
One physically ordered OCF count, stored-size, payload, and sync-marker unit. It is not a Row Group, Page, Stripe, Stream, partition, or Arrow batch.
_Avoid_: Avro Page, generic block, scan partition

**Avro Block Detail**:
The bounded Live result of Introspect on one exact Avro Data Block, containing
its retained framing identity plus one at-most-64-byte stored payload sample.
Codec remains Header evidence; a checksum or decoded-size value is shown only
when that exact codec and checked reader produce it, never inferred. It owns no
record-position table and is not retained by Open.
_Avoid_: Block dump, decoded rows, Physical entries

**Avro Decode Preflight**:
The format-native, fail-closed qualification of one exact Avro subject's checked Header and Block framing, Writer Schema, codec, and writer-field projection before logical decoding may begin. It grants no source authority, allocation reservation, Structure availability, or row-truth claim.
_Avoid_: reader Schema, Access Lease, decoder budget, Query result

**CSV Read Contract**:
The immutable, versioned application interpretation bound by one CSV Session and reused unchanged by Open, Preview, and Query. It fixes encoding, framing, header, Schema, width, and empty-field meaning; it is not metadata declared by CSV.
_Avoid_: CSV options, detected dialect, inferred file metadata

**CSV Record stream**:
The source-ordered sequential organization of CSV records under one CSV Read Contract. It owns no retained record children, record Routes, or byte-offset index.
_Avoid_: Record Index, CSV Block, line collection

**CSV Sample Coverage**:
The bounded leading-record and source-byte evidence retained by CSV Open, including stop reason, EOF, and observed external newline style. It contains no sampled values and makes no validity claim about an unseen suffix.
_Avoid_: validated file, sample rows, inferred Schema

**CSV Preview Cursor**:
One opaque, process-local continuation minted at a validated complete-record boundary for a CSV Preview lineage. It is Live operation state, not Structure evidence or a caller-visible byte offset.
_Avoid_: record offset, page number, Structure Cursor

**Decoder Safety Ceiling**:
A non-adjustable upper limit enforced inside a format decoder on source-controlled decoded output or work before or during allocation. It is distinct from an adjustable Open or Live Read Budget, a Retained Account, and a process-RSS guarantee.
_Avoid_: user setting, Retained Account, RSS limit

**Page-local position**:
An ordinal within one Page's decoded level/value stream. It does not imply a logical row, an application value identity, an original encoded value, or an independently addressable encoded byte range; encoded provenance remains stream- or section-scoped.
_Avoid_: logical row number, file offset, byte address

**Physical value ordinal**:
The zero-based Page-local occurrence order among decoded positions whose levels consume a present physical value, exposed as `physicalValueOrdinal`. It is not a Dictionary index, unique-value ID, logical row, file/byte offset, or encoded span. Repeated equal decoded values remain distinct occurrences and therefore may have different ordinals. Any future real Dictionary index must arrive as separate typed native evidence and must never be inferred from this ordinal or from the decoded value.
_Avoid_: Dictionary ID, dictionary index, unique value ordinal, byte offset

**Run Tab**:
The stable Pane-local work item for one successful Execution Run, with its original binding and already-delivered bounded evidence preserved through Worker loss. It owns a mutable Run Route through that immutable evidence; a later query or reopened File Session never rewrites the Run.
_Avoid_: Latest Run pointer, Query editor Tab, route Tab

**Inspection Session**:
One Worker-owned inspection state bound to an independently opened Target Revision, with its native identity scoped to that Worker's epoch. It owns retained structure and source/provider execution state while the host owns its presentation record; epoch loss ends the native Session without restoring it automatically.
_Avoid_: Inspection Document, Execution Run, shared source session

**Host Session Handle**:
A Window-owned opaque host reference resolving to one Worker, Worker Epoch and Worker-minted Session identity. It permits only the operations authorized through that owner's native mapping and is not another native Session identity.
_Avoid_: Display path, unqualified Worker Session ID, transferable Session, native Session owner

**Session Presentation Record**:
The host-owned association of Session identity and authorized source intent with bounded display evidence, SQL draft, Latest Run pointer and File/Run Tab references. It can preserve drafts and delivered Run evidence after native Session loss without making the old handle callable.
_Avoid_: Worker arena, provider, restored Inspection Session, complete structure cache

**Purpose-bound Read Operation**:
One Worker-local use of Delegated Source Authority for a Session, Target Revision and reading job, with its fixed purpose, policy, credentials and live cancellation/revocation state. Its readers cannot reuse that job's authority for later jobs or turn retained evidence into a new source grant.
_Avoid_: reader session, source factory, query handle

**Standalone ORC Source Binding**:
The Worker-owned association from a standalone ORC Inspection Session to its delegated location and exact local or remote Revision witnesses. It remains beside the pure ORC Inspection Subject; new reading jobs obtain their own credentials without changing that source or Connection binding.
_Avoid_: ORC subject, path handle, object URL

**ORC Inspection Subject**:
The pure immutable ORC-native evidence and Decode Preflight retained by one Inspection Session for one Target Revision. It owns no path, reader, Access Lease, Live Read Availability, or publication authority.
_Avoid_: ORC file handle, ORC Session, source object

**Avro Inspection Subject**:
The pure immutable Avro Header Wire Evidence, Writer Schema, Data-Block directory, lookup, and decode-preflight evidence retained for one Target Revision. It owns no source, reader, Access Lease, mutable availability, or publication authority.
_Avoid_: Avro reader, Avro Session, source object

**Open-time Structure Snapshot**:
The complete, revision-bound structural outcome captured while an Inspection Session opens. Every reachable node in the supported Structure Views has retained evidence or an explicit Structure Availability such as `unavailable` or `notImplemented`; none remains unloaded for a later source read. Later bounded structure navigation and paging project this retained outcome without rereading the source. It is not a byte snapshot and excludes later payload or row evidence such as Preview, Page Detail and its Stored payload or decoded positions, and Execution Runs.
_Avoid_: WebView preload, complete file copy, data cache, query snapshot

**Open Request**:
One Window-owned intent to open an authorized source, from selection and waiting through a Worker attempt and host attachment or terminal failure. Its destination slot and cancellation remain identifiable before any native Session exists.
_Avoid_: Inspection Session, Query Run, partial file

**Open Queue**:
The bounded waiting order of accepted Open Requests for their declared Worker capacity. It owns neither Session evidence nor a Target Revision, and its positions are not completion estimates.
_Avoid_: Session history, query queue, progress percentage

**Open Attempt**:
One Worker's effort to capture and locally publish a complete Open-time Structure Snapshot inside an Open job. Its capture lifetime excludes host startup/queue waiting and is distinct from later attachment of a successful result to a Tab.
_Avoid_: Open Session, background job, open queue item

**Open Budget Policy**:
The versioned limits frozen for an Open and applied by its Worker within a declared capture, Session or Worker scope. The host supplies the settings and displays the applied policy without a cross-Worker resource ledger; fixed parser/protocol bounds remain distinct.
_Avoid_: hard-coded format limit, Retained Account, RSS limit, parser safety rule

**Run Evidence Budget Policy**:
The versioned limits frozen for optional Run evidence and its declared Worker-local retention scope. It grants no source authority and is neither engine execution memory, Open Budget Policy nor a host-wide resource ledger.
_Avoid_: query memory limit, Open Budget Policy, Run timeout, Session retention

**Physical Detail Budget Policy**:
The versioned capacity policy frozen for one explicit Physical Artifact Detail request, bounding its source work, decoder high-water, response, paging, concurrency, and replaceable candidate. It does not enlarge or lazily complete the Open-time Structure Snapshot.
_Avoid_: Open Budget Policy, artifact byte range, Preview budget, parser safety rule

**Session Publication Point**:
The Worker's local transition at which one complete, coherent Open outcome becomes a retained Inspection Session. It follows native validation and does not depend on host resource admission or Tab attachment.
_Avoid_: Host Session Attachment, partial registration, first visible metadata page, UI completion

**Host Session Attachment**:
The association of a successful Worker Open result with its exact live host owner and destination Tab after bounded contract and private display validation. It creates no second Session publication or candidate commitment.
_Avoid_: Session Publication Point, Worker commit, source capture, automatic recovery

**Retained Account**:
The Worker's report of a Session's retained structure representation under a declared measurement policy and scope. It distinguishes reported, unavailable and historical values without asserting a host audit, admission permit, total Worker memory or process RSS.
_Avoid_: Host resource ledger, verified process total, RSS, heap profile, Open Budget Policy, query memory

**Operation Resource Account**:
The Worker-local accounting of one job's resource use and ownership, separate from a long-lived Session's Retained Account. A host display of its report does not become the job's resource ledger or a process-memory measurement.
_Avoid_: Retained Account, memory profile, reader cache

**Structure Availability**:
The terminal open-time disposition of one structural subject or optional evidence item. `available` means its evidence was captured; `unavailable` means supported capture was attempted but failed; `notImplemented` marks a deliberate product cut; `rejected` marks a containment or authorization failure; `inactive` and `conflict` mirror why a Paimon identity has no active child structure without replacing its Paimon Active-file Account outcome; and `notRetained` records optional evidence deliberately omitted with a reason. A successful Inspection Session contains no unloaded or retry-pending structural subject; a failure that prevents a coherent or admitted snapshot rejects the Session instead.
_Avoid_: Loading state, Live Source Read availability, retry queue

**Evidence Trust**:
The independent qualification of whether available native evidence may support one named derived use: trusted, untrusted with a reason, or not applicable. It never changes Structure Availability; for example, a legacy Bloom may be available yet untrusted for pruning.
_Avoid_: Structure Availability, supported boolean, evidence presence

**Live Source Read**:
A post-open operation that must access an Inspection Target's current source bytes rather than only project retained evidence. Preview, acquiring format-native Detail and its Stored payload sample, Execution Runs, and opening a nested file as a separate Inspection Target are Live Source Reads; rendering already committed evidence, structure navigation, and metadata paging are not. A Live Source Read may become unavailable when the bound source bytes change or disappear without invalidating the retained structure snapshot.
_Avoid_: metadata paging, structure navigation, byte snapshot

**Live Read Availability**:
The monotonic, scope-specific eligibility of an Inspection Session, File Reference, or table Query for new Live Source Reads. Confirmed source drift can make it unavailable without changing Structure Availability or erasing already committed evidence; a transient operation failure alone does not.
_Avoid_: Structure Availability, loading state, retry status

**Query Context**:
An accepted-next query-analysis scope that would own a SQL draft, explicit Table Bindings, and at most one Current Run across several Target Revisions. The implemented single-file Query remains Session-scoped and creates immutable Run Tabs after success.
_Avoid_: File query, global query, Execution Run

**Table Binding**:
The association in one Query Context from a SQL-visible relation name to one exact Inspection Target and Target Revision under the access context required to query it.
_Avoid_: Active file, selected tab, inferred catalog entry

**Inspection Target**:
A typed, resolved subject of inspection, rooted at either one file or one table reference whose native authority resolves its state. An Inspection Session, rather than the Target itself, binds one observed Target Revision.
_Avoid_: File, source

**File Format Target**:
An Inspection Target rooted at one file and interpreted through that file format's native structure and evidence semantics. Parquet, ORC, Avro, and CSV are distinct File Format Target kinds; sharing Workspace capabilities never makes their physical structures interchangeable.
_Avoid_: Generic file, universal file structure, Table Format Target

**Format Capability Parity**:
The requirement that distinct Inspection Target kinds support the same Workspace lifecycle and evidence interactions wherever each has an honest format-native counterpart. It preserves native structure and reports a missing counterpart explicitly rather than renaming one format's object as another's.
_Avoid_: Structural isomorphism, universal structure hierarchy, feature checkbox parity

**Format Plugin**:
A complete provider of a format's interpretation and matching presentation, with Open as its required capability and Metadata Preview, Data Preview, Query with Run presentation, and Generate as optional capabilities. Distinct Format Plugins may interpret the same Format Identity without sharing their private evidence or Session identities.
_Avoid_: Format Identity, Tauri plugin, Query-only provider, universal structure adapter

**Format Identity**:
The identity of a storage format such as Parquet, independent of which Format Plugin interprets it. It describes the source's format rather than an implementation, engine or selected provider.
_Avoid_: Plugin Identity, Worker Package, Query Engine

**Plugin Identity**:
The stable identity of one complete Format Plugin, distinct from its Format Identity and from any particular release or running lifetime. Two plugins for Parquet have different Plugin Identities even when they expose the same capability names.
_Avoid_: Format Identity, Worker Epoch, package version

**Default Plugin Selection**:
The application preference identifying which admitted Format Plugin receives a newly accepted independent Open or Generation Request for a format. It changes no existing Plugin Binding or already accepted request.
_Avoid_: capability declaration, Worker Availability, automatic fallback, Session migration

**Plugin Binding**:
The frozen association of an accepted operation, Inspection Session or Execution Run with its owning Plugin Identity and exact admitted implementation and evidence meaning. A later default selection cannot reinterpret that object's evidence or transfer its native references to another plugin.
_Avoid_: current default, Format Identity, transferable Session, renderer preference

**Metadata Preview**:
An optional bounded presentation of format-native metadata supplied by the owning Format Plugin. It is distinct from the minimum source and Revision identity established by Open and from a preview of stored data values.
_Avoid_: Data Preview, mandatory Open result, universal structure schema

**Data Preview**:
An optional bounded presentation of data values for one declared source or structural scope, supplied by the owning Format Plugin. Its scope and coverage distinguish it from Query Results and from Metadata Preview.
_Avoid_: Query Run, complete dataset, Metadata Preview

**Format Plugin Contribution**:
The declared capabilities and matching presentation belonging to one Plugin Identity in an application composition. It describes that plugin's contribution without granting source authority or implying independent installation.
_Avoid_: Format Identity, Worker process, installed extension

**Plugin Source Manifest**:
The declaration of a Format Plugin Contribution's identity, implementation entries, capabilities and dependency roles. It describes what may be assembled, rather than what is installed, currently callable or authorized to read a source.
_Avoid_: Format Plugin Startup Inventory, runtime plugin discovery, source grant

**Inspection Owner**:
The Format Plugin responsible for one accepted Open and the resulting Inspection Session's evidence and lifecycle. Another plugin for the same format acquires no ownership of that Session merely by becoming the default.
_Avoid_: format-wide singleton, only Query engine, universal format provider

**Query Implementation**:
One Worker-qualified operation that supplies a public Query capability for declared target kinds and source-binding requirements. It is distinct from the capability's product identity and from the execution engine it uses.
_Avoid_: Function ID, Inspection Owner, engine version, global operation name

**Query Engine**:
The execution technology used by a Query Implementation, identified independently from its Worker process, client adapter and inspected format. Its native planning, SQL admission, settings application and evidence semantics belong to that Worker's implementation.
_Avoid_: Format Worker, target kind, Inspection Session, client SDK

**Query Route**:
The host-authorized association from a Session's Plugin Binding and declared Query capability to one qualified Query Implementation for a Job. It preserves the Inspection Owner through completion or failure, independently of later default selections.
_Avoid_: editor route, automatic engine fallback, transferable Session handle

**Engine Binding**:
The immutable provenance of a Run's executing engine, version availability, Query Implementation and applied settings. It exists independently of Plan evidence and never derives an execution-engine version from a client SDK version.
_Avoid_: Target Binding, Plan Producer, current engine preference

**Named Source Binding**:
A reserved description of a source by a name or location for a future external execution engine. It alone proves neither access to that source nor equivalence to an Inspection Session's bound Target Revision.
_Avoid_: exact Revision binding, byte-read grant, transferable Session, implicit upload permission

**Compute Connection**:
A reserved Connection to an external query execution service, separate from the Connection that authorizes access to stored data. Its channel credentials authorize compute access and do not establish source scope, data credentials or an Inspection Target.
_Avoid_: data-source Connection, Inspection Target, Credential Generation, cluster data permission

**Format Worker**:
The native execution owner of a Format Plugin's Inspection Sessions and declared operations across the application's Windows. Its current epoch scopes its Sessions, jobs and handles; sharing this owner does not merge the Windows' separate Session ownership or source authority.
_Avoid_: Per-Window worker, Per-Session process, plugin sandbox, host-owned Session arena

**Default Format Worker**:
The implemented first-party Rust Worker package for the application. Its build-selected inspection adapters and declared Query/Generate capabilities own their Sessions and execution inside one Worker process; lazy process start does not select or add capabilities.
_Avoid_: fallback host, runtime plugin selection, one Worker per format, future external engine

**Worker Package**:
The exact platform-specific tree containing one Worker executable and its declared catalogs, schemas, resources and provenance. Inventory and artifact identity admit the whole tree; a cache entry or executable alone is not a package.
_Avoid_: Cargo package, runtime plugin directory, build cache, loose sidecar

**Worker Job**:
One epoch-scoped operation accepted by a Format Worker for a Window owner and, where applicable, an Inspection Session, with a frozen Job Policy Snapshot and an execution lifetime independent of its RPCs. Open, Query, Generate, Preview and Introspect use queued, credential-wait, running, canceling and immutable terminal states; retained zero-I/O projections are separate.
_Avoid_: RPC lifetime, host request, Execution Run, synchronous structure page

**Job Policy Snapshot**:
The immutable non-secret settings and policy selected when the native host accepts a request, retained through its eventual Worker Job and result lifetime. It is separate from fresh credentials resolved at execution readiness and from the current shared admission policy that controls available capacity.
_Avoid_: Credential Generation, mutable settings lookup, whole application settings dump, host resource ledger

**Job Result**:
The bounded immutable terminal payload of one Worker Job, whose available, claimed, discarded or expired delivery state is separate from execution outcome. A Query result retains only its declared window despite complete execution; an unclaimed Open result owns cleanup of its already-published orphan Session.
_Avoid_: complete query dataset, Structure arena, progress history, latest mutable Run

**Result Receipt**:
The atomic acknowledgement that the host has stored a bounded Job Result and accepted cleanup responsibility for any delivered Session handle. It competes with expiry/discard, is idempotent, and never authorizes Worker Session creation or restores an expired handle.
_Avoid_: candidate commit, Session Publication Point, destructive fetch, durable Run persistence

**Worker Availability**:
The current ability of one Format Worker to serve its declared capabilities, independently of other Workers and of whether an inspected source supports an operation. An unstarted Worker may start on demand; a failed Worker requires an explicit retry and never recovers its old Sessions automatically.
_Avoid_: Application-wide readiness, Format Capability Directory, Structure Availability, source corruption

**Availability Stream**:
The process-lifetime sequence of authoritative Format Capability Directory snapshots, identified independently from Worker epochs. Revision notifications invalidate realm-local projections; they do not carry catalog patches or authorize calls.
_Avoid_: Job progress stream, Worker Epoch, mutable frontend registry, event log

**Availability Revision**:
The monotonic position of one complete Format Capability Directory snapshot inside its Availability Stream. It orders realm updates but cannot make an old Worker epoch, Session or Job current.
_Avoid_: Worker Epoch, Settings Document Revision, incremental catalog patch

**Function Callability**:
The frontend projection of whether one declared Function may accept a request under its selected Worker's current Availability. It remains separate from queue capacity, native authorization and whether the exact source/route supports the operation.
_Avoid_: Format Capability, source applicability, `notProvided`, Worker health boolean

**Worker Availability Summary**:
The bounded non-modal Status Bar projection of the Format Capability Directory, with one shared explanation and eligible retry control per Worker entry. It owns no Worker state, operation authority or Session recovery.
_Avoid_: startup blocked page, Worker manager Activity, telemetry dashboard, automatic recovery

**Worker Epoch**:
One lifetime of a running Format Worker, which scopes its Sessions, jobs and retained handles. Restart begins a new epoch with no identity continuity for those objects.
_Avoid_: Application lifetime, Target Revision, restored Session, package version

**Worker Presentation Binding**:
The safe frontend correlation from a Session Presentation Record to its Worker entry and exact epoch, used to mark that Session lost when the epoch ends. It is not a Host Session Handle, dispatch authority or permission to attach the Session to a replacement Worker.
_Avoid_: Host Session Handle, Query Route, transferable Worker Session, current Worker lookup

**Resource Report Freshness**:
The explicit distinction between a report from a live matching Worker epoch (`current`), its final retained observation after loss (`lastReported`), and the absence of any report (`notReported`). It never infers current use from history or turns missing data into zero.
_Avoid_: timestamp recency, process RSS guarantee, retained evidence availability

**Delegated Source Authority**:
The host's permission for a Format Worker to read one explicitly authorized local or remote source scope for its Session. Its location and Connection binding remain fixed while remote reading jobs receive fresh Credential Generations; copied paths and credentials are not technically retractable by the host.
_Avoid_: Display path, Source Port, host-proxied read, transferable Access Lease, OS sandbox

**Format Plugin Contract Identity**:
The exact compatibility identity shared by a host and its admitted Format Plugins for common schemas, semantic revisions, authority/policy behavior, target platform and internal SDK inputs. Under ADR-0142 the operation identity includes Protobuf descriptors, RPC modes and explicit Job/receipt/validation semantics; it remains distinct from artifact identity or repository revision.
_Avoid_: Repository commit, application version, plugin artifact hash, compatible version range

**Format Plugin Startup Contract Identity**:
The exact identity for inventory, package, catalog, Worker Availability, startup/restart, recognition and failure semantics on one target platform. It can admit and correlate a Worker epoch but does not establish compatibility for its execution operations.
_Avoid_: Complete Format Plugin Contract Identity, Artifact Identity, worker operation compatibility

**Format Plugin Artifact Identity**:
The host-recomputed identity of one admitted Worker Package's exact manifest and declared byte tree, including normalized path, role, mode, size and content digest. The startup inventory pins it independently from Contract compatibility.
_Avoid_: Contract Identity, self-reported worker hash, package version, repository revision

**Format Operation Catalog**:
The immutable, artifact-bound declaration of one Format Worker's qualified operations, public capabilities, accepted targets, binding requirements, private schemas and supported policy/lifecycle semantics. Query declarations distinguish engine and Inspection ownership; applied settings and resource use remain separate reports.
_Avoid_: Format Capability catalog, frontend route registry, universal format DTO, renderer command list

**Format Plugin Startup Inventory**:
The fixed Resources document that names Worker entries, declared functions, launch policies and expected package identities for one application lifetime. Build composition remains fixed while each entry's Worker Availability changes independently.
_Avoid_: PATH search, plugin-directory scan, runtime setting, best-effort provider list

**Format Recognition Catalog**:
The host-compiled extension, start/end magic and directory-marker rules from verified declarations. Recognition remains available independently of the declaring Worker's liveness and never by itself grants permission to open a candidate.
_Avoid_: worker probe fan-out, source Open, file-extension switch, renderer recognizer

**Format Capability**:
A format-namespaced product function with its own contract, prerequisites and associated View Modules, which may span several native pages. Its identity describes the capability, while separately qualified implementations identify which Worker supplies it.
_Avoid_: Universal feature flag, Structure Availability, shared page template

**Application Build Plan**:
The deterministic, fully resolved composition of the host, frontend, Worker Package, exact identities, cache roles and verification for one platform, profile and explicit Application Build Configuration. It freezes the selected public capabilities and their private closure before compilation, without migration state or runtime selection.
_Avoid_: Startup inventory, runtime catalog, mutable Settings, dependency guess

**Application Build Configuration**:
The explicit input selecting which Format Plugin Contributions and capability implementations belong to an application. It is distinct from Default Plugin Selection among those contributions, and a private reader or engine dependency adds no public capability.
_Avoid_: Cargo feature list, runtime plugin directory, selected Worker cohort, mutable user Settings

**Application Build Cache Cohort**:
The compatibility class for reusing one host, frontend or Worker Package's build outputs inside a worktree, fixed by platform, toolchain, profile, lock and package/feature topology. It excludes source revision and cannot prove that an artifact matches current source.
_Avoid_: Git commit cache, cross-worktree target, Format Plugin Artifact Identity

**Application Build Receipt**:
The phase-labelled exact record joining an Application Build Plan and closed current source inputs to the artifacts actually produced for preparation, development or an assembled application. A receipt for an earlier phase cannot prove a later one, and cache freshness cannot replace it.
_Avoid_: Cargo fingerprint, mutable latest pointer, startup self-report, signing receipt

**Application Worker Cutover**:
The completed 2026-09-20 product switch from the retired static application to the engine-free Host and one Default Format Worker. It removed host-resident format providers and alternate composition features in one build. Later build selection changes which public capabilities are compiled, but no shipped format mixes providers or switches at runtime.
_Avoid_: runtime fallback, partial product migration, feature toggle, per-format switch

**Capability Closure**:
The complete set of public prerequisites and private implementation resources required to provide a declared Format Capability. It does not make every internal dependency independently selectable or promise function-level compiler pruning.
_Avoid_: Selected options only, installed standalone plugins, file membership

**Capability Availability**:
The current projection of a declared Format Capability through Function Callability and its separate source/route applicability. It remains distinct from compilation, absence of a format-native counterpart and native authorization.
_Avoid_: Structure Availability, source corruption, supported boolean

**Format Capability Directory**:
The native application's bounded, revisioned projection of trusted Worker entries, verified Function declarations and current Worker Availability. Every frontend realm strictly decodes it to derive Function Callability; it grants no source authority and carries no Job progress.
_Avoid_: immutable startup selection, frontend module registry, source capability evidence, renderer authority

**Frontend Format Registry**:
The inventory of admitted plugin presentation owners, their declared capabilities, prerequisites and exact evidence meanings. It distinguishes plugins for the same format and contains neither current default selection nor live Worker Availability.
_Avoid_: Format Capability Directory, runtime-loaded module, Worker catalog, source registry

**Format Frontend Module**:
The presentation owned by one Format Plugin for its declared capabilities, including File and Run views, navigation, loading and optional generation controls. It preserves that plugin's evidence meanings while the Workbench owns the surrounding Windows, Tabs and Tool arrangement.
_Avoid_: Remote frontend, second React root, generic structure renderer, Format Worker

**Table Format Target**:
An Inspection Target whose resolved subject is one table identified by a self-describing root, an exact metadata location, or a catalog-owned reference, and whose format metadata defines committed state and member artifacts. The table is the subject; a member file reached beneath it is not thereby the same Target as that file opened independently.
_Avoid_: Directory-backed dataset, Workspace Root, folder, table file

**Table Revision Account**:
The complete, provenance-bearing explanation of one Table Format Target's bound Target Revision, expressed in that table format's own revision, membership, layout, change, delete, statistics, and capability vocabulary. It is a shared evidence quality contract, not a universal table-state schema or navigation tree.
_Avoid_: Generic manifest, normalized lakehouse tree, latest table state

**Iceberg Bound Snapshot**:
The immutable Iceberg revision fixed by one Inspection Session: exact table-metadata authority, table UUID, selected reference and Snapshot ID, and the Schema, partition spec, sort order, manifests, data files, and delete artifacts reachable from it.
_Avoid_: latest metadata file, metadata directory, generic Bound Revision

**Delta Bound Version**:
The immutable Delta revision fixed by one Inspection Session: table identity, exact Log Version, applicable checkpoint and replay inputs, Protocol and Metadata state, and reconciled Add, Remove, CDC, and deletion-vector evidence.
_Avoid_: latest `_delta_log`, checkpoint version, generic Snapshot

**Hudi Bound Instant**:
The immutable Hudi revision fixed by one Inspection Session: table configuration and timeline layout together with one selected completed Timeline Instant and its admitted partitions, File Groups, File Slices, base files, and ordered Log Files.
_Avoid_: latest file listing, commit filename, generic Snapshot

**Current Revision Account**:
The complete, provenance-bearing explanation of one Paimon Inspection Session's bound Target Revision: its selected Snapshot and Schema, Manifest and index ledgers, active-file and layout state, and section coverage. “Current” means current for that immutable Revision, never latest after Open.
_Avoid_: latest table state, mutable table status, Query scan account

**Bound Revision**:
The user-facing immutable Paimon scope fixed when one Inspection Session opens, naming its branch, selected Snapshot, and bound Schema while projecting its Current Revision Account. “Bound” never means wall-clock latest.
_Avoid_: Current Revision, latest Snapshot, mutable table state

**Paimon Metadata Lineage View**:
The Structure View that follows one Bound Revision's authoritative Snapshot, bound Schema, Manifest-list declarations, Manifest occurrences and artifacts, and Entry Occurrences. References from an Entry to a Data File Identity are Reveals rather than file ownership.
_Avoid_: current-state tree, filesystem tree, Manifest file list

**Paimon Current State View**:
The Structure View that projects one Bound Revision's merged data-file membership, physical Layout, changelog artifacts, and table-index state. Its groupings reference the same identities retained by Metadata Lineage and never create duplicate evidence owners.
_Avoid_: metadata lineage, query result, latest table state

**Revision Change Account**:
A coverage-bearing difference derived from two independently admitted Current Revision Accounts by stable field IDs and exact format-native comparison keys; process-local references and source ordinals never align Revisions. It is not history selection, a logical row changelog, compaction lineage, or a cross-Session Comparison relationship.
_Avoid_: table history, row diff, compaction graph, Comparison

**Paimon History Inventory**:
The optional, complete-or-terminal Open-retained evidence of branch names and one selected branch's observed Snapshot, Schema, and tag roots through a fixed head coverage. It is selector evidence, not a collection of Current Revision Accounts or a source of post-Open reads.
_Avoid_: table history cache, Revision list, lazy history, Current Revision Account

**History Inventory Identity**:
The opaque identity and generation of one Paimon History Inventory, scoped jointly to its owning Session, complete Target Revision, frozen policy version, selected branch, and observed head. An equal inventory captured by another Session has a different identity.
_Avoid_: branch name, Snapshot ID, Session ID, History Selector Reference

**History Selector Reference**:
One opaque, process-local, Session- and History-Inventory-scoped address for a retained latest-branch, exact-Snapshot, or tag selection. It can start one new Open Attempt through the source Session's retained target authority but grants no read to the owning Session and is never selector text or a source path.
_Avoid_: branch name, tag name, Snapshot path, source-read capability

**Paimon Ordered Revision Relationship**:
The proven same-table, same-branch order between two independently admitted Paimon Inspection Sessions, established through one retained History Inventory and independent selection validation. It authorizes a Revision Change Account but owns no synchronized presentation, shared lifetime, source access, or general Comparison semantics.
_Avoid_: Comparison, Session pair, Snapshot ID ordering, linked Tabs

**Query Scan Account**:
The immutable, coverage-bearing explanation owned by one successful Execution Run for the exact Paimon scans in its final physical plan. It distinguishes pushed input, metadata planning, observed reads, and runtime pruning or index evidence, and is neither a Structure route nor a Plan Artifact.
_Avoid_: Current Revision Account, query log, parsed plan text, scan cache

**Query Scan Account Availability**:
The successful Run's exhaustive Query Scan outcome: `noPaimonScan`, dependency-bound `notImplemented`, `available` with one sealed Account, or budget-driven `notRetained`. Only `available` can carry a Paimon Run Evidence Lease; producer unavailability belongs inside that Account, while a failed query publishes no Run or availability.
_Avoid_: query status, Run failure, Plan completeness, Session availability

**Paimon Run Evidence Lease**:
The Window-owned native lifetime and process charge for one available Query Scan Account whose sole frontend owner is its still-open Run Tab. It is neither a native Run, Run history, Session Latest Run, nor generic evidence registry entry.
_Avoid_: Execution Run, Run Tab, native Run registry, Session lifetime

**Paimon Scan Instance**:
One actual Paimon provider scan occurrence in a successful Run's final exact physical plan, bound to that scan's exact Target Binding Reference. Repeated scans of the same Target remain distinct instances.
_Avoid_: table name, Plan label, Target Binding, candidate scan

**Paimon Active-file Account**:
The revision-bound result of resolving every admitted ordinary base/delta Manifest Entry Occurrence under the exact selected Paimon reader semantics, classifying each Paimon Data File Identity as active, inactive, or intrinsic conflict. Provider cross-checks never change that membership; child Structure Availability, provider readability, physical file existence, and logical table rows remain separate.
_Avoid_: live file listing, drill-in availability, table rows, provider plan

**Paimon Changelog Account**:
The revision-bound ledger of changelog Manifest occurrences, shared Artifacts, Entry Occurrences, and physical counts declared by one selected Snapshot. It proves produced changelog artifacts, not a synthesized logical change stream or absence of logical change.
_Avoid_: row changelog, logical diff, ordinary active-file set

**Paimon Index Account**:
The revision-bound ledger of every selected Index Manifest Entry Occurrence together with the ADD occurrences visible to the exact pinned provider. It describes persisted index presence and declared coverage, not index use, pruning, or result completeness.
_Avoid_: active index count, index hit, Query scan evidence

**Paimon Layout Account**:
The revision-bound physical layout whose independent populations are Paimon Partition Identities and their child Paimon Bucket Coordinates, with aggregates over active identities. It never collapses the two populations into one count.
_Avoid_: Partitions & buckets, partition list, bucket count

**Paimon Partition Identity**:
One revision-scoped partition value identified by the selected Schema's ordered partition field IDs and types together with its exact retained BinaryRow. Typed values are a decoder-derived projection; a directory spelling or remote object prefix is not the identity.
_Avoid_: partition path, object prefix, display label

**Paimon Bucket Coordinate**:
One revision-scoped physical grouping combining a Paimon Partition Identity, bucket mode, actual bucket ID, and the file-written total bucket count. It is not a logical partition, a bucket count, query parallelism, or a cross-Revision identity.
_Avoid_: bucket ID alone, partition, task slot

**Paimon Manifest Artifact**:
One decoder-labelled manifest file belonging to a pinned Paimon Snapshot, distinct from each Manifest-list occurrence that references it. Repeated occurrences share one Artifact within a Revision; across Revisions, same Artifact requires the same table and branch, equal format-native file name, and comparable equal exact artifact witnesses rather than name alone or a content-digest claim.
_Avoid_: Manifest occurrence, manifest entry, data file

**Manifest Occurrence Reference**:
One opaque, process-local, Session- and Revision-scoped reference to one source ordinal in one Snapshot-declared base, delta, or changelog Manifest List. Repeated occurrences keep distinct references even when they share one Paimon Manifest Artifact, and neither the reference nor ordinal aligns occurrences across Revisions.
_Avoid_: Manifest file name, Manifest Artifact identity, File Reference

**Paimon Manifest Entry Occurrence**:
One source ordinal in one Paimon Manifest Artifact recording an ADD or DELETE claim about a Paimon Data File Identity. Occurrences remain independent evidence when they duplicate or net out and do not themselves become membership outcomes, active files, or File References.
_Avoid_: Active data file, File Reference, physical file

**Paimon Data File Identity**:
The format-native identity used within one pinned Paimon Snapshot to determine which ADD and DELETE occurrences refer to the same data file: partition, bucket, level, file name, extra files, embedded index, and external path. Membership, statistics, location, occurrence, and source authority remain separate; after excluding occurrence provenance and ordinal, any difference among complete normalized decoder-native non-identity DataFileMeta for that identity is intrinsic conflict with no reconciliation or last-wins rule.
_Avoid_: File name, canonical path, File Reference

**Paimon Data File Identity Reference**:
One opaque, process-local, Session- and Revision-scoped evidence address for one contained retained Paimon Data File Identity, shared by all its occurrences regardless of active, inactive, or conflict outcome. It grants no source read or drill-in authority, remains distinct from a File Reference, and never serves as a cross-Revision alignment key.
_Avoid_: File Reference, file path, object key, Manifest Entry reference

**Paimon Index Entry Occurrence**:
One source ordinal in the selected Snapshot's Index Manifest recording an ADD or DELETE claim with partition, bucket, native index type, and complete index-file metadata. Cross-Revision alignment uses the exact normalized decoder-native entry multiset under a comparable Index Manifest Artifact key, never its ordinal or opaque reference; provider-visible ADD proves presence or declared coverage, not use.
_Avoid_: Active index, index hit, file-format index, Manifest Entry occurrence

**Deletion Vector Declaration**:
One Paimon Index Entry Occurrence's declared association from an index-file range to a data-file name, with offset, length, optional cardinality, and an exact Paimon Data File Identity only when independently resolved; it is metadata, not decoded positions, logical keys, or observed filtering. Cross-Revision declarations compare only inside parent Index Entry multisets already aligned by complete normalized decoder-native value, including all index-file metadata and exact multiplicity, then by full Data File Identity and exact range-tuple multiplicity; a declared name alone is weak or ambiguous, and opaque references never align it.
_Avoid_: deleted rows, delete changelog, manifest DELETE, decoded deletion vector

**Paimon Artifact Reference**:
One opaque, process-local, Session- and Revision-scoped capability reference for a contained physical Paimon subject that is not an active ordinary data-file identity, such as a changelog child, index file, sidecar, or declared deletion-vector payload. It grants only the typed artifact operation that minted it and is never a path, object key, offset, range, or generic byte-read handle.
_Avoid_: File Reference, Retained Value Reference, artifact path, byte-range handle

**Family Admission Gate**:
The fixed clean, worst-legal, malformed, scale, accounting, timing, and local/contained-remote matrix that atomically activates one physical artifact family's selected capability cells under a predetermined policy. Failure leaves the family `notImplemented`; optimizing and rerunning the unchanged gate requires no new product decision.
_Avoid_: feature flag, smoke test, benchmark target, partial support

**Physical Artifact Detail**:
One explicit, replaceable, bounded Live Source Read of typed physical evidence for a retained artifact or structural child. It neither lazily completes the Open-time Structure Snapshot nor becomes Preview, table Query, or arbitrary raw-byte access.
_Avoid_: Structure navigation, Preview, Page Detail, byte viewer

**Physical Changelog Rows**:
The bounded rows physically stored by one admitted changelog child, preserving producer row kinds and system columns. They are not a synthesized logical history, ordinary Physical File Rows, or table Query results.
_Avoid_: row diff, audit log, table rows, Physical File Rows

**Dedicated Column Values**:
The bounded values or array elements physically stored in one admitted Paimon dedicated-column artifact and addressed by its retained row-position relationship. They are not independent table rows, logical null synthesis, or a generic Blob payload.
_Avoid_: table rows, Blob download, Physical File Rows, arbitrary bytes

**File Reference**:
One opaque, process-local, Session- and Revision-scoped capability reference for one unique active Paimon Data File Identity whose nested file subject was admitted. When minted, every active ADD occurrence for that identity shares it; DELETE, inactive, rejected, conflicting, and deliberately non-drillable identities have none. It addresses the file subject and its captured Structure Availability within the table Inspection Session, including a terminal `unavailable` outcome when supported capture fails; it does not promise readable source bytes. It is neither a filesystem path, a Paimon Data File Identity Reference, nor a Manifest Entry occurrence.
_Avoid_: File path, Manifest Entry reference, Retained Value Reference, standalone Target identity

**Retained Value Reference**:
One opaque, process-local, Session- and Revision-scoped reference to a complete text or binary value already owned by an Open-time Structure Snapshot. It permits bounded projection of that value without a Live Source Read and is neither a File Reference nor a source-file offset or byte range.
_Avoid_: File Reference, source offset, lazy source value, payload cache key

**Target Revision**:
The scheme-qualified identity of the exact target state that was observed, with its scope and guarantees kept explicit. A remote Target Revision includes its Connection Revision and the Object Revisions needed to distinguish the bytes and table state admitted into that Session.
_Avoid_: Content digest, source version

**Revision Witness**:
A format-native observation used to test whether source required by evidence still belongs to one Target Revision. It supports validated attribution but is neither a content digest, byte snapshot, lock, nor promise that every mutation is detectable.
_Avoid_: content identity, immutable bytes, filesystem snapshot

**Object Revision**:
The exact native read identity of one remote object within a Connection Revision, bucket, and normalized key: a non-null provider Version ID when available, otherwise an explicitly weaker ETag-conditioned observation with size and last-modified evidence. It is neither a content digest nor the Target Revision that may compose several objects.
_Avoid_: checksum, content hash, Target Revision, latest object

**Validated Object Closure**:
The complete Target-Revision-bound set of positive Object Revisions and negative absence observations admitted while one remote Paimon table opens under one Connection Revision, bucket, and table prefix. Only present members may participate in whole-table query or receive a File Reference; a positive ORC or Avro member may supply retained child capture and its strict whole-table reader bridge, but no leaf receives discovery or mutation authority. A path observed absent remains absent for that Session even if a later object appears there.
_Avoid_: bucket listing, folder sandbox, discovery Mount, latest table state

**File-or-Query Route**:
One File Tab's current presentation path through either its Session's format-native File structure or its SQL Query editor. The Route changes inside the File Tab and is not evidence identity or browser history.
_Avoid_: structure Tab, Global destination, Node Reference, visit history

**Run Route**:
One Run Tab's current presentation path through Summary, Plans, optional Query Scan Account, Results, or Arrow Batch evidence for that Tab's exact Execution Run snapshot.
_Avoid_: Latest Run pointer, File Route, Run history

**Structural Breadcrumb**:
The clickable rendering of the active File Tab's File-or-Query Route or active Run Tab's Run Route ancestors. It expresses the current hierarchy, not the order in which destinations were visited.
_Avoid_: Browser history, canonical native ancestry

**Tab Outline**:
The single shared Tool View projection of the active Pane's active Tab hierarchy, expressed as a complete but bounded and lazily expanded address tree that is collapsed by default. Changing the active Route changes its current-location indication, not the disclosed revision-bound structure; it may also project the active Plans selection, but owns no Tab, Route, Revision, Run, Plan evidence, selected-node identity, or native lifetime.
_Avoid_: Session Outline, Explorer Outline, Open Tabs, lifecycle surface

**Quick Look Account**:
One bounded zero-I/O projection of a Session's retained structure as two axes and their crossed cells, for one subject. It states its own coverage, carries a lineage ribbon only on a target's own page, and names a node by typed identity rather than by route; it owns no Tab, Route, source authority, or evidence the Session did not already retain.
_Avoid_: chart data, aggregate table, structure DTO

**Picture**:
An account card whose body is a reading drawn as a matrix, not a listing; depth 1 in the Account Grid, one per page, first. It is an account like any other, with a coverage chip and a provenance, and it is not a second navigator: the Tab Outline remains the address owner.
_Avoid_: chart, visualization, dashboard

**Detail**:
Which of a Picture's two states a Tab shows for one subject: `folded`, the whole layer in an elided form (an axis past 24 rows or 48 columns drawn as that many ranges, nothing capped beneath), or `all`, every member on both axes with nothing elided, asked for once by the strip under the folded picture and kept for the Tab's life. There is no third state; a click on a folded head or cell loads the whole layer and lands on the first member it stood for. Both states weigh the same: margins and totals count every member, so the detail never changes what the card's coverage declares.
_Avoid_: row cap, pagination, window, zoom level, opened range

**Even share**:
What one member crossing of a Picture's two axes would carry if the layer's declared load on the chosen metric were spread evenly over the crossings that declare it. It is the only thing colour means: a node is drawn by `log₂` of its load against its own expected load — the even share times the crossings it stands for, so a folded range that stands for fourteen members is expected to carry fourteen shares — clamped to the range the reader picks, with even at the yellow stop. It is a reading of one account and never a comparison between two, and it is not a maximum: an evenly spread layer is yellow everywhere rather than red.
_Avoid_: average cell, baseline, normalisation, heaviest cell, expected value

**Tool Dock Layout**:
The presentation-only arrangement of Prisena's fixed Tool Views among Primary Sidebar, Secondary Sidebar, and Bottom Panel. It is orthogonal to the Editor Split Tree and owns no Tab, Pane, Session, Route, Run, evidence, or native lifetime.
_Avoid_: Dock Tree, Editor Split Tree, Workspace state, persisted layout

**Panel Alignment**:
The Bottom Panel's normal horizontal span relative to the Primary Sidebar, Editor Part, and Secondary Sidebar: Left spans Primary plus Editor, Center spans Editor only, Right spans Editor plus Secondary, and Justify spans all three. Maximize temporarily ignores that footprint and occludes the other Workbench content surfaces without changing their requested state; Restore returns to the normal Alignment.
_Avoid_: Panel Position, Editor Split, Tool View placement, persisted layout

**Tool View**:
One of the fixed Workspace Explorer, active-Tab Outline, Evidence, Preview, Physical entries, or Run Result projections that the Tool Dock Layout may place, reveal, or hide without changing the projected object's identity or ownership.
_Avoid_: Editor Tab, extension View, runtime plugin, lifecycle surface

**Evidence Tool View**:
A read-only Tool View projection of exact typed state already available for the active File Tab, its Session, and its Route. It creates no evidence, log, event chronology, or native observation of its own.
_Avoid_: Event log, terminal output, telemetry, evidence owner

**Preview Tool View**:
The File-Tab-only read-only projection of that Tab's single logical-row Preview slot, including its honest empty or unavailable state. It owns no format-native Detail, Physical entries, query, Execution Run, Results evidence, or Editor Route and never falls back to Latest Run.
_Avoid_: combined Results Tool, Run result, Preview owner

**Physical entries Tool View**:
The File-Tab-only Tool identity that projects the explicit native variant of bounded entries from matching Detail started by Introspect: decoded positions for a Parquet Page or stored chunks/extents for an ORC Stream. It is contextual to that exact physical subject and separate from Preview. Preview and Physical entries share application-session presentation preferences for the metadata rail's visibility and width and for whether their tables include structural/provenance metadata columns. Hiding table metadata columns does not hide, resize, or remove the rail; hiding the rail leaves a restore action in the Tool's current region.
_Avoid_: Preview mode, Detail owner, universal entry model, logical rows

**Run Result Tool View**:
The Run-Tab-only read-only projection of the active Run Tab's exact immutable Results. It owns no query, Execution Run, Results evidence, or Editor Route and never resolves through a File Tab's Latest Run pointer.
_Avoid_: Results editor, mutable Run result, output owner

**Structural Quick Navigation**:
The Pane-local, on-demand projection of format-valid fixed roots and the current evidence-backed trace for that Pane's active Tab. It re-resolves a typed Route before dispatch and accepts no arbitrary path, ordinal, offset, manifest name, or File Reference. It owns no Tab, Route, evidence, or navigation history.
_Avoid_: Command registry, arbitrary route input, Tab Outline, browser history

**Current Run**:
The sole accepted Execution Run retained by one Query Context, whether Running, Completed, or Failed. A newly accepted attempt replaces it; it is neither a successful-only pointer nor Run history.
_Avoid_: Latest successful Run, Run history, global Run

**Comparison**:
A deliberate Workspace coordination relationship among two or more Inspection Session or Execution Run views. It is independent from split layout, and synchronizes only where evidence compatibility has been established.
_Avoid_: Diff, split screen

**Comparison Anchor**:
The fixed, revision-scoped Inspection Target, Structure Node, or Plan Artifact that defines one participant's scope in a Comparison.
_Avoid_: Current selection, visible row

**Comparison Participant**:
One Inspection Session or Execution Run view enrolled in a Comparison together with its fixed Comparison Anchor and current capability state.
_Avoid_: Visible Pane, open Tab

**Comparison Baseline**:
The participant explicitly chosen as the reference for alignment and delta direction in a multi-participant Comparison. It is not privileged as source truth.
_Avoid_: Ground truth, canonical side

**Comparison Capability**:
An Adapter- or View Module-declared contract for which anchored evidence can be aligned, synchronized, or compared under explicit compatibility rules.
_Avoid_: Comparable boolean, universal diff

**Comparison Bridge**:
A compiled, version-aware mapping between particular native Comparison Capabilities that states exactly which evidence semantics are compatible.
_Avoid_: Generic normalizer, runtime plugin

**Comparison Alignment**:
A provenance- and strength-bearing correspondence among participant evidence established for one Comparison. It may be one-to-many and does not assert source identity or equality.
_Avoid_: Match, inferred equivalence

**Comparison Highlight**:
A non-focusing visual indication of evidence aligned with another participant's Session Selection.
_Avoid_: Synchronized selection, secondary selection

**Comparison Scroll Link**:
An opt-in, capability-gated scroll relationship driven by accepted alignments or an explicitly shared coordinate system.
_Avoid_: Shared pixel offset, synchronized row number

**Comparison Filter**:
A semantic predicate over a Comparison that is translated and reported separately for each participant.
_Avoid_: Shared raw filter, copied field expression

**Linked Expansion**:
An opt-in propagation of expansion across a capability-proven one-to-one child alignment.
_Avoid_: Mirrored tree depth, recursive expansion sync

**Derived Comparison Result**:
A provenance-bearing result computed from participant evidence under one Comparison Capability and its accepted Alignments.
_Avoid_: Source evidence, universal diff

**Comparison Coverage**:
The explicit scope, completeness, limits, and examined population supporting a set of Comparison Alignments and Derived Comparison Results.
_Avoid_: Loaded row count, assumed completeness

**Comparison Generation**:
One calculation state for fixed participants, anchors, revisions, capability versions, and comparison rules. Re-anchoring creates a new generation rather than extending the old results.
_Avoid_: Live diff, refreshed result set

**Execution Run**:
One accepted planning or execution attempt and its evidence, bound to the exact Target Revisions and Engine Binding it used. Its Run Input is frozen and its terminal evidence immutable, independently of later settings or Worker availability.
_Avoid_: Inspection Session, Run Tab, query result

**Run Input**:
The immutable SQL, execution options, Target Bindings and selected Query Implementation frozen for an Execution Run. It preserves the accepted Job settings rather than consulting later mutable preferences.
_Avoid_: Current draft, current Table Bindings, query form state

**Results**:
The logical output evidence of one Execution Run, including its output schema, authoritative totals, and any explicitly bounded retained rows. Retained-row paging, sorting, and selection do not have structural-route identity.
_Avoid_: Preview, Run Result Tool View, complete export, row hierarchy, Arrow Batches

**Arrow Batches**:
The Run-scoped collection of final output batch evidence, keeping the authoritative total separate from any bounded set of captured Batch Summaries.
_Avoid_: Result pages, source Row Groups, complete Arrow transport

**Batch Summary**:
A bounded description of one final output batch captured for an Execution Run, identified only within that Run.
_Avoid_: RecordBatch payload, source batch, global Batch ID

**Plan Phase**:
The engine-native named stage represented by a plan, optionally annotated with a normalized family for qualified cross-engine comparison.
_Avoid_: Universal logical stage, universal physical stage

**Plan Artifact**:
An immutable engine-native plan representation captured for one Execution Run at one Plan Phase. It is the authoritative evidence regardless of whether its native form is text, rows, JSON, or another media type.
_Avoid_: Parsed plan, rendered plan

**Plan Projection**:
A replaceable, versioned structure derived from a Plan Artifact for navigation, visualization, or qualified comparison.
_Avoid_: Authoritative plan, normalized plan

**Plan Node Inspector**:
The read-only contextual projection of one selected Projection Node Reference resolved against its exact Run and Plan Artifact evidence. Placement beside the Tab Outline does not make it a selection or evidence owner.
_Avoid_: Plan evidence owner, stable operator identity, cross-Run selection

**Plan Phase Pair**:
A transient View Module presentation that moves from an Evidence Overview into a Twin Canvas containing two distinct Plan Artifacts from the same Execution Run. It coordinates artifact choice and side-by-side presentation only; each Artifact keeps independent Raw evidence and Projection state, and the pair asserts no cross-phase node identity, metric comparability, Comparison Alignment, or Derived Comparison Result.
_Avoid_: Plan diff, before/after comparison, matched operators, Plan Comparison

**Projection Node Reference**:
The identity of one derived node scoped to an exact Plan Artifact and Plan Projection schema version; it makes no cross-phase, cross-Run, or cross-engine continuity claim.
_Avoid_: Node Reference, stable operator ID, universal plan node ID

**Plan Capability**:
The plan evidence an Engine Adapter can provide under a particular engine version, configuration, and safety policy.
_Avoid_: Plan UI configuration, supported boolean

**Analyze Safety**:
The native-layer policy and enforcement under which an Engine Adapter may execute a statement to collect runtime plan evidence.
_Avoid_: Execute confirmation, unrestricted analyze

**Artifact Availability**:
The collection state of one expected artifact in one Execution Run, kept distinct from whether the engine supports producing it.
_Avoid_: Empty artifact, unsupported

**Capture Profile**:
The requested breadth and depth of evidence collection for one Execution Run, recorded together with its native flags and limits.
_Avoid_: Display mode, verbosity toggle

**Execution Binding**:
The explicitly proven relationship between a Plan Artifact, an Execution Run, and any runtime evidence associated with it.
_Avoid_: Has actuals, metrics attached

**Run Metric**:
An engine-native estimate or measurement belonging to an Execution Run, with explicit unit, scope, aggregation semantics, and evidence source. An optional normalized role never replaces its native meaning.
_Avoid_: KPI, normalized metric

**Target Binding**:
The mandatory association from an Execution Run to one exact Inspection Target and Target Revision under the name and snapshot context used by the run.
_Avoid_: Selected document, current source

**Scan Binding**:
An evidenced association from a native plan node to a Target Binding and, when actually reported, to storage structures or ranges. It keeps requested, accepted, planned, and observed claims distinct.
_Avoid_: Inferred lineage, parsed table-name link

**Source Reveal**:
A weak, non-owning cross-Tab navigation from a typed Scan Binding to its exact Target Binding and, when evidenced, a revision-scoped Structure Node. It never substitutes the latest Revision, creates lifecycle ownership, or derives a link from rendered Plan text.
_Avoid_: Path lookup, automatic refresh, inferred Plan hyperlink

**Structure View**:
An Adapter-defined navigation projection over an Inspection Target's native structure. Different Structure Views may reference the same object without changing its identity.
_Avoid_: Universal structure tree, section

**View Module**:
A presentation module that renders declared evidence and navigation capabilities while leaving their truth and provenance with the Adapter. It may be supplied by a Format Plugin without becoming that plugin's native worker or source authority.
_Avoid_: Native Format Worker, backend-defined UI

**Node Reference**:
The stable identity of one native structure object within an exact Target Revision. Cross-revision continuity is a separate, optional claim rather than part of this reference.
_Avoid_: Display path, tree position, row number

**Native Kind**:
The Adapter-namespaced, format-native classification of a Structure Node.
_Avoid_: Generic node type, translated label

**Semantic Role**:
An optional cross-format role that supplements a Structure Node's Native Kind for qualified discovery or comparison without changing its identity or hierarchy.
_Avoid_: Normalized kind, universal node type

**Structure Node**:
An evidence-backed native structure object identified by a Node Reference. Its identity and relationships do not depend on where a Structure View displays it.
_Avoid_: Tree node, table row

**Node Summary**:
The minimal identity, labeling, availability, and navigation description of a Structure Node. Format-native detail remains separate evidence.
_Avoid_: Property bag, generic detail record

**View Item**:
One placement in a Structure View, either referencing a Structure Node or acting as an explicitly presentation-only group.
_Avoid_: Structure Node, evidence object

**Structure Cursor**:
An opaque continuation bound to one Target Revision, Structure View, parent View Item, and view query.
_Avoid_: Page number, portable offset

**View Query**:
An explicitly scoped search, sort, or filter applied to loaded items, one Structure View, or an entire Inspection Target.
_Avoid_: Global filter, implicit search scope

**Child Collection State**:
The evidence state of one View Item's child enumeration, distinguishing unknown, unloaded, partial, complete, absent, unsupported, inaccessible, and failed outcomes.
_Avoid_: Has children, loading boolean

**Session Selection**:
One Inspection Session's primary selected Node Reference together with the Structure View and View Item path through which it was reached.
_Avoid_: Global selection, selected row

**Session Navigation State**:
The revision-scoped File-or-Query Route, Structure View, expansion, paging, selection, reveal, and scroll state projected through one File Tab over an Inspection Session.
_Avoid_: Global navigation state, persisted evidence

**Structure Drag Reference**:
A revision-scoped reference to a Structure Node and its source Inspection Session occurrence used for non-mutating Workspace navigation.
_Avoid_: Serialized evidence, storage move

**Reveal Path**:
An Adapter-provided View Item path that locates a Node Reference in one Structure View; a node may have zero, one, or several valid paths.
_Avoid_: Canonical ancestry, inferred breadcrumb

**Structure Relation**:
An evidence-backed, typed and directed association between Structure Nodes or from a Structure Node to a separately resolved target.
_Avoid_: Hidden parent, inferred link

**Logical Schema**:
The source-declared logical type and field model, kept independent from how values are physically stored.
_Avoid_: Physical column tree, storage hierarchy

**Physical Structure**:
The evidenced organization of stored data, encodings, indexes, streams, ranges, and material resources.
_Avoid_: Logical schema, field model

**Physical File Rows**:
The rows as one Parquet, ORC, or Avro data file stores them, before any table-level merge, delete-marker application, deletion-vector masking, or schema-evolution mapping, and including whatever system columns the format writes. They are evidence about that file, not the rows of the Paimon target that contains it; standalone CSV rows have no Paimon ancestry.
_Avoid_: Table rows, current data, query results

**Semantic Mark System**:
The complete Prisena-owned visual vocabulary for application identity, system document identity, Inspection Target identity, structure, data types, encodings, codecs, evidence, operational state, actions, and parameterized transitions. It includes icons, glyphs, badges, tags, and quantitative indicators rather than forcing every semantic value into an icon.
_Avoid_: icon pack, logo set, file icon theme

**Semantic Mark ID**:
The stable, never-reused identity of one semantic mark across every Render Profile, appearance, and optical asset revision. It names meaning rather than an SVG path, Codicon name, CSS class, generated symbol, or support state.
_Avoid_: asset name, icon class, provider glyph, file path

**Semantic Mark Registry**:
The versioned canonical design-source graph declaring Semantic Mark IDs, color ownership, legal variants, Render Profiles, provenance, and tracked master assets. Generated catalogs and consumer-specific outputs are projections of it and never independent sources of truth.
_Avoid_: runtime plugin registry, generated icon map, asset directory alone

**Color Owner**:
The single semantic color token and namespace that belongs to one mark, such as Product Identity, Structure Role, Data Type, Value Encoding, Compression Codec, Evidence, Status, or Action. Appearance resolution may change the rendered value but never the ownership relationship.
_Avoid_: raw hex color, inherited format color, CSS selector

**App Icon**:
The authored multicolor Prisena application identity shown by macOS for the application itself. It owns the brand palette and is never recolored by target, structure, type, encoding, codec, evidence, or status tokens.
_Avoid_: Document Icon, Target Icon, format logo

**Document Icon**:
The macOS document or package identity associated with one supported local file or directory kind. It combines a Prisena-owned document-family silhouette with the matching Product Identity Color and is distinct from both the App Icon and in-application Target Icon.
_Avoid_: App Icon, Target Icon, Finder thumbnail

**Document Association**:
The macOS Alternate Viewer registration through which Prisena may appear in Open With and receive a supported local file for an explicit Open lifecycle. It does not imply format support beyond the registered current file kinds and does not turn a table directory into a package.
_Avoid_: default editor, Workspace discovery, directory package

**Product Identity Color**:
The theme-resolved categorical color belonging to one format, engine, database, or store identity across its Document and Target Icons. It references product identity only and never expresses structure, evidence, operational status, or support availability.
_Avoid_: brand endorsement, Structure Role Color, status color

**Target Icon**:
The in-application identity of one Inspection Target, engine, database, or store. It shares identity grammar and Product Identity Color with any corresponding Document Icon but says nothing about structural role, evidence state, or support availability.
_Avoid_: Structure Glyph, official project logo, status badge

**Structure Glyph**:
The visual symbol for one native or cross-format Semantic Role within an Inspection Target. Its Structure Role Color is shared across formats and does not inherit the Target Icon's Product Identity Color.
_Avoid_: Target Icon, tree-depth color, format badge

**Structure Role Color**:
The theme-resolved categorical color assigned to one cross-format Semantic Role such as schema contract, revision, metadata inventory, data artifact, physical group, field segment, encoded unit, or stored payload. It follows semantic role rather than raw tree depth or Native Kind.
_Avoid_: depth color, Product Identity Color, status color

**Data Type Glyph**:
The compact projection of one logical or physical value-type family such as number, text, temporal, boolean, nested, binary, or other. Each family owns a distinct categorical color. Exact source type text remains authoritative, and physical-versus-logical presentation does not create a different family color.
_Avoid_: exact type name, Structure Glyph, Encoding Glyph

**Value Encoding Glyph**:
The compact projection of a value-encoding family such as plain, dictionary, run-length, delta, bit-packed, byte-stream-split, or other. It owns an Encoding Family Color and remains distinct from both Data Type and Compression Codec semantics.
_Avoid_: Compression Codec Glyph, Data Type Glyph, compression ratio

**Compression Codec Glyph**:
The compact projection of a compression-codec family such as Zstandard, Snappy, Gzip, Brotli, LZ4/LZO, uncompressed, or other. Exact codec text remains authoritative, and its Codec Family Color never implies compression quality or operational health.
_Avoid_: Value Encoding Glyph, compression ratio, success state

**Evidence Glyph**:
The supplementary mark for evidence provenance or completeness, kept separate from operational success or failure. It overlays or accompanies an identity glyph without recoloring that base identity.
_Avoid_: Status Glyph, Target Icon, authoritative color

**Status Glyph**:
The supplementary mark for operational success, warning, danger, loading, disabled, unavailable, or neutral state. It never substitutes for evidence provenance or the semantic identity of the marked object.
_Avoid_: Evidence Glyph, format color, structure color

**Action Icon**:
The neutral or shell-accented symbol for a user verb such as Open, Run, Inspect, Refresh, Reveal, Move, or Close. It owns no format, structure, type, encoding, codec, or evidence color; destructive or warning-bearing actions may additionally use status presentation.
_Avoid_: Target Icon, Structure Glyph, command status

**Parametric Glyph Variant**:
A typed visual variation of one semantic mark for direction, expansion, selection, availability, or transition state without changing the mark's identity or color owner. Motion is supplementary, respects reduced-motion preferences, and is never the only expression of state.
_Avoid_: separate semantic icon, animation-only state, decorative motion

**Semantic Mark Render Profile**:
One optically authored rendition of a Semantic Mark for a bounded size and consumer, such as compact Workbench, presentation, macOS Document, or App Icon. Profiles share semantic identity and color ownership but are not required to share one scalable drawing.
_Avoid_: automatic SVG scaling, separate semantic icon, responsive CSS size
