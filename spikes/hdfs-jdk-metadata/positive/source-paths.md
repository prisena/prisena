# Exact source selection paths for a later normal GSS fixture

Current status: source review only. Every JDK source cited here belongs to the
59-file,1037266-byte [finite inventory](source-inventory.json), exact official
commit20a272cada273ceeec432dc027ddb62a93304143. Sources are unchanged and retain
original headers. These direct selection paths do not qualify the entire JDK,
cryptographic/JNI/plugin/loader closure, Temurin source equivalence, allocation
bounds, runtime behavior, authentication or application adoption. The new
metadata case is still absent in the separately frozen parent phase-A sources.

## Public factory and explicit credential selection

1. [GSSManager.java](upstream/src/java.security.jgss/share/classes/org/ietf/jgss/GSSManager.java):151–153
   creates `GSSManagerImpl`.
   [GSSManagerImpl.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/GSSManagerImpl.java):40–56
   reads `sun.security.jgss.native`; a later launch must exclude an ambient true
   value. Its132–153 methods create/wrap the explicit single-mechanism credential
   and public context. No provider-order operation is required.
2. [ProviderList.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/ProviderList.java):124–145
   uses the current `Security.getProviders()` when native mode is false; its
   180–244 factory search still depends on the actual installed configuration.
   [SunProvider.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/SunProvider.java):74–91
   maps the standard Kerberos OID to `Krb5MechFactory`. This is a source mapping,
   not proof of the provider actually selected in a later VM. Freeze the installed
   security configuration and observe the actual class/module origins without
   adding/reordering providers or private exports/reflection.
3. [GSSCredentialImpl.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/GSSCredentialImpl.java):66–74/418–480
   with explicit name/OID/INITIATE_ONLY or ACCEPT_ONLY requests one element.
   The extra opposite-usage acquisition is conditional on INITIATE_AND_ACCEPT,
   which this fixture does not select. Avoid the default-mechanism array overload.
   [Krb5MechFactory.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/krb5/Krb5MechFactory.java):110–141
   searches Subject credentials then selects the appropriate init/accept factory;
   186–209 avoids its null-credential acquisition when passed the explicit element.
4. [Krb5NameElement.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/krb5/Krb5NameElement.java):70–94
   with principal OID1.2.840.113554.1.2.2.1 uses KRB_NT_PRINCIPAL directly.
   [PrincipalName.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/PrincipalName.java):397–483
   parses a full supplied realm; its InetAddress/host-canonicalization branch is
   KRB_NT_SRV_HST. Select complete fictional names and the explicit Kerberos OID
   at public name creation, not host-based or enterprise name types. No DNS
   closure for arbitrary names is claimed.

## Instance-local JAAS and named Subject/keytab paths

[LoginContext.java](upstream/src/java.base/share/classes/javax/security/auth/login/LoginContext.java):245–281/506–527
uses its supplied nonnull Configuration; null would use global configuration.
A nonnull CallbackHandler avoids default-handler loading at519–520. Use two
fresh explicitly supplied Subjects, per-instance configuration with one exact
REQUIRED module, and a no-prompt handler. Never install global configuration.
[Subject.java](upstream/src/java.base/share/classes/javax/security/auth/Subject.java)
contains the public `doAs` implementation; no internal fabricated Subject or
credential implementation is selected.

[Krb5LoginModule.java](upstream/src/jdk.security.auth/share/classes/com/sun/security/auth/module/Krb5LoginModule.java):460–493/540–544/640–764
parses the explicit options, permits a principal-property override, conditionally
uses ticket caches, and chooses a named bound keytab when principal/file are
supplied. Future fixture options must exclude ticket cache, prompting, global
refresh, shared-password reuse and debug, and exclude overriding properties.
The keytab initiator calls builder.action; isInitiator=false does not. Commit
1075–1120 adds TGT only for the initiator and the bound KeyTab when storeKey=true.
Normal client AS/TGT acquisition is intentional, not a metadata-query side effect.

[Public KeyTab.java](upstream/src/java.security.jgss/share/classes/javax/security/auth/kerberos/KeyTab.java):160–168/220–235
requires nonnull explicit principal/file and later passes that file to the
internal snapshot. [Internal KeyTab.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/internal/ktab/KeyTab.java):142–168
uses its default-keytab branch only for null; its285 onward selects service keys.
This prevents selecting the default path in this finite caller design; it is not
an allocation/cache-lifetime, key-erasure or malformed-keytab qualification.

