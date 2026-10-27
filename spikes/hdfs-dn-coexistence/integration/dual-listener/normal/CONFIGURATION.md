# Normal-only local configuration preparation

The [generator](configuration.py) is authored, unexecuted source. It performs no
operation at import time. Invocation requires the complete fixed input/cohort
review; no KDC, credential, TLS key, storage directory or listener was created by
this preparation. This is an excluded development fixture, not deployable cluster
configuration or application HDFS adoption.

The intended cohort uses one explicitly selected UID0 in an owned read-only-root,
cap-drop-ALL, network-none container. It needs no user switch or privileged bind.
All four explicitly generated Kerberos identities map to the fixture-only root
HDFS namespace owner, allowing the normal writer to create only its fresh test
path. This is a controlled local identity simplification, not production identity,
ACL, multi-user or cluster-administration acceptance. Services run in separate
JVMs and do not reset each other's login UGI.

All generated storage, keytab, TLS and configuration paths are under private tmpfs state. The
parent must supply a fresh64-hex-character TLS password through its private
process memory. The password file and XMLs are0600; directories are0700. The
return contains file paths, lengths, modes and SHA-256 only. Raw XML, keytabs,
passwords and tokens must not be exported. Directory removal is not erasure.

The Kerberos realm is fixed and local. Its profiles permit only enctype20 and
explicit loopback KDC lookup. NN, DN, HTTP and the ordinary/GSS test consumer
receive distinct explicit keytabs. The DN alone loads the controlled module pair
and derivative. RPC/data protection is privacy, block-token secret generation is
HmacSHA256/256, and HTTPS_ONLY uses a fresh private TLS store. Configuration and
successful ordinary reads alone do not prove actual NN GSS key metadata.

NN RPC is19100; stock DN transfer19966; GSS transfer19968; DN IPC19967; NN/DN HTTPS
are19971/19965. Every bind is loopback. The NN still advertises the stock transfer
endpoint. Both NN URI and RPC address use127.0.0.1 with the explicit nn/localhost SPN.
An unverified WebHDFS-enable property was removed before execution; no disabled
HTTP API claim is made. The clients use the native HDFS RPC/transfer path.
The GSS consumer needs the explicit exact stock-to-GSS mapping and
SPN; no endpoint arithmetic or fallback is allowed.

The exact official references are [HDFS defaults](config-upstream/hdfs-default.xml)
and [core defaults](config-upstream/core-default.xml), at the same Apache commit
as the derivative. Their source inventories retain exact Git blob/mode facts.
HDFS defaults are actually100755 and core defaults100644. The earlier assumption
that the HDFS XML would be0644 was rejected before import and corrected against
the actual parent tree; original bytes and modes are preserved.

The DataNode uses the shared core key ipc.server.listen.queue.size; this fixture
sets32, inside the derivative's1..128 bound. A proposed DataNode-specific backlog
key was removed by static source/reference inspection before any execution.
Actual initial handshake/read/write timeouts are10s and keepalive5s; the
immutable GSS adapter also enforces the allowed read range. Domain sockets and
short-circuit data are disabled explicitly. Caps and timeouts supply containment,
not complete JVM/native allocation funding or an interruptibility guarantee.

The staged controller still needs exact source/artifact/tool/configuration
freezes, compile controls, PID-owned listening evidence, real block-token/storage
reads and checksum comparisons, public normal stop returns, actual child waits,
private-state cleanup and owned Docker cleanup. No normal result replaces the
separately stopped validation or full credential/source/Reader/native gates.
