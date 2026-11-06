# Source-neutral native-funded HTTP candidate

This candidate preserves every file, manifest, license and mode from published
http 1.4.2, archive SHA-256
6970f50e31d6fc17d3fa27329444bfa74e196cf62e95052a3f6fee181dba6425,
matching the application lock; upstream commit
82db5b8af1e3939678fee88f3c57b72fee7e3a7b.
The upstream inventory records all 35 original files. The native-funding patch
is the exact maintained source delta. Original Cargo manifests, lock and both
licenses remain unchanged. The original library declares Rust 1.57; added
library code uses APIs available at that floor. A current-toolchain result is
not a Rust 1.57 compiler or native application qualification claim.

ADR-0257 and Root's necessary-source-hook selection authorize candidate work,
not application pinning, Source/profile qualification, a funding exemption or
native acceptance. Original current, future escrow, disjoint IPC, complete
source/caller/artifact cohort and actual outer physical proof remain separate.
The candidate creates no account, scope Arc, pool, task, lane, FD or connection.
It reuses the SAME already-original-prepaid bytes native-funding ScopeRef,
RequestedLayout, Charge and owner contract. Public scope visibility grants no
Source, adoption, original-currency or refund authority.

The actual map source quotes its private Pos, Bucket<HeaderValue> and
ExtraValue<HeaderValue> arrays using full requested capacities, plus its concrete
Invoice Box: three Backing layouts and one Invoice layout. HTTP never invents
a bytes Shared object or borrows an old bootstrap invoice. New backings use
direct exact-Layout allocation without unspecified Vec reserve growth. Growth
prepays a complete new map while the entire old map backing remains charged,
moves values into paid capacity, then physically frees old backing before
releasing its original fee. Capacities, not map length, are the bill.

HeaderMap::try_with_native_capacity prepays actual private storage.
try_reserve_native checks the exact scope and all headers, then funds any new
full backing. try_insert_native and try_append_native require already-funded
input names/values or allocation-free builtin names/static values. They never
hide an earlier unpaid native constructor by adopting it later.
try_copy_native creates separate new paid copies; try_clone_native pays for
new arrays before cloning already-paid immutable aliases.

Unsafe try_adopt_native requires source-proven ordinary non-HDFS map backing
before this operation's first native use. It charges actual indices length and
entries/extra capacities. Old dynamic names/values are replaced by new paid
copies; unknown ordinary Bytes aliases are never declared paid retrospectively.
A refusal retains the real partial map custodian and exact charge; ready stays
false so partial adoption cannot publish. Foreign-scope map mutation refuses.

HeaderValue and dynamic HeaderName native constructors validate or normalize
into funded Bytes. Clones retain actual backing invoices through the last alias.
Attachment uses the bytes full-backing API, never length. Ordinary static
HeaderValue constructors are source-tagged as allocation-free without changing
equality, hashing, sensitivity or bytes. Builtin standard names need no dynamic
backing. Custom static names from the ordinary API must use the explicit native
name constructor; this source does not guess an unknown ByteStr's origin.

Map Drop frees indices/entries/extras, then consumes and physically unboxes
Invoice before its Charge. IntoIter transfers that exact custody and frees
remaining vector/iterator allocations before release. Every Invoice retains its
ScopeRef until AFTER its actual Charge owner/control is destroyed. Unknown or
panic paths retain the complete Invoice and lease. Inner scope Drop is never
full physical proof. Inline HeaderMap/HeaderValue storage and any containing
Request/Response, Box/Arc, codec or queue shell remain the enclosing source's
separate original-paid physical obligation. This backing seam proves no full
transport or Host-scope retirement.

Scope-None map/name/value semantics follow upstream. Native legacy growth is
fenced before unquoted allocation. Funded map Clone requires the checked clone
API; owning multi-value drain vectors require a separately prepaid output owner.
Infallible bypasses are programmer contract failures with checked guidance, as
for funded BytesMut growth and clone. Native callers MUST preflight capacity and
use admitted checked paths so user input reaches normal refusal, not panic.
Mutable raw views grant no unpaid replacement authority: validate native scope
before publication. Arbitrary external model constructors are not controlled.

## Independent gates

No child agent ran Cargo. Root must run locked tests and strict checks, repair
source, refreeze inventory/patch, and review actual caller/cohort before adoption:

    python3 verify-source.py
    cargo test --manifest-path checks/Cargo.toml --locked --offline
    cargo clippy --manifest-path checks/Cargo.toml --all-targets --locked --offline -- -D warnings

The harness includes upstream HeaderMap and StatusCode integration
suites plus fixture-only exact-layout/System-free, alias, growth, refusal and
ordinary-path tests. Its payer is not a production original or Source qualifier.
Untouched upstream fuzz and complete library tests remain preserved; their
primary-package locked execution and default/no-default checks are separate
Root gates. Compiler/test results, mutation red oracles, actual production
coverage and native acceptance must be reported separately. Full outer scope
and keeper integration remain closed.

Four equivalent upstream HeaderMap test spellings are maintained for strict current-toolchain lints: associated usize::MAX, implicit const lifetime, and two iterator forms preserving indices/order. Original tests remain immutable in the archive, and the exact maintained test delta is inventoried; no lint suppression or library semantic change is used.

