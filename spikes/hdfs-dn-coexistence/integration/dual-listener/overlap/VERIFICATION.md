# Four-peer normal observation — 2026-10-28

Case A passed on its first actual invocation. This is a source-bound normal
Linux arm64 container observation, outside the application. It qualifies four
established mixed peers after valid reads, not simultaneous active READ execution
or whole shared-resource compatibility. No adverse, stopped, stress or pressure
validation was invoked.

## Exact inputs and receipts

The [compact root verification](case-a-root-verification.json) records independent
assertions over the two completed fixed structured receipts and source snapshots.
The receipts themselves remain private and are identified below; raw logs and
raw TCP tables are not publication artifacts.

| Input or receipt | Bytes | SHA256 |
| --- | ---: | --- |
| `cohort.json` | 27602 | `bb0b64e38cbe3d71428ab26607d928eff9823053c68849a4589825a0691eccc9` |
| `fixture.py` | 28319 | `b34a7a3caaa54116ea48ca1cb6098eb39748cbda2cdefad8ff078e1c206bef51` |
| `run_fixture.py` | 56897 | `b68e3f88d683cb7952c7a9dc5fad92226c756b987832e41df131659d35f14f13` |
| Private `controller.json` | 76526 | `684423aaf421ee82665bca740c634887b829df4dacc4b81414c9f2be6c2bf16b` |
| Private `fixture-result.json` | 223518 | `3cdf7a26aa857c9dc0f364f257c6d46efa85e82ba28476ad136db4857184128b` |

The three source files are mode `0o644`; the two private receipts are `0o600`.
All 64 additional source facts and modes match before/after and match the
installed reviewed sources. H105 and the previously passed TCP67 are unchanged.

| Read-only snapshot | Files | Source bytes | Manifest bytes | Manifest SHA256 |
| --- | ---: | ---: | ---: | --- |
| H `/input` | 105 | 5060179 | 20547 | `b0e31e872b5657b90c24552f6c11f6401ee421c7439a60606a5b22c7082a654c` |
| New `/overlap-input` | 64 | 1022188 | 10676 | `b47f87e08c407aacde129ed15d79993d018ac32e7f9f21291e676376962b8efe` |

Both manifests reconstruct exactly, totaling 6113590 bytes / 171 files including
the manifests. Exact copied upstream license/source bytes and original modes are
retained. Source inventory and fragment records establish provenance, not
source-to-vendor-binary equivalence.

## Source review history

Before binding, independent source review found two ownership/verification gaps:
the group controller could miss actual reaping when its log collector refused,
and the Host snapshot comparison ignored source modes. V2 retains the first
error, directly waits each actual remaining process and never repairs failure
into success; the snapshot comparison includes actual byte/hash/mode facts and
manifest mode. Both fixes passed independent source review before the first
runtime. The prior authored source bytes and review findings remain preserved.
No runtime failure is invented as a test-first result. The full bound Standards
and Spec reviews independently found zero remaining P1/P2 findings, and the
installed source copy matched exactly.

## Actual reads and peers

The unchanged seed consumer writes/closes/readbacks the 346300-byte, six-block
independent Parquet oracle. The four fresh readers use that closed file read-only
and all report first block `blk_1073741825`. The ordinary readers each return all
65536 first-block bytes matching the oracle and preserve public position zero.
The GSS readers each return exactly offset 17 / length 1025 matching the oracle,
one READ / one ACK write, two packets / three checksum chunks and normal EOF.
Each GSS report observes six wraps, ten unwraps and maximum received token 503.
Those finite counters do not qualify final server ACK consumption.

Both censuses select the following ESTABLISHED endpoint pairs in the same DN
TCP table and common network namespace `4026532562`:

| Role / client PID | Client port / inode / FD | DN PID / port / inode / FD |
| --- | --- | --- |
| stock-1 / 294 | 45964 / 13389 / 339 | 160 / 19966 / 10413 / 385 |
| stock-2 / 295 | 45962 / 1709 / 339 | 160 / 19966 / 8291 / 382 |
| gss-1 / 296 | 40212 / 10411 / 339 | 160 / 19968 / 9683 / 381 |
| gss-2 / 297 | 40208 / 12270 / 339 | 160 / 19968 / 12553 / 378 |

