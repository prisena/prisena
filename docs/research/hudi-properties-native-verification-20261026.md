# Hudi properties-only native qualification

Observed 2026-10-26 at source
`c64fb8740e88c106ad5255c25ab0ebbcec4495be`, on the properties Open
[#747](https://github.com/prisena/prisena/pull/747) stack. This qualifies one
local development Open slice. It does not establish a valid Hudi table,
timeline, snapshot, row source, Preview, Query or total native C/P/W.
The [Hudi plan](../HUDI_PLUGIN_PLAN.md) retains the full COW/MOR read-only goal.

## Exact application and Worker

The Hudi worktree was clean at the tested source. The ordinary macOS app was
built with `build-configs/hudi-development.json`, Rust 1.98.1, locked offline
dependencies, two build jobs, debug information disabled and incremental
compilation disabled. The debug app and debug sidecar were built together;
this is local development evidence, not release/distribution acceptance.
The configuration retains only Hudi Open/recognize and ordinary Parquet
inspection/Preview/Query/Generate. No runtime JVM, remote operation, Host/Tauri
permission, wire schema or application engine identity changed.

The paired app's SHA-256 is
`4857762e18788e91ca7fa2e6ed27a34e226ca049150bc08a05ebf3b18b95bcfd`
(90,336,848 bytes); its bundled Worker's is
`5dd09283b67924df0f5803de8592e6e38c1a7bb6e1e5b2fb1329c5338be73ec8`
(382,812,624 bytes). The actual `--describe` names Hudi and Parquet,
build identity `16088312c72ecdf4` and `prisena-worker-protocol-v3`.
The root Cargo.lock SHA-256 is
`804adcd7ce32f34f100dfefb13da02e413fca11e326d6e42f854a83a1bc9db31`.
The [machine-readable record](hudi-properties-native-checks-20261026.json)
binds source, artifacts, exact commands, logs and the scoped observations.

## Confined process and native observations

The new ignored `hudi_spawned_worker` gate ran explicitly against the built
Worker: one passed, zero failed/ignored, 122 filtered out. The actual Host
supervisor described and spawned Worker PID 64539; diagnostic Ready was emitted
only after `confine_process`. Exact inline Open and five refusal classes
(missing member, symlink, FIFO, directory, malformed Unicode escape) passed,
each followed by successful recovery on the same PID. Final shutdown reaped
that process. This test does not separately prove graceful rather than
fallback-kill shutdown, child source-FD retirement before exit or native GUI.
Independent review found no actionable issue in the gate.

The packaged native app then used Host PID 95304 and Hudi Worker PID 95813,
with a disposable table root named `Hudi 属性 %2F#?`. Canceling the actual
directory picker left Start without a File Tab. A successful native selection
preserved the literal name/path and showed 559 source bytes, 12 ordered
occurrences and the properties-only limitation. No Hudi Preview/Query/Generate,
Schema, Snapshot, active-file or logical-row evidence was offered. Properties
retained `first`/`last`, their source spans and precedence, continuation
`onetwo`, Unicode `数据` and the schema property's declared JSON text.

The actual routed Properties Tool showed source/declaration facts and caveats.
Original hex/Bytes showed stored escape spelling. Go-to offset 558 selected
`0A`, decimal/uint8 10, matching the original 559-byte member. After replacing
only the disposable member with malformed Unicode, retained Bytes still
rendered their original content; Open Latest failed `hudiInvalidProperties`
at original byte 4. Removing that member and retrying failed
`sourceTreeNotFound`, without fallback. Restoring exact original bytes and
retrying succeeded in the same Hudi process with a fresh witness-bound
properties Revision (`a60fc7bc…` → `6cf5edd1…`).

System, explicit Light and explicit Dark were visually inspected on the native
app; System was restored. The real minimum window was 400×270 logical pixels
(800×540 captured pixels). With the Bottom Panel hidden, vertical scrolling
reached the last duplicate, continuation and Unicode rows; the table's
horizontal scrollbar remained available. Command-P opened keyboard Quick
Access and Escape dismissed it. The original minimum window was restored
before Quit. These are native observations, separate from the earlier Browser
Mock checks and recordings.

Closing both Hudi File Tabs while the app and original Hudi Worker remained
alive left zero descriptors beneath the disposable Hudi source on those same
processes, observed by Darwin `lsof`. This is source-FD retirement, not a
measurement of total process FDs, allocator/RSS or actual Job account-zero.

## Parquet and final retirement

The same packaged selection opened a disposable Parquet path with Unicode,
spaces and literal `%2F#?`. Native Preview showed 0–49 of 6,000. The real
`SELECT COUNT(*) AS rows FROM data` returned 6,000, with four plan phases and
255 metric observations on six executed operators. The existing generator
offered Parquet only, published a new 25-row nation output, and its actual
query returned `COUNT(*)=25`, `SUM(n_nationkey)=300` (256 observations).
These are Parquet regression checks; no Hudi rows follow from them.

Both File Tabs closed while Run 1/Run 2 retained real Results/Profile. Closing
the Runs and completed generation Tab left zero source REG descriptors on the
same Host and two Workers (Parquet PID 16182). The Host retained only its one
explicitly selected Generate-parent DIR, separate from source files, until
normal Quit. After the native Command-Q action, all three original PIDs were
absent. No force termination was issued during this native run.

## Automated scope

The full workspace test rerun passes 1,626/0 with 24 explicitly ignored; strict
workspace Clippy and rustfmt pass. The first sandboxed attempt failed five
`prisena-core` OS setup tests (loopback listener/native grant EPERM). Its
unchanged-source unsandboxed core rerun passes 216/0 and the full rerun above
passes. Both RED and GREEN histories are retained; no product source was
changed to hide execution restrictions.

All 30 Worker test selections and all 30 strict Worker checks pass, with the
script's final success marker. Its 1,886 passes and 289 ignored tests are
aggregated across repeated feature modes, not unique test cases. Earlier
frontend 2,403/0, build/import, generated registration, wire 98/schema 2,
engine-free Host and selected frontend bundle results remain bound to their
recorded source in the [Open preparation record](hudi-properties-open-verification-20261026.md).
The sole later Rust source delta is the new ignored spawned test. Native
acceptance does not complete H2 timeline/file-slice work, H3 COW, H4 MOR or H6.
