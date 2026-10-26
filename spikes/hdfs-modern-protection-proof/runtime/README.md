# Networkless Java/Hadoop protection runtime

This standalone runtime belongs to
[Verify modern authenticated protection for native HDFS](https://github.com/prisena/prisena/issues/771).
It runs the sibling `java/` probes and records their exact stock cohort.
It starts no KDC, NameNode or DataNode and changes no application dependency,
credential placement or production protection policy.

## Observed runs

- Exact cached fixture image:
  `sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`,
  linux/arm64, Hadoop 3.5.0 / Temurin 17.0.18+8.
- The full strict-javac suite exited zero in approximately 5.6 seconds, without
  OOM or the outer timeout. Its output, including temporary compiled classes,
  was 35686 bytes.
- A second run used the exact existing compiled class for the NTLM auth-only
  control: exit zero, approximately 0.57 seconds, 788 output bytes.
- Both runs used network none, a read-only root filesystem and source mounts,
  dropped all capabilities, no-new-privileges, an arbitrary unprivileged host
  UID/GID, 768 MiB container memory, two CPUs, 128 PIDs and 64 MiB tmpfs.
  Regular files were capped at 8 MiB each; timeout was 90 seconds inside the
  container and 120 seconds outside. The host console had a monitored 2 MiB
  budget. These are probe controls, not application resource guarantees.
- Java used an explicit dummy realm `PRISENA.PROBE` and unreachable
  `127.0.0.1:9` KDC. No user configuration/cache/keytab was mounted or read.
  All callback credentials were synthetic and confined to the Java process.
- The image entrypoint was overridden with `/usr/bin/timeout`.
  Creation assertions verified that the HDFS service bootstrap could not run.
- Both exact owned containers were removed after observation. See
  `cleanup-receipt.json`. No volumes, custom network, published ports or new
  images were created.

The initial attempt never started Java: Docker's local log driver rejected
compression with max-file=1. That owned container was removed. The successful
attempt used bounded json-file logging; the startup failure is separate from
the SASL results.

## Records

- `probe-results.json`: sanitized JSON case results, actual provider/JDK/Hadoop
  artifact SHA-256 identities and version output.
- `observed-cohort.json`: full-suite image IDs, command arguments, source/output
  hashes, checked container isolation and final state.
- `control-observed-cohort.json`: the additional same-class NTLM control.
- `disk-audit.json`: read-only target-size observations; no deletions.
- `recorded-suite-runner.py`: byte-exact original suite controller.
- `recorded-control-runner.py`: byte-exact controller used for the additional
  same-class NTLM control. Both are historical evidence, not replay entrypoints.
  The current `run_container.py` requires an explicit local Docker socket;
  the artifact verifier maps each captured source hash to its archived runner.
- The sibling Java findings own the interpretation of mechanism/QOP/tamper
  observations. An exit-zero probe does not mean modern HDFS admission passed.

Raw temporary class files and console logs were not copied into this directory.
They remain in the private runtime solely as local proof artifacts; no actual
authentication credentials were generated there.

## Reproduce

Run from the repository root. The exact image must already exist locally;
the controller verifies it and never pulls or builds an image.

```sh
proof_docker_host=unix:///absolute/path/to/docker.sock
proof_runtime=$(python3 spikes/hdfs-modern-protection-proof/runtime/prepare_runtime.py)
python3 spikes/hdfs-modern-protection-proof/runtime/run_container.py \
  --docker-host "$proof_docker_host" \
  --runtime-root "$proof_runtime" \
  --source "$PWD/spikes/hdfs-modern-protection-proof/java"
```

The output directory must initially be empty. To replay the additional control
using that exact compiled class:

```sh
control_runtime=$(python3 spikes/hdfs-modern-protection-proof/runtime/prepare_runtime.py)
python3 spikes/hdfs-modern-protection-proof/runtime/run_container.py \
  --docker-host "$proof_docker_host" \
  --runtime-root "$control_runtime" \
  --source "$PWD/spikes/hdfs-modern-protection-proof/java" \
  --ntlm-auth-control-classes "$proof_runtime/output/classes"
```

Replace the example `proof_docker_host` with an existing local Unix socket.
The required `--docker-host` accepts only an absolute `unix:///` socket path,
at most 103 UTF-8 bytes, without escapes, control characters, query or fragment.
TCP/SSH endpoints and ambient Docker host/context settings are not accepted.
Each runtime uses its private empty Docker configuration, and the controller
strips inherited `DOCKER_*` variables. The current controller records the
selected host in the new cohort. Provider artifact/module hashes are captured
by the read-only metadata wrapper before executing Java.

Captured cohorts and archived controllers retain observed nonsecret paths
under the [historical evidence exception](../../../CONTRIBUTING.md#commits-and-review).
Their hashes describe prior runs; they do not describe a run of the current
portable replay controller. Do not execute an archived runner as a replay.

After reviewing results, remove only the created runtime's private
`docker-config/` and `dummy-krb5.conf`; preserve sanitized evidence as needed.
No default-cache kdestroy, Docker prune or unrelated object removal is part of
this workflow.

## Scope

These are in-memory SASL provider and factory observations on one stock Linux
JDK/Hadoop image. They establish neither native Rust interoperability nor
Host-to-KDC, TOKEN Worker or DataNode application acceptance. No GSSAPI
authentication was attempted, and no architecture alternative was selected.
The exact cached image and its shared base remain stored locally; no target
directory or Docker image was deleted for this small Java proof.
