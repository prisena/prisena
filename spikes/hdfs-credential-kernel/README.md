# HDFS native credential kernel: isolated slices

This excluded kernel is implementation work under the owner-accepted
[service-only controlled-HDFS route](../../docs/decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md).
It is outside the application Cargo graph. No root dependency, complete GSS
owner, Worker credential transport or application HDFS capability is admitted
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

The proposed next [scoped GSS interface](../../docs/research/hdfs-scoped-gss-interface-20261027.md)
attaches ownership to names/credentials/contexts and closes default
cache/mechanism/plugin paths. It is a source design, not implemented behavior.
Host KDC acquisition, complete source/credential/account fences and the real
four-lane Worker/native workflow require their separate qualification.

The [implementation plan](../../docs/HDFS_IMPLEMENTATION_PLAN.md) owns the
remaining stages. Keep the historical service-ticket proof and its immutable
source/artifact evidence separate from new qualified code. All test output is
private temporary build output; no credentials or services are used here.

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
