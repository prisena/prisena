# Prisena Data Engineering Workbench

Prisena is a desktop data engineering application for examining data-storage structure and query evidence. Parquet is the only product format; CSV, read-only ORC and Avro OCF are development formats. Each is presented through the one generic plugin path, as an Inspection Document ([ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md), [ADR-0184](docs/decisions/0184-reintroduce-orc-and-avro-through-generic-plugins.md)). This glossary names concepts across the current product, including its multi-Window, multi-Session Workspace.

> **Scope note:** The default and only product is Parquet inspection, read-only
> SQL, and Parquet test-data generation
> ([ADR-0155](docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)).
> See the [Product Map](docs/PRODUCT_MAP.md) for current scope and
> [Building Prisena](docs/BUILD.md) for build composition.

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
The process-local discovery hint that refines one Workspace Entry from `checking` to a format candidate such as Parquet, a `notTarget` outcome, or a typed `unavailable` outcome. Recognition rules are compiled from each selected plugin's declaration rather than a hand-written per-format switch. It never proves that Open will succeed, never becomes Session evidence, and is discarded with its Root generation or directory listing epoch.
_Avoid_: Open Attempt, Structure Availability, Live Read Availability, file validation

**Activation Observation**:
The Root-bound, non-authoritative current-Revision observation used only by ordinary `focusOrOpen`: a temporary local descriptor/witness or the remote protocol's bounded native observation under the Root's exact discovery Access Lease. An exact match may focus an existing Inspection Session; otherwise the observation is discarded before a new authoritative Open acquires its own source binding.
_Avoid_: Entry Recognition, Open Attempt, Inspection Session source binding

**Remote Layout Hint**:
A positive observation that a remote directory's own listing contains the markers of one or more admitted format layouts. It carries the native callability of those formats, without identifying an Inspection Target, asserting a table Revision or authorizing Open. Its absence makes no negative statement about the directory.
_Avoid_: Entry Recognition, table detection, remote table, Open candidate

**Connection**:
A named, reusable access context for one remote service. It binds that service's location and security policy to a Credential Binding, but owns no mounted discovery scope, Inspection Target, Inspection Session, Target Revision, or evidence.
_Avoid_: Workspace Root, dataset, source, credential, Inspection Session

**Connection Revision**:
The immutable identity of the exact access-affecting Connection configuration used for one access decision. Changing endpoint, security policy, or Credential Binding creates a new Revision; renaming does not, and an existing Inspection Session never silently adopts it.
_Avoid_: Target Revision, mutable connection settings, credential version

**Transport Security Policy**:
The explicit S3 access-affecting choice on one Connection Revision between HTTPS with system trust and cleartext HTTP. Cleartext HTTP is a supported policy for any endpoint rather than a test-only exception, but remains visibly marked; it neither permits invalid-certificate bypass nor authorizes scheme-downgrade or cross-origin signed redirects.
_Avoid_: test mode, certificate exception, remembered warning acknowledgment

**Bucket Discovery**:
An explicit, optional Connection capability that asks an S3-compatible service for bounded pages of bucket candidates. Its results, service continuation state, and capability status are process-local and bound to one Connection Revision; lacking permission or protocol support never prevents a manually specified bucket and prefix from becoming a Mounted Root Specification.
_Avoid_: Connection validation, persisted bucket inventory, mandatory mount prerequisite

**Object-store Workspace Root**:
A Workspace Root mounted at one bucket and optional prefix through a Connection. It is a discovery scope rather than the Connection itself or a directory-backed dataset.
_Avoid_: Connection, bucket dataset, Inspection Target

**Mounted Root Specification**:
The durable, non-secret, protocol-qualified discovery scope from which one remote Workspace Root can be recreated in a later process: bucket/prefix/region for an object store, or an absolute namespace path for HDFS. Restoration performs no remote access, mints fresh process-local references, and leaves the Root unchecked until an explicit operation needs access. It is not the process-local Root or one of that Root's opaque references.
_Avoid_: Workspace Root, Root ID, recent source, dataset

**Mount ID**:
The durable opaque identity of one Mounted Root Specification across application launches. Editing its protocol-qualified discovery scope preserves the Mount ID but replaces every process-local Root ID, generation, Entry, Cursor, and discovery cache derived from the old specification.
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
The declared boundary at which a committed setting applies: `immediate`, `nextRun`, `nextOpen`, ADR-0142’s `nextJob`, `nextAdmission` and `nextCall`, or ADR-0176’s `nextLaunch`. Job policies freeze at native request acceptance, shared admission changes drain down without rewriting existing work, and calls keep their starting deadlines; the high-refresh choice freezes at application startup for every Window in that process.
_Avoid_: hot reload, eventual consistency, debounce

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

**Keytab Credential**:
The Credential Vault-owned copy of long-term Kerberos keys bound to one explicitly selected principal. Its import location is not an ongoing Credential Source.
_Avoid_: TGT, Kerberos Service Credential, HDFS Delegation Token, live keytab path

**Kerberos Service Credential**:
A ticket and matching secret session key authorizing one client identity to authenticate to one service within issuer-controlled validity. It is distinct from a TGT, a Keytab Credential and an HDFS bearer token; a local Job association does not cryptographically restrict it to that Job or path.
_Avoid_: HDFS Delegation Token, HDFS Block Token, TGT, Keytab Credential

