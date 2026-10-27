# Native MOR source capture: implementation and unclosed adoption seam

Current-source integration note (2026-10-27): ordinary Open now invokes this
component through `source_capture::capture` with its actual existing C/input,
retains the candidate in its covered HudiSession, audits capacities and preserves
its original finish/verify/guard-drop/seal/publication order. MOR Rows/Preview/
Query were deliberately refused before P at this capture-design checkpoint.
The current binder now connects original-P planning and original-W complete
records/selection as described in [MOR_CANDIDATE.md](MOR_CANDIDATE.md) and
[MOR_ROWS.md](MOR_ROWS.md). The unresolved/future wording below records that
checkpoint, not a present claim that the binder is unwired. Combined native/
Some/Worker/App acceptance was pending at that original design checkpoint.
The integrated delivery at `83ae34f3` retains source752c's Rust/Worker qualification: 2945 workspace tests (32 ignored), strict and the official gate covering 38 Worker selections plus isolated SDK/native/generator checks (command aggregate 4779 passed; 398 ignored). The752c matched native workflow retains its own source label. The83 frontend role fix separately passes focused97/full2422 tests, build/selection and BrowserMock appearance checks; BrowserMock DuckDB+Parquet actual Source region is-data, Light/Dark/System and400x270, scoped presentation only; viewport/System restored; tab and owned server closed. [The source record](../../../../docs/research/hudi-cow-mor-integration-verification-20261028.md) keeps the213/94 failures and observations under their original labels. This accepts the finite declared v6 COW/MOR subset only; no broader profile, remote/write/Generate or arbitrary alias authority follows.


See [the integration record](MOR_OPEN_INTEGRATION.md). The component design body
below is retained from the reviewed source packet; its future/unwired ordinary-
Open statements describe that packet's former boundary. They do not describe
the current source callsite or establish any executed qualification. The future
P/W, framing/schema/records/merge and native obligations remain open.

This is private source, not a qualified native plugin path. The function performs
real SDK capture when a future ordinary Open supplies its existing live input,
metadata IDs, timeline, original C runtime and Job gate. It never constructs a
source/runtime/Job or publishes a Session. Registration and the actual Open→
covered Session C handoff remain deliberately unimplemented here. Any Err must
abort that complete attempt; silently retaining a partially extended input after
Err would leave extra observations outside the old metadata Revision.

## Exact interface and ownership

`capture(&mut TableInputCapture, properties_member, &ActiveTimeline,
&CaptureRuntime, caller_gate, observer) -> Result<CapturedMor, AdapterFailure>`
returns data-only `FrozenMorCandidate` plus its original construction guards.
The candidate retains actual member IDs, physical ordinals, full observed
witnesses/lengths, base declaration source IDs/ranges, frozen completed T and
observed-source digest. It is NOT a snapshot, schema, physical/row admission,
Required source token or read grant. It retains no source, Job, Task, runtime or
callback; the separate temporary guards retain original C only until handoff.

The fixed `.hoodie/hoodie.properties` literal is observed through the same input;
its returned opaque ID must equal the passed captured-metadata ID. This enforces
same-input identity and literal path without exposing an SDK getter or accepting
a display path. The already captured bytes are reparsed under their actual
prior properties quote, not read again. Proper Java-properties semantics and
original callback errors are reused. Exact6/layout1/MERGE_ON_READ, Parquet,
fixed archived location, no bootstrap and no dropped partition columns are the
first finite property profile. Nonempty actual bootstrap-index members also
refuse from the full namespace, without reading them.

The original H3 COW full-tree discovery algorithm is extracted unchanged into
`discover`: same SDK Root/descendant lists, cached original active namespace,
full witness comparisons, work/hash/checkpoint order and Required empty archive.
No COW module is duplicated. Source verification expands its new call back to the
old body; existing COW tests and native acceptance still need fresh execution.

