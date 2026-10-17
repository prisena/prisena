# Run Evidence inventory verification, 2026-10-17

Source: `154634513dff9649339bd2794fb5a489390ba196`, clean at build.
The change splits the standalone runtime freezer into inventory and final
value capture. Current Query Jobs still use V2 capture; the new inventory is
not called by the native workflows below. No terminal barrier, Capture Outcome,
staging budget or segmented delivery is accepted by this record.

## Automated and decoder checks

**Passed:** Rust format, locked workspace unit tests and workspace/all-target
Clippy with warnings denied. The Query crate passed 53 tests, with its export
probe ignored in the regular suite. Six new tests cover:

- DataFusion's actual `BaselineMetrics` destructor recording an end timestamp
  after inventory, with all strong plan references gone before freezing.
- An actual `HashJoinExec`'s cached pending build future: dropping the output
  stream leaves it retained by the plan; final plan destruction increases
  `elapsed_compute`, and freezing the saved handles captures that increase.
- Shared DAG parent edges and identity lookup rejecting a dead root.
- Late registrations being absent from the fixed membership snapshot while
  updates to existing handles remain visible. This is not a completeness proof.
- The same exact encoded byte allowance across both steps, with no partial
  result on exhaustion.
- Independent cancellation and native-formatter panic handling in both steps.

The explicit `export_real_run_evidence_for_decoder` probe also **passed**.
It ran a real four-partition DataFusion query, inventoried its actual root,
dropped the plan and SessionContext, asserted zero strong root references,
then froze 5 operators, 294 observations and 33 summaries into 77,961 bytes.
The production frontend `RunEvidenceDecoder` accepted the segment at 1-byte,
7-byte, 1-KiB and 1-MiB boundaries. This is an in-process engine/decoder check,
not Host/Worker delivery or native GUI evidence.

## Native V2 regression

The debug app and bundled Worker were built with
`build-configs/parquet-development.json` on macOS 27.0.1 (26A434), arm64,
with the development performance line off and only Parquet selected.
The tracked fixture was unchanged:
`test-data/prisena-demo.parquet`, SHA-256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
Observed through the actual WKWebView:

| Case | Result |
| --- | --- |
| `SELECT count(*) AS joined FROM data a JOIN data b ON a.trip_id = b.trip_id` | **Passed.** Succeeded Run 1 returned 6,000 and offered four Plan artifacts. |
| `SELECT CAST(note AS BIGINT) FROM data` | **Passed.** Its independent Run 2 failed with `queryExecutionFailed (datafusion)`; no Results were offered. |
| `SELECT SUM(a.trip_id + b.trip_id + c.trip_id) FROM data a CROSS JOIN data b CROSS JOIN data c` | **Passed.** Run 3 entered Running; Cancel produced Canceled and the explicit no-Results note. This exercised real execution, not the development hold control. |
| Metrics off, same Session after cancellation: `SELECT count(*) AS after_cancel FROM data` | **Passed.** Run 4 returned 6,000 and four Plan artifacts. Executed Map showed its six operators with No metrics, and Profile was unavailable. |

The app was quit after the check. Appearance remained System; no durable
settings were changed. This regression checks the unchanged V2 execution path.
Native use of the new freezer, Worker-loss/delivery races, remote sources,
release/distribution and the complete appearance/layout matrix were **not run**.
