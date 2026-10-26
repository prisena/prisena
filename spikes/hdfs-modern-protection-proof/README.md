# Native HDFS modern-protection probes

These standalone experiments answer
[Verify modern authenticated protection for native HDFS](https://github.com/prisena/prisena/issues/771).
They are outside the application workspace and do not select production
dependencies, change accepted policies or grant native HDFS support.

- [Verification record](../../docs/research/hdfs-modern-protection-viability-verification-20261026.md):
  the finding, executed checks and unverified boundaries.
- [Source audit](../../docs/research/hdfs-modern-protection-viability-source-20261026.md):
  exact client/server/provider sources and protection alternatives.
- [Native TLS transport audit](../../docs/research/hdfs-scram-tls-native-transport-20261026.md):
  why separate web HTTPS does not protect native NN/DN ports.
- [Service-ticket GSSAPI audit](../../docs/research/hdfs-service-ticket-gss-native-viability-20261026.md):
  the alternative credential boundary and unverified DN handshake obligations.
- [Stock Java probes](java/README.md), [observed results](java/RESULTS.md) and
  [runtime replay](runtime/README.md): synthetic networkless provider/factory
  experiments in the exact cached Hadoop 3.5.0 / Temurin 17.0.18+8 image.
- [Additional Elytron SCRAM probe](elytron-scram/README.md): a separate provider
  and callback experiment; authentication does not establish SASL privacy.

The successful stock `auth-conf` controls use the owner's rejected legacy
cipher. No successful runner or provider listing is a modern HDFS admission
result. Real credentials, GSS acquisition, native Rust/HDFS interoperability,
application inspection, Preview and SQL are outside these executed checks.
