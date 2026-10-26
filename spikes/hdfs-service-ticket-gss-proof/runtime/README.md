# Service-ticket-only GSS runtime prototype

Task: [Prove service-ticket-only GSSAPI for native HDFS with controlled DataNode changes](https://github.com/prisena/prisena/issues/776).
This standalone prototype changes no application/root dependency graph or accepted ADR.

## Finite experiment

1. Use the exact cached ARM64 Hadoop 3.5.0 / Temurin 17.0.18+8 fixture image.
   Start a fresh synthetic realm/namespace in one owned container, volume and
   owned Docker bridge. Publish only the explicit loopback ports below.
2. Generate only AES-SHA2 keys (etypes20/19) for the KDC/TGT and exact service/
   client identities. Keep service keys in the owned volume; export reader,
   denied and separate fixture-admin keytabs only into the Host-only directory.
3. Let the native Host acquire MEMORY credentials, transfer only exact NN/DN
   service credentials through bounded private IPC, and inspect the Worker's
   unique MEMORY cache. Worker gets no Host directory/TGT/keytab/KDC grant.
4. Run stock DataTransfer GSS controls with the original two-class implementation.
   Name/Subject/fixed-exchange failures must be labelled by what actually ran.
5. Compile only the reviewed two Java class roots in a separate networkless
   read-only container. Mount its exact JAR before stock JARs only for the DN.
   Preserve mutual authentication, required auth-conf and readBlock token checks.
6. Use the native fixture-admin writer, with the same GSS privacy route, to seed
   only the copied bounded Parquet oracle. Then retain the same owned namespace
   for stock/patched comparisons. No legacy or plaintext setup fallback.
7. Native reads compare known ranges across a65536-byte block boundary. Controls
   cover missing/wrong/expired exact service credentials, wrong endpoint/SPN,
   denied identity, bad block token, tamper/replay/order, inadequate protection,
   deadline/cancellation and scoped resource/drain observations.
8. Record source/image/patch/class/config/negotiated identities and actual case
   status. After the root finishes, remove only owned services and generated
   secrets; preserve sanitized evidence. No UI/app/bundle acceptance follows.

## Frozen endpoint and credential contract

- Realm: PRISENA.GSS.PROOF.
- NN: hdfs://localhost:19100, SPN nn/localhost@PRISENA.GSS.PROOF.
- DN: localhost:19966, SPN dn/localhost@PRISENA.GSS.PROOF.
- KDC: localhost:61188 TCP/UDP.
- Host-only principals: hadoop@realm (fixture admin), reader@realm, denied@realm.
- Explicit Host profile points only at the fixture KDC. Worker profile uses
  the same realm/enctype restrictions, disabled DNS discovery, and127.0.0.1:9
  as an unusable KDC. Its presence alone does not prove no fallback; confinement
  and actual native observations own that result.
- Host keytabs live only under the0700 runtime/host-only directory. The Worker
  profile is a separate runtime/worker-input/krb5.conf; grant it individually.
- Canonical Parquet is copied unchanged:346300bytes, SHA256
  78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588.
  Target:/prisena-tests/service-ticket-gss/proof.parquet; blocksize65536.

Enctypes20/19 are documented by both MIT1.20 and Java17; actual negotiated
reply/ticket/session types must be measured separately.
[MIT enctype controls](https://web.mit.edu/kerberos/krb5-1.20/doc/admin/enctypes.html),
[Java17 supported types](https://docs.oracle.com/en/java/javase/17/security/kerberos-5-gss-api-mechanism.html).

## Exact base and Java changes

Image: sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775.
Official base digest:sha256:41b5460a5206e469b9e77331500ca574abc4490d3785b42652473a919484c224.
Hadoop3.5.0 source:dbcc7cd797100e6b32cd84f85b53a5193a5f9af0.
Temurin17.0.18+8; fixture MIT KDC package1.20.1-6ubuntu2.10.

The sibling server/ owner controls only SaslParticipant and
SaslDataTransferServer plus their generated inner classes: explicit DN acceptor,
UGI Subject, finite generic SASL exchange and full protected streams. DataXceiver,
BlockTokenSecretManager and SecretManager stay unpatched and are byte-inventoried.
No Java client patch is approved; fixture seeding is assigned to the native
prototype writer. Build.sh uses the exact image classpath/compiler, not Maven.

Both daemon configurations select HmacSHA256 with256-bit token keys before
SecretManager initialization. Configuration is not proof: distinguish actual
selected generator/public-vector observations, NN-issued block-token password
length and genuine untouched readBlock verification. GSS enctypes, HDFS token
MAC and CRC are separate evidence.

Patch mode enables these explicit keys only:
prisena.proof.dn.gss.enabled,
prisena.proof.dn.gss.acceptor.principal,
prisena.proof.dn.gss.allowed.clients.
Its GSS factory does not require a global TOKEN-mechanism override. Stock-gss
mode sets HADOOP_SASL_MECHANISM=GSSAPI only in the DN process as the stock
configuration control; NN stays unchanged.

## Runtime commands and bounds

Prepare from repository root:

```sh
python3 spikes/hdfs-service-ticket-gss-proof/runtime/prepare_runtime.py
python3 spikes/hdfs-service-ticket-gss-proof/runtime/launch.py \
  --runtime-root <printed-owned-root> --mode stock-gss
```

After the exact approved patch build is frozen:

```sh
python3 spikes/hdfs-service-ticket-gss-proof/runtime/launch.py \
  --runtime-root <same-owned-root> --restart --mode patched \
  --patch-jar <exact-owned-build>/prisena-hdfs-gss-patch.jar
```

The controller checks the immutable cached image, ownership labels and only
the two permitted class roots. It never pulls/builds images or touches user
Docker config. A private empty config and explicit Docker socket are used.
The root filesystem and source/fixture/patch mounts are read-only, with one owned
writable volume and128MiB temporary filesystem. Services have2GiB memory,2CPUs,
512PIDs,16MiB per-file limit and3600-second lifetime. Published ports bind127.0.0.1.
The distinct container hostname plus IPv4 preference avoids the prior Hadoop
localhost multi-connector thread issue. No system DNS/Kerberos file is modified.

Initial live runtime:
/private/tmp/prisena-hdfs-service-ticket-proof-20261026.71p2qr4k.
Owned container/volume/network:
prisena-hdfs-service-ticket-71p2qr4k.
contract.json carries exact Host/profile/fixture paths and current-launch.json
records the current source/configuration launch. No secrets are written here.
Fresh KDC principal metadata confirms only AES20/19 keys; actual native read/
stock/patch/negotiated-protection observations are still pending at scaffold time.

## Observed scaffold corrections

The initial internal Docker network kept all four requested publications empty
and all three Host TCP endpoints refused connections, although daemon AES20
AS/TGS and NN/DN registration worked inside the container. Its logs and failure
record remain in observations. Only that owned network was replaced with a
normal owned bridge, retaining explicit127.0.0.1 publications. All three Host
TCP endpoints then accepted connections. This makes no server-egress-isolation
claim; the native Worker's endpoint confinement remains a separate proof.

Final source patch ff02e74dd95a3a3b532d28e2210c4ab7a2b9a7a56245b997f9a7e67c05f7e61e
compiled from a frozen snapshot with strict javac and eight frame checks. Its
JAR SHA256 is8af4ebf0e1ab376309046c7084ea9817a7f6c492860a61ae5a96f6abbab8829a.
The deployed daemon emitted actual patch origins/class hashes plus HmacSHA256,
256-bit generator/public-vector verification and32-byte public-vector output.
Those startup observations do not alone establish native records or a real
NN-issued block token. An earlier non-final compilation is never deployed or
used as the final source cohort.

The nonsecret patch directory/JAR is0755/0644 below the0700 private runtime so
the nonroot daemon can read it. The first patched launch recorded scaffold-file
hashes at launch completion; no immutable executed controller snapshot was
captured for that phase. Subsequent launches snapshot public scaffold inputs
before side effects. Patch source/build/class/JAR identity is independently
checked and observed in the daemon.
