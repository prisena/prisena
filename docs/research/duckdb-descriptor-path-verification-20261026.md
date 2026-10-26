# DuckDB descriptor-path verification

2026-10-26. Status: excluded exact-engine feasibility, not application source,
dependency or row adoption. The reproducible
[probe and full cohort record](../../spikes/duckdb-fd-feasibility/README.md)
remain outside the Cargo application workspace.

On macOS 27.0.1 / 26A434 arm64, exact `libduckdb-sys 1.20000.0` with defaults
disabled and `bundled,capi-v1`, plus Arrow 59.3.0, reads a held O_RDONLY source
through `/dev/fd/<actual_fd>` under the unchanged production local Worker
Seatbelt profile. No application-created whole-file scratch snapshot/staging
exists in this harness. Native allocation/read volume and large-file throughput
were not measured. The actual native artifact retains its packaged
`v2.0.0-dev88614` label and `d54cbbe3df` source ID; it is not relabeled stable.

The final cases receive the source by **SCM_RIGHTS after confinement**. Child
inherits only the AF_UNIX lane, uses cwd `/` and an empty environment, attests no
source/parent inode in its bounded FD inventory, applies the production profile
and flushes ready. Parent waits for ready before sending the source. Ordinary
and renamed/replaced sources both yield the original three Arrow rows and sum
3; direct/native original-path opens fail EPERM, original-FD writes fail EBADF,
raw O_RDWR and native READ_WRITE reopening fail EACCES, and read-only UPDATE is
refused at statement validation. Original bytes and descriptor witnesses stay
unchanged. An actual committed WAL is separately refused by the Host-only
negative gate; the FD surrogate cannot discover original WAL siblings.

| Gate | Evidence/status |
| --- | --- |
| Exact native artifact identity and Arrow cohort | Measured; strict label + source ID, archive/manifest/lock/binary hashes in probe README |
| Unchanged local Seatbelt profile | Measured; actual runtime sandbox module included by source path, default production function called |
| Source delivered after confinement, no parent authority | Measured ready-before-send SCM_RIGHTS handshake and `pass_fds=(lane,)`; bounded pre-receive source/parent FD check |
| Source identity under rename/replacement | Measured original rows + unchanged original witness; display/original paths remain denied |
| FD-number reuse after native open | Measured in separate inherited-FD cases: old native instance keeps old object after alias number names replacement; stale-number reopening is not authorized |
| Read-only access and no promotion | Measured raw/kernel and native open/statement denials; unchanged source/replacement bytes |
| Exact original-WAL absence | Host-side gate measured against real crash WAL; still mandatory with compatible shared OFD lease |
| Extra `/dev/fd` profile rule | Separate experimental comparison passes, but brings no required capability in this cohort; no profile change adopted |
| Strong original FD ownership, no string-keyed native cache | Required application design; `duckdb_open_ext` uses a fresh instance, cache API is separate; wrapper must retain original FD through every native/interrupt alias |
| Complete source/row budgets, original-account payment/zero and cancellation/drain | Not qualified by this mechanism probe; required P2b/P4/P5 work |
| Full native Worker bootstrap/ABI/closed-process integration, GUI Open/Preview/Query | Not qualified here; separate native acceptance remains required |
| Large database performance or hard C++ RSS bound | Unmeasured |

Original measurement location was the ignored
`duckdb-readonly/prisena/.scratch/duckdb-fd-probe` worktree directory. The tracked
manifest, independent lock and final Rust wrapper are byte-identical copies;
the relocated runner adds only an optional exact-binary environment override.
The relocation itself received format, syntax, diff and link checks only, not
a fresh C++ build or native run. Preserved
[final result bytes](../../spikes/duckdb-fd-feasibility/evidence/post-confinement-scm-rights.json)
have SHA-256 `c1460bde228c9f33b41dc7106d5ffbc26bb4b5451ffcc6c61d183e5642622e4b`.

The baseline inherited-only result and hashes remain distinct. The later
post-confinement wrapper rebuild took 2.82s and reused the original C++ outputs;
only one native build variant was compiled. Source/plan decisions may evaluate
this alternative, but this record grants no new application capability.
