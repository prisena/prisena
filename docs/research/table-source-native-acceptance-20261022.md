# P2a native source-authority regression, 2026-10-22

## Result and scope

The affected P2a source/runtime native smoke passed. This is a real macOS
WKWebView/Host/Worker run of the default Parquet selection, separate from the
37-check confined runtime mechanism proof and six spawned-Worker tests.
It adds no Delta/Iceberg declaration or table-plugin GUI/row acceptance.

The application was built from implementation `bf6ae6c42cc041dd3bba7d79a340dc5bead2ae13`.
During the run the clean checkout was `6ed3cb258f31f879b08b757319057a2c8e33d3a7`;
its only difference from that implementation was the migration ledger. The
standard `bun run app:build --debug` paired a debug Host with the optimized
Worker selected by its normal before-build step. The development Status Bar
performance line was off; no performance benchmark is claimed.

| Identity | Observed value |
| --- | --- |
| Host SHA-256 | `f413baccc16e38ef4a58bc2887e46c545979ac4a34b3bd244dfef777706ad269` |
| Bundled Worker SHA-256 | `a608eeb35421651b97138e81eefb2a1303dfe538a57b3015bd7c144238b2d04b` |
| Actual Host startup description | build `812d712eb4f20b37`, plugins `[parquet]`, bundled `Contents/MacOS/prisena-default-worker` |
| Canonical fixture SHA-256 | `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588` |
| Generated lineitem/copy SHA-256 | `e47d49ca50e298c04a37235b9b0199f7d1e914a08a58d567e5062c108cbc54ae` |

The first pass launched the bundle through the native app tool. Its stdout and
stderr were `/dev/null`. A second unchanged paired-app process captured the
actual Host startup line in `/tmp/prisena-p2a-native-startup.log` using the
normal command execution tool; native UI interaction remained in the native
app tool. That process quit with exit code zero. The tool prohibited graphical
Terminal control, so no Terminal UI was used to run a command.

## Actual observations

Disposable files lived below `/private/tmp/prisena-p2a-smoke-b_r7zrm1/`.
The tracked canonical fixture was never modified.

| Case | Native observation |
| --- | --- |
| Open and retained structure | Native picker opened `source.parquet`, 346,300 bytes, 6,000 rows, 12 Row Groups. Schema showed 13 top-level fields, 19 declared nodes and 15 leaves. RG 0 / `vendor_id` showed 500 values; physical Page navigation and automatic Detail succeeded. |
| Preview paging | `0–49 of 6,000` began with trip ID 10,000,000, distance 0.4 and fare 5.16. `50–99` began with trip ID 10,000,050, distance 5.4, fare 15.91, wallet payment and Brooklyn. These are boundary-row checks, not a claim that all rows were visually compared. |
| Query Results/Plan/Profile | `SELECT COUNT(*) AS row_count, MIN(trip_id) AS first_id, MAX(trip_id) AS last_id, SUM(trip_id) AS id_sum FROM data` returned `6000 / 10000000 / 10005999 / 60017997000`. The delivered executed Plan had six operators and the Profile showed 258 observations. |
| Read-only refusal | The valid statement `CREATE TABLE forbidden AS SELECT 1` failed with `queryPlanningFailed (sql)`. The UI used its generic planning summary; no more specific user-facing diagnostic is asserted. |
| Query cancel and recovery | A real triple cross-join aggregate reached Running, then native Cancel produced terminal Canceled with partial metrics. 8.42 s was the total Run duration. Canceled appeared in the first post-click AX observation, within the combined 0.646 s click/read tool call; this is not an internal cancellation-latency benchmark. `SELECT 2 AS recovered` then returned 2 in the same Session. |
| Bytes and numeric decoding | Page 1 of RG 0 / `vendor_id` was Data Page V2: 24-byte header, 20-byte stored payload and 34 decoded bytes. Source offsets 39–42 were `15 06 15 44`; native four-byte selection reported uint32 little-endian 1,142,228,501, matching the actual file. Both stored and decompressed views opened. |
| Source change fences | Flipping only the disposable file's first byte preserved its extent. A never-read Page 3 Detail, its Preview and a fresh count Query all failed `sourceChanged (revision)`. Previously retained 6,000/12/15 metadata stayed readable. |
| Retained versus fresh Bytes | Page 2 Detail had already supplied its entire small initial Bytes artifact before mutation, so later displaying that artifact was valid retained evidence. It was not counted as a fresh read. For the generated large copy, RG 0 / `l_orderkey` / dictionary Page 0 had 59,867 stored and 120,000 decoded bytes. After capturing window 0, mutation and Go to file offset `0x4004` (Page offset `0x4000`) requested unheld window 1: `sourceChanged (revision)` was returned and the unread bytes stayed blank. |
| Restore and Open Latest | Bytes were restored without restoring old modification time. Open Latest made a new File Tab/Session, with Revision changing from `rev·7392d7e8a686784e` to `rev·a0da7db02220404c`; a fresh count returned 6,000. |
| Worker loss and Retry | Only the verified idle Worker child (88692 of Host 88210) was terminated. Native availability became FAILED, then Retry became READY at epoch 2 instead of epoch 1. The old Session had disabled Query and a Worker-lost explanation. Explicit Reopen followed by a fresh count returned 6,000. |
| Generate and output Open | SF 0.01, nation + lineitem, default Parquet settings (65,536 RG rows, 1 MiB / 20,000-row Page targets, Snappy) completed two outputs. Nation had 25 rows; native output Open and `COUNT(*) / MIN(n_name)` returned `25 / ALGERIA`. Lineitem had 60,175 rows and supplied the separate large-Bytes copy. |
| Generate cancel | A first SF 1 attempt finished before the invalidated AX action; it published 227 MiB and is **not** claimed as canceled. A separate `tpch-1-20261022-012709` task was canceled while running (557,056 current-output rows observed). Native terminal state said nothing was published; the batch directory was absent and no hidden staging remained. Previously completed output batches remained. |
| Close and shutdown | All 15 test-created File/Run/Generate tabs closed. While Worker 92303 stayed live, its three disposable source descriptors fell to zero. Native Quit then removed both Host 88210 and Worker 92303. The second startup-capture process also exited cleanly. |

The canonical fixture and both restored disposable source copies had their
original SHA-256 values after these checks. The published generated originals
were not mutated for the Bytes test. The actual selected sources and output
parents stayed local; no credentials, remote sources, catalogs or Tauri permissions
were added.

## Limits of this record

System/light and explicit Light/Dark baseline native appearance states were
checked, including a Dark screenshot, and System was restored. A 400×270 drag
attempt did not resize the window; **no minimum-window acceptance is claimed**.
P2a changes no frontend/layout behavior. P7 still owns the actual formats'
appearance and minimum-window acceptance.

This is not the complete historical [Local Acceptance](../LOCAL_ACCEPTANCE.md)
matrix, an active-generation Window-close test, a dedicated Web Inspector
console pass, or distribution acceptance. In particular there is still no
real table plugin here, so no TableRoot GUI capability or Delta/Iceberg semantics
is inferred from Parquet or the confined subprocess proof. Remaining format and
combined gates are tracked in [the migration plan](../TABLE_FORMAT_PLUGIN_PLAN.md).
