# Original source for normal NameNode startup frames

This finite, unmodified Apache Hadoop source inventory maps public frames from
an already recorded normal startup failure. It is outside the frozen normal
controller input set. It performs no compilation, authentication, service start,
variant or hostname-correction run, and grants no application acceptance.

The selected commit is `dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`.
[The inventory](source-inventory.json) binds exact file SHA-256, original Git
blob identity, size and mode. [Mode evidence](mode-evidence.json) retains complete
nonrecursive leaf trees and selected immutable directory-response facts. Original
[LICENSE](hadoop/LICENSE.txt) and [NOTICE](hadoop/NOTICE.txt) are copied from the
existing same-commit inventory and independently checked against its hashes and
Git blobs. The finite files are not complete dependency/native source closure or
source-to-vendor-binary equality; release/signature trust remains unverified.

[MetricsSystemImpl.java](hadoop/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/metrics2/impl/MetricsSystemImpl.java)
lines551–557 calls `InetAddress.getLocalHost().getHostName()`, catches `Exception`,
logs it and returns the fixed hostname `localhost`. The hostname exception is
therefore an observed warning path in this source, not proof of a propagated
NameNode constructor failure.

[HttpServer2.java](hadoop/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/http/HttpServer2.java)
lines508–511 evaluates a configured authentication-type value with an unchecked
`.equals(...)` call. There is no local-hostname lookup at that lambda line. The
builder defaults to prefix `hadoop.http.authentication.` at253–255 and exposes
prefix replacement methods at388–397. The exact caller below does not replace
that prefix. Therefore the value dereferenced at511 is
`hadoop.http.authentication.type`, not the hostname lookup result.

[NameNodeHttpServer.java](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/NameNodeHttpServer.java)
lines152–155 obtains the builder from `DFSUtil.getHttpServerTemplate`, and167
calls `build()`. The newly inventoried
[DFSUtil.java](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/DFSUtil.java)
`getHttpServerTemplate:1745–1808` passes the supplied Configuration, security
flag, SPNEGO principal/keytab keys and endpoints without invoking either prefix
setter. `getSpnegoKeytabKey:1596–1600` selects the configured Web authentication
keytab key when nonempty, otherwise the explicitly supplied default key.
The existing NameNode source calls this from
`startHttpServer:1097`, `initialize:906`, constructor1163 and factory1911.
The original NameNode constructor catches only `IOException` and
`HadoopIllegalArgumentException` in its initialization try; the wrapper receives
no NameNode handle when factory construction does not return.

The existing diagnostic frame arrays flatten selected symbols across both
private streams and multiple exceptions. They preserve neither exception-cause
association nor complete stack boundaries. Adjacent emitted `InetAddress` and
`HttpServer2` frames must not be treated as a demonstrated direct cause chain.
A changed container hostname might address the separately observed hostname
warning; these sources do not establish that it fixes the builder failure.

The separately inventoried same-commit `../config-upstream/core-default.xml`
lines3147–3148 supplies `hadoop.http.authentication.type=simple`. Its SHA-256 is
`aecc613c77518c78796748cdffd3e26a1e4a1ac6823311272ad6908e32f3b793`.
The fixture deliberately uses `Configuration(false)` and its explicit generator
omits this key, so that default resource does not supply the missing value.
The original Configuration source documents the false flag at817–822 and
branches on it at3074–3083. This source mapping supports the unchecked-null
explanation of the observed builder line; it does not identify every retained
thread or claim complete provider/native source closure.

A minimal proposed normal-fixture correction is to specify only
`hadoop.http.authentication.type=kerberos` explicitly, preserving the already
selected HTTPS/SPNEGO intent and current hostname/deadlines. `kerberos` keeps the
`initSpnego` branch at513–518, which reads the selected principal/keytab at
1420–1430. `simple` is an upstream default fact, not a recommended bypass for
this secure fixture. No setting is changed or run by this source inventory;
a fresh reviewed normal run must establish the actual result.


