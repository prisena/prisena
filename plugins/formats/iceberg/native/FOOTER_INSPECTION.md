# Held Iceberg Parquet footer inspection (source candidate)

Fixed source35082dc87c8f9bacc22334bce634944a5b304b7c. This is implemented source,
**UNCOMPILED_UNRUN**. It does not qualify ordinary row/native behavior or finish
P7-B/P7/P8. No dependency, pin, vendor source, SDK issuer or account is added.

## 2026-10-28: shared footer pages (ADR-0233)

The page model below is replaced by the shared
`prisena-parquet-footer-document` leaf
([ADR-0233](../../../../docs/decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md)).
Funding, source authority, read limits, Required verification and drain are
unchanged. Where the sections below give the eight-record model's numbers,
these supersede them:

- **Pages.** The data file, the physical schema, the Row Groups, each Row
  Group with its Column Chunks, and each Column Chunk, in windows of 32
  records. Page ids also name the Column Chunk.
- **Request.** The private request gains `column`, and its sections are
  `file`, `schema`, `rowGroups`, `rowGroup` and `columnChunk`; the earlier
  names are refused. Request decoding prices eight expected keys.
- **Requests.** A page makes at most 512 builder requests and 68 links of
  eight requests each, plus its id and envelope: 1,058 requests in all. The
  model control is `Layout::array<PlanningLease>(1058)`. The P admission is
  that control, the first error's storage, and 1,058 times the largest one
  request (the leaf's 9,216-byte bound, an eight-field request map, the
  validator's scratch or a descriptor).
- **Request maps.** Each link's map has at most eight fields: one BTree leaf,
  or an IndexMap entry Vec of capacity eight and sixteen raw buckets. Its
  eight key Strings, role, section and revision Strings and five possible
  decimal Strings are paid with it. The landing link's map has six fields,
  within the Complete Document's existing seven-field price.
- **Validation.** Each page's one table pays its column-id BTree leaf when
  it is made, beside each link's request scratch.
- **Observation.** `Kind` maps one to one from the leaf's `RequestKind`; the
  leaf brackets every request through `Payer::construct`, and its
  `checkpoint` is the same zero-byte reserve, called in every footer walk.

`iceberg.physical` is a metadata LiveRead over an already captured row-eligible
Parquet `BoundMember`. Its selector is occurrence + entry + exact data,
position-delete or equality-delete role; every descriptor/Page ID also includes
section, Row Group and eight-item window offset. A64-character lowercase parent
metadata revision is echoed and checked, not described as a physical content
hash. Only the owned Session/window's opaque held member is resolved. No path,
member ID, extent or grant is accepted from JSON. Unknown role/occurrence,
stale revision, basic window mismatch and known extent mismatch refuse before
Required/member I/O. Footer-local schema/RowGroup/column bounds necessarily
refuse after the bounded footer is read. There is no JSON/row/provider fallback.

The checked helper's inherited file extent64GiB, footer256KiB, schema2048,
RowGroups32, columns512, declared rows16384 and all other limits remain unchanged.
A page has at most8 footer records plus observed read counters,20 facts/record,
512UTF-8-byte cells and1024 bounded native prepayment subtotals. Longer
source values become explicitly Absent; no truncated value is labelled complete.
Counts, codecs, offsets and physical names/IDs are footer declarations, not
executed/logical rows, Page boundaries or applied deletes. Annotations are the
published checked metadata representation, not raw Thrift field presence/order.
Encoding/column/size statistics remain NotCaptured. No Page/Bytes, decoding,
physical Preview, CDF, new file family, remote or historical source is admitted.

## Actual original P and lifetime

The private `footer_source::Funding` is minted only inside the actual compiled
local callback. It admits P from that actual Task and retains its exact Weak,
the same CoveredSession Arc and original current Job/context borrows. It accepts
no supplied P. Its consuming open rechecks Task allocation, exact captured
occurrence/entry/role/member/extent and then uses the existing QuerySource and
QueryTableReads initial Required verifier. Resource equality alone is not the
binding. Each model/helper reserve uses the same nominal Scope; no raw P getter
or reusable SDK issuer is exposed. The source permits only FramingAndFooter and
also sets Data byte limits to0. ColumnChunk rejects before any read. SDK reads
use the same held FD, original Job Attempt/Completion gates and actual read-byte
counters. Cancellation/source errors keep their typed code/subject; no rendered
unbounded error chain is created. Closed SDK errors have diagnostic=None and
code/subject capacities<=96 each; their separate native192B clone family remains
paid by the request lease throughout final fencing.

The helper preparation owns original metadata/source permits through every
borrowed footer view. The native model copies bounded evidence into separately
prior-paid original-P Strings/Vecs/maps/Boxes. It emits no Arrow/schema/source
alias. Its model drops before its leases, and preparation drops before the final
Required fence. Every outcome requests close and awaits real SDK drain/final
verification. Success drops original model, source and P before completion/mint.
Only the actual current LiveRead receiver's fixed Vec/owner survives terminal;
there is no naked Vec handoff, Open issuer borrowing or source back-edge. Existing
canonical RetainedValueOwner/QueryTableGuard behavior is unchanged.

## Source-derived request ledger

These are requested Layouts, not RSS or permission. Let Qc be the existing
QueryPlanningOwner control quote; Qs = QuerySource control + QueryTableReads
control; Qr be the same frozen input's required_verification_attempt_bytes.
The source-P admission is Qc + Qs +2Qr + inherited helper64MiB joint ceiling +
model upper + request quote.2Qr covers one remembered earlier failure overlapping
one sequential final attempt; it is not authority for a second producer. The
helper ceiling remains its enforced bound, not an unallocated model allowance.
Every real helper request still calls its original P control before allocation.

Model control: `Layout::array<PlanningLease>(1024)` is reserved before its fixed
Vec. A request-count and largest-one-request guard precede every later reserve.
The finite model upper is that control + first-error storage +1024 times the
maximum of actual typed Block(9), KeyValueRow(20), Value(5), PageDescriptor,
seven-field map+256String bytes,512-cell bytes and1024 validator scratch bytes.
This is only a hard P admission bound. Each following request pays its actual
Layout or exactly counted String length before allocation; unused ceiling is
never used as payment. No unpriced DF/engine work is folded into it.

- Vec<T>: exact typed Layout with fixed capacity, refusal before growth.
- String: original byte length, or allocation-free fmt::Write counting followed
  by exactly reserved fixed String output. Locked primitive/annotation/path Debug
  formatters allocate no intermediate object. The512-byte check precedes output.
- Each deferred OperationRef: one actual SerializeStruct map with7fields. Map
  storage is max(full std BTree node upper, IndexMap entry Vec capacity7 + raw8
  buckets), using actual String/Json Layout and alignment. All7key Strings,
  role/section/revision Strings and four possible arbitrary-precision u32 decimal
  Strings are separate. Actual PageDescriptor Box, id/title/function/label/icons
  are separately paid, not borrowed map credit.
- Document validation serializes each actual private OperationRef once. Its
  seven-field/u32/64-byte-revision encoding is<=256B (source test), and its
  to_vec128→256 request history is covered by a separate4×256B prior request.
  KeyValues pages have no Table-ID/outline sets to price.
- Counting/encoding use serde's actual CompactFormatter direct Write path. They
  create no whole-body String/Vec. Native DTO/serializer/IO first-error storage
  and fixed bounded strings are separately reserved. Final encoded capacity and
  the actual type-erased owner are paid by receiver.encoded_bytes_quote, not P.
- Request decoding is paid before serde: escaped scratch<=4n, retained revision
  String<=n, first Unexpected::Str error formatting/shrink<=5(6n+fixed) plus
  actual ErrorImpl upper and native192B source-error clone; implementation uses
  the named conservative36n family, with fixed7expected keys. Input obeys the
  existing Document request bound. No new JSON or footer decoder is introduced.

Complete retained/Open navigation is paid by its existing original model quote:
new PhysicalLink invokes Budget::descriptor once. The former3complete-map/cap7
terms dominate the new1seven-field map; four10-digit u32 and two64B revision
Strings fit that same named request String family. The source comment records
this dominance. Its ordinary dynamic Value/column/validator counts increase for
the added member cell; no fixed old Open ceiling is spent as credit.

## Tests and required gates

Six new ordinary Host cases use the actual generated factory and original trusted
writer setup: schema/RG/column with Metadata>0/Data0; original Task/account0/FD and
pure result after release; unknown/role/window/stale refusal+sameHost recovery;
Required member change+newOpen; actual position/EQ roles; canceled real callback;
real repeated parent occurrences and9-group/9-column eight-item windows. The
catalog conformance case follows that same ordinary fixture, without synthetic
Task, provider callback or fixture funding. Three native source tests cover7key
request limits/identity, exact revision and hostile request refusal. All are
UNCOMPILED_UNRUN; no test name is runtime evidence.

Pending qualification explicitly includes actual whole native P/model q/q−1 and
allocator requests, constructor-failure/expired-source/intermediate-cancel first
cause and last-alias/drain, both helper feature modes, generated/source/cohort,
closed Worker/all-target tests/strict, frontend and real native pages/appearances/
minimum window/FD/Quit. Existing helper q−1/lifetime sources do not qualify this
new native consumer. Further footer statistics, Page/header/detail/Bytes, physical Preview and
non-Parquet child details are explicitly unavailable in this finite scope.
ADR0188 permits a precise limitation plus tests; these are not silently moved
to remote scope or an unconditional requirement to add new decoders. P7/P8
completion still requires the final cross-feature limits/tests and actual gates.


## Real-callback boundary observer source (unexecuted followup)

The test-support-only scoped observer is installed by the existing Host wrapper
around the SAME generated callback. It borrows actual Task/Job/private Scope;
ordinary factory state and payload types gain nothing. A null atomic slot is
the ordinary None fast path; no Mutex/TLS or native heap is initialized by it.
The ordinary None and foreign-Job constructor path calls its original run directly,
without catch_unwind or measurement initialization. Three static atomics and a
documented reader grace period keep the temporary
shared pointer alive, clear on unwind and prevent cross-Job delivery. Handler
storage is ordinary Host test setup, not an unpriced native model allocation.

The only test Support fields added to Funding/Scope are the existing admitted
usize total, on the synchronous stack. Prepared/Member/Control, SDK envelopes,
physical byte owners and original result owner Layouts do not gain fields.
Model's accumulated validation subtotal is also stack-only. All source-derived
fee formulas/numeric policies stay unchanged; model operations now bracket the
SAME original reserves/constructors. Controls' actual Vec measurement uses only
its exact typed array fee, excluding unused error-family credit; map, validation,
Box, String, formatter, typed Vec and schema-version requests are independent.

For actual P q/q−1 a short-lived MemoryConsumer on that actual pool leaves Q
or Q−1 available around the REAL QueryPlanningOwner admission. For model q/q−1,
a private stack loan takes existing original-P credit (found by bounded real
reserve/drop trials), leaving n or n−1 around the REAL next reserve. Neither
amount nor policy is replaced. Loans are never returned to a handler, and drop
immediately after that exact operation on success/error/unwind. No P/source
getter, new account, Task, Job, reader or source authority is exposed.

Nine ordinary Host boundary tests are written, UNCOMPILED_UNRUN: actual pool P
q/q−1; model q/q−1 before the real controls constructor; prior real callback's
retired Weak receipt against the shared production task predicate; first actual
footer range cancellation; Required member change AFTER successful model/encoding
but BEFORE final fence/newOpen recovery; all-five per-constructor Layout requests;
ordinary None/cross-Job scope filtering and the ACTUAL callback-returned native
AdapterPayload alias after Task/account/Session/source release; exact original
payload-ledger payment remains through its last alias and drops to0 only after
its final Drop (fresh existing policy-ACK usage readings, not Host byte copies);
observer unwind and account0/recovery; actual constructor observation panic
with paired allocator stop and preservation of the original panic over a secondary
cleanup-handler panic. The test-support wrapper resumes the original panic into
the runtime; no production error route changes. One matching-observer reader
registration covers the complete Before/run/After constructor pair; scope clear
cannot split that pair or leave its measurement trace armed. A running synchronous Task is borrowed
strongly by the SDK and cannot legitimately expire midcallback: the expired
case uses a genuine already-retired receipt, never a fabricated replacement Task.

The all-five allocator case reuses the Worker's existing unique global allocator
and fixed TLS family trace. Four existing test-module/bridge edits expose only
scoped start/end scalar counts; no second allocator, Trace clone in the measured
region or changes to existing capture APIs occur. Each actual constructor is
compared with its OWN prior family; validation is compared with the sum of its
actual operation scratch charges. Other cohorts' whole-C/allocator/ABI proof is
still required; this all-five test cannot qualify Iceberg-only automatically.

These are source tests, not execution results. Full current closed-Worker,
q/q−1/native allocator/cohort, first-error and native gates remain unpassed until
Root runs the exact new source. Original packages and all earlier failures remain
historical; no old native acceptance is relabelled.
