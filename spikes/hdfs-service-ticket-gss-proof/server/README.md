# Controlled DataNode GSSAPI proof patch

This excluded spike supports [Prove service-ticket-only GSSAPI for native HDFS with controlled DataNode changes](https://github.com/prisena/prisena/issues/776). It is **not** a production Hadoop fork, application dependency, completed cipher policy or general remote support. The owner separately authorized this finite prototype. Accepted ADR-0210/0213 bodies, application/root dependencies, wire generation and credential-vault implementation are unchanged.

## Exact patch scope

Only two original Hadoop 3.5.0 Java classes at commit `dbcc7cd797100e6b32cd84f85b53a5193a5f9af0` are compiled into the replacement JAR:

- `SaslParticipant`: add an explicit GSSAPI server factory taking the actual protocol/server name, safe implementation identity and unpublished-context disposal. The original default factories remain byte-for-byte outside that addition.
- `SaslDataTransferServer`: require a separately enabled finite GSS-only proof profile; derive protocol/server name from an explicit acceptor SPN matching the actual DataNode login UGI; perform the entire acceptor exchange under that UGI's `doAs`; enforce actual auth-conf and retain SASL streams. Replace its fixed two-evaluation exchange with a bounded completion loop. Refuse raw cipher options, handshake-secret/QOP overrides and plaintext/trusted/privileged bypasses.

`upstream/` preserves the complete original bytes of these **two** files, Apache headers included. `src/` contains their checked variants, `hadoop-3.5.0-gss.patch` is their exact diff and `source-inventory.json` binds original/checked/patch hashes. This finite copy is not a claim of complete Hadoop source inventory or adoption.

`DataXceiver`, `BlockTokenSecretManager`, `BlockPoolTokenSecretManager`, DelegationToken and base `SecretManager` are **not patched**. The build records original class hashes for the readBlock/token/MAC classes and refuses packaging them. Existing `readBlock` still requires the actual block token's pool/block/READ/expiry/password checks; no GSS identity replaces it. The stock caller passes null expected userId, so automatic GSS-principal-to-block-token-owner equality is not claimed.

## Explicit fixture configuration

Read from owned `hdfs-site.xml`:

```text
prisena.proof.dn.gss.enabled=true
prisena.proof.dn.gss.acceptor.principal=dn/localhost@PRISENA.GSS.PROOF
prisena.proof.dn.gss.allowed.clients=hadoop@PRISENA.GSS.PROOF,<exact reader principal(s)>
```

Use one to four exact synthetic client principals, no controls, at most 256 Java characters each. A GSS authorization identity must equal its authenticated peer identity and be in that finite set. Client GSS authzid is null: it defaults to that authenticated principal, **not** a serialized block-token identifier. The acceptor is the real configured DN principal, not `hdfs/0`; its full principal must exactly equal `UserGroupInformation.getLoginUser().getUserName()`.

Also require `dfs.block.access.token.enable=true`, secure Hadoop configuration, `dfs.data.transfer.protection=privacy`, nonprivileged DN transfer port, `dfs.encrypt.data.transfer=false`, empty `dfs.encrypt.data.transfer.cipher.suites`, and no trusted/secure-channel bypass. No global `HADOOP_SASL_MECHANISM` override is needed: this explicit server factory selects GSSAPI without changing NN TOKEN initialization. No custom crypto/SASL provider is added.

NN target SPN remains `nn/localhost@PRISENA.GSS.PROOF` through ordinary RPC KERBEROS/GSSAPI. DN target is `dn/localhost@PRISENA.GSS.PROOF`, i.e. host-based `dn@localhost` with the explicit realm. Worker service-ticket-only import, actual names, confidentiality/mutual flags, enctypes and no-TGT/no-KDC behavior belong to the paired native client proof; the presence of a GSS library is insufficient.

## Native DataTransfer wire contract

Use the existing four-byte SASL transfer magic and length-delimited `DataTransferEncryptorMessageProto`. No protobuf schema extension is made.

1. Client sends SUCCESS with its first GSS token (AP-REQ). Omit `handshake_secret` and `cipher_option` completely.
2. Server evaluates it and sends SUCCESS containing the next GSS/SASL token. The client evaluates a challenge and sends its resulting token, including an empty intermediate token where required.
3. Repeat until the client has produced its final protected SASL layer selection and considers itself complete. It still sends that final token.
4. Server verifies complete **auth-conf**, then sends a final SUCCESS with **empty payload, no cipher option**.
5. A client already complete validates this final empty acknowledgement without calling GSS step again. It then sends the normal original-token readBlock/create/write operations inside the established SASL protected streams. No raw AES/CTR stream replaces SASL.

The proof permits at most eight client frames/evaluations, each frame body at most 64 KiB, cumulative bidirectional frame bodies plus conservative five-byte delimiters at most 256 KiB, and a ten-second remaining socket deadline checked around each read/write/provider step. These are disposable fixture allowances, not production constructor/CPU/RSS policy; they do not preempt JDK/GSS computation or bound its internal allocation before a returned buffer is inspected.

`HandshakeFrameBounds` tests exact/one-less aggregate admission, max/oversized frames, noncanonical/overflow delimiters and refusal **before body read**; it opens no socket and constructs no DataNode. It is compiled separately and never packaged in the patch JAR. Runtime mutual auth, protected tamper/replay, principal mismatch, real valid/invalid block token, lost/stalled handshake and cleanup still require actual paired observations.

## Independent token MAC boundary

Hadoop 3.5.0 base `SecretManager` independently chooses its token-key/MAC algorithm. The upstream defaults are **HmacSHA1 and 64-bit generated keys**. That is separate from GSS/Kerberos record protection; switching GSS to AES does not change it, and block CRC32/CRC32C is not a MAC. Both BlockToken and DelegationToken managers inherit the base mechanism.

The new isolated cohort must put these official Hadoop settings in owned `core-site.xml` **before NN/DN JVM startup and before creating namespace/token keys**:

```text
hadoop.security.secret-manager.key-generator.algorithm=HmacSHA256
hadoop.security.secret-manager.key-length=256
```

No SecretManager/crypto source is changed. The patch reads only safe selected algorithm/key-length metadata and verifies a fixed **public** message/key vector through the actual `SecretManager.createPassword` path against JCA HmacSHA256; it refuses any other result. This check occurs at startup and on the GSS handshake thread. It outputs algorithm, key bit count, vector-verification boolean and digest length, never key/token bytes. It must be combined with actual NN-returned block-token password length and real unchanged DN validation; configuration or selected static fields alone are not every issuer's operational proof.

Primary sources: [SecretManager selection/createPassword](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/token/SecretManager.java#L73), [official defaults](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/resources/core-default.xml#L1059), [block-token validation](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/security/token/block/BlockTokenSecretManager.java#L403).

## Build and actual loaded-code proof

Use the self-contained controller from the checkout, passing an existing explicit local Unix Docker socket and fresh absolute output:

```sh
python3 spikes/hdfs-service-ticket-gss-proof/server/build_container.py \
  --docker-host "$LOCAL_DOCKER_HOST" --output /absolute/fresh/server-build
```

It verifies the exact cached linux/arm64 image, never pulls, overrides its entry point, and runs only the compiler with `--network none`, read-only source/root, a 64 MiB tmpfs, 768 MiB memory, two CPUs, 128 PIDs and a 120-second timeout plus ten-second kill-after allowance. A private empty Docker config and filtered environment remove inherited `DOCKER_*`; only its ownership-labelled compiler container is stopped/removed. No KDC/NN/DN is started. The `/opt/hadoop` and `/opt/java/openjdk` paths are contracts of this pinned image, not arbitrary Host prerequisites.

Inside that image, `build.sh OUTPUT COMPILE_COHORT_JSON` requires the controller's exact image cohort. It snapshots approved source and tests; binds image identity, java/javac/jar executable SHA values and all 328 explicit classpath JARs; and verifies test/source bytes before/after compilation. Directory classpath entries must contain no loose class files (nested JARs are loaded only through explicit JAR entries). Strict `--release 17 -Xlint:all -Werror` compilation, fixed-date packaging and eight frame checks produce an inventory of every class/JAR byte. Untouched class-resource and containing-JAR hashes have distinct fields. Source stability is checked again before the manifest is emitted.

The 2026-10-27 [rebuild audit](audit/rebuild-observations.json) records two independent clean network-none compilations with identical class and JAR bytes, matching the historical deployed JAR `8af4ebf0e1ab376309046c7084ea9817a7f6c492860a61ae5a96f6abbab8829a`. Both compiler containers/private configs were removed. It also retains the initial over-strict classpath guard failure; that failed compiler container was removed. This qualifies exact cached-image byte replay only. Reconstructing the image from its floating apt inputs, general toolchains and native/service acceptance are not proven. `history/audit-entry-20261027/` seals the previous build scripts before this audit; it is not a retroactive claim that the historical build captured these newly added inputs.

Prepend `prisena-hdfs-gss-patch.jar` to **only the owned DN process** via `HADOOP_CLASSPATH` and `HADOOP_USER_CLASSPATH_FIRST=true`. Actual daemon logs must contain `PRISENA_GSS_PROOF_V1` with both patched classes' code-source URL and class-resource SHA, actual acceptor fields, effective token-MAC vector result, completed round count, JDK GSS implementation and QOP. Compare those bytes to `build-manifest.json`; merely setting classpath is not proof of loaded code.

Stock Java DataTransfer uploaders retain the incompatible fixed exchange/naming. The fixture-admin operation therefore uses the paired controlled Rust GSS writer, not legacy/plaintext/trusted-bypass seeding and not an extra patched Java class. Stock negative controls remain separate exact artifacts. Source-only parser/build passes are not HDFS, confined Worker, UI, bundle, distribution or complete resource admission.
