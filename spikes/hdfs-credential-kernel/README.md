# HDFS native credential kernel: isolated slices

This excluded kernel is implementation work under the owner-accepted
[service-only controlled-HDFS route](../../docs/decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md).
It is outside the application Cargo graph. No root dependency, complete GSS
owner, Reader credential transport or application HDFS capability is admitted
by the existence of this directory.

The first implemented slice is the [immutable profile adapter](profile/README.md):
one bounded constructor and official MIT profile/context consumers. It copies
non-secret relation data, supports independent profile/copy lifetimes and
concurrent readers, and needs no profile file or global selected profile.
It deliberately selects no product keys, realm/endpoint/algorithm policy or
plugin behavior. Caller pointer validity and release/use ordering are part of
its C interface. Upstream and whole-kernel failure/accounting limits remain
explicit in its guide.

[Qualify immutable memory-only Kerberos profiles](https://github.com/prisena/prisena/issues/800)
tracks this finite slice. Eleven public-consumer cases pass; the
[source/artifact-bound publication record](profile/verification.json) records
normal and ASan/UBSan runs from frozen source copies. Those runs use the exact
historical v3-patched MIT install, with prebuilt uninstrumented dylibs; they do
not qualify a pristine binary, GSS, credentials, source drain or Job account zero.
The [test record](profile/TESTING.md) retains actual red/green sequences and the
unexported `profile_copy` observation. The build entry takes explicit local
prefix/output arguments and downloads nothing.

The proposed full [scoped GSS interface](../../docs/research/hdfs-scoped-gss-interface-20261027.md)
attaches ownership to names/credentials/contexts and requires closed default
cache/mechanism/plugin paths. That full contract remains unqualified; the finite
offline step below implements only its recorded subset.
Host KDC acquisition, complete source/credential/account fences and the real
four-lane Worker/native workflow require their separate qualification.

The [implementation plan](../../docs/HDFS_IMPLEMENTATION_PLAN.md) owns the
remaining stages. Keep the historical service-ticket proof and its immutable
source/artifact evidence separate from new qualified code. All test output is
private temporary build output; no real user credentials or services are used
by these component checks.

## Offline owned GSS first step

[The scoped GSS slice](scoped-gss/README.md) implements opaque per-owner
construction, exact service-slot channels, a real first AP-REQ and partial
context cleanup. Independent profiles/identities, mixed and stale handles,
concurrent owners, input lifetime, deadline-second refusal and sequential
cross-thread close pass nine public checks in normal and full-library
ASan/UBSan builds. The complete original inventory and exact controlled patch
bind those artifacts. Synthetic Tickets prove no authenticated peer or privacy.
Full call-graph/loading closure, actual issuer/NN/DN protection, native funding,
fault injection and application integration remain unqualified; task804 stays
open. The recorded macOS library also links the system Kerberos framework.

## Native loading-only derivative

[The loading slice](loading/README.md) reconstructs the exact merged scoped
source and applies a two-file configure policy that removes macOS CCAPI/API
default selection and its Apple Kerberos framework link. Its source/mode gate
checks all 4,869 entries, preserving the official inventory/licenses and exact
predecessor patch. The archive-generated `configure` (Autoconf 2.71) is adjusted with
the same literal block as `configure.ac`; no regeneration with 2.72 is claimed.

Three small public immutable-profile/context/loading groups pass in a fresh
normal-only cohort, with five actual loaded MIT library hashes, exact public
symbol bindings and native image metadata. Parent verification independently
repeated that finite smoke, full source check and 190-entry installed inventory.
No credentials, GSS initiation, SASL or services ran; the GSS library's private
profile adapter was not exercised. Earlier functional/sanitizer results do not
transfer to these new artifacts. KCM/Mach, other caches, exports, plugins,
network/default paths, allocator/drain, relocatable signed packaging and actual
Reader/Host/application qualification remain open. The interrupted SASL
validation stays stopped and is not substituted by this loading work.

## Borrowed keytab v2 format

[The keytab kernel](keytab/README.md) validates a bounded complete v2 byte
inventory and exposes private borrowed structured principal/key views, with no
implicit identity or algorithm selection. Its selected strict45KiB/256-header/
64-live-entry format contract is narrower than the general MIT FILE reader.
It preserves kvno32 override, record boundaries and zero-filled holes/padding,
and accepts unused other-enctype entries without granting their use. Raw45KiB
is not proof that a complete vault envelope fits64KiB.

Eighteen public unit tests and five compile-fail contracts, format and strict
Clippy pass. Ten allowlisted fictional zero-key fixtures agree with the pinned
MIT FILE reader through public native APIs; they are not authentication or a
production FILE-keytab source. Actual helper exit/reap precedes exact current
fixture-copy cleanup. Earlier20 retained public copies were cleaned later and
are recorded as late cleanup, without a timely historical claim. Native sheet/
vault/principal/key-role confirmation, MEMORY/TGT/acquisition, all allocation/
copy/drain owners and Reader/application qualification remain unimplemented.

## Atomic empty MEMORY factory

[The native factory](memory-factory/README.md) adds one controlled fresh-only
constructor to the exact MIT source. It derives a bounded private name from a
fixed32-byte native ID and checks/allocates/publishes under the existing global
MEMORY lock. Observed collisions return EEXIST/null; its64-node inspection and
admission ceiling returns E2BIG/null before allocation under capacity/foreign
pressure. Generic resolve/dup/backend behavior remains unchanged and unbounded
by this primitive; the constructor is not an authorization boundary against
hostile native code. A future trusted Host owner must keep its names/handles
private and provide real lifetime/funding controls.

Eight public consumer groups pass in normal and full-library ASan/UBSan cohorts,
including official public copy/cursor/dup consumers, true last-alias retirement
and two real threads. Parent replay independently checks both4870-entry source/
mode trees, exact three-file patches,190-entry packages and actual library/
symbol images. These are synthetic MEMORY operations with public dummy keys,
not authentication or new AS/TGS/GSS/SASL functional qualification. Full Host
principal/key selection and ownership, allocator/release-failure/erasure, actual
funding/drain, runtime closure and Reader/application gates remain open.


## Non-acquiring keytab owner

[The native owner](keytab-owner/README.md) privately holds one explicit principal,
one immutable-profile context and one freshly created MEMORY keytab reference.
Its create/retire seam imports only one admitted ordinary client type1 and one
exact matching20/32-byte/nonzero-kvno key, refusing eligible duplicates or wrong
used-role lengths. These conservative constructor rules were selected under
standing owner configuration delegation; raw keytab name-type hints grant no
host/enterprise identity. The native cursor supplies bounded safe confirmation,
without a key getter, locator or raw native-handle escape. Constructor descriptors
still require the future strict-parser adapter's provenance and stable storage.

This finite component leaves native-sheet/vault/OCC, real operation reservation,
all attributable native backing/copies/failure paths and actual AS/TGS acquisition
unqualified. Ordinary retirement and source review cannot prove key usability,
erasure or complete account-zero. No authentication, private Reader delivery,
confinement or application source capability follows from this owner alone.
The interrupted separate SASL validation remains stopped.
