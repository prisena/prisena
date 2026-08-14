# Prisena Inspection Workbench

Prisena is an environment for examining data-storage structure and query evidence. This glossary names the concepts used to discuss its evolving multi-Session Workspace.

## Language

**Workspace**:
The active environment containing typed Workspace Roots, open File and Run Tabs, and their presentation arrangement.
_Avoid_: Session, project, canvas

**Workspace Root**:
A typed discovery scope from which the Workspace Explorer may enumerate or resolve Inspection Targets. It owns no Tab, Inspection Session, Query Context, Target Revision, Run, route, or evidence, and browsing a Root does not make it one logical dataset.
_Avoid_: Inspection Session, dataset, source Revision

**Workspace Explorer**:
The Workspace-level projection of Workspace Roots and their discoverable targets. It dispatches open or focus actions but is neither the list of open Tabs nor a lifecycle or evidence owner.
_Avoid_: Open Tabs, Session registry, dataset browser

**Split Tree**:
The recursive Workspace layout whose leaves are Panes and whose branches express resizable horizontal or vertical arrangement. It creates no evidence or Comparison relationship.
_Avoid_: Comparison tree, source hierarchy

**Pane**:
A Split Tree leaf that owns one local Workbench Tab Group, focus, and layout position inside the main application window but no Inspection Session, Query Context, Revision, Route, Run, or evidence.
_Avoid_: Inspection Session, Query Context, comparison participant, detached window

**Workbench Tab Group**:
One Pane's ordered collection of File Tabs and Run Tabs together with its active Tab. It has no Pinned/Preview partition.
_Avoid_: Open Sessions, source list, Pane Assignment, Page Tab Group

**File Tab**:
The stable Pane-local work item for one revision-bound Inspection Session. It owns one mutable File-or-Query Route and one replaceable, route-local Preview; navigating through Overview, Schema, Row Groups, Column Chunks, or physical Pages changes this Route in place and never creates another Tab.
_Avoid_: structure Page Tab, route Tab, Inspection Session

**Preview**:
The single replaceable, bounded current-data inspection state owned by one File Tab for its current structural scope. It is distinct from Results and has no Run identity, lifecycle, or history.
_Avoid_: Run result, Preview Tab, Results fallback, Query current data

**Page Preview**:
The Page-scoped form of Preview: a bounded decoded logical-row window shown only when native evidence proves that one physical Data Page has a trustworthy row range. Its row offset is Page-relative; it is not a payload byte offset, physical value position, or Page Detail.
_Avoid_: Page dump, encoded values, Page Detail, file offset

**Page Detail**:
A fixed-budget structural evidence snapshot bound to one exact revision-scoped physical Parquet Page and rendered inline beneath that Page after Introspect. It describes the Page header, retained on-disk payload sample, encoded stream layout, and bounded Page-local level/value positions; it is neither Preview nor logical rows.
_Avoid_: Preview, raw file access, complete Page export, logical rows

**Introspect**:
The explicit action on one exact physical Page that admits its matching Page Detail, expands that evidence inline on the current Page, and reveals Physical entries beside Preview. It does not change the File-or-Query Route and is neither a destination nor a Preview mode.
_Avoid_: Page Introspect Route, Page Detail Tab, eager Page load

**Physical entries**:
The contextual Tool View for the bounded decoded level/value positions contained in the active Page Detail. It has a lifecycle separate from Preview and does not imply a logical row, Dictionary index, unique value identity, or per-entry encoded byte offset or span.
_Avoid_: Preview mode, logical rows, Dictionary IDs, encoded row bytes

**Stored payload**:
The typed Editor child directly beneath one physical Page that renders Page Detail's already-retained 64-byte on-disk payload prefix as a read-only Hex + ASCII page. It creates no additional native read and never accepts or claims a file offset, codec-decoded section, or complete Page coverage.
_Avoid_: child of Introspect, hex editor, complete Page dump, file range, raw file access

**Page-local position**:
An ordinal within one Page's decoded level/value stream. It does not imply a logical row, an application value identity, an original encoded value, or an independently addressable encoded byte range; encoded provenance remains stream- or section-scoped.
_Avoid_: logical row number, file offset, byte address

**Physical value ordinal**:
The zero-based Page-local occurrence order among decoded positions whose levels consume a present physical value, exposed as `physicalValueOrdinal`. It is not a Dictionary index, unique-value ID, logical row, file/byte offset, or encoded span. Repeated equal decoded values remain distinct occurrences and therefore may have different ordinals. Any future real Dictionary index must arrive as separate typed native evidence and must never be inferred from this ordinal or from the decoded value.
_Avoid_: Dictionary ID, dictionary index, unique value ordinal, byte offset

