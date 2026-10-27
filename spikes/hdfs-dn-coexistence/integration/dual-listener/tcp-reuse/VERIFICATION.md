# Ordinary TCP reuse verification — 2026-10-28

Case D passes one finite stock-client TCP reuse observation in the excluded
Linux arm64 container fixture. This records a source-bound experiment; application
HDFS remains disabled and the complete authentication/native gates remain open.
All four executions below were ordinary positive cases against owned local state.

## Evidence and frozen inputs

The compact records are [A](case-a-root-verification.json),
[B](case-b-root-verification.json), [C](case-c-root-verification.json) and
[D](case-d-root-verification.json). Their underlying private structured receipts
are identified by SHA256 in those records. Raw service/authentication logs and
raw trace files are not publication artifacts. The original H105 source snapshot
and [normal ledger](../normal/VERIFICATION.md) remain unchanged.

| Case / reviewed source revision | File | Bytes | SHA256 |
| --- | --- | ---: | --- |
| A / B | `cohort.json` | 28470 | `1781af09f1dece6b8816363afcda4888f2b67ba5e75ab479b2042f50ef4e1ee3` |
| A / B | `fixture.py` | 41893 | `b0312400d0b12133e49fdcab9db051f737e98ca292ae03fb0c5a8468c6a02cb2` |
| A / B | `run_fixture.py` | 54903 | `de372b534aee8ff9668e4b19aa5b6f5132277f59e657c53447b5a22608f69c12` |
| B / C | `cohort.json` | 28470 | `3a32468d40401cd8c5a329a47b4d7ea663f07ae4c15e622919bc7feb8a36fcb7` |
| B / C | `fixture.py` | 44200 | `f33f64bbdfd5ffe8d2df23fe9a4e8f29daaefd99ea2c15d355060144ccf92d94` |
| B / C | `run_fixture.py` | 54935 | `4f007e5b6369a6c7268db71e05e93a024fe111c0806aaeb44e6f2c8b35c7f94a` |
| C / D | `cohort.json` | 28470 | `4aa83959b56964e94ee30c0edf79fc5e7b6da9e49ede48d25c89320b1d086aa8` |
| C / D | `fixture.py` | 47466 | `7ce90f2fa5830c0c47abf5857e5c72d37ee0e7c04bef9594f880e772f4e2713a` |
| C / D | `run_fixture.py` | 55844 | `44b769fac58d578f7edf5037b3449fc3ce3478135b8607547b7fcab75682e339` |
| D / E | `cohort.json` | 28471 | `61a0d88e86ab44c59d3be358af54cb58b03570905e6f5dc07ebee35cecfc5cfa` |
| D / E | `fixture.py` | 47468 | `ce26bef4eb17960d063755c445c6aa1adc2633104636e1e20d4ace1c3c642000` |
| D / E | `run_fixture.py` | 55845 | `3437f45c9bc2605005505ab5dc2b895d338b7ae779d77b122e0e51e9c62be302` |

All source files above are mode `0o644`. Current execution uses [cohort.json](cohort.json),
[fixture.py](fixture.py) and [run_fixture.py](run_fixture.py); earlier actual source
snapshots stay separately preserved. Raw authored drafts retain their own original
hashes and are distinct from the bound execution sources.

| Case-D read-only snapshot | Files | Source bytes | Manifest bytes | Manifest SHA256 |
| --- | ---: | ---: | ---: | --- |
| Original H `/input` | 105 | 5060179 | 20547 | `b0e31e872b5657b90c24552f6c11f6401ee421c7439a60606a5b22c7082a654c` |
| New `/reuse-input` | 67 | 1100350 | 12095 | `d8a87b23ec7983a1d4ede748f3f144ecf08d42b2a4ac4c515b55d8bd59ef44c2` |

The two manifests reconstruct exactly from the receipt file facts. All 174 files
including both manifests total **6193171 bytes**, within the unchanged 8 MiB input
bound. Each actual byte/mode and both snapshots agree before and after execution.

## Failed-first ledger

| Case | Result and retained evidence | Change before the next independently bound run |
| --- | --- | --- |
| A / source B | FAIL: strict javac exits 0 with empty diagnostics; original H consumer passes; new reader exits 1 before `FIRST_READ_RETURNED`. No structured reader report was retained. | Source inspection found that `Configuration(false)` omits the empty `dfs.domain.socket.path` XML value, while the reader required an empty String. This is a source-derived likely cause, not an observed reader failure report. Require the actual absent raw value and retain only fixed structured reader facts after actual wait. |
| B / source C | FAIL: reader reports both full oracle-matched reads, unchanged position, successful close/logout and exit 0. First observation is absent; deadline reports generic `Refusal`. | Preserve a finite whitelist of the observer's own fixed refusal codes; add failure-only bounded trace shape counts. No timer or transport predicate changes. |
| C / source D | FAIL: exact deadline suffix is `pid-fd-entry-limit`; first observation is absent. Reader passes. Post-wait trace shape is 999 bytes, two typed 17-key schema rows, zero fixed refusal rows and zero other rows. | Increase only the observer FD census ceiling from 256 to 1024 in its source, host validation and cohort. |
| D / source E | PASS: both actual transport observations, reader data/close results, original H consumer and owned normal retirement pass. | This finite result is the recorded milestone. |

A–C actually wait all 17 children and remove credential-state paths and their owned
containers. Their KDC cleanup records timeout/forced termination, so none qualifies
as a normal passing retirement. Successful reader output in B/C does not repair the
missing transport observations or cleanup. These failures remain FAIL.

