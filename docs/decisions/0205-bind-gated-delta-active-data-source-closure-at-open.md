# ADR-0205: Bind a gated Delta active-data source closure at Open

- **Date:** 2026-10-23
- **Status:** Proposed; source implementation, compiled tests and native
  acceptance remain separate gates.
- **Scope:** Internal strict NoDV source-candidate closure, gated from the
  current metadata-only factory. No row provider, dependency or row capability.
- **Related:** ADR-0188/0189/0190/0191/0200–0204 remain intact.

## Context

Future Delta execution must read a fixed Version's admitted active data through
already held opaque members. Binding a file by path during Query would acquire
new authority after Open and lose the original witness. Conversely, requiring
unused data files during today's metadata-only inspection would turn successful
inspection of archived/missing data into failure without supplying rows.

## Decision

Keep one native Open body with an internal metadata-only or strict NoDV
source-candidate strategy. The current generated factory remains metadata-only,
with its existing request, warning and revision behavior. An explicit native
test-support factory exercises the strict production code through real submitted
TableRoot Jobs. Activate strict source acquisition in the existing factory only
with the later admitted row provider and declared row Functions. Add no extra
plugin, environment switch, WebView argument or default product format.

Classify source eligibility from bounded leaf metadata before data binding.
Admit only explicitly enumerated protocol/feature/configuration/schema/Add
shapes: the legacy1/2 or selected v2Checkpoint3/7 family, Parquet, flat supported
scalar types, exact string partition keys and no active DV/row-tracking/CDF or
unadmitted mapping/domain semantics. Preserve raw values and the metadata-only
rows_unadmitted evidence. This classifies a source candidate, not official
normalization, partition transforms, physical schema or rows. Known unsupported
metadata stays metadata-only before any data acquisition. Once strict binding
starts, any source/size/limit/cancel/I/O refusal aborts that Open with its original
cause; partial source acquisition never falls back to a successful metadata Open.

Bind only current active Adds, using original raw Add identity, once-decoded
relative path, declared size, input-bound opaque member ID and all seven held
witness fields. Tombstones/CDF/history references are not data grants. Reserve
metadata/data role separation on actual objects: reject the reserved log first
component including ASCII case aliases before opening, then reject a data held
device/inode equal to any selected metadata or hint object. Lexical spelling
alone is insufficient on macOS or for hardlinks. Distinct data paths may refer
to the same data object; their logical Add semantics are not silently deduplicated.

Hint, selected JSON/checkpoint/sidecar and distinct active data share the same
original 128-member/133-descriptor profile. The metadata ceiling is not a second
data allowance. Check the complete count before the first data bind; actual SDK
capture remains authoritative. Observing data descriptors delivers zero data
payload bytes and proves no codec/Page/row/maximum-file-size admission.

Retain shallow Add indices and selected metadata recipe role/indices with their
held IDs; use the original FrozenTableInput for paths/witnesses/captured bytes.
Prepay each new Vec's checked exact requested extent from the original unsealed
Open capture before constructing it; independently remeasure actual capacities.
Include the enlarged Session inline shell once, and subtract already prepaid
retained storage from the later semantic payment to avoid a second charge.
Existing final source/current Job gates, independent full audit, exact original
seal and one covered Session publication remain mandatory. No Open deadline or
Query/runtime owner survives in the Session. Original admission stays through
actual last covered metadata/descriptor cleanup under ADR-0203.

Keep metadata-only revision identity intact. Strict bound Sessions use a distinct
held-source revision domain over the fixed metadata recipe, role identities,
original Add/normalized path/declared size and held witnesses. Exclude transient
IDs/FDs/pointers/capacities and mutable directory timestamps. Discovery hint
updates and future V+1 do not change fixed-V evidence. The retained recipe is
selected input evidence, not a claim that every optional CRC/metadata path is
known absent or that a whole live namespace has been captured.

## Verification and remaining integration

Require pure classifier refusal/interruption tests; exact/one-less prior storage
payment and independent audit; actual submitted TableRoot strict/default Opens;
active-only, V2 checkpoint/partition/evolution source candidates; real prefix
failure/cancel/mutation, original-cause preservation, cleanup/retry and joint
member boundary. Prove metadata/hint object aliases refuse, including actual
case-insensitive lookup and hardlinks, with a genuine failing pre-fix regression.
Preserve earlier source-fence assertions and bounded FD probes.

The explicit strict factory is tested in-process; the normal spawned binary
cannot select it. Keep prior confined member-open proof, normal spawned/native
metadata regression and strict in-process composition distinct. Actual strict
confined/native row composition is a later activation gate. Run relevant leaf
feature modes, native/SDK/Worker tests, full selected graphs/strict/generated
checks, fresh affected native regression and independent review before accepting
this gated source mechanism.

Official provider/source and Rust-floor policy, complete metadata/DV constructor
admission, actual provider/task/resource binding, checked physical/partition
adaptation, admitted production P/W and Preview context/profile, Delta rows,
Iceberg and migration closeout remain required. This closure supplies none of
those remaining permissions or capabilities.