The subsequent normal C startup reached servlet-filter initialization and emitted
public `KerberosAuthenticationHandler.init:148` and`:215` frames. This is a
separate source path from the builder's missing-type dereference. The exported
symbols remain flat, so exception-cause ordering is not inferred from adjacency.
The exact source at148 rejects an absent or empty `kerberos.principal`;215 wraps
that initialization exception. Keytab presence/path checks occur later at150–156,
and wildcard keytab enumeration later still at162–166.

The complete finite initializer chain is now inventoried:

- `DFSUtil.getHttpServerTemplate:1751–1769` installs the HDFS
  `AuthFilterInitializer`.
- [AuthFilterInitializer](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/web/AuthFilterInitializer.java)
  fixes its prefix to `hadoop.http.authentication.` at38–44, copies only those
  prefixed authentication properties, and at63–66 registers `AuthFilter`.
- [AuthenticationFilterInitializer](hadoop/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/AuthenticationFilterInitializer.java)
  strips the supplied prefix at66–76 and resolves an explicitly supplied
  `kerberos.principal` at78–88. It does not inherit the separate `dfs.web.*`
  or NameNode internal-SPNEGO role settings.
- [AuthFilter](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/web/AuthFilter.java)
  extends `ProxyUserAuthenticationFilter` at36 and supplies no alternate init
  or property remapping. Its WebHDFS delegation-token request branch is not
  invoked or adopted by this source inventory or native HDFS fixture.
- [ProxyUserAuthenticationFilter](hadoop/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/authentication/server/ProxyUserAuthenticationFilter.java)
  delegates to `AuthenticationFilter.init` at54–57.
- [AuthenticationFilter](hadoop/hadoop-common-project/hadoop-auth/src/main/java/org/apache/hadoop/security/authentication/server/AuthenticationFilter.java)
  initializes the selected handler at157–180/189–194.
- [KerberosAuthenticationHandler](hadoop/hadoop-common-project/hadoop-auth/src/main/java/org/apache/hadoop/security/authentication/server/KerberosAuthenticationHandler.java)
  requires the two exact properties `kerberos.principal` and `kerberos.keytab`
  at80/86/146–156. Their values have no application-specific default here.

`HttpServer2.initializeWebServer:825–830` runs these initializers on a copied
Configuration. The later builder `initSpnego` call supplies its own separate
parameter map at1413–1431. Its explicit NameNode/`dfs.web.*` principal and keytab
do not populate the already registered HDFS `AuthFilter` map. The separately
inventoried
[ProxyUserAuthenticationFilterInitializer](hadoop/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/authentication/server/ProxyUserAuthenticationFilterInitializer.java)
also uses the same core prefix, but DFSUtil replaces that generic initializer
with the HDFS initializer in this selected path.

The minimal valid proposed C follow-up is the required credential pair under
that existing core prefix:

```
hadoop.http.authentication.kerberos.principal=HTTP/localhost@PRISENA.DUAL.NORMAL
hadoop.http.authentication.kerberos.keytab=/state/fixture/HTTP.keytab
```

These are explicit references to the same finite fixture HTTP principal/keytab
already created; they do not add a role, wildcard, default credential source or
remote endpoint. Adding only the principal would leave the next required keytab
property absent in this source path. Existing HTTPS, type=kerberos, native
RPC/data privacy and all other settings remain outside this source import.
This is a source-supported diagnosis and proposed configuration correction;
this inventory does not run or verify the correction. The caught metrics hostname
warning remains separately non-fatal in the selected metrics source.


`KerberosAuthenticationHandler:179–185` calls the global KerberosName rules and
rule-mechanism setters only when `kerberos.name.rules` or
`kerberos.name.rules.mechanism` is present in that handler's Properties.
The selected initializer copies the core HTTP prefix and proxy-user settings;
it does not copy `hadoop.security.auth_to_local` into those handler fields.
The proposed pair adds neither name-rules field and leaves the existing explicit
core auth-to-local mapping unchanged. This proves that the two new fields do not
trigger those handler setters; the complete UGI/HadoopKerberosName global-state
implementation is outside this finite source import.


