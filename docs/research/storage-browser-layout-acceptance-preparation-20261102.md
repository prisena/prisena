# WP14-4 protocol and native acceptance preparation

Date: 2026-11-02. Historical preparation record. On 2026-11-03 the
[source-bound debug protocol runs](storage-browser-layout-protocol-verification-20261103.md)
passed; that follow-up supersedes the unexecuted-protocol status below.
[Finite release loopback timings](storage-browser-layout-performance-20261103.md)
were recorded separately afterward, with all samples and small positive median
differences. Native owner acceptance remains pending.
Base candidate: WP14-2 `9acbc4cf397819271ca6e5ab61c54353b8539f9c`.
The WP14-2 branch is retained unchanged. The work is on the separate
`codex/storage-layout-acceptance-20261102` branch in the same managed tree.
WP14-3's independent UI candidate and this producer must be integrated and
built before the [owner smoke](../LOCAL_ACCEPTANCE.md#storage-browser-wp14--remote-layout-hints--owner-smoke-pending).

## Prepared cases

Both generators add `t/{_delta_log,metadata,schema,.hoodie}`, `s/_delta_log`
(a relative symlink to the real directory), `u/_DELTA_LOG`, and `f/_delta_log`
(an ordinary file). All are inside their existing disposable volume/tmpfs.
No fixture, Docker command, native UI or generated credential has been executed
or changed during preparation.

The ignored SFTP and FTPS layout scenarios route actual Driver batches into the
existing Projection/LayoutEvidence test seam. The finite test declarations are
not a second production catalog. Tests assert exact raw names/kinds, all four
positive hints, absent symlink/file/case-variant hints, source completion and
identical paired empty-rule/real-rule Driver and server request counts. This
is protocol evidence; original-account funding is tested in WP14-2's real
StorageBrowser tests, not inferred from this isolated projection.

SFTP `--only layout` enables DEBUG3 on only its disposable main SFTP subsystem.
Its probe exports request/session totals, not raw logs. FTPS `layout-all` opts
only the two Pure-FTPd fixtures into command logging and consumes ProFTPD's
existing command log. The counter helper returns numeric verb counts and fails
on unavailable logs. Nonzero MLSD/request counters are required; missing logs
cannot count as successful zero requests. The normal harness route is unchanged.
Upstream Pure-FTPd 1.0.54's non-DEBUG parser masks PASS arguments in command logs
([parser source](https://github.com/jedisct1/pure-ftpd/blob/1.0.54/src/ftp_parser.c#L296-L303));
`-d` is its existing command-logging option
([option source](https://github.com/jedisct1/pure-ftpd/blob/1.0.54/src/ftpd.c#L5489-L5493)).
No daemon dependency, native network permission or production Driver changes.

S3's existing random-loopback paired measurement uses a 500-entry server
response and the default **50-row window**. The first committed nonempty-window
time includes the test's 1 ms polling sleeps. Each sample then averages 50
calls to the existing native publish seam on that same window, without
interleaving ACKs; this includes Delivery coalescing. Across 20 alternating
pairs it records medians and maxima. The publish maximum is the maximum of
sample **averages**, not a single-call maximum or p-max. One HTTP request and
one acquisition are asserted in each mode. These measures exclude later
WebView rendering and do not claim native end-to-end latency. Use a quiet
host and bind exact source, build/profile and the complete hash inventory.

Server log snapshots are not accepted after an arbitrary 200 ms wait. The
Driver first completes and settles; SFTP then requires a newly logged session
close, FTPS requires its observed 221 QUIT reply and a newly logged QUIT. Both
require three equal counter snapshots separated by 50 ms after that terminal
event, within a bounded poll. Timeout fails the case. These are completion plus
quiet boundaries under exclusive fixture traffic, still pending qualification
against the real cohort's ordered log writes; they are not a general log-flush
proof and static tests do not pass that gate.

## Commands for the later exclusive slots

Do not run these while another agent owns Cargo, fixed fixtures or measurements.
The coordinator first checks Cargo/rustc are idle, refreshes this tree's Rust
source mtimes and confirms compiler paths. Use the assigned shared target;
never create a second full target merely for these tests.

```sh
export CARGO_TARGET_DIR=/Users/xunixhuang/Source/mine_project/prisena/.claude/worktrees/sb-hd3/target
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
cargo test --locked -p prisena-core --lib --no-run
cargo clippy --locked -p prisena-core --all-targets -- -D warnings
cargo fmt --all -- --check
cargo test --locked -p prisena-core passive_layout
cargo test --release --locked -p prisena-core --features storage-browser-measurements \
  passive_layout_first_window_measurement -- --ignored --nocapture --test-threads=1
spikes/storage-browser-sftp/run.sh --driver --only layout --debug-harness --keep-image --results wp14-layout
python3 -I spikes/storage-browser-ftp/harness/run.py layout-all --debug-harness \
  --record spikes/storage-browser-ftp/results/wp14-layout.json
```

The coordinator approved explicit `--debug-harness` for protocol correctness
only on 2026-11-03 because the shared target has no release cache. Default
release behavior remains unchanged. Core and FTP certificate generator use the
same selected profile, and reports record profile, source and binary hashes.
FTP's standalone `layout --debug-harness` is rejected before any Cargo or
Docker call; debug is admitted only by the self-contained `layout-all` route.
The standalone route retains its previous default release behavior.
Debug protocol results cannot qualify first-window/publish performance or a
release artifact; the release measurement above requires its own later quiet
and resource slot. This changes test-runner configuration, not production
protocols or budgets.

The FTP runner now honors `CARGO_TARGET_DIR` for its certificate-generator
binary as well as Core tests; a shared-target lease must cover both builds.
The `layout-all` route records remote deletion/probe failures and always runs
local synthetic-credential cleanup in a real finally block. An unknown probe,
failed deletion, local cleanup failure or remaining container/volume makes the
run fail. If the scenario already failed, its original exception remains the
primary failure and the separate cleanup result is still recorded. SFTP's EXIT
handler follows the same rule and preserves the original scenario exit code. SFTP uses random loopback ports; FTP retains its existing
fixed ports. Do not run `layout` alone against a native acceptance container or
reuse an untraced cohort. Do not overwrite historical result records.

## Static checks and remaining gates

Preparation checks: shell parse, Python AST compile, direct Rust formatting,
diff whitespace and offline fake-process cleanup regression tests. These tests
create only synthetic temporary text and invoke mock/fake Docker processes. No Cargo, Bun writer, fixture, measurement,
container or native result is claimed. Rust type checking and ignored scenario
execution remain pending, including observation of actual server log syntax.
After each run retain numeric reports, environment/image identities, source
commit and changed-file SHA-256, and record failures without relabelling them.
The owner native steps, combined artifact, source policies and deferred remote
Open/Catalog boundaries remain as specified by ADR-0244 and the execution plan.
