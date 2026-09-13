# Native worker v2 evidence — 2026-09-13

The corrected descriptor Open uses the existing local File seek/prefix algorithm.
The original result is preserved in [historical/v1](historical/v1/MEASUREMENTS.md).
A fresh run of the old executable reproduced the bug: **96,106,558 of 96,108,627
bytes** read during Open. `open-read-regression.py` rejects that 99.9978% result
against the controlled fixture's 5% threshold.

The same 96 MB fixture now opens through the descriptor with **166,666 bytes,
1,472 actual File.read calls and 1,473 successful seeks**. The new File entry point
and the Path entry point share the same body; the regression compares their
actual read request/completion sequences and retained projections. The label
passed with a File is display-only and is never resolved or opened.

A real uncompressed Parquet file with **180,000,000 rows / 2,162,480,828 bytes**
then passed the independent generator count/sum oracle in both modes. The explicit
preset permits 4 GiB files, 32 GiB cumulative reads and 600-second operation/socket
deadlines. The default remains 128 MiB / 30 seconds and rejected this large file.

| Large-file sample | Descriptor | Proxy |
| --- | ---: | ---: |
| Open algorithm | Local File seek/prefix64 | Random-access column blocks |
| Open delivered bytes | 3,793,636 | 2,162,442,274 |
| Open read calls / ranges | 32,966 File reads | 5,500 ranges |
| Successful local seeks | 32,967 | Not a File-seek counter |
| Open wall | 0.708 s | 2.536 s |
| Complete Query bytes | 2,160,758,078 | 2,160,758,078 |
| Complete Query ranges | 5,494 | 5,494 |
| Complete Query wall | 28.906 s | 31.546 s |

Open comparisons include different algorithms. Query uses the same native scan
path. One Open-only warmup per mode preceded one full sample; these are feasibility
observations, not statistical throughput or architecture-selection claims. In
particular, this proxy sample does not measure a brokered local seek/prefix strategy.

Natural midway cancellation in both modes observed one active Query runner after
176 completed ranges. A separate probe held one completion after real source I/O:

| Cancellation boundary, both transports | Query runners active | Reads active | Reads finished / canceled |
| --- | ---: | ---: | ---: |
| Held-completion Cancel accepted | 1 | 1 | 170 / 0 |
| Cancelled terminal after Runtime drop and thread join | 0 | 0 | 170 / 1 |

All four large-file cases reached zero active ownership, passed an idle retained
projection without new reads, then completed a native `LIMIT 1` Query in the same
worker. `Cancelled` carries no successful Run. Internal failure stops read
admission separately from explicit Cancel; an accepted Cancel wins until atomic
runner retirement. The proof uses ordinary Runtime drop and an actual thread
join, not kill or a counter-only assertion. The deterministic hold is after I/O,
not a simulated blocked disk syscall.

After that foundation passed, the same executable gained explicit Parquet/CSV
selection and advertises `["parquet", "csv"]`. Both CSV transports use the existing
`csv-standard-v1` all-Utf8 contract, a zero-read retained Columns projection, and
native streaming Query. They drained 6,000 rows with 32 retained rows and matched
the count/sum oracle; held cancellation and recovery also passed. The unchanged
CSV-capable binary then opened and queried Parquet. This proves executable
cardinality, with one source per invocation; Paimon and multi-Session scheduling
remain deferred.

Cohorts are separate. The preserved Parquet-only `v2-large` worker hash is
`73af6b8fd259432f18eb10f3b131667c3a18b6b8d01ba355e2946b36ae002ecc`.
Its intermediate host hash was not recorded. The final CSV-capable cohort's hashes,
source hashes, exact counters, raw-report hashes and cancellation snapshots are in
[MEASUREMENTS.json](MEASUREMENTS.json). Its v2 worker-rebuild proof preserves host
hash `8213b22db42e56762a04d85964abcca3bac640d59b2e6e762c60ef819e4b36d6`.
No new cold-build comparison is claimed.

Final gates: rustfmt, 13 spike tests, 62 Parquet leaf tests, one CSV contract test,
and all-target Clippy with warnings denied for the spike and changed Parquet leaf
pass. Production edits are confined to the Parquet File-taking entry point,
its equivalence test, and optional seek observer; core, Tauri and frontend are
unchanged here. Protocol v2 and the final 64-command bound are explicit. This is
an unsandboxed first-party experiment and remains draft work.
