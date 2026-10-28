# Pure Rust native HDFS normal integration verification

2026-10-28. **PASS**, Linux arm64 Docker, Hadoop 3.5.0, one NameNode/DataNode,
ordinary replicated closed Parquet file. This is an excluded standalone spike;
application HDFS and macOS runtime acceptance remain unfinished.

The owner explicitly permitted pure Rust client/authentication plus Hadoop and
existing server patches in Docker, in a separate worktree. This verification
belongs to [Assess a pure-Rust native HDFS Kerberos client](https://github.com/prisena/prisena/issues/850).
No root Cargo dependency, application binary, wire type or Tauri permission changes.

## Actual result

[The machine-readable index](verification.json) binds the source/lockfiles and
[actual public runtime receipt](evidence/pass-runtime.json) to the
[outer wait/removal receipt](evidence/pass-parent.json). Only sanitized receipts
are retained here; private authentication/service/reader logs and credentials are
not copied, printed or read for diagnosis.

| Observation | Actual value |
| --- | --- |
| Rust client | `krb5 =1.0.0`, default features off; Rust AS/TGS, RFC4752 GSS/SASL and native NN/DN |
| TGT, NN and DN ticket/session enctypes | 20; each session encryption key 32 bytes |
| Actual NN/DN message-key enctype | 20, expected encryption-key size 32 bytes |
| Full remote file | 346300 bytes, six blocks, byte-for-byte equal to independent oracle |
| Full-file SHA256 | `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588` |
| Additional ranges | Five cases, 1133 requested bytes, seven block-relative reads |
| Fresh DN reads / observed EOFs | 13 / 13 |
| DataNode packets / physical data bytes | 105 / 350584, including checksum-aligned extra bytes |
| CRC32C chunks actually verified | 686 |
| NN inbound / DN combined application privacy records | 4 / 195 |
| File metadata after reads | Same fileId, length, replication, block size and ordered block/DN witnesses |
| Rust child | Actual wait0, 102ms; one public JSON line, empty stderr |
| Whole Docker fixture | Actual wait0, 12702ms; all20 owned children waited and exited0 |
| Retirement | Normal DN shutdown and NN stop/join markers; planned KDC stop; no forced termination |
| Cleanup | Private state/config/classes removed after waits; exact owned container removed and absence checked |
| Stability | Input, server runtime and compiled wrapper facts unchanged before/after |

Requested NN/DN context flags62 are labelled **requested**, not peer-flags
observations. Confidential, integrity-verified application records are admitted
by the mechanism, separately from integrity-only RFC4752 negotiation records.
There is no stock transfer fallback. Each range uses a real fresh remote read;
no local full-file result substitutes for it.

## Exact build and infrastructure cohort

The runtime binary is a 2290248-byte AArch64 Linux ELF, SHA256
`ea39c5bea46dc833723052e3d7b9833c01e11b62f75c7b22f5e06227082e1943`.
Program-header/dynamic inspection found no PT_INTERP or DT_NEEDED library.
The same artifact also passed the final checked-in portable build command;
see [runtime build](evidence/runtime-client-build.json) and
[portable build](evidence/portable-client-build.json). Rust1.98.1 compiles with
`--locked --offline --release --target aarch64-unknown-linux-gnu --jobs1` and
`RUSTFLAGS=-C target-feature=+crt-static`. This eliminates a client JVM and
MIT/Heimdal linkage; ordinary Rust standard-library/libc OS interfaces remain.

The [resolved Linux graph](evidence/linux-resolved-graph.json) has42 selected
packages:40 registry packages and the two local crates; krb5 features are empty.
The standalone lock has67 registry entries plus those two crates. Registry
archive/source checks from the earlier API investigation remain source evidence,
not a crypto/compiler audit or production dependency adoption.

- Cached Rust build image: `sha256:c1999f81da8e1f787006d58cbaece8ac4837d7ae04ad16784d829470f4bebc8d`.
- Cached Hadoop test image: `sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`.
- The existing normal cohort fixes the ordered328 stock JARs, tools and four
  exact controlled server JARs. NN stays stock; DN uses the existing two module
  overlays and two controlled transfer JARs. These are server infrastructure.
- Three unchanged Java service wrappers are compiled. Ordinary Hadoop CLI and
  infrastructure-only kinit seed one private file; their cache is removed before
  the Rust child independently acquires credentials. No old Java GSS consumer runs.
- Runtime kinit identity is additionally bound to SHA256
  `7fa197853379d66e817c0d4d0616d2734e82def61f9120ba24bac39c7f7687ab`.

The fixture preserves network-none, loopback endpoints, no published ports,
read-only root/input, cap-drop ALL, no-new-privileges,3GiB/2CPU/512PIDs,
384MiB state tmpfs and128MiB tmp. Runtime fsize is16MiB; input is16MiB/file,
32MiB total. The build separately uses128MiB fsize for compiler artifacts.
Runtime outer deadline360s+10s kill-after, Rust child60s, NN30s, each DN20s;
protocol/frame/packet/allocation bounds are explicit in the client source.

## Preserved earlier failures and source correction

No blind retry or adverse test was used. Each normal execution had fresh owned
state/container, fixed source/binary identities and a separately retained result:

1. Case a stopped at input admission, before any child/credential/service operation.
   A producer-schema KeyError exposed different controller success fields in the
   historical module and server build receipts. They are now explicitly checked
   according to each producer's schema. [Runtime](evidence/preflight-failure-runtime.json),
   [parent](evidence/preflight-failure-parent.json).
2. Case b seeded successfully but Rust exited1 with fixed code
   `wire-unsupported-field`. All actual children were reaped and private state
   removed; the result remained failed. [Runtime](evidence/read-failure-runtime.json),
   [parent](evidence/read-failure-parent.json).
3. A source comparison found that Hadoop3.5 adds DatanodeInfo `softwareVersion`
   tag18, absent from the older reference protobuf. The normal producer supplies
   it. The client now accepts only that extra known field with duplicate/type/
   UTF-8/255-byte checks, and retains unknown-field refusal. Fixed field-set error
   contexts were added. The next fresh normal run, case c, passed. Its original
   [runtime](evidence/first-pass-runtime.json) and [parent](evidence/first-pass-parent.json)
   remain unchanged; their captured outer source is retained in commit
   `28eb6ed11cd3039a004832258c43b537671e4039`.
4. Final standards review found host-specific Docker path defaults in the current
   replay entrypoint. Both paths are now required explicit CLI parameters. The
   final entrypoint and the portable-build artifact passed fresh normal case d
   with the same actual read/CRC/privacy counts and complete cleanup.

[The28-message official source comparison](evidence/hadoop35-wire-crosscheck.json)
retains the correction to the earlier source review. The generic case-b code did
not independently name its failing stage/field; the source discrepancy and the
successful corrected cohort are the evidence. Initial compile checks also caught
SHA2 0.11's unsupported LowerHex formatting and one Clippy style diagnostic;
both were fixed before credential execution. No dependency or server policy was
relaxed. Normal Hadoop Kerberos context sends the verified full principal,
preventing accidental proxy-user interpretation.

## Reproduce on this Apple Silicon Docker host

Prerequisites are the two fixed cached images, the reviewed private offline Cargo
cache and retained successful module/server producer outputs. Commands do not
pull an image, download dependencies, install patches or touch an external cluster.
Run from the isolated worktree root; choose fresh output/case names each time.
The recorded normal run used the same binary as the portable build below.

```sh
python3 -I -B spikes/hdfs-pure-rust-client/integration-client/docker/build_client.py \
  --output /private/tmp/prisena-pure-rust-linux-build-reproduce-a \
  --cargo-home /private/tmp/prisena-hdfs-pure-rust-cargo-home-20261028 \
  --docker-config /private/tmp/prisena-pure-rust-hdfs-docker-control-20261028 \
  --docker-cli /Applications/Docker.app/Contents/Resources/bin/docker \
  --docker-socket /Users/xunixhuang/.docker/run/docker.sock

python3 -I -B spikes/hdfs-pure-rust-client/integration-client/docker/run_fixture.py \
  --case /private/tmp/prisena-pure-rust-hdfs-case-reproduce-a \
  --binary /private/tmp/prisena-pure-rust-linux-build-reproduce-a/rust-client \
  --build-receipt /private/tmp/prisena-pure-rust-linux-build-reproduce-a/build-receipt.json \
  --module-build /private/tmp/prisena-jdk-metadata-case-build-20261027-b \
  --server-build /private/tmp/prisena-dn-dual-compile-20261028-a \
  --docker-config /private/tmp/prisena-pure-rust-hdfs-docker-control-20261028 \
  --docker-cli /Applications/Docker.app/Contents/Resources/bin/docker \
  --docker-socket /Users/xunixhuang/.docker/run/docker.sock
```

The final portable build was actually run at
`/private/tmp/prisena-pure-rust-linux-portable-build-20261028-a`, reusing only the
explicit task-owned target cache. The final successful runtime case was
`/private/tmp/prisena-pure-rust-hdfs-case-20261028-d` (earlier case c also passed). The independent worktree is
`/Users/xunixhuang/.codex/worktrees/hdfs-pure-rust-client/prisena` on
`codex/hdfs-pure-rust-client`. Original repository branch/HEAD/status and all seven
pre-existing modified tracked-file hashes were rechecked unchanged; untracked
contents were not read.

## Remaining gates

This combines test-Host acquisition and reader code in one process. It does not
qualify vault keytab import, per-Job confined Reader/service-only delivery, secret
erasure, complete allocation funding, production revision/source authority,
macOS executable runtime, application browsing/inspection/SQL, multiple users/DNs,
HA, EC, encryption zones, upgrades or server distribution maintenance. Context/
socket reuse is not exercised. Separately stopped validation remains stopped.
No malformed, fault, tamper, replay, stress or sanitizer test was introduced.