The subsequent normal D startup reached storage-image loading and emitted the
public `FSImage.recoverStorageDirs:394` frame. The selected
[FSImage.java](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSImage.java)
reads image/edit URI sets at232–233 and at245 calls `recoverStorageDirs`.
That method calls `StorageDirectory.analyzeStorage` at389 and throws at394
specifically for `StorageState.NON_EXISTENT`. `NOT_FORMATTED` is a separate
branch at396–397; an entirely unformatted namespace instead reaches253–255.
Thus the recorded394 frame is not itself evidence of the generic unformatted
error, nor does it expose the failed directory path.

The exact selectors in
[FSNamesystem.java](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSNamesystem.java)
show the configuration difference. `getNamespaceDirs:1694–1695` reads the image
key through `getStorageDirs:1712–1740`. For any missing storage key outside IMPORT,
1736–1738 returns the explicit `DFS_NAMENODE_EDITS_DIR_DEFAULT` constant.
`getNamespaceEditsDirs:1785` adds that already nonempty result to its set; the
empty-set image-directory fallback at1793–1796 therefore does not apply on this
missing-key path. This source import identifies the constant reference and
branch without claiming to have observed its resolved runtime path.

The independently inventoried same-pin `../config-upstream/hdfs-default.xml`
lines493–494 instead defines `dfs.namenode.edits.dir=${dfs.namenode.name.dir}`.
The fixture formatter runs the original NameNode main with the private CONF
first in its explicit classpath; NameNode main1976 passes null configuration,
and factory1852–1853 selects HdfsConfiguration. NameNode format1387–1400 selects
image and edits separately with these same selectors. The normal service wrapper
passes a default-free Configuration with only the two private site XMLs. The
fixture explicitly sets name.dir but omits edits.dir, so one cannot equate those
two configuration-selection paths merely because the format child exited0.

[Storage.java](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/common/Storage.java)
`analyzeStorage:641–643/659–697` returns NON_EXISTENT when a root is missing
outside FORMAT/HOTSWAP, is not a directory, is not writable under FileUtil's
check, or raises SecurityException. FORMAT may create the root at680–684.
The source thus supports a storage-selection discrepancy as the first hypothesis;
it does not exclude an actual inaccessible root, because the sanitized public
result did not retain that path or a directory-state observation.

The minimal proposed valid-fixture alignment is one explicit setting:

```
dfs.namenode.edits.dir=file:///state/fixture/namenode
```

This uses the already explicit image directory and matches the upstream XML
relationship for this one owned NameNode. It changes neither formatter API nor
wrapper default-resource policy, credentials, endpoints, hostname or deadlines.
It is a source-supported candidate requiring a fresh reviewed normal result;
this source inventory does not apply or execute it.


The missing-key selector is also used for the required-edits list at
`FSNamesystem.getRequiredNamespaceEditsDirs:1705–1708`. The same source's
`checkConfiguration:783–787` explicitly skips any required URI equal to
`DFS_NAMENODE_EDITS_DIR_DEFAULT` before checking membership in selected edits or
shared directories. It therefore does not reject the proposed explicit private
edits directory on that default-required entry alone.

The actual consumer in
[FSEditLog.java](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/FSEditLog.java)
likewise adds no extra URI from that required set. Its constructor252–264 copies
the supplied edits directories. `initJournalsForWrite:267–273` passes that list;
`initJournals:288–309` iterates only the selected list and checks the required set
with `.contains(u)` at297–298 to mark each existing journal. It does not iterate
or open additional default-required URIs. These two explicit source facts
counter the proposed required-default membership objection. No
`dfs.namenode.edits.dir.required` addition follows from this review. The result
still does not prove the actual D failed directory or a successful corrected run.


Normal E reached both public CREATE-return markers, then the parent's one-shot
DN listener-set predicate refused before preserving the DN socket snapshot.
Only the NN set was retained. This supplies no actual extra/missing DN port
value. Its cleanup recorded STOP pipe sends and actual NN/DN exit0; the cleanup
path did not consume or retain STOP-return markers. Those markers are therefore
not an observed acceptance fact for E.

