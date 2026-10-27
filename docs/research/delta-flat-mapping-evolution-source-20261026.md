# Delta flat mapping and current-schema evolution source candidate

This is an **uncompiled, unrun source implementation**, derived from43f15d7 and
retaining the two later d9c7698 compilation repairs. It does not qualify C/P/W,
activate a normal Rows/Preview/SQL capability or complete P4. The root lock,
kernel0.28.1, core1.1.2, all upstream manifests,16-patched/6-added policy and
six production None profiles stay unchanged. Archived V1 code is reference.

## Actual input and behavior

The additional pure leaf classifier identifies a flat mapped NoDV source
candidate; the original NoDV/DV classifier interpretation is unchanged. The
native private binder admits the existing finite16-field/16-Add/64-JSON,
32KiB aggregate JSON/8KiB current schema and at most one nullable String
partition geometry. Mapping uses qualified reader2/writer5 or closed3/7
columnMapping(+v2Checkpoint) protocols. Each original named field has exactly
the original id and physicalName annotations, ID1..i32::MAX, a unique ID and ASCII case-insensitively unique physical name. This finite
pre-C profile refuses `col-a`/`COL-A`, including distinct IDs, before the
original StateInfo StructType validation can allocate its owning duplicate-name
error; the official path also rejects that schema. Logical names are bounded64-byte non-control strings with allocation-free
Unicode-fold overlap refusal (including conservative sigma/final-sigma
unification before kernel duplicate diagnostics); physical
names are bounded64-byte ASCII letters/digits/underscore/hyphen. Nested and
other metadata/type families refuse. DV and mapping remain separate families.
Embedded `ARROW:schema` remains outside the shared flat physical metadata
profile. This finite boundary does not reinterpret it or strip source metadata.

Final current Metadata/schemaString, actual Version, original active Add
origin/physical line and tags None versus Some(empty) all remain intact.
Current NoDV schemaString may differ from previous metadata and checkpoint
base; table ID, Protocol and partition-list equality remain checked. The
original captured JSON is inspected again only after prior C to verify that
historic mapping mode is consistent with current mode. The leaf history DTO
omits old configuration, so current configuration alone is never taken as
proof of a historic mode. Base configuration is checked from its retained
original capture. This is not a new source read or a second replay engine.
An old file's real descriptor determines missing nullable fields. Required
fields/types outside the admitted current physical contract refuse. No stats
or declared Add count supplies rows; a real decoded leaf remains the carrier.

## Official call and ownership chain

The separate reconciled mapped-NoDV constructor passes original typed
Metadata/Protocol/Adds to the original TableConfiguration/MakePhysical and
NoStats Snapshot route. It never synthesizes a NoDV seed for a DV table.
In real original Fn4, the checked footer exposes a metadata-only owning view
of ArrowReaderMetadata over the SAME already paid ParquetMetaData Arc. It uses
try_new(skip_arrow_metadata=true), never load/default reader/another footer.
The view retains original prepared owner and original P until its last alias.

Native first compares original real file IDs/names against requested official
physical fields. Name permits exact declared physical-name fallback when IDs
are absent; it rejects a conflicting present ID or an ID pointing at another
physical name. Id requires actual unambiguous file IDs, and accepts matching
IDs with different real file names/order. Missing IDs cannot borrow generic
name fallback. New missing nullable identities may be filled. Original
`parquet_read_plan` supplies the actual mask/reorder tree to the existing
checked decoder; original `fixup_parquet_read` applies the requested PHYSICAL
schema. The original DeltaScanExec then applies physical-to-logical mapping.
No logical name is written into the physical source evidence.

The original HeldRangeBatch is authenticated before fixup. A BatchOwner
retains it, its normalized batch, ReadPlan, metadata view and original W
subdivisions; every forwarded data/offset/validity Buffer retains this owner.
Iterator EOF is not a refund. Schema/control owners and typed official errors
retain their prior fee. No Scope/Task/engine backedge is added to ReadPlan.
Source quiescence/FD release, value last Drop and Job account-zero remain
separate. COUNT/all-missing nullable selections keep genuine decoded rows. For an
actual checked0-column batch and actual empty kernel Struct target only, core
preserves that exact batch rather than invoking the zero-field-incompatible
StructArray::try_new inside the kernel empty-patch evaluator. Nonempty and
nonchecked evaluation keep their original routes; no rows/stats are invented.

ScanFileStream additionally retains one immutable physical Arrow schema for
its own lifetime: previously each poll, including Pending/EOF, reconstructed
owned metadata before polling its child. The original per-poll checkpoint
remains. Actual reflected stream Layout changes; earlier artifacts cannot
qualify it. There is no process cache or new source authority.

## Requested-source bill candidate

