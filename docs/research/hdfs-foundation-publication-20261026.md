# HDFS policy and negative-protection evidence publication

Date: 2026-10-26. This publication assembles accepted policy and completed
research for [Plan native HDFS browsing, Parquet inspection and SQL with Kerberos](https://github.com/prisena/prisena/issues/752).
It adds no application source implementation, root dependency, credential
protocol, Worker grant or native acceptance.

## Canonical accepted records

Published main already assigned ADR-0210 to DuckDB and ADR-0213 to Hudi while
the HDFS records were written in an isolated older checkout. The HDFS records
now use [ADR-0220](../decisions/0220-choose-checked-native-hdfs-and-bundled-kerberos.md)
and [ADR-0221](../decisions/0221-own-hdfs-keytabs-and-delegate-job-tokens.md).
Each has an identity-correction preface followed by the entire originally
accepted body, byte for byte. The old full HDFS slug paths are navigation
notices, preserving historical links without replacing the other decisions.
Original-body SHA-256 values are respectively
`df72734e010e2e9926d72cfe9b8c9f442a0a01cfe6990d81863e8184e4777584`
and `7b7f2411a2b52b36080bff089f751f51ad3ae42e09b2a04a0fdaaee95370d1c2`.

The route/cohort and credential policies remain accepted policy only. The
legacy-protection rejection is a hard requirement. The
[modern protection verification](hdfs-modern-protection-viability-verification-20261026.md)
found no qualified stock token-only route on the inspected cohort. The
[separately authorized service-ticket GSS prototype](https://github.com/prisena/prisena/issues/776)
is ongoing and excluded from this publication. Its authorization does not
revise the accepted TOKEN-only application boundary or make a prototype pass
application adoption.

## Evidence chronology and scope

| Record | Scope and qualification limit |
| --- | --- |
| [Native-client research](hdfs-native-client-kerberos-macos-20261026.md) | Original published hdfs-native 0.14.6 and JVM alternatives; source-only, before isolated compatibility experiments. |
| [Environment research](hdfs-kerberos-integration-environment-20261026.md) | Original proposed disposable Hadoop/KDC topology; its proposal and local-tool observations are historical, not the executed runtime cohort. |
| [Identity/consistency research](hdfs-file-identity-consistency-20261026.md) | Exact Hadoop 3.4.2 reference study, including closed-at-capture versus open-at-capture snapshots; does not qualify the separate 3.5.0 cohort or select a revision policy. |
| [Token cryptography](hdfs-native-token-cryptography-20261026.md) | Original client and Hadoop/JDK record-protection findings. |
| [Modern source audit](hdfs-modern-protection-viability-source-20261026.md) | Exact Hadoop 3.5.0/JDK/client and concrete provider alternatives; no new route selected. |
| [SCRAM/TLS transport audit](hdfs-scram-tls-native-transport-20261026.md) | Stock native TCP entrypoints and callback requirements; separate web HTTPS does not protect native NN/DN transport. |
| [Limited service-ticket GSS audit](hdfs-service-ticket-gss-native-viability-20261026.md) | Source-only fixed-handshake/Subject/identity barriers; the later authorized prototype is a separate task, with no runtime result claimed by this audit. |
| [Current-code seam audit](hdfs-source-contract-code-seams-20261026.md) | Repository snapshot d9c769852e4cfeb85a9fc008fbd527280a70ee67; its path/line references describe that inspection, not automatic acceptance of proposed HDFS interfaces. |
| [Modern-protection verification](hdfs-modern-protection-viability-verification-20261026.md) | Executed stock and added-Elytron synthetic provider observations, with exact artifact records under the [excluded proof](../../spikes/hdfs-modern-protection-proof/README.md). |

The earlier [isolated native compatibility proof](https://github.com/prisena/prisena/issues/761#issuecomment-6412041995)
reported native listing/ranges and the empty-environment delivery failure.
Its service/harness assets are not copied here; the self-contained resolution
remains the evidence pointer. Small-file compatibility and synthetic provider
success do not prove bounded reading, cancellation/drain, credential isolation,
file consistency or macOS application acceptance.

## Publication checks

Before publication, the canonical ADR suffixes were checked against both full
original bodies and their recorded hashes. Local document targets and Markdown
heading anchors were checked; source-line links remain explicitly tied to their
research baseline. All seven Python sources parse, all five shell sources pass
`bash -n`, and all twelve JSON artifacts parse. Recorded stock source/output
hashes, their 19+1 captured JSON cases and the same-class control agree; the
added Elytron source/runtime/output/JAR hashes and eleven captured cases were
cross-checked against the preserved local artifacts. Publication also reran compile-only strict `javac -Xlint:all -Werror` for both
Java sources in the exact cached image, with network none, read-only inputs and
finite resources. The resulting main-class hashes matched the recorded
`be827b6d733e6781511f3cf6ff5369e320997cbca5c82c6a12ad815890437c65`
and `b0225786243a9b7eb5232f79943b21f1c66bce2cbf90bb2515b50771f3c9c268`.
Its owned one-shot container was removed on exit. These publication checks do
not rerun authentication, services, experiments or the application; experiment
execution belongs to the exact recorded prior runs.

Only source, sanitized JSON and Markdown are published. No JAR/class binary,
keytab, cache, raw console log, generated wire or application build output is
included. Runtime scripts intentionally name the exact local Docker socket and
owned ephemeral paths used by the experiment; their guides explain deliberate
adaptation and the local cached-image prerequisite. Preserved source/recorded
controller hashes keep those historical paths intact.