**HDFS Delegation Token**:
An HDFS-service-issued bearer credential with server-controlled identity/service scope and validity. It is distinct from a Kerberos Service Credential and does not establish a Target Revision or Delegated Source Authority.
_Avoid_: Kerberos Service Credential, Keytab Credential, TGT, file permission, Delegated Source Authority

**HDFS Block Token**:
A bearer authorization for the server-declared block, access modes and validity checked by an HDFS block operation. Possession does not itself establish a binding to the authenticated GSS peer or local Job/source authority.
_Avoid_: Kerberos Service Credential, HDFS Delegation Token, Target Revision, Delegated Source Authority

**Access Lease**:
A non-serializable, host-local capability binding one native access scope to an exact Connection Revision, resolved location, Credential Binding, Credential Generation and revocation state. It serves host access and credential ownership, and does not cross into a Worker or substitute for Delegated Source Authority.
_Avoid_: Connection Revision, persisted authorization grant, shared credential cache, Inspection Session

**Remote Read Budget Policy**:
The versioned finite resource envelope frozen by one remote operation, covering its requests, attempts, admitted source bytes, received HTTP body bytes, concurrency, deadline, listing, and cache participation. It limits work without granting source authority, changing a Target Revision, or claiming to bound total process memory.
_Avoid_: Connection security policy, Target Revision, process RSS guarantee, telemetry configuration

**Remote Read Summary**:
The bounded evidence derived from one remote operation's exact request ledger: completed request and retry counts, admitted source and received HTTP body bytes, cache use, list progress, limiting outcome, and policy version. It is neither process-wide telemetry nor a request log and contains no URL, header, continuation token, credential, or raw provider error.
_Avoid_: access log, performance trace, monitoring dashboard, credential diagnostic

**Storage Access Layer**:
The Host module through which every remote protocol lists a directory, stats an entry and reads a byte range, with one Storage Session per Connection Revision. It grants no read by itself: browsing a Workspace Root and an Inspection Session's source authority stay separate.
_Avoid_: virtual filesystem, universal file interface, Reader, host proxy

**Storage Session**:
The Host-local, in-memory state of one Connection Revision and Credential Binding inside the Storage Access Layer: its connections, negotiated protection and credentials. It starts on first use, closes when idle, and is cleared by Vault Lock, revocation or a new Connection Revision. Nothing in it is persisted or exposed to a Worker or the WebView. Its operations and reading Jobs share one Credential Generation, which replaces per-Job resolution once ADR-0298 is implemented.
_Avoid_: Inspection Session, Access Lease, persisted credential cache, connection pool across Connections

**Range Channel**:
The private per-Job channel on which a Format Worker requests byte ranges of the one remote source its Inspection Session bound, and the Storage Access Layer returns them. It carries no path, credential or endpoint, and closing it cancels the Job's reads.
_Avoid_: Reader range lane, Delegated Source Authority, object-store client, remote proxy

**Minimum Protection Requirement**:
The access-affecting choice on one HDFS Connection Revision of the weakest negotiated protection an operation may proceed with: follow the cluster, at least integrity, or privacy required. It never strengthens what a cluster offers and never permits a retry at weaker protection than the server offered.
_Avoid_: cipher policy, Transport Security Policy, encryption setting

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
The Worker-owned Generate Job execution for one accepted Generation Request, including writers, staging, validation, publication and cleanup. It publishes the complete set together or reaches a drained terminal outcome and owns no Inspection Session or Execution Run.
_Avoid_: Open Attempt, Query Run, saved job history, dataset Revision

**Delegated Output Authority**:
The host's job-bound permission for a Format Worker to create one named child under an explicitly authorized local parent, write only its new staging tree and publish it with no replacement. It is cooperative path scope, carries no opened-Session write or remote credential authority, and cannot retract path knowledge already sent.
_Avoid_: arbitrary directory path, Output Port, Access Lease, table write permission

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
The stable Pane-local work item for one revision-bound Inspection Session. It owns one mutable File-or-Query Route over the Session's Inspection Document pages, its bounded rows windows and one replaceable, page-local Preview; navigating within the document changes this Route in place and never creates another Tab.
_Avoid_: structure Page Tab, route Tab, Inspection Session

**Preview**:
The single replaceable, bounded current-data window owned by one File Tab for the page it was read from: the rows of that page's preview block or of a rows link on it, shown in the Preview Tool. The Tool reads the page's preview block while the reader sees it, on its own for a local source and on its Read for a remote one (ADR-0179); a rows link, the subject bar's Preview data and paging read on the reader's action. Per-row annotations the plugin states (such as Row Group or Page row) are metadata beside the rows. It is distinct from Results and has no Run identity or result history.
_Avoid_: Run result, Preview Tab, Results fallback, Query current data

**Page Preview**:
The Page-scoped form of Preview: a bounded decoded logical-row window shown only when native evidence proves that one physical Data Page has a trustworthy row range. Its row offset is Page-relative; it is not a payload byte offset, physical value position, or Page Detail.
_Avoid_: Page dump, encoded values, Page Detail, file offset

**Page Detail**:
A fixed-budget structural evidence snapshot bound to one exact revision-scoped physical Parquet Page, read as the Page page's Detail Read (ADR-0160) and presented on that page. It describes the Page header, the first Byte Window of each of the Page's Byte Views, encoded stream layout, and bounded Page-local level/value positions, the latter in the Physical entries Tool; it is neither Preview nor logical rows.
_Avoid_: Preview, raw file access, complete Page export, logical rows