| Original payer, before allocation | Independent request families |
| --- | --- |
| C | Current two-entry CM metadata serde maps and untagged physicalName Content/String; failed Number-attempt owning serde_json errors with complete geometric
formatter growth plus final shrink; original Unicode logical-name lowercase
growth independent of the old ASCII schema units; MakePhysical seen-ID/sibling tables, metadata clones/moved map and physical field names; logical/physical subsets; actual provider logical Arrow metadata and numeric serializer128-byte initial Vec. Prior raw schemaString copy remains its own family. |
| C, original JSON verification | Separate per-physical-line SliceRead escape scratch minimum/growth and decoded mapping-mode string. Old tags/path allowance is untouched. |
| P, each actual scan | Logical projection metadata; actual per-field StateInfo MakePhysical maps; existing five forward/three conversion stats schema source units' metadata upper; logical/physical TryIntoArrow metadata; physical name/path copies; mapping's empty transform Arc/expression even without a partition. |
| P, actual execution | Original DeltaScanStream logical output_type metadata deep clone; typed stream Layout remains reflected by the core source. |
| P, footer metadata view | Existing actual schema-construction requests plus its NEW owning control/root ParquetField Arc, before try_new; old Schema-only owner/descriptor fees cannot pay it. |
| W, each file | Original StructType::project metadata/Vec/Arc; actual official read-plan indices/reorder/found-set/ID-map/mask and per-matched temporary unshredded-variant comparison constructor; prior ReadPlan Arc. |
| W, each batch | Caller raw.clone; RecordBatch→StructArray controls; reorder vectors, official missing-null arrays, fix_nested_null_masks typed wrappers and Buffer Vecs, apply_schema field/metadata/128-byte numeric serialization/schema controls and first official owning errors. |
| W, actual Delta transform | Mapping creates the existing evaluator even without partition insertion. Pay its old empty-schema controls separately plus real output_type metadata clone/apply_schema conversion. Existing dictionary/file-ID/forwarding wrappers remain separate original-W requests. |

These are source request terms requiring independent source review and actual
requested-Layout execution. They are not RSS, observed total pricing, a new
ceiling or arbitrary engine pricing. The old legacy public calculators/global
Scalar-alignment gate and DV formulas are unchanged. None of the previous
successful tests/artifacts qualify the new calls or stream Layout.

## Written verification and remaining work

Parent-generated real Parquet/JSON fixtures exercise actual ordinary Host
V0→V1 nullable-add→V2 stable-identity rename, Id actual-name/order differences,
Name absent-ID fallback, strict Id missing-ID refusal and new-Open recovery,
COUNT/SUM/repeats/residual filters/windows, Required mutation/restoration and
real Job/account/FD cleanup. Raw inspection units verify actual origins and
None/Some(empty), mode transition refusal and raw/node identity mismatch.
The SDK mechanism test withholds q−1 before the official plan constructor,
compares actual requested bytes under q and retains original W to last owner;
it is not whole native C/rows qualification. Shared helper tests cover no new
I/O, raw metadata aliases, q−1, cancellation and original permit lifetime.
All new Rust tests remain **UNCOMPILED/UNRUN**.

Still required: compilation/strict tests in both leaf/helper/provider modes,
exact application source/artifact/ABI/constructor requested-Layout qualification,
actual Host source/alias/error/cancellation gates, full Worker closure and
fresh affected native acceptance before normal capabilities. Nested mapping,
DV×mapping/evolution, wider field IDs/physical types/default/type changes and
partition evolution remain P4 work; CDF row/child-file detail reconciliation
and P7/P8 are also separate. This finite first family is not the full migration.

## Independent draft findings preserved

The first draft abfa051e was never adopted or runtime-qualified. Non-author
narrow C/P review3013cf44 found a real same-family formatter underquote at the
64-byte physical-name boundary and a Unicode lowercase source-premise gap.
The former now pays up to4*final message bytes for all geometric formatter
requests plus a separate1*final shrink; the latter derives an allocation-free
actual character lowercase extent and pays its growth independently in the
logical parse/project/schema units. Written tests execute the original
serde_json invalid_type formatter at63/64 and original str::to_lowercase on
İ/sigma cases under the requested-allocation observer. They remain uncompiled/
unrun. The original first draft and review are retained outside the new packet;
they are not retagged as passing evidence. Remaining audit/execution gates
still apply to every new source term.

## Full independent review repairs in v2

The frozen1bf4854 packet and its actual evidence remain unchanged. Independent
full review found two P2 source-boundary failures. v2 rejects ASCII physical
name case collisions before original C/P with a borrowed no-allocation check;
real admitted raw metadata tests prove both Name/Id and64-byte collisions, run
the original MakePhysical→StructType::try_new as a caller-paid error oracle,
and keep noncolliding mixed-case names admissible. No formatted-error credit
is borrowed from another source family.

The actual output CM metadata now selects the evaluator/apply_schema surcharge.
The prior input-presence shortcut failed for a partition-only query whose
source input has a real row carrier/synthetic ID and no CM data field. v2 keeps
that partition family: both original output_type metadata deep clone and
apply_schema metadata conversion still receive original W before allocation.
COUNT's empty logical output has no metadata surcharge and retains its genuine
row count. Written tests include allocation-free output quote, parent-generated
normal-factory partition-only/COUNT/repeats with account/FD cleanup, and real
same-Task partition-only Preview plus standalone COUNT and a generated String
offset Buffer retained through final fence/last Drop. None/empty/nonempty
partition values use independent real fixtures. These additional tests and all
new implementation remain UNCOMPILED/UNRUN; independent fix review and actual
runtime/artifact/native gates are still required.