Only delta actions with positive completed evidence qualify. Retained pending
markers of a completed instant do not make it pending; an unresolved pending
instant or any commit/replace/rollback/clean/compaction/unknown control refuses.
No missing-history or archive-boundary fallback is inferred. Only one actual
BaseWrite path per partition/fileId is admitted initially. Identical repeated
path declarations are deduplicated; log stats' repeated `baseFile` references are
not BaseWrites. Different BaseWrite paths for one group refuse, with no maximum-
filename/current-slice heuristic. The native dedup applies only after the finite JSON projection admits the
stat. That projection requires a plain BaseWrite path's filename instant to
match its payload's declared write instant; a later completed delta repeating an
old base path as a new plain BaseWrite is therefore still unadmitted at that
separate boundary. This is not confused with the normal old `baseFile` references
in log stats. Original fixtures contain22 unique BaseWrite paths and zero
repeated same-path BaseWrite declarations; that finite restriction does not reject
those fixtures merely because they reference old bases. Broader historical
repetition semantics need their own projection/source evidence, not last-wins.

Both complete metadata passes use `commit::mor` over its original Index. There
is one live decoder at a time; returned work is debited from the same cumulative
native semantic meter before any following operation. Unadmitted semantic fields
refuse; no operation/schema/metadata flag is treated as row authority. Base/log
references must exist and match their actual group/base origin. Log-only cases
remain explicit refusals. After declaration checks, the **actual complete tree**
is classified: every potential log with that group/base instant is held Required,
including ones absent from the declaration list. Every unexplained physical base,
foreign group/log or unsupported physical basename refuses. The declaration list
is never used as absence evidence or as the source's complete set. It stays in
original2,1,3 order in metadata; this component does not sort logical log reads.

Every selected descriptor is obtained by `observe_member`; its complete held
witness must equal the original namespace witness. Data/data and metadata/data
inode aliases refuse before the aliased descriptor is opened. Source paths,
symlink/special-file checks, temporary FD accounting and revision checks remain
inside the actual Host-delivered SDK. No ambient path/file open occurs here.
`fileSizeInBytes` is never compared with log length: it is a declared append-write
quantity. Only actual namespace/held witnesses supply observed source length.

## C and finite limits

One original Open C is supplied by the caller. The component never creates a
second account, source allowance, CaptureRuntime or Query owner. Each constructor
reserves its own prior exact Rust array Layout/component bound through that C.
Caller error storage remains the existing H3 two96-byte-field/two2KiB-diagnostic
family; original E moves through the leaf bridge, and generated failures use
bounded labels/original offsets. The new offset prefix fits the old formatter
bound. Stack, allocator internals and RSS are not claimed.

`high_water_quote` conservatively sums the original Tree builder quote, actual
native origin/held arrays and completed-string quote, one properties quote, one
MOR JSON decoder quote and one timeline-view quote. Actual guards reserve each
family before its constructors. It is a **component** getter, not an already
adopted whole-Open policy or proof that an arbitrary caller paid it. The future
ordinary Open must explicitly use max(COW,MOR component), plus existing retained,
SDK input/list/member transient, Document/control/error and binding costs. A new
high-water number, cold ABI/allocator cohort or caller C acceptance is not claimed.
The existing TableInputCapture API does not expose an account-identity comparison:
like H2g, this private function requires the closed ordinary Open callsite to pass
the exact runtime used by TableInputCapture::new(runtime.clone()). A different
runtime would split payment and is forbidden. That single original-C callsite,
its error guard and its whole-Open overlap are not wired/audited here; this packet
stops at that ownership seam rather than claiming a completed C proof or adding
an account/token/constructor API.

Shared original tree limits are512 physical entries,32 directories,128KiB owned
paths, depth8 and8Mi tree-work units. Candidate limits are32 groups,64 potential
logs and96 total held data members; a log's actual extent must be nonzero and at
most8MiB, and all candidate logs sum to16MiB. A base's observed extent is at most
64GiB, without reading or admitting its contents. The existing SDK bounds remain
257 members,262 descriptors,32 listings,576 raw entries and801 observations;
129 metadata slots plus96 candidates fit them. SDK path/retention/working limits
also intersect and can refuse earlier. Nothing broadens Tauri permissions.

