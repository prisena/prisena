# Added Elytron SCRAM probe runtime — 2026-10-26

This is a new synthetic provider experiment on the exact cached Hadoop 3.5.0 /
Temurin 17.0.18+8 linux/arm64 image, adding Elytron 2.6.0.Final. It does not
replace or alter the prior stock-provider observations. No TLS, HDFS, KDC or
GSS authentication was started, and no real credential was used.

The one-shot container had network none, read-only root/source/dependency
mounts, dropped capabilities, no-new-privileges and finite CPU/memory/PID/file/
console/runtime limits. Strict javac passed. It exited zero in approximately
4.5 seconds, no OOM/timeout, with 49622 output bytes including compiled classes.
An exit-zero experiment is not modern HDFS protection acceptance.

Records:

- `observed-cohort.json`: precise added-provider scope plus unchanged embedded
  raw runtime metadata and full raw-file SHA. The raw metadata inherited an
  inaccurate stock-provider label; the wrapper explicitly corrects that label.
- `probe-results.json`: eleven sanitized case files, actual JDK/Hadoop/added-JAR
  artifact identities, versions and source/class hashes. Interpretation belongs
  to the sibling `elytron-scram/` findings.
- `dependency-manifest.json` and `classpath-manifest.json`: Maven Central POM /
  parent/property/management/BOM traversal, edges/exclusions and exact selected
  21-JAR compile/runtime closure (1694172 bytes). Initial acquisition fetched
  28 POMs / 22 JARs, 2337062 bytes in 16.6 seconds. One initially fetched
  servlet JAR is provided-scope and excluded from the selected classpath.
- `cleanup-receipt.json`: the ownership-labeled one-shot container was removed
  by its controller. No volume/network/port was created. No real keytab/cache
  was generated. Root requested preserving the nonsecret scratch afterward;
  the empty private Docker config and dummy realm profile therefore remain.
- `hash-audit.json`: exact source/runtime/output hashes and all 21 selected JARs
  checked; original executed controller is `recorded-executed-runner.py`.

Only sanitized JSON/source records are copied into the repository, no JAR,
class binary or raw console log. The original runtime is
`/private/tmp/prisena-hdfs-modern-proof-20261026.0fof_gs_`; public dependencies are
`/private/tmp/prisena-hdfs-elytron-deps-20261026.5_yj3ksf`.

Minimal replay using the preserved, hash-verified public classpath, from the
repository root:

```sh
proof_docker_host=unix:///absolute/path/to/docker.sock
proof_dependencies=/absolute/path/to/verified/classpath
proof_manifest=/absolute/path/to/verified/classpath-manifest.json
probe_runtime=$(python3 spikes/hdfs-modern-protection-proof/runtime/prepare_runtime.py)
python3 spikes/hdfs-modern-protection-proof/runtime/elytron/run_container.py \
  --docker-host "$proof_docker_host" \
  --runtime-root "$probe_runtime" \
  --source "$PWD/spikes/hdfs-modern-protection-proof/elytron-scram" \
  --dependencies "$proof_dependencies" \
  --dependency-manifest "$proof_manifest"
```

Replace the example variables with an existing local Unix Docker socket and
the exact hash-verified public dependency paths. The required `--docker-host`
uses the same local/UTF-8/103-byte checks as the stock replay; ambient
`DOCKER_*` variables are stripped and only the private empty configuration is
used. This replay command was not separately executed. The captured run used
the byte-exact `recorded-executed-runner.py`, not the current portable
controller, which also corrects the scope description. Historical nonsecret
paths remain only as [preserved evidence](../../../../CONTRIBUTING.md#commits-and-review);
they are not defaults for current replays. Do not execute an archived runner.
`resolve_maven.py` is the bounded, Central-only scratch resolver used for the
published dependencies, not a general Maven replacement or a dependency-adoption
policy. No Maven plugins/settings/ambient repositories were executed.