**Run Tab**:
The stable Pane-local work item for one successful Execution Run. It retains that Run's immutable frontend evidence snapshot and owns one mutable Run Route through Summary, Plans, Results, or Arrow; a later successful query creates another Run Tab and never rewrites this one.
_Avoid_: Latest Run pointer, Query editor Tab, route Tab

**Inspection Session**:
One independently opened Inspection Target bound once to one Target Revision. It owns retained inspection evidence, one SQL draft, and the Latest successful Run pointer but no durable presentation Route. Its File Tab and any retained Run Tabs may reference it until the final Tab closes.
_Avoid_: Inspection Document, Execution Run, shared source session

**Open-time Structure Snapshot**:
The complete, revision-bound structural outcome captured while an Inspection Session opens. Every reachable node in the supported Structure Views has retained evidence or an explicit Structure Availability such as `unavailable` or `notImplemented`; none remains unloaded for a later source read. Later bounded structure navigation and paging project this retained outcome without rereading the source. It is not a byte snapshot and excludes later payload or row evidence such as Preview, Page Detail and its Stored payload or decoded positions, and Execution Runs.
_Avoid_: WebView preload, complete file copy, data cache, query snapshot

**Open Attempt**:
One foreground effort to capture and admit an Open-time Structure Snapshot for a new Inspection Session. It owns progress and cancellation until it publishes that Session or ends without one, and is neither a queued job nor a partial Session.
_Avoid_: Open Session, background job, open queue item

**Open Budget Policy**:
The versioned capacity policy frozen by one Open Attempt and used to decide whether its complete Open-time Structure Snapshot may be captured and admitted. Its adjustable limits are distinct from fixed parser-safety and bounded-projection protocol rules.
_Avoid_: hard-coded format limit, Retained Account, RSS limit, parser safety rule

**Session Publication Point**:
The one boundary at which a complete, coherent, and admitted Open-time Structure Snapshot becomes an Inspection Session. Before it an Open Attempt owns no Session and cannot publish partial evidence; after it source drift may change Live Read Availability but never the retained structure snapshot.
_Avoid_: partial registration, first visible metadata page, UI completion

**Retained Account**:
The audited representation-accounted resource ownership carried by one published Inspection Session until its final close. It measures the retained native snapshot contract rather than allocator overhead, operating-system cache, WebView memory, or process RSS.
_Avoid_: RSS, heap profile, Open Budget Policy, query memory

**Structure Availability**:
The terminal open-time disposition of one structural subject or optional evidence item. `available` means its evidence was captured; `unavailable` means supported capture was attempted but failed; `notImplemented` marks a deliberate product cut; `rejected` marks a containment or authorization failure; `inactive` marks a Paimon occurrence netted out by table semantics; `conflict` marks contradictory identity or artifact claims; and `notRetained` records optional evidence deliberately omitted with a reason. A successful Inspection Session contains no unloaded or retry-pending structural subject; a failure that prevents a coherent or admitted snapshot rejects the Session instead.
_Avoid_: Loading state, Live Source Read availability, retry queue

**Live Source Read**:
A post-open operation that must access an Inspection Target's current source bytes rather than only project retained evidence. Preview, acquiring Page Detail and its Stored payload sample, Execution Runs, and opening a nested file as a separate Inspection Target are Live Source Reads; rendering already committed evidence, structure navigation, and metadata paging are not. A Live Source Read may become unavailable when the bound source bytes change or disappear without invalidating the retained structure snapshot.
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
A typed, resolved subject of inspection, rooted at either one file or one self-describing directory. An Inspection Session, rather than the Target itself, binds one observed Target Revision.
_Avoid_: File, source

**Table Format Target**:
An Inspection Target whose resolved subject is a self-describing table directory, one whose own metadata defines its member files, partitioning, schema history, and committed revisions. The table is the subject; a file reached beneath it is not thereby the same Target as that file opened on its own.
_Avoid_: Directory-backed dataset, Workspace Root, folder

**Paimon Manifest Artifact**:
One decoded manifest file belonging to a pinned Paimon snapshot, distinct from each manifest-list occurrence that references it. Repeated occurrences preserve their own role and provenance while referring to the same artifact evidence.
_Avoid_: Manifest occurrence, manifest entry, data file

**Manifest Occurrence Reference**:
One opaque, process-local, Session- and Revision-scoped reference to one manifest-list occurrence. Repeated occurrences keep distinct references even when they share one Paimon Manifest Artifact.
_Avoid_: Manifest file name, Manifest Artifact identity, File Reference