The 256-entry observer refusal proves its census encountered more than 256 entries;
it does not identify every descriptor target. The frozen classpath contains 328 JAR
entries. The explicitly reviewed 1024-entry observer ceiling is not a service
capacity, OS permission, application grant or source/funding allowance. The 1-second
per-observation and 2-second total budgets, 4096-character FD link bound, 64 KiB TCP
table bound, 16 KiB trace bound and 2048-byte trace-line bound remain fixed.
Container limits remain 3 GiB, 2 CPUs, 512 PIDs, 384 MiB state tmpfs, 128 MiB `/tmp`
and 360-second outer / 10-second kill-after bounds. H privacy/algorithm configuration,
stock cache capacity 16 / expiry 3000 ms and DN keepalive 5000 ms are unchanged.

## Case-D actual TCP evidence

The original H consumer writes/closes and independently validates the 346300-byte,
six-block oracle through both existing listeners. It retains five ordinary range
groups and five GSS range groups, seven GSS block reads/ACK writes, 14 packets and
nine checksum chunks. The new public reader opens one `FSDataInputStream` and makes
two complete positioned `readFully(0, 65536)` calls; both match the independent
frozen oracle and leave the public position at zero. Close and logout return once.

The first passive observation takes 12 ms; the second takes 11 ms; first-to-second
observation takes 38 ms. Both PID→FD inode→TCP-table observations show the same
ESTABLISHED reversed tuple `127.0.0.1:53756` ↔ `127.0.0.1:19966`. Client PID 293
retains inode `11940` with census 340; DN PID 159 retains inode `10088` with census
383. Each endpoint's inode is stable across observations; the two endpoint inodes
are distinct. No further READ is issued to obtain this evidence.

Exactly two real synchronous clienttrace READ rows match that peer, block and client.
Their diagnostic numeric thread ID is 89. Identity comes from the Layout's one weak
reference comparing the actual plain `Thread` object, including first-row self
comparison; numeric thread ID alone supplies no identity proof. Both rows report
offset zero and BlockSender transfer bytes 66048 = 65536 data + 512 CRC bytes.
The final 996-byte sanitized trace has SHA256
`d1dda28b3e12d9c356faf636314eccb5483bdd385c694851a0940630b0b2587d`.

The second actual READ on that same worker/immutable peer supports the source-derived
inference that the first client status was consumed. Final client status-write and
final server ACK-consumption qualification both remain **false**. No private peer
or status getter supplies evidence.

## Compilation, runtime identity and retirement

Strict Java17 compilation (`--release 17`, `-proc:none`, `-implicit:none`,
`-Xlint:all`, `-Werror`) exits 0 with empty stdout/stderr before fixture credential
preparation. The exact eleven-class set totals 71808 bytes and is unchanged after
execution. The three new measured classes total 23770 bytes:

| Actual compiled class | Bytes | SHA256 |
| --- | ---: | --- |
| `prisena/fixture/OrdinaryTcpReuse.class` | 16835 | `616a1172cedcb5d22125bbef85bb39620b968dad407bc5a4f06cb97ffb7297f6` |
| `prisena/fixture/OrdinaryTcpReuse$Facts.class` | 2034 | `41a08872ca7d6c7020faad5773f32c4a81762f38ee8838e904e99516c94aea41` |
| `prisena/fixture/TcpReadTraceLayout.class` | 4901 | `0f18754f6fe33a3be7c9ac3b1d610a442bf8dd591dc546433676ac38fc370e78` |

Actual class-load origins match the cohort: diagnostic/reader classes from
`file:/tmp/normal-code/`; SLF4J adapter from the first ordered
`common/lib/slf4j-reload4j-1.7.36.jar`; synchronous reload4j classes from
`common/lib/reload4j-1.2.22.jar`; original reader/cache classes from the pinned
Hadoop client JAR. `Thread`/`WeakReference` load from `jrt:/java.base` and the
ordinary reader's `Krb5Context` from `jrt:/java.security.jgss`. All measured runtime
JAR/tool and class facts agree before/after. Inventoried primary source, measured
classes and runtime origins do **not** prove source-to-vendor-binary equivalence;
that flag remains false. No Java distribution is selected for product shipping.

All 17 actual children are waited with exit 0, no timeout, kill or forced retirement.
DN `SHUTDOWN_RETURNED` and NN `STOP_JOIN_RETURNED` markers are consumed; KDC follows
its planned SIGTERM and exits 0. The reader's two fixed replies total 16 stdin bytes,
then EOF; its actual process wait is separate from public close/logout observations.
The container exits 0 without OOM, is waited, removed and explicitly confirmed
absent. All six started CLI children are actually waited; the expected absence
probe is not described as an all-CLI-exit-zero result. Private Docker configuration
and fixture credential-state paths are removed after waits; secure erasure is not
claimed.

The root D compact is 19491 bytes, SHA256
`c8d8858ead421f470cb3959f23913f0dbdc503cb03911c7e16fd6a5cffa8c3e7`.
Underlying controller: 79162 bytes,
`bce959dd1f7a355aa4493be313a970d654c14a8681f84ff73d5f20d5b0a85744`;
fixture receipt: 216311 bytes,
`1c2120d0d0fc0a1c30fbece9873bd1b7725a68dccf5d0f7ac7270c3840a4d2f1`.

`ordinaryTcpReuseQualified=true` applies only to this exact finite fixture cohort.
Actual NN20, full authentication, full source/native closure, funding, Reader
credential-boundary and application acceptance remain **false**. Mixed overlap,
normal DataNode restart, application Host/Reader implementation, native macOS
acceptance and distribution remain separate unfinished work.