The selected
[DatanodeHttpServer.java](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/web/DatanodeHttpServer.java)
constructor starts an internal Jetty listener unconditionally. At112–120 it
reads the internal-proxy port with default0, creates `http://localhost:<port>`
and uses find-port behavior; at132/140–141 it builds, starts and obtains the
actual connector address. This occurs before the HTTP/HTTPS policy branches
at152/201, so HTTPS_ONLY does not remove that internal listener. The Netty HTTPS
listener is separate, and its public start302–332 waits for bind completion.
The original hdfs-default XML149–153 describes the internal-proxy port as0,
selecting an available port at runtime. No actual E port is inferred from that
source/default fact.

The already controlled DataNode source calls its HTTP constructor/start in
`startInfoServer:1528–1529`, before constructor completion. Its transfer sockets
are bound at1702; both acceptors start at647 before first NN refresh649.
The factory3434 additionally calls daemon startup;3285 requires the enabled
group running and3291 starts IPC before the wrapper prints CREATE-return.
Thus source-based expected endpoint accounting, especially the internal Jetty
listener, ranks ahead of an assumed delayed transfer bind. It does not prove
which listener E actually lacked or added.

[BPServiceActor.java](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/BPServiceActor.java)
retains original upstream Git mode100755. It is source material and is not
executed by this import. `retrieveNamespaceInfo:258–273` repeatedly calls
versionRequest and catches transient I/O/timeout. At275–278, absence of namespace
info after shouldRun becomes false throws the shutdown-before-connect error.
The observed278 frame therefore is not the original versionRequest262 failure
site; parent-triggered cleanup while handshake is pending is a valid explanation.
No RPC authentication or registration root cause follows from the flat symbols.

The minimal next proposed observation is to retain the already bounded,
PID-owned DN socket snapshot before the existing exact predicates, keeping every
expected port, deadline, configuration and success predicate unchanged. An
explicit internal-proxy port would require a separately reviewed cohort and
actual endpoint proof; it is not applied or adopted by this source inventory.


Normal G passed the exact NN and five DN IPv4 loopback listener predicates,
then refused the ordinary public client write. Its bounded public DN symbols
include `RoundRobinVolumeChoosingPolicy.chooseVolume:124/:93` and the real stock
DataXceiver write path. This is a nominal finite-fixture configuration diagnosis,
not a disk-pressure, stress, malformed-input or resource-failure experiment.
No raw authentication/service logs are read or exported by this source import.

The exact
[RoundRobinVolumeChoosingPolicy.java](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/fsdataset/RoundRobinVolumeChoosingPolicy.java)
uses the configured additional-space value or its Java default at62–65.
It chooses a volume only when `availableVolumeSize > blockSize +
additionalAvailableSpace` at110–114. A full loop without an eligible volume throws
at124; the no-volume case is separately at82–84.

The original
[DFSConfigKeys.java](hadoop/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/DFSConfigKeys.java)
lines1220–1225 defines the exact key
`dfs.datanode.round-robin-volume-choosing-policy.additional-available-space`
and the Java default `1024L * 1024L * 1024L`, or1073741824 bytes.
This matters for `Configuration(false)`: the Java fallback applies even without
loading the matching hdfs-default XML2757–2758. The original constant source
retains upstream Git mode100755 and is not executed by this inventory.

The fixture's frozen state tmpfs total ceiling is402653184 bytes (384MiB),
already below the default1GiB additional-space requirement before counting the
requested block. The actual volume available-byte observation was not retained.
The source and finite-cap mismatch support a configuration correction but do not
invent an observed free-space measurement or promise a corrected run succeeds.

The root-selected minimal valid-fixture candidate is one explicit positive
headroom setting:

```
dfs.datanode.round-robin-volume-choosing-policy.additional-available-space=67108864
```

This keeps64MiB additional headroom and the real strict space predicate; it does
not disable the check, increase state/memory/log caps, change the volume chooser,
change block-token/storage/checksum handling, or alter authentication/privacy.
The normal oracle is346300 bytes and remains the same fixed read-only input.
This finite private-fixture value is not a production-cluster policy adoption.
The source import does not apply the setting or run the next normal cohort.
