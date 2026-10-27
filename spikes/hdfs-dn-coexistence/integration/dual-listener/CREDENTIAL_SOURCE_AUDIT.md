# Captured DataNode acceptor source audit

This is a finite primary-source audit for the development derivative, not an
authentication or runtime result. The exact files, original Git blobs, local
modes and source-inventory references are recorded in
[source-inventory.json](source-inventory.json). Original notices are retained.
The cached Java17.0.18+8 source is context only; no shipping baseline is selected.

The additional unmodified SecurityUtil source at Hadoop commit
dbcc7cd797100e6b32cd84f85b53a5193a5f9af0 was retrieved by immutable official file
response. Its35,280 bytes, blob1b6db31e7eb1d2a7c8ef5c1b1b2a2462405b15b3 and
SHA-2568281733588d2e39de8ce444527fcaafc9493324d43c3da80fc1e6c995796f0c8
were verified. Its100644 mode/blob/size match the nonrecursive parent Git tree
already identified by the inventoried UGI. The additional original SunProvider
file is blob-bound and its100644 mode/blob/size match eight bounded nonrecursive
Git directory responses traced from the exact OpenJDK commit.
Neither file is a compiled overlay in this source tree.

## Capture and actual worker Subject

SecurityUtil.java319–336 returns early only in nonsecure mode, otherwise requires
the keytab, resolves the configured principal and calls UGI.loginUserFromKeytab.
The new pre-login policy excludes nonsecure mode, default principal selection,
_HOST and interpolation. UGI1130–1146 obtains the keytab login and sets the
global login user before return. The new DataNode captures that login once
immediately afterward and verifies Kerberos, keytab origin, no proxy and the
complete expected principal.

UGI.getLoginUser675–697 can lazily create a login when its global reference is
null. The source argument for the intended call's non-null branch is the
immediately preceding successful existing login. This relies on serialized
process startup: no foreign reset/replacement of the global UGI in between.
The public getter does not itself enforce that invariant. A complete qualified
bootstrap must establish it or supply a source-qualified non-acquiring capture
seam. The code does not claim a new no-acquisition proof under arbitrary global
mutation. No worker calls getLoginUser/getCurrentUser to select an identity.

UGI1936–1958 delegates doAs to SubjectUtil using its retained Subject.
PrisenaTransferService invokes the actual worker directly without installing
one; therefore the explicit doAs must be inside that actual worker. The new
worker covers credential creation, context creation, receiver use and finally
cleanup in the one retained scope. SubjectUtil.current supplies only a current
Subject observation for the checked principal/credential-sharing precondition.

## Exact acceptor acquisition path

Explicit principal-name OID1.2.840.113554.1.2.2.1 and explicit Kerberos mechanism
OID1.2.840.113554.1.2.2 avoid host-based name inference. Krb5NameElement91–94
selects KRB_NT_PRINCIPAL; PrincipalName468–480 avoids the host-based DNS branch
when that name type and realm are explicit.

GSSManagerImpl132–135, GSSCredentialImpl418–487, Krb5MechFactory110–141 and
Krb5AcceptCredential62–99 show explicit ACCEPT_ONLY creation. With
javax.security.auth.useSubjectCredsOnly=true, Krb5Util112–126 consults the current
Subject and does not take its GSSUtil.login fallback. No initiator, TGS or referral
acquisition appears in that examined acceptor-acquisition chain. That finite
source result is not complete provider/native/network closure.

GSSManagerImpl39–56 and ProviderList121–139 otherwise consult native/provider
configuration. SunProvider's original mapping binds the Kerberos OID to
sun.security.jgss.krb5.Krb5MechFactory. The new worker checks that finite selected
provider shape and explicitly places it first for this mechanism on its local
manager. ProviderList180–252 shows an explicit provider/mechanism failure throws
instead of selecting another provider. It neither changes global provider order
nor grants a production bundle origin/trust claim.

## Sharing and disposal

Krb5MechFactory65–86 and GSSUtil307–350 first search existing Subject
GSSCredentialImpl entries and can reuse their exact acceptor SPI. A newly
returned public wrapper therefore cannot by itself prove exclusive disposal
authority. The development worker refuses preexisting GSSCredential instances
under the public credential-set lock before constructing its own wrapper.
Complete Subject mutation/alias closure remains required; no keytab/TGT clone
or immutability is inferred from that check.

ServiceCreds87–135 retains Subject keytab/key references and may retain a TGT.
ServiceCreds216–236 and KrbApReq268–273 show lazy keytab reads/key-copy allocation.
ServiceCreds253–260 clears references without destroying shared Subject secrets.
The new source reads no key bytes and exports no key/credential handle, but
its real provider can allocate key material. Frame/session/thread caps are
neither allocation payment nor erasure evidence.

GSSContextImpl164–168,323–340 stores the explicit public credential and uses its
matching acceptor element. Disposal646–654 clears context references without
calling public credential.dispose. The worker therefore retains two distinct
owners. It disposes the public credential only after known context/receiver
disposal. A context-construction or disposal uncertainty is retained, stops the
group and cannot become account-zero or a clean shutdown. Hidden partial
provider failure closure, delegated/held roles, expiry, loading closure and all
outcome native funding remain unqualified.

No authentication, service, compiler, adverse test or stopped-source validation
was executed for this audit. Source retrieval was limited to the two named
official immutable context files and nine bounded nonrecursive mode responses.