Native JSON policy narrows source to32KiB, partitions32, stats128, aggregate
references128, per-stat references64 and unadmitted fields128. It otherwise uses
the predecessor's fixed JSON/decoded/schema/Layout limits. The single semantic
work meter is64Mi across properties/timeline projections, both complete metadata
passes and all candidate matching. Each leaf call receives only remaining work;
there is no fresh per-file allowance. The separate original tree meter is8Mi.
All text copies/comparisons/name parses and loop steps prepay their bounded work;
namespace/member operations retain SDK cooperative Job/deadline gates. Failures
and original cancellation stop with no returned/published candidate.

The temporary `MorWorking` owner is declared before tree/native payloads. Each
new guard moves immediately into its Option field with no fallible step in
between, mirroring H3. On Err/cancel/unwind all later payload locals destruct
before that owner refunds actual C. Constructor-local guards likewise precede
their partial arrays. Success returns candidate before working fields; the
covered caller must retain original construction C until actual retained C has
been committed. This ordering is source, not runtime qualification.

## Publication and future Query obligations — still required

The ordinary Open integration must retain **only** the candidate, original raw
metadata/active evidence and the same one FrozenTableInput in its covered Session.
It must hash the candidate digest into the real Revision alongside existing
properties/root/source-reference binding. `finish` must fence every original
Discovery and Required observation; covered preparation, independent retained
capacity audit, final Required verification, dropping all original construction
guards, original C seal and publication must retain current H3 ordering. The
candidate's heap audit counts actual physical/name/origin/held/string capacities;
the enclosing Session counts its shell once. An error/unavailable fallback that
keeps extra captured observations requires its own truthful Revision ownership;
this is why no partial new Open path is wired in this packet.

After publication, later ordinary commits do not advance T. Only actual Required
members and archive closure are reverified for reads; Discovery is not re-listed
to choose a new source. Required metadata/base/log mutation, deletion, replacement
or append must fail. New Open builds a new input/Revision. Release removes lookup
but the original covered admission remains through the last readable owner.
Native FD-zero, source retirement and same-Worker recovery remain real hosted
and supervised gates, not C-progress-counter assertions.

**No payload reads occur on Open C.** There is no framing, magic probing, sparse
zero-filled slice, mmap, Parquet/footer/schema read, merge or row construction.
Future Query/Preview must bind the actual current Task/runtime, same source/root/
Revision and Required member map, prepay original planning P and execution W,
read the complete original opaque log body in bounded64KiB source quanta and
retain those original bytes/leases through framing and any aliases/errors.
Framer input cannot be fabricated from disjoint ranges or implicit zero fill.

**Unresolved binder timing:** Required/source/frozen-snapshot metadata/profile
admission must hold even on paths that bypass scans. Before actual row output,
including the first Preview prefix, the future binder must complete the finite
profile's required whole-input Rows/key/merge/decode validation. This does not
prescribe full-table Data reads or complete row decoding for every WHERE false
or COUNT/typed-empty plan. Existing H3 separates metadata/schema planning P from
demand-driven checked-data execution W; that rule is unchanged.

The current whole-byte framer needs complete original Data-backed bytes, while
H3 planning views admit Metadata reads only. How metadata-only range admission
and the actual original W stage compose, and precisely when those checks occur,
still needs alignment with central PLUGINS/H3 Task/runtime/funding rules. This
packet adds no alternative policy, body read in Open/on P, minted W or new ctor.
Until that handoff is aligned and qualified, MOR Rows/Some/Query stays unwired.

Successful future execution must stop/close registration, drain actual queued/
running producers and source activity, settle tickets, then final-verify Required
sources. Value last-Drop, original P/W ownership and actual Job account-zero are
separate facts. No new native acceptance follows from current source drafts,
old COW closed11 or any pure leaf/fixture result.