The explicit current request API is shared with bytes: actual borrowed Layouts
plus IpcCharge::Control or explicit layout-index byte Subshares. HTTP's private
Pos/Bucket/Extra arrays and Invoice request explicitly Control because those
arrays hold control/handles, not IPC byte backing. Name/value methods ending in
_request require the actual source caller's explicit IPC choice; they never
derive it from Role, visible length, coincident Layouts or a default. Their
read-only actual-layout quote exposes full funded backing for alias subshares.
Source validation does not establish that a chosen classification is correct;
the selected actual caller and mutation gates must prove it.

Unclassified legacy byte-name/value convenience constructors/copies remain
legacy only; a strict current Scope must reject them. Whole-map legacy copy or
adoption may therefore refuse before publication when dynamic fields need such
a constructor. A qualified current caller must explicitly walk those fields
through classified constructors/copies before the admitted handoff; this source
does not silently invent one blanket IPC classification for an arbitrary map.
Partial adoption remains paid and unpublishable. No Source/profile is enabled.

Whole-map current callers can use try_copy_native_with or unsafe
try_adopt_native_with. The map source pays private array/control backing first;
each callback then invokes its actual source-classified name/value constructor.
The callbacks are explicit at the real source call site, can name each new
backing's actual subshare, and cannot publish changed names, bytes, sensitivity
or unfunded fields. No generic map-wide zero/all-IPC policy is selected.
Refused partial adoption retains its paid real map custodian with ready=false.
Original unknown ordinary byte aliases are replaced by new prior-paid copies,
not retrospectively claimed as admitted original backing.

A collision-triggered Yellow growth paid by try_reserve_native completes the
upstream Yellow-to-Green transition on that replacement. The following checked
insertion therefore cannot attempt a second ordinary unpaid growth. Its
black-box fixture constructs real ordinary collisions, observes upstream growth
on a clone, adopts the actual original map, and checks one paid replacement.
This regression is staged for Root execution; no new passing gate is claimed.

The readonly matches_header_map_layouts validator reconstructs the exact
source-private Pos/Bucket<HeaderValue>/ExtraValue<HeaderValue> capacities and
Invoice Layout. It checks the actual allocator shapes without allocating or
inferring IPC. Growth continues to submit a complete new family while the full
old family remains charged. Core must explicitly select this source validator;
a matching shape alone grants no payment, ownership, origin or Source authority.

The explicit lowercase native name constructor rejects uppercase and invalid
HTTP/2 token bytes before payment or allocation. It preserves the existing
from_lowercase protocol rule rather than normalizing an invalid peer name.
Its separate general native constructor continues to normalize ordinary input.

Method's checked native constructor validates all token bytes before payment
and construction. Standard and short extension methods remain inline. A long
native extension retains the existing paid Bytes family, while the ordinary
constructor retains its original Box<[u8]> allocation and deep clone behavior.
Allocated-method equality and hashing use the same original byte slice, so
ordinary and native storage preserve identity and the original hash prefix.
Native clones retain real backing aliases; ordinary unknown Boxes cannot be
attached retrospectively and require a separately paid checked copy.

## Actual primary-source gates

checks/source-tests compiles the actual src/lib.rs as its primary library,
including all in-crate unit and Rustdoc examples, source strict checks at the
original 1.57 API floor and primary manifest declaration, complete upstream HeaderMap/fuzz/StatusCode tests and
the native observers. Its README separates the current test-toolchain floor
from production MSRV checking. Root must normalize its exact lock first. Only
doc-comment 0.3.4 and quickcheck 1.1.0 are upstream test-only package additions;
all application packages retain exact selected versions/source/checksums,
checked by verify-source-cohort.py. No application HTTP pin is implied.

The Root-only run-source-ownership-gates.py helper compiles the actual primary
source in fresh copied trees and unique targets, records source/library/test
artifacts and dep-info, and directly runs the selected System-free binary.
Before-map-payment and early-map-refund source mutations must behaviorally fail;
verifier/compiler failures cannot substitute. These new helpers are staged,
not executed by a child and not yet evidence of a completed gate.

Primary-source strict repairs remove the ignored private find ?Sized bound and
use Vec::append to move the complete old vectors into already-paid replacement
capacity; old capacities/fees still live until physical array free. The three
Parts structs retain their exact immutable private _priv sentinel and field
layouts, with only item-local pristine-pattern lint annotations preserving their existing construction/pattern restriction
explicit; the original _priv sentinel is retained and no lint is suppressed. pristine-lint-evidence.json proves the entire three
pre-edit source files were byte-identical to the archive and all Parts bodies
stay exact. Root's pristine source compiler baseline is a separate lint gate;
no behavior mutant or old-toolchain result is claimed by static comparison.

Primary Clippy 1.98 still rejects the published private sentinel even with a
non_exhaustive attribute. The maintained source preserves all three original
Parts fields/layouts and uses only three item-local manual_non_exhaustive lint
annotations. The independent pristine archive baseline reproduces those exact
original warnings; no native ownership or resource warning is suppressed.
