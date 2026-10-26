# Isolated Elytron SCRAM provider/callback probe

This extends the modern-protection investigation without changing the original
stock-provider records, application dependencies or accepted policy. Only exact
published Elytron 2.6.0.Final runtime dependencies may be supplied; their published
POM closure, versions, URLs, sizes and SHA-256 identities are recorded separately.
No production cryptography, TLS transport, HDFS plugin or protocol is implemented.

Run in the exact cached Hadoop 3.5.0/Temurin 17 image, with network disabled,
source/dependencies mounted read-only, owned bounded output and dummy Kerberos
configuration:

```sh
bash /probe/run.sh /owned-output /probe-deps
```

`run.sh` uses the real Hadoop classpath, strict javac, a 128 MiB JVM heap and
in-memory synthetic callback values. The container owner applies overall
runtime/memory/output limits. It starts no sockets, GSS authentication or services
and reads no real token/cache/keytab. No callback values or SCRAM messages,
passwords, proofs, signatures or digest bytes are emitted.

Two handler variants are measured separately: ordinary stateful
Name/Password/Authorize callbacks, and a public Elytron CredentialCallback
adapter supplying a synthetic ClearPassword through official APIs. Unsupported
callbacks are returned explicitly so Elytron can exercise its documented
PasswordCallback fallback. Positive, wrong-password, unknown-authentication-ID
and denied-authorization-ID controls are distinct. No custom password derivation
or cryptographic algorithm is written.

A third narrow diagnostic instantiates the actual Hadoop
SaslDigestCallbackHandler with explicit empty configuration and null transport/
SecretManager, solely to observe callback grouping. It traces callback class
names and whether PasswordCallback arrives without NameCallback in the same
batch. That diagnostic cannot establish full Hadoop handler/token validation
compatibility; its deliberately absent context and any resulting failure remain
explicit. Ordinary generic-handler success is never called a drop-in Hadoop
handler success.

Raw QOP and Hadoop's effective interpretation are recorded separately: Hadoop
3.5.0 treats null as `auth`. The probe also requests `auth-conf` as a negative
admission control and attempts wrap/unwrap after successful authentication.
There is no TLS or supplied channel binding. Any SCRAM authentication success
is **not privacy, protected payload, token-only HDFS or application acceptance**.

Official source cohort: [Elytron 2.6.0.Final](https://github.com/wildfly-security/wildfly-elytron/tree/2.6.0.Final).
Relevant public source: [password callback fallback](https://github.com/wildfly-security/wildfly-elytron/blob/2.6.0.Final/mechanism/base/src/main/java/org/wildfly/security/mechanism/_private/MechanismUtil.java#L72),
[unconfigured wrapping](https://github.com/wildfly-security/wildfly-elytron/blob/2.6.0.Final/sasl/base/src/main/java/org/wildfly/security/sasl/util/AbstractSaslParticipant.java#L243),
[Hadoop callback grouping](https://github.com/apache/hadoop/blob/rel/release-3.5.0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslRpcServer.java#L317).
