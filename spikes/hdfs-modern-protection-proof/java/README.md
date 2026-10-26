# Java SASL/provider probes for the modern HDFS proof

Run only in the exact cached Hadoop 3.5.0/Temurin 17 fixture image, network
disabled, with an owned writable output directory and explicit dummy Kerberos
configuration. No real credentials or cache/keytab files are inputs. The
probe creates no sockets and never initiates GSSAPI authentication.

```sh
bash /probe-source/run.sh /probe-output
```

The runner obtains the actual Hadoop classpath with
`/opt/hadoop/bin/hdfs classpath --glob`, compiles with `javac -Xlint:all -Werror`,
and limits each JVM heap to 128 MiB. The container owner supplies total timeout,
CPU/memory/output limits and cleanup. Source can be mounted read-only; compiled
classes/results go only beneath the supplied output directory.

`providers` enumerates actual registered providers and factories, including
their advertised mechanisms under requested `auth-conf` properties. Enumeration
alone does not prove authentication or absence of all possible extensions.

`handshake MECHANISM [QOP] [CIPHER]` actually attempts client/server creation
and bounded synthetic in-memory negotiation. It records selected mechanism,
QOP, cipher metadata, exact-payload round trip and a changed protected-message
outcome. No password, challenge, response, digest or payload bytes are emitted.
GSSAPI is deliberately skipped because it needs separately authorized Kerberos
credentials and does not establish the selected TOKEN-only Worker route.

The synthetic DIGEST control requests legacy `3des` explicitly. Its success
is labelled `modernAdmission: false`. A configured mechanism that lacks a
matching client/server or cannot negotiate `auth-conf` is not a modern pass.
The runner also tries an auth-only CRAM control to distinguish provider presence
from privacy capability.

Cipher metadata reflection reads only the known `negotiatedCipher` field on
synthetic participants. The `--add-opens` flag is a probe-only observation aid,
not a proposed production JVM permission. Failure to observe it is reported.
No key-length guarantee is inferred from `Sasl.STRENGTH` or a cipher label.

`hadoop-factory MECHANISM` records actual Hadoop TOKEN and DataTransfer factory
selection in a separate JVM under an explicit process-local synthetic override,
then attempts reflected DataTransfer participant creation with `auth-conf`.
Hadoop 3.5.0 DataTransfer uses `SaslMechanismFactory`; it is **not hardcoded to
DIGEST-MD5**. An override selecting a name does not install its provider or
prove HDFS interoperability. No production mechanism/architecture is selected.