**Introspect**:
The bounded live read of one exact format-native physical subject's Detail: in Parquet, `parquet.page-introspect`, a physical Page's Detail Read. Since ADR-0160 it is no reader action: the Page's page runs it when shown (on its own for a local source, on the page's Read for a remote one). It is not a Preview mode.
_Avoid_: Detail Tab, Introspect button, Preview mode

**Physical entries**:
The contextual Tool presenting the current page's `physical` blocks: bounded format-native physical entries a read committed, such as the decoded positions a Parquet Page's Detail Read returns. It has a lifecycle separate from Preview and introduces no shared entry evidence model beyond the document's blocks.
_Avoid_: Preview mode, universal physical entry, logical rows

**Stored payload**:
The bytes of one exact physical subject as the source stores them after its header, such as a Parquet Page's possibly codec-compressed payload. On a Page's Bytes page it is a range of the On disk Byte View, one opaque range under its codec when a codec compressed it; its codec-decoded sections are only the Decompressed view's.
_Avoid_: decoded payload, codec-decoded section, raw file access

**Byte View**:
One way a `bytes` block presents a subject's bytes whole (ADR-0178), such as a Parquet Page's bytes On disk (from its header's first byte, each byte at its Page offset and file offset) or Decompressed (its codec-decoded payload, at payload offsets of its own). A view names its own offsets and never mixes another's; its named ranges state what the producer decoded each to as a whole; one the producer cannot read states why.
_Avoid_: hex editor, byte range, file range, sample

**Bytes page**:
A document page's `bytes` block browsed whole (ADR-0178): the page's route with one level more (`… › Page #1 · Data Page V2 › Bytes`), an instrument that fills its pane as the Query editor does, drawing each Byte View in hexadecimal or binary with ASCII and its parts. The reader selects bytes on it by pressing them — one byte, or with Shift or ⌘ every byte from where the selection began — by sweeping the pointer across them with the button held, or by keys; moving the pointer with no button held selects nothing — and the Selected bytes Tool View reads the selection. It is the page's, not a second address of it: Properties, Physical entries, Preview, the Outline row and the page's detail read follow the page. The page itself shows only a preview of the first bytes.
_Avoid_: hex editor, Stored payload page, Detail page, byte dump

**Byte Field**:
One field of a structure a producer's decoder read from a Byte View, at exactly the bytes it consumed, such as a Parquet Page header's `num_values` (ADR-0178): its name, how deep it nests and, when it holds one, the value read. A decoded value or level has no Byte Field; no decoder states which bytes one took.
_Avoid_: value span, byte boundary guess, structure overlay

**Byte Window**:
One window of a Byte View's fixed 16 KiB grid, the unit its live read returns. The WebView names a window by the view's Worker-minted request and the window's ordinal, never by a file offset or byte range; a byte not yet read is drawn as not read, never as a value.
_Avoid_: byte range, cursor, file offset, chunk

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
The stable Pane-local work item for one accepted Execution Run, from acceptance through its outcome, with its original binding and already-delivered evidence preserved through Worker loss. It owns a mutable Run Route through that immutable evidence; a later query or reopened File Session never rewrites the Run. Closing it releases its evidence and leaves a Run Record; a pinned Run Tab is skipped by batch closes.
_Avoid_: Latest Run pointer, Query editor Tab, route Tab

**Run Record**:
The Runs-menu entry a Session keeps for one of its Execution Runs: number, SQL, state, duration and whether metrics were collected, with no evidence. Every Run whose Tab is open has one, and at most the 100 most recently closed ones are kept; records end with the Session and cannot reopen a Run Tab.
_Avoid_: Run history, Latest Run, persisted Run

**Inspection Session**:
One Worker-owned inspection state bound to an independently opened Target Revision, with its native identity scoped to that Worker's epoch. It owns retained structure and source/provider execution state while the host owns its presentation record; epoch loss ends the native Session without restoring it automatically.
_Avoid_: Inspection Document, Execution Run, shared source session

**Host Session Handle**:
A Window-owned opaque host reference resolving to one Worker, Worker Epoch and Worker-minted Session identity. It permits only the operations authorized through that owner's native mapping and is not another native Session identity.
_Avoid_: Display path, unqualified Worker Session ID, transferable Session, native Session owner

**Session Presentation Record**:
The host-owned association of Session identity and authorized source intent with bounded display evidence, SQL draft, metrics choice, Current Run, bounded Run Records, successor link and File/Run Tab references. It can preserve drafts and delivered Run evidence after native Session loss without making the old handle callable.
_Avoid_: Worker arena, provider, restored Inspection Session, complete structure cache

**Purpose-bound Read Operation**:
One Worker-local use of Delegated Source Authority for a Session, Target Revision and reading job, with its fixed purpose, policy, credentials and live cancellation/revocation state. Its readers cannot reuse that job's authority for later jobs or turn retained evidence into a new source grant.
_Avoid_: reader session, source factory, query handle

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
The terminal open-time disposition of one structural subject or optional evidence item. `available` means its evidence was captured; `unavailable` means supported capture was attempted but failed; `notImplemented` marks a deliberate product cut; `rejected` marks a containment or authorization failure; and `notRetained` records optional evidence deliberately omitted with a reason. A successful Inspection Session contains no unloaded or retry-pending structural subject; a failure that prevents a coherent or admitted snapshot rejects the Session instead.
_Avoid_: Loading state, Live Source Read availability, retry queue

**Evidence Trust**:
The independent qualification of whether available native evidence may support one named derived use: trusted, untrusted with a reason, or not applicable. It never changes Structure Availability; for example, a legacy Bloom may be available yet untrusted for pruning.
_Avoid_: Structure Availability, supported boolean, evidence presence

**Live Source Read**:
A post-open operation that must access an Inspection Target's current source bytes rather than only project retained evidence. Preview, acquiring format-native Detail and its Byte Windows, Execution Runs, and opening a nested file as a separate Inspection Target are Live Source Reads; rendering already committed evidence, structure navigation, and metadata paging are not. A Live Source Read may become unavailable when the bound source bytes change or disappear without invalidating the retained structure snapshot.
_Avoid_: metadata paging, structure navigation, byte snapshot

**Live Read Availability**:
The monotonic, scope-specific eligibility of an Inspection Session, File Reference, or table Query for new Live Source Reads. Confirmed source drift can make it unavailable without changing Structure Availability or erasing already committed evidence; a transient operation failure alone does not.
_Avoid_: Structure Availability, loading state, retry status

**Query Context**:
An accepted-next query-analysis scope that would own a SQL draft, explicit Table Bindings, and at most one Current Run across several Target Revisions. The single-file Query remains Session-scoped and opens one immutable Run Tab for every accepted Run.
_Avoid_: File query, global query, Execution Run

**Table Binding**:
The association in a Session's Query or a future Query Context from a SQL-visible relation identity to one exact Inspection Target and Target Revision under the access context required to query it. Several native schema/table relations may belong to the same Session and Target Revision.
_Avoid_: Active file, selected tab, inferred catalog entry

**Session Query Catalog**:
The complete set of SQL-visible relations one Session can bind from its Target Revision, with column-path hints and an optional explicit default relation. It combines no Target Revisions and creates no Query Context.
_Avoid_: Workspace catalog, discovered database list, Query Context

**Inspection Target**:
A typed, resolved subject of inspection, rooted at either one file or one table reference whose native authority resolves its state. An Inspection Session, rather than the Target itself, binds one observed Target Revision.
_Avoid_: File, source

**File Format Target**:
An Inspection Target rooted at one file and interpreted through that file format's native structure and evidence semantics. Parquet is the current File Format Target kind; sharing Workspace capabilities never makes a future format's physical structure interchangeable with it.
_Avoid_: Generic file, universal file structure

**Format Capability Parity**:
The requirement that distinct Inspection Target kinds support the same Workspace lifecycle and evidence interactions wherever each has an honest format-native counterpart. It preserves native structure and reports a missing counterpart explicitly rather than renaming one format's object as another's.
_Avoid_: Structural isomorphism, universal structure hierarchy, feature checkbox parity

**Format Plugin**:
A complete provider of a format's interpretation, published as an Inspection Document, with Open as its required capability and Metadata Preview, Data Preview, Query and Generate as optional capabilities. Its optional frontend module adds only Custom Block Renderers and SQL defaults. Distinct Format Plugins may interpret the same Format Identity without sharing their private evidence or Session identities.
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

**Plugin Scaffold**:
The minimal runnable Format Plugin and development selection produced from a format identifier.
_Avoid_: starter template alone, runtime plugin loader

**Extension Probe**:
The build gate that adds a scaffolded Format Plugin in isolation and verifies that it works without handwritten changes to shared files.
_Avoid_: format recognition probe, test-only plugin declaration

**Worker Job**:
One epoch-scoped operation accepted by a Format Worker for a Window owner and, where applicable, an Inspection Session, with a frozen Job Policy Snapshot and an execution lifetime independent of its RPCs. Open, Query, Generate, Preview and Introspect use queued, credential-wait, running, canceling and immutable terminal states; retained zero-I/O projections are separate.
_Avoid_: RPC lifetime, host request, Execution Run, synchronous structure page

**Job Event**:
One ordered message the native host pushes on a dispatched Worker Job's own Channel: `submitted` once the Job is known, `progress` whenever its nonterminal reading changes, then exactly one of `completed`, `failed` or `canceled`. The host watches the Job itself and answers its credential requests; the WebView never reads a Job's state.
_Avoid_: poll result, Job snapshot, progress history, Availability Stream

**Job Policy Snapshot**:
The immutable non-secret settings and policy selected when the native host accepts a request, retained through its eventual Worker Job and result lifetime. It is separate from fresh credentials resolved at execution readiness and from the current shared admission policy that controls available capacity.
_Avoid_: Credential Generation, mutable settings lookup, whole application settings dump, host resource ledger

**Query Resource Cohort**:
A group of accepted Queries sharing one effective per-plugin Worker resource policy, distinct from later target policies and retained completed results.
_Avoid_: process RSS budget, shared executor, settings revision, result pool

**Worker Memory Ceiling**:
A process-scoped memory policy for a development Format Worker. Its hard stop ends the Worker Epoch and all Sessions it owns.
_Avoid_: per-Job budget, result pool, single native allocation limit

**Query Execution Units**:
The per-plugin Worker scheduling measure assigned to a Query from its frozen executor setting. It expresses scheduling occupancy rather than CPU time or total process threads.
_Avoid_: CPU quota, process thread limit, DataFusion partitions

**Operation Diagnostic**:
Optional, bounded public evidence explaining a Worker operation's failure alongside its stable code and subject. Its classified stage and explicit truncation or omission distinguish available explanation from the failure outcome; it grants no source authority and does not expose an arbitrary underlying error chain.
_Avoid_: raw engine exception, transport failure, performance log, SQL editor range

**Failure Origin**:
The source location where a first-party producer constructed or mapped a failure. It identifies a diagnostic observation point in the code.
_Avoid_: root cause, source data offset, stack trace

**Developer Detail**:
Optional bounded failure text selected by a producer for local development, with its own truncation or omission information.
_Avoid_: Operation Diagnostic, complete error chain, public failure message

**Unclassified Detail**:
Labelled Developer Detail derived from an underlying error or panic message under positively known local development authority.
_Avoid_: public diagnostic, classified cause, raw panic payload

**Development Note**:
A bounded first-party Worker Log observation for a known local development scope, with best-effort delivery.
_Avoid_: stderr, telemetry, Job Event, performance record

**Worker Log**:
The Host's bounded local record of a Format Worker's lifecycle observations and associated failure reports, separated by launch attempt or Worker Epoch.
_Avoid_: performance capture, telemetry, Job state, shared error history

**Job Result**:
The bounded immutable terminal payload of one Worker Job, whose available, claimed, discarded or expired delivery state is separate from execution outcome. A Query result retains only its declared window despite complete execution; an unclaimed Open result owns cleanup of its already-published orphan Session.
_Avoid_: complete query dataset, Structure arena, progress history, latest mutable Run

**Result Receipt**:
The acknowledgement that the Workbench has accepted a decoded, bounded Job Result and the Host has accepted cleanup responsibility for any delivered Session handle. It follows the repeatable pre-settlement fetch as one Framed Response and transfers payload ownership to the Workbench. A bounded reconciliation window returns the original receipt for duplicate settlement; it never authorizes Worker Session creation, repeats publication or restores an expired handle.
_Avoid_: candidate commit, Session Publication Point, destructive fetch, durable Run persistence

**Framed Response**:
One raw Host reply, `[u32 big-endian envelope length][UTF-8 JSON envelope][payload bytes]`, that carries a Job Result or a retained projection to the WebView as one `ArrayBuffer`. The envelope states the payload's kind (`json` or `binary`) and exact length; the payload is the Worker's own bytes, never re-encoded, base64 or JSON text inside JSON.
_Avoid_: result envelope with embedded JSON, two-call fetch, tabular frame (the Worker's `binary` payload inside it)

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

**Build Identity**:
The single deterministic identity computed from the plugin contract crate's own sources at compile time, exchanged with the protocol version, plugin identity and operation catalog in the Worker's `--describe` output and its startup Hello. It replaces the retired three-identity system (public declaration fingerprint, per-plugin wire-profile digest, build receipt); a mismatch fences the Worker rather than admitting mixed code.
_Avoid_: Repository commit, application version, package receipt, compatible version range

**Format Operation Catalog**:
The immutable, artifact-bound declaration of one Format Worker's qualified operations, public capabilities, accepted targets, binding requirements, private schemas and supported policy/lifecycle semantics. Query declarations distinguish engine and Inspection ownership; applied settings and resource use remain separate reports.
_Avoid_: Format Capability catalog, frontend route registry, universal format DTO, renderer command list

**Format Recognition Catalog**:
The host-compiled extension and start/end magic rules from each selected plugin's `plugin.json` declaration. Recognition remains available independently of the declaring Worker's liveness and never by itself grants permission to open a candidate.
_Avoid_: worker probe fan-out, source Open, file-extension switch, renderer recognizer

**Format Capability**:
A format-namespaced product function with its own contract, prerequisites and associated View Modules, which may span several native pages. Its identity describes the capability, while separately qualified implementations identify which Worker supplies it.
_Avoid_: Universal feature flag, Structure Availability, shared page template

**Application Build Configuration**:
The explicit input selecting which Format Plugin Contributions and capability implementations belong to an application. It is distinct from Default Plugin Selection among those contributions, and a private reader or engine dependency adds no public capability.
_Avoid_: Cargo feature list, runtime plugin directory, selected Worker cohort, mutable user Settings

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

**Family Admission Gate**:
The fixed clean, worst-legal, malformed, scale, accounting, timing, and local/contained-remote matrix that atomically activates one physical artifact family's selected capability cells under a predetermined policy. Failure leaves the family `notImplemented`; optimizing and rerunning the unchanged gate requires no new product decision.
_Avoid_: feature flag, smoke test, benchmark target, partial support

**Physical Artifact Detail**:
One explicit, replaceable, bounded Live Source Read of typed physical evidence for a retained artifact or structural child. It neither lazily completes the Open-time Structure Snapshot nor becomes Preview, table Query, or arbitrary raw-byte access.
_Avoid_: Structure navigation, Preview, Page Detail, byte viewer

**Retained Value Reference**:
One opaque, process-local, Session- and Revision-scoped reference to a complete text or binary value already owned by an Open-time Structure Snapshot. It permits bounded projection of that value without a Live Source Read and is neither a File Reference nor a source-file offset or byte range.
_Avoid_: File Reference, source offset, lazy source value, payload cache key

**Target Revision**:
The scheme-qualified identity of the exact target state that was observed, with its scope and guarantees kept explicit. A remote Target Revision includes its Connection Revision and the protocol-qualified source witnesses needed to distinguish the state admitted into that Session; their guarantees remain explicit.
_Avoid_: Content digest, source version

**Revision Witness**:
A format-native observation used to test whether source required by evidence still belongs to one Target Revision. It supports validated attribution but is neither a content digest, byte snapshot, lock, nor promise that every mutation is detectable.
_Avoid_: content identity, immutable bytes, filesystem snapshot

**Object Revision**:
The exact native read identity of one remote object within a Connection Revision, bucket, and normalized key: a non-null provider Version ID when available, otherwise an explicitly weaker ETag-conditioned observation with size and last-modified evidence. It is neither a content digest nor the Target Revision that may compose several objects.
_Avoid_: checksum, content hash, Target Revision, latest object

**HDFS File Observation**:
A bounded observation of one HDFS file's namespace identity, closure state, visible extent and complete ordered block descriptors at an observation point. It grants no read lease, snapshot, conditional-read guarantee or new source authority.
_Avoid_: immutable file, content digest, HDFS writer lease

**HDFS Revision Witness**:
The retained content-relevant identity from an HDFS File Observation against which later source observations are compared. Replica locations and bearer tokens are separate access material; a match is not proof that every intermediate change was detected.
_Avoid_: Object Revision, ETag, cryptographic content version, immutable bytes

**File-or-Query Route**:
One File Tab's current presentation path through either its Session's format-native File structure or its SQL Query editor. The Route changes inside the File Tab and is not evidence identity or browser history.
_Avoid_: structure Tab, Global destination, Node Reference, visit history

**Run Route**:
One Run Tab's current presentation path through its Run page's views for that Tab's exact Execution Run snapshot: Results (Rows or Batches), Plan (one retained plan phase) or Profile (Operators or Observations). The view a reader chooses carries to the next Run Tab.
_Avoid_: Latest Run pointer, File Route, Run history

**Navigation History**:
The Workspace-owned chronology of visits to existing Tabs and their presentation pages. It spans the main window and its Editor Windows, preserves exact Session and Run identity, and grants no new source or execution authority.
_Avoid_: Tab order, Tab MRU, Structural Breadcrumb, SQL undo history, operation replay

**Structural Breadcrumb**:
The rendering of the active File Tab's page trail, as the Inspection Document states it, or of the active Run Tab's Run Route ancestors; an entry naming a page the Session knows is a way back to it. It expresses the current hierarchy, not the order in which destinations were visited.
_Avoid_: Browser history, canonical native ancestry

**Tab Outline**:
The single shared Tool View projection of the active Pane's active Tab hierarchy, expressed as a complete but bounded and lazily expanded address tree that is collapsed by default. Changing the active Route changes its current-location indication, not the disclosed revision-bound structure. For a Run Tab it lists the Run page's views and their second views, never Operator Instances. It owns no Tab, Route, Revision, Run, Plan evidence, selected-node identity, or native lifetime.
_Avoid_: Session Outline, Explorer Outline, Open Tabs, lifecycle surface

**Inspection Document**:
The format-neutral presentation a Format Plugin publishes for one Inspection Session: an outline and pages of typed blocks (key-values, as facts or a metric strip, tables, trees, code, badges, warnings, rows windows and custom blocks), links, Deferred Pages and lazily listed outline nodes, each bounded and validated before it leaves the Worker. Its pages, blocks, rows, tree and outline nodes and links may name the Workbench icon they are drawn with, and a text value or link the Semantic Mark ID the plugin classified it into. The Workbench draws every plugin's document with one renderer and keeps one typed Document state; no shared Workbench code names a plugin's page or evidence type.
_Avoid_: Inspection Session, universal structure DTO, private File page

**Deferred Page**:
A page an Inspection Document does not list, named by a descriptor (id, title, breadcrumbs and the operation that projects it) carried by a link or an outline node. Opening it records the descriptor for the Session and projects it: without a source read when its operation is a retained projection, and only on the reader's explicit action (the link itself, or the page's Read) when it is a live read.
_Avoid_: route cache, prefetched page

**Detail Read**:
The one operation a projected page may name to complete itself with what only the source holds (ADR-0160): a live read returning the same page whole, which names no detail read of its own. The Workbench runs it once a File Tab shows the page, on its own for a local source and on the page's Read for a remote one; the projection stays drawn while it runs and if it fails, and the page it returns replaces the projection.
_Avoid_: prefetch, second page, Introspect route

**Custom Block Renderer**:
A plugin frontend module's renderer for one of its own `custom` block kinds (`<formatId>.<name>`), for a view the other blocks cannot express. It receives the block's bounded payload and the Session's scoped projection, rows and link reads, keeps its own UI state, and adds no Workbench state or action; the Parquet Quick Look is the current one.
_Avoid_: private File page, format-specific Workbench component

**Quick Look Account**:
One bounded zero-I/O projection of a Session's retained structure as two axes and their crossed cells, for one subject. It states its own coverage, carries the File Layout only on a target's own page, and names a node by typed identity rather than by route; it owns no Tab, Route, source authority, or evidence the Session did not already retain.
_Avoid_: chart data, aggregate table, structure DTO

**File Layout**:
A target file's bytes in order as its retained footer declares them: the leading magic, each Row Group's pages then its bloom filters, the column and offset indexes, the footer and its 8-byte tail. Bytes no declaration covers are said as undeclared rather than given to a neighbour, and a structure declared without a length is a point at its offset whose length is not declared, never measured. Only a target's Quick Look Account carries it, and the card draws it above the Picture: to scale, then as the references a reader follows from the tail. Its colours name a region's kind; it measures bytes rather than load, so no even share applies to it.
_Avoid_: ribbon, lineage, byte map, hex map

**Picture**:
An account card whose body is a reading drawn rather than listed: a matrix of two crossed axes (the Structure overview), or one reading across a subject's parts as bars on one scale (a `bars` or `series` block, ADR-0177); depth 1 in the Account Grid, one per page, first, under the page's figures and over its details. It is an account like any other, declaring its coverage (a chip only where the coverage falls short), and it is not a second navigator: the Tab Outline remains the address owner. It draws no provenance chip: the picture is the account's own derivation (ADR-0157).
_Avoid_: chart, visualization, dashboard

**Detail**:
Which of a Picture's two states a Tab shows for one subject: `folded`, the whole layer in an elided form (an axis past 24 rows or 48 columns drawn as that many ranges, nothing capped beneath), or `all`, every member on both axes with nothing elided, asked for once by the strip under the folded picture and kept for the Tab's life. There is no third state; a click on a folded head or cell loads the whole layer and lands on the first member it stood for. Both states weigh the same: margins and totals count every member, so the detail never changes what the card's coverage declares.
_Avoid_: row cap, pagination, window, zoom level, opened range

**Even share**:
What one member crossing of a Picture's two axes would carry if the layer's declared load on the chosen metric were spread evenly over the crossings that declare it. It is the only thing colour means: a node is drawn by `log₂` of its load against its own expected load — the even share times the crossings it stands for, so a folded range that stands for fourteen members is expected to carry fourteen shares — clamped to the range the reader picks, with even at the yellow stop. It is a reading of one account and never a comparison between two, and it is not a maximum: an evenly spread layer is yellow everywhere rather than red.
_Avoid_: average cell, baseline, normalisation, heaviest cell, expected value

**Tool Dock Layout**:
The presentation-only arrangement of Prisena's fixed Tool Views among Primary Sidebar, Secondary Sidebar, and Bottom Panel. It is orthogonal to the Editor Split Tree and owns no Tab, Pane, Session, Route, Run, evidence, or native lifetime. A Workspace window's requested layout is remembered in the Workbench State Document; the layout module decides whether a remembered one is usable.
_Avoid_: Dock Tree, Editor Split Tree, Workspace state, Workspace restoration

**Workbench State Document**:
The native, Host-owned record of what the reader left the Workbench looking like (ADR-0173): the Tool Dock Layout a Workspace window last requested, with each stacked View's height as its share of its Side Bar (ADR-0174), and the remembered Presentation Choices. It is schema 4 since the Run Result Tool View left the fixed set (ADR-0182); an older document is read without that Tool, and a schema 1 or 2 one also gains the Selected bytes Tool beside Physical entries (ADR-0178). It is state, not configuration — last writer wins, outside the Application Settings Document's revision, concurrency and export — and it holds no path, Root, Session, Tab, Run, evidence or secret.
_Avoid_: settings, Workspace restoration, session store, localStorage

**Presentation Choice**:
One remembered setting of a view control, such as how the Quick Look is coloured or whether a rail shows, keyed `<owner>.<name>` and stored as a short token its owner checks against its own closed set; a token the owner does not offer reads as its default. A plugin's renderer receives only its block kind's choices.
_Avoid_: setting, preference, Effect Timing, evidence

**Panel Alignment**:
The Bottom Panel's normal horizontal span relative to the Primary Sidebar, Editor Part, and Secondary Sidebar: Left spans Primary plus Editor, Center spans Editor only, Right spans Editor plus Secondary, and Justify spans all three. Maximize temporarily ignores that footprint and occludes the other Workbench content surfaces without changing their requested state; Restore returns to the normal Alignment.
_Avoid_: Panel Position, Editor Split, Tool View placement, persisted layout

**Tool View**:
One of the fixed Workspace Explorer, active-Tab Outline, Properties, Preview, Physical entries, or Selected bytes projections that the Tool Dock Layout may place, reveal, or hide without changing the projected object's identity or ownership.
_Avoid_: Editor Tab, extension View, runtime plugin, lifecycle surface

**Properties Tool View**:
The read-only Tool View of the properties of what the active Tab's page shows, formerly the File Tool View (ADR-0158). On a File Tab it states the routed page's subject (its kind and name; where it sits is the Structural Breadcrumb's, ADR-0175) and the facts that page places in the Tool — on the landing page the file's, for Parquet its Source (path and Revision among them), Format, Storage, Encoding and indexes, Open account and any Open Attempt caveats; on a Row Group, Column Chunk, Page or schema field page that subject's own. Where a page states none of its own (Schema, Row Groups, Revision, Query) it states the file's, under the file's name. On a Run Tab its subject is the Run (ADR-0182): the Run's facts its page does not state, such as the file it read, the bounds that limited its Results, its Table Bindings, resource reservation and engine settings, the same on every view and never following a selection. It creates no evidence, log, event chronology, or native observation of its own.
_Avoid_: File Tool, Details, Evidence Tool, Inspector, event log, telemetry, evidence owner

**Preview Tool View**:
The File-Tab-only read-only projection of that Tab's single logical-row Preview slot, including its honest empty or unavailable state. It owns no format-native Detail, Physical entries, query, Execution Run, Results evidence, or Editor Route and never shows a Run's Results.
_Avoid_: combined Results Tool, Run result, Preview owner

**Physical entries Tool View**:
The File-Tab-only Tool identity that projects the native variant of bounded entries from the matching Detail a page's Detail Read returned: decoded positions for a Parquet Page. It is contextual to that exact physical subject and separate from Preview, and draws no context rail: its page is its name and the Structural Breadcrumb's last entry (ADR-0175). Preview keeps the remembered presentation preferences for the metadata rail's visibility and width and for whether its table includes structural/provenance metadata columns. Hiding table metadata columns does not hide, resize, or remove the rail; hiding the rail leaves a restore action in the Tool's current region.
_Avoid_: Preview mode, Detail owner, universal entry model, logical rows

**Selected bytes Tool View**:
The File-Tab-only read-only statement of the bytes selected on the active page's Bytes page (ADR-0178), one byte or a span, in the Properties grammar: where they are and how many, one byte's value in each base or a span's hexadecimal and UTF-8 text, the little-endian numbers exactly their length holds (the reader's readings, never structure; one byte is never an int64) and what a decoder says they are — the header field that holds them with the header's every field, or their parts' facts. It is offered only on a Bytes page whose page holds its bytes, reads nothing and holds no bytes: the page publishes its selection, and a header field chosen here is selected whole by the page.
_Avoid_: Inspector, hex inspector, byte editor, Properties

**Structural Quick Navigation**:
The Pane-local, on-demand projection of format-valid fixed roots and the current evidence-backed trace for that Pane's active Tab. It re-resolves a typed Route before dispatch and accepts no arbitrary path, ordinal, offset, manifest name, or File Reference. It owns no Tab, Route, evidence, or navigation history.
_Avoid_: Command registry, arbitrary route input, Tab Outline, browser history

**Current Run**:
The most recently accepted Execution Run of one Query Context or, for the single-file Query, of one Session, whatever its state: queued, running, succeeded, failed or canceled. A newly accepted Run replaces it, and closing its Run Tab does not; it is neither a successful-only pointer nor Run history.
_Avoid_: Latest successful Run, Latest Run, Run history, global Run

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
The immutable SQL, execution options (the Capture Profile among them), Target Bindings and selected Query Implementation frozen for an Execution Run. It preserves the accepted Job settings rather than consulting later mutable preferences.
_Avoid_: Current draft, current Table Bindings, query form state

**Results**:
The logical output evidence of one Execution Run, including its output schema, authoritative totals, and any explicitly bounded retained rows. Retained-row paging, sorting, and selection do not have structural-route identity.
_Avoid_: Preview, Run Result Tool View, complete export, row hierarchy, Arrow Batches

**Run Evidence**:
What an Execution Run delivers besides its Results: its Plan Artifacts, and when metrics were collected its Operator Instances, Metric Observations and Metric Summaries. It is delivered once the Run ends, belongs to the Workbench and is released when the Run Tab closes.
_Avoid_: Run frame header, metrics payload, plan cache

**Arrow Batches**:
The Run-scoped collection of final output batch evidence, keeping the authoritative total separate from any bounded set of captured Batch Summaries. It is read as the Results view's Batches.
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
The read-only reading beside the Plan Map of one selected Projection Node Reference, resolved against its exact Run and Plan Artifact evidence: the operator's kind, label and attributes with its output schema, then its summary-type Metric Summaries and the ways to its observations in Profile and to its line in Raw (ADR-0182). It is not a Tool and not a second Profile inspector, and owns no selection or evidence.
_Avoid_: Plan evidence owner, stable operator identity, cross-Run selection, Outline inspector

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
The collection state of one expected artifact in one Execution Run, kept distinct from whether the engine supports producing it. An Executed phase kept without runtime metrics is available; a phase whose delivery was interrupted is unavailable with its reason.
_Avoid_: Empty artifact, unsupported

**Capture Profile**:
The requested breadth and depth of evidence collection for one Execution Run, frozen in its Run Input: whether runtime metrics are collected (collect or off, an enumeration that may gain depths) and the observation budget for one Run, recorded together with its native flags and limits.
_Avoid_: Display mode, verbosity toggle

**Capture Outcome**:
What became of one Execution Run's metrics capture, kept apart from the Run's state: notCollected, complete (past the terminal barrier), incomplete (the barrier could not be proven), partial (frozen at a cancel or failure during execution) or notKept (freezing, encoding, budget or delivery failed, or a cancel while keeping), each with its reason. A capture outcome never changes the Run's state.
_Avoid_: Run status, metrics error, metrics success

**Execution Binding**:
The explicitly proven relationship between a Plan Artifact, an Execution Run, and any runtime evidence associated with it.
_Avoid_: Has actuals, metrics attached

**Run Metric**:
An engine-native estimate or measurement belonging to an Execution Run, with explicit unit, scope, aggregation semantics, and evidence source: its Metric Observations and the engine's Metric Summaries of them. An optional normalized role never replaces its native meaning.
_Avoid_: KPI, normalized metric, Prisena-computed statistic

**Metric Observation**:
One metric value the engine exposed for one Operator Instance on one partition, or for all of its partitions, with its ordered labels, engine variant, type, category, exact value and the engine's own display. Observations that repeat a name, partition and labels are each kept. A time of zero reads as not recorded; a Custom metric keeps only its native display.
_Avoid_: Metric row, aggregated metric, rounded value

**Metric Summary**:
The engine's merge of one Operator Instance's Metric Observations of one name and variant, computed by the Worker with the engine's own rule and naming that rule and its source observations. Custom metrics have none, and no other statistic is derived from observations.
_Avoid_: Prisena statistic, average, rollup

**Operator Instance**:
One operator object of an Execution Run's actually executed graph, numbered within that Run; a shared subplan is one instance under several parent edges. Metric Observations belong to it, not to Projection Nodes. It is not a stable operator identity across Runs.
_Avoid_: Projection Node Reference, plan node ID, stable operator ID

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
The rows as one Parquet data file stores them, before any table-level merge, delete-marker application, deletion-vector masking, or schema-evolution mapping, and including whatever system columns the format writes. They are evidence about that file, independent of any table structure that might reference it.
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