The eight inodes are distinct and each PID/FD/inode/reversed tuple remains stable
between censuses. Client FD counts are 340 and DN count 387; each full census
requires stable before/after FD maps. Each shared table is 9300 bytes / 61 rows.
The table SHA256 changes between observations, while all eight selected peers
remain stable; unrelated table changes are not a failed identity match. Raw
tables are not exported. Observations take 102 ms and 21 ms. First GO attempt
through all four FINISH writes and stdin closes takes **409 ms**, within the
fixed 2000 ms total / 1000 ms per-census limits and unchanged cache/keepalive.

## Compilation and normal retirement

Strict Java 17 compilation with `-proc:none`, `-implicit:none`, `-Xlint:all` and
`-Werror` returns zero with empty stdout/stderr before credential generation.
The expected 16-class set is actually measured and unchanged after execution.
The eight new classes are:

| Actual compiled class | Bytes | SHA256 |
| --- | ---: | --- |
| `prisena/fixture/OverlapGssReader$DriverFacts.class` | 2006 | `6aa03f7aca1783eeacfc360db1b01be8fa27f32c7d50452db8d2a23727cc472a` |
| `prisena/fixture/OverlapGssReader$Facts.class` | 1090 | `9231106519eb3d47237497d467ab92860e0be8dd93c0f5f04eb38f7d10c821d1` |
| `prisena/fixture/OverlapGssReader$GssClient$1.class` | 926 | `49367c76e8c38132407e75fae0b139c17e39207b393a939d9438d476ca524b53` |
| `prisena/fixture/OverlapGssReader$GssClient$2.class` | 2714 | `782419c1749e057bb46d23b91a9f2943a02e3d1a6f00c7706feed59492bf7a11` |
| `prisena/fixture/OverlapGssReader$GssClient.class` | 17648 | `05f9d503ca80fae2a0c770e9cd87753b4a1de5609a88ce17ff5631a7ae9f007f` |
| `prisena/fixture/OverlapGssReader.class` | 23495 | `ae434bf62a9ba6e96a2552a6112ffdfb81b2430b5b013a7d19cce6c1e4eb6f4a` |
| `prisena/fixture/OverlapStockReader$Facts.class` | 2040 | `8668284e4d9272d105dcdb92fa3e032bc65b8bdab42db421c3f70fdb11e4b3c8` |
| `prisena/fixture/OverlapStockReader.class` | 17861 | `a9da949ddf2deabf3a655e776af6c3776154b3c2b0fda2cad031b2c6be9c15b0` |

All 328 ordered Hadoop JAR identities and measured tools agree before/after.
The extra class origins match all four fixed role maps: ordinary Hadoop classes
come from their original JARs, fixture classes from the private compiled directory
and client `Krb5Context` from `jrt:/java.security.jgss`. Only the DN receives the
paired controlled module overlays and disjoint server derivatives. This historical
Java baseline is not selected for shipping; complete native/runtime closure
remains unqualified.

All 20 children are actually waited with exit zero, no timeout, kill or forced
termination. Four readers consume GO plus FINISH/EOF once and return clean
stream/session/filesystem close and logout. NN stop/join and DN shutdown return
markers are observed, and planned KDC stop returns zero. State/configuration/code
paths are removed after actual waits. The outer container exits and waits zero,
without OOM or emergency stop, is removed and is explicitly absent. All six CLI
children are actually waited; the final absence probe has expected exit one.
The private Docker configuration is removed. Source snapshots, runtime identities
and class facts stay unchanged.

Bounded sanitized service diagnostics retain the ordinary metrics hostname
`UnknownHostException` class/frames for NN/DN; the client has no such class.
No scan cap is reached, no raw message is exported and this does not override
any lifecycle or data predicate. Source-only compiler outputs are empty.

## Scope retained

Only `fourEstablishedMixedPeersAfterValidReadsObserved` is qualified at the
combined controller level. Leaf transport/combined flags remain false. Ordinary
TCP reuse belongs to its separate case D; final client-status write, final server
consumption, actual NN20, full authentication/source/native closure, shared
funding, Reader credential boundary and application acceptance remain false.
General concurrency/load, shared throttler pressure and restart/rollout remain
open. This positive result neither retries nor substitutes for stopped validation.
The [verification index](verification.json) binds source, compact result and
independent reviews without changing frozen source-cohort creation-time flags.