[Krb5Util.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/krb5/Krb5Util.java):85–103/112–126
searches the current Subject via
[SubjectComber.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/krb5/SubjectComber.java),
with JAAS fallback only when Subject credentials are unavailable and
useSubjectCredsOnly=false. [GSSUtil.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/GSSUtil.java):264–276
makes explicit true select Subject-only behavior for this caller. The fixture
must pass explicit names/credentials and true, not rely on fallback or defaults.
[Krb5AcceptCredential.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/krb5/Krb5AcceptCredential.java):70–100
gets that named ServiceCreds; [ServiceCreds.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/krb5/ServiceCreds.java):87–135
selects Subject principals/KeyTabs/keys/TGT. A fresh acceptor Subject with only its
named KeyTab does not select an unbound or TGT-based service credential.

[Krb5InitCredential.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/krb5/Krb5InitCredential.java):160–197/350–389
gets the Subject TGT and copies its proxy association. A normal fresh fixture
TGT is required; never insert a proxy or captured ticket.
[Krb5ProxyCredential.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/krb5/Krb5ProxyCredential.java):123–141
returns the initiator unchanged when its proxy is null. This is no generic
impersonation prohibition or full credential-acquisition proof.

## Explicit config, normal AS/TGS and replay protection

[Config.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/Config.java):188–242/866–880
selects a supplied java.security.krb5.conf; use a prevalidated exact private file,
not native defaults or process-wide refresh. Its1236–1273 uses the realm's kdc
entry before DNS; libdefaults dns_lookup_kdc=false/dns_lookup_realm=false and a
literal127.0.0.1:highport endpoint make the selected lookup explicit.
[KdcComm.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/KdcComm.java):140–162/217–262/283–340
selects configured endpoints, retries/timeouts and parses the explicit port.
The later controller must separately impose a real child/outer deadline; these
settings are not provider allocation or full network bounds.

[KrbAsReqBuilder.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/KrbAsReqBuilder.java):119–140/264–280/334–377/494–498
holds the explicit keytab and performs normal AS/preauthentication exchanges.
Ordinary KDC preauthentication challenge handling is part of healthy setup; do
not inject failed-authentication sequences or count setup failure as feature RED.
[KrbAsReq.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/KrbAsReq.java)
and [KrbAsRep.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/KrbAsRep.java)
are included for the direct request/reply path, not as proof of all cryptographic
implementations. Enctype configuration remains a request until actual role
observations support it; the new context20/32 observation exists only in GREEN.

[Krb5Context.java](upstream/src/java.security.jgss/share/classes/sun/security/jgss/krb5/Krb5Context.java):702
intentionally obtains the service ticket through
[Credentials.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/Credentials.java),
[CredentialsUtil.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/internal/CredentialsUtil.java):164–170/321–343,
and [KrbTgsReq.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/KrbTgsReq.java):214–236.
The source has referral/fallback branches; do not describe same-realm names alone
as proof they are all closed. A proposed later launch may explicitly select the
source-supported sun.security.krb5.disableReferrals=true (Config:75–82), with
canonicalize=false and complete fixed realm names. Builder:429–431 and
CredentialsUtil:331 then select the non-referral path. Root must freeze those
exact options before authentication; no such VM was launched here.

[KrbApReq.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/KrbApReq.java):59/325
performs normal replay-cache check/store.
[ReplayCache.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/internal/ReplayCache.java):39–59
selects [MemoryCache.java](upstream/src/java.security.jgss/share/classes/sun/security/krb5/internal/rcache/MemoryCache.java)
when the replay-cache property is absent. Preserve that normal VM-private check;
“no caches” excludes ambient credential caches, not replay protection. Never
select none or conduct replay/order/tamper cases. The inspected DflCache source
is retained context only and is not selected. No cache erasure/bounds claim follows.

The remaining native tool foreground/loopback/private-input choices are separate
from this JDK selection review. Installed manpages were absent in the actual
[tool-only evidence](tool-verification.json); version-bound official tool source,
distribution delta review and a separately reviewed normal-fixture controller
must precede any authentication/service execution.
