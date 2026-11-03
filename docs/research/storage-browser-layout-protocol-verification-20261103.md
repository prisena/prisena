# WP14-2/4 implementation and protocol evidence — 2026-11-03

This record qualifies finite **debug protocol correctness and request counts**.
A later [release loopback measurement](storage-browser-layout-performance-20261103.md)
is independently bound to its own source and binary and does not promote these
debug results. This protocol record does not qualify release performance,
first-window/publish timing, native
application behavior or owner acceptance. Those remain the combined native
workflow in [LOCAL_ACCEPTANCE](../LOCAL_ACCEPTANCE.md#storage-browser-wp14--remote-layout-hints--owner-smoke-pending).

## Source and artifact

The WP14-2 candidate `9acbc4cf` remains on its original branch. Its producer
and the explicit unverified WP14-4 checkpoint were rebased onto main
`9992b03e450aec32a8ebb653cba362800a326672` (includes WP14-3 UI #971 and Reader
#972); the CHANGELOG conflict retained both entries. No HDFS contract changed.
The final protocol run uses source **`21f62ec6b290b6d82f5a3150ce9c74650ce7d12a`**,
Core test binary SHA-256
`e7b22b536bf68a83da559dcb0e8637ac956e3dbe7165b47f5451cdc1c62c9a7e`,
and the **debug** profile. FTP's same-profile certificate-generator binary is
`df42af86d624886c2fd65f631158ebcc01cd0e0d25ea33d765d3915ba0f14bc8`.
The only subsequent runner change rejects standalone `layout --debug-harness`
before any Cargo/Docker operation; supported `layout-all` execution and all
Rust/fixture/counter sources are unchanged. Its offline CLI regression passed.
Documentation and result archival do not create a new protocol or native run.

The shared target was used exclusively with jobs=2 and incremental=0, after
checking for other Cargo/rustc and refreshing this tree's Rust sources. Logs
show this tree. No second full target was created. Explicit `--debug-harness`
was coordinator-approved for these protocol runs because no release cache was
available; default release behavior remains unchanged. Original production
budgets and protocol implementations are unchanged by the runner option.

## Automated checks on the rebased producer and harness

| Check | Result |
| --- | --- |
| Core library test build, including both ignored harnesses | Passed, actual compilation |
| `passive_layout` Core/Host/Worker | 17 passed, 0 failed |
| Hint spare-capacity accounting | 1 passed |
| Complete Core suite | 1393 passed, 0 failed, 52 ignored |
| Complete Host suite | 150 passed, 0 failed, 10 ignored |
| Complete Worker suite | 233 passed, 0 failed, 5 ignored; two confinement tests passed |
| Core/Host/Worker/Tauri all-target Clippy | Passed, warnings denied |
| Wire export | 122 schemas, 3 outputs current; no drift |
| Host/schema source graph | Engine-free on both macOS targets |
| Frontend build and full Bun | Build passed; 2794 passed, 0 failed, 43292 assertions |
| Rust format, shell parse and diff whitespace | Passed |
| Offline FTP runner / SFTP cleanup / SFTP counter tests | 11 / 3 / 3 passed |

This is the affected-package gate, not a claim that every unrelated workspace
package was rebuilt/tested. The original contract-only `retained_bytes` accessor
has no wire/schema change. Compiled rules and retained layout evidence still
use the original Lease account; delivery retains payment for old status copies.
Those production accounting/source assertions are exercised by the Core tests,
not inferred from a protocol harness's isolated Projection.

## OpenSSH protocol cohort

[Environment/source/image identity](../../spikes/storage-browser-sftp/results/wp14-layout-debug-20261103-r2/environment.json),
[fixture manifest](../../spikes/storage-browser-sftp/results/wp14-layout-debug-20261103-r2/fixtures.json),
[80 passing assertions](../../spikes/storage-browser-sftp/results/wp14-layout-debug-20261103-r2/layout.json)
and [cleanup](../../spikes/storage-browser-sftp/results/wp14-layout-debug-20261103-r2/cleanup.json)
are retained. The disposable OpenSSH 10.3p1 container used random loopback ports.
Its image ID is bound in the environment record; `prisena-sftp-owner` and its
host keys were not changed.

For each of `/data/t`, `/data/s`, `/data/u`, `/data/f`, both the empty-rule and
hint-rule mode used exactly **7 server request identities, 7 Driver sends,
1 session open and 1 session close**. No probes or extra authentication or
transport were added. Actual raw names and kinds matched: the four real
marker directories produced all four sorted hints; symlink, uppercase spelling
and ordinary-file cases produced none. Every authority ticket and owner settled.

OpenSSH DEBUG3 logs repeat each request ID in dispatch and reply records. The
counter groups `(pid, session, request id)` rather than counting lines; this is
consistent with the upstream [reply logging](https://github.com/openssh/openssh-portable/blob/V_10_3_P1/sftp-server.c#L517).
The retained [initial run notice](../../spikes/storage-browser-sftp/results/wp14-layout-debug-20261103/README.md)
explains why its value 14 is log events and is superseded as request evidence.

## FTPS protocol cohort

The [complete r2 report](../../spikes/storage-browser-ftp/results/wp14-layout-debug-20261103-r2.json)
contains environment/image/source/binary identities, 13 passing cases, raw-name
hex/kind facts, numeric request counters and cleanup. Pure-FTPd's ordinary and
raised-list-limit variants plus ProFTPD each exercised `/t`, `/s`, `/u`, `/f`
in both modes: **9 server commands, 1 USER, 1 PASS, 1 MLSD, 1 QUIT**, with zero
MLST and no additional request/authentication count when hints were enabled.
All four real marker directories produced the expected ambiguity. Symlink,
uppercase and ordinary-file cases produced no hint.

vsftpd's absent MLSD capability is the negative case: the actual existing Driver
returned **UnsupportedPath / MachineListingUnavailable**, with zero entries and
no hint. Application NotQualified is not a fabricated Driver error code. The
[initial report](../../spikes/storage-browser-ftp/results/wp14-layout-debug-20261103.json)
remains `pass: false` because its assertion had confused these axes; no product
code or source permission was changed to make it pass.

## Completion, cleanup and limits

Each count boundary follows actual Driver completion/settlement. SFTP observed
a new server session-close event; FTPS observed the 221 QUIT reply and its
server-side QUIT. Three equal numeric snapshots separated by 50 ms followed
that terminal event within the bounded poll. This fence passed on these exact
exclusive-traffic cohorts. It is not a general log-flush guarantee; missing or
unreadable logs and absent completion markers fail rather than count as zero.
No raw server log or generated secret was exported.

Both real cleanup reports state `released: true`, with no remaining test
container or volume. FTP server connection counters are all zero. The cleanup
helpers retain failed deletion/probe/local-removal outcomes and guarantee local
synthetic-credential removal is attempted in finally; offline nonzero/timeout/
OSError/residual tests pass. If the scenario also fails, its original failure
remains primary and cleanup is separately recorded.

No ignored first-window/publish measurement ran. Its prepared method is a
500-entry response with the default 50-row window, includes 1 ms polling in
first-window latency, and averages 50 same-window native publishes without
interleaved ACKs (Delivery coalescing included). Max is the maximum of sample
averages, not single-call p-max. Release resources and a quiet slot must be
assigned before interpreting performance. Native UI/credentials, theme/minimum
window and owner evidence remain pending under WP14-4. The root task retains
exclusive HDFS/S3/native fixtures; only this task's disposable protocol fixtures
were run.
