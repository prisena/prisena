# Native HDFS service-ticket GSSAPI feasibility proof

This standalone, finite prototype answers [Prove service-ticket-only GSSAPI for
native HDFS with controlled DataNode changes](https://github.com/prisena/prisena/issues/776).
It is excluded from the application workspace. It changes no application
credential policy, dependency selection, format capability or native acceptance.
The owner authorized this experiment and publication; adopting its changed
credential and server boundaries remains a separate decision.

The executed macOS arm64 client obtained exact NameNode and single-DataNode
service credentials in a Host with an explicit synthetic keytab. A confined,
empty-environment child imported only those credentials, with no TGT/keytab or
KDC endpoint grant, and read Parquet ranges through native HDFS protocols. Both
actual GSS contexts used enctype 20 with mutual authentication, confidentiality
and integrity. **The DataNode needed the controlled two-class server patch.**
The same final client refused the stock-server control.

Read the [verification record](../../docs/research/hdfs-service-ticket-gss-verification-20261027.md)
for the pass/fail/unrun matrix and precise limits. This is a mechanism
feasibility result, not a production constructor, four-lane Worker, complete
budget/drain proof, application Open/Preview/SQL test or distribution result.

## Sources and entry points

| Component | Source and role |
| --- | --- |
| Native bridge | [native/README.md](native/README.md): official MIT keytab, acquisition, marshal/import and borrowed GSS credentials |
| Controlled MIT | [source manifest](native/mit-patch/source-manifest.json), seven-file patch and [builder](mit-build/build.py); explicit profile/cache-only proof mode and metadata-only context-enctype inquiry |
| Rust client | [client/README.md](client/README.md): published `hdfs-native` 0.14.6 archive, complete original inventory and eight-file proof patch |
| Confinement | [confinement/README.md](confinement/README.md): explicitly modified finite Seatbelt profile and direct endpoint/path probes |
| Server | [server/README.md](server/README.md): exact Hadoop 3.5.0 two-class source patch, original source inventory and strict compilation/frame checks |
| Local fixture | [runtime/README.md](runtime/README.md): owned local Docker/KDC lifecycle, finite endpoints, native case capture and cleanup |
| Evidence | [runtime/evidence/README.md](runtime/evidence/README.md), [artifact cohort](evidence/native-artifact-cohort.json) and [rejected first matrix](evidence/rejected-first-matrix.json) |

Obtain the public archives explicitly and verify the manifest hashes before
building. Each component's guide supplies its exact arguments. No entry point
reads a real Kerberos cache or imports an application keytab. Runtime setup
creates fresh synthetic credentials only in its owned private namespace.
Build and runtime outputs belong in private temporary directories; do not add
libraries, binaries, JARs, raw logs, profiles, keytabs or caches to the repository.

The historical records retain observed non-secret temporary paths and artifact
identities. Active entry points use explicit inputs. Changing an output prefix
changes linked artifact identities; a replay must record its own cohort rather
than reuse the historical successful binary hash.

## Limits carried into the next decision

The MIT hook installs one process profile. It retains file-backed profile data
that can reload; it is not an immutable configuration snapshot or a concurrent
multi-profile API. The Rust proof installs one credential owner per process.
Production needs descriptor-bound, frozen configuration, separate Job/Generation
authority, finite acquisition/cancellation, actual source/allocation accounting
and terminal source/resource fences. See the
[production seam audit](../../docs/research/hdfs-service-ticket-production-seams-20261027.md).

After explicit client bootstrap, `python3 verify_cohort.py` checks the 55
captured Rust sources, seven native sources, final binary identity agreement
and exact rejected-to-final source delta without starting services. The runtime
evidence verifier checks outcomes separately. A clean v3 MIT source build also
passed; its [record](mit-build/clean-v3-build-record.json) is a separate cohort
that has not rerun HDFS.

The original failed NN tamper/replay cases correctly detected bad records but
then reconnected and published a successful result. The final prototype makes
that failure terminal for its credential owner. Both results and the exact
[source delta](evidence/historical-retry-terminal-fix.patch) remain reviewable.
Tampering and replay were injected at the client protected-record boundary;
record reordering and a full hostile network test were not executed.

All owned services have stopped and generated credentials/KDC state have been
removed. The cleanup receipt explicitly records that deletion finished after
the finite service lease expired. No current cluster is left running.