**Paimon Manifest Entry Occurrence**:
One position in one Paimon Manifest Artifact recording an ADD or DELETE claim about a Paimon Data File Identity. Occurrences remain evidence when they duplicate or net out and do not themselves become active files or File References.
_Avoid_: Active data file, File Reference, physical file

**Paimon Data File Identity**:
The format-native identity used within one pinned Paimon snapshot to determine which ADD and DELETE occurrences refer to the same data file: partition, bucket, level, file name, extra files, embedded index, and external path. It is distinct from a filesystem path, a Manifest Entry occurrence, and a File Reference.
_Avoid_: File name, canonical path, File Reference

**File Reference**:
One opaque, process-local, Session- and Revision-scoped reference for one unique active Paimon Data File Identity. Every active ADD occurrence for that identity shares the reference; DELETE, inactive, rejected, and deliberately non-drillable occurrences have none. It addresses the file subject and its captured Structure Availability within the table Inspection Session, including a terminal `unavailable` outcome when supported Parquet capture fails; it does not promise readable source bytes. It is neither a filesystem path nor a Manifest Entry occurrence.
_Avoid_: File path, Manifest Entry reference, Retained Value Reference, standalone Target identity

**Retained Value Reference**:
One opaque, process-local, Session- and Revision-scoped reference to a complete text or binary value already owned by an Open-time Structure Snapshot. It permits bounded projection of that value without a Live Source Read and is neither a File Reference nor a source-file offset or byte range.
_Avoid_: File Reference, source offset, lazy source value, payload cache key

**Target Revision**:
The scheme-qualified identity of the exact target state that was observed, with its scope and guarantees kept explicit.
_Avoid_: Content digest, source version

**Revision Witness**:
A format-native observation used to test whether source required by evidence still belongs to one Target Revision. It supports validated attribution but is neither a content digest, byte snapshot, lock, nor promise that every mutation is detectable.
_Avoid_: content identity, immutable bytes, filesystem snapshot

**File-or-Query Route**:
One File Tab's current presentation path through either its Session's format-native File structure or its SQL Query editor. The Route changes inside the File Tab and is not evidence identity or browser history.
_Avoid_: structure Tab, Global destination, Node Reference, visit history

**Run Route**:
One Run Tab's current presentation path through Summary, Plans, Results, or Arrow Batch evidence for that Tab's exact Execution Run snapshot.
_Avoid_: Latest Run pointer, File Route, Run history

**Structural Breadcrumb**:
The clickable rendering of the active File Tab's File-or-Query Route or active Run Tab's Run Route ancestors. It expresses the current hierarchy, not the order in which destinations were visited.
_Avoid_: Browser history, canonical native ancestry

**Tab Outline**:
The single shared Tool View projection of the active Pane's active Tab hierarchy, expressed as a complete but bounded and lazily expanded address tree that is collapsed by default. It may also project the active Plans selection, but owns no Tab, Route, Revision, Run, Plan evidence, selected-node identity, or native lifetime.
_Avoid_: Session Outline, Explorer Outline, Open Tabs, lifecycle surface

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
The File-Tab-only read-only projection of that Tab's single logical-row Preview slot, including its honest empty or unavailable state. It owns no Page Detail, physical entries, query, Execution Run, Results evidence, or Editor Route and never falls back to Latest Run.
_Avoid_: combined Results Tool, Run result, Preview owner

**Physical entries Tool View**:
The File-Tab-only projection of bounded decoded positions from the matching Page Detail started by Introspect. It is contextual to that exact Page and separate from Preview. Preview and Physical entries share application-session presentation preferences for the metadata rail's visibility and width and for whether their tables include structural/provenance metadata columns. Hiding table metadata columns does not hide, resize, or remove the rail; hiding the rail leaves a restore action in the Tool's current region.
_Avoid_: Preview mode, Page Detail owner, logical rows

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
One accepted planning or execution attempt and its evidence, bound to the exact Target Revisions it used. Its identity and Run Input freeze when it starts, and its evidence becomes immutable in a terminal state beneath its owning Query Context.
_Avoid_: Inspection Session, Run Tab, query result

**Run Input**:
The immutable SQL, execution options, and Target Bindings frozen when an Execution Run is accepted.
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
A compiled presentation module that renders declared evidence and navigation capabilities while leaving their truth and provenance with the Adapter.
_Avoid_: Runtime plugin, backend-defined UI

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
The rows as one data file stores them, before any table-level merge, delete-marker application, deletion-vector masking, or schema-evolution mapping, and including whatever system columns the format writes. They are evidence about that file, not the rows of the target that contains it.
_Avoid_: Table rows, current data, query results
