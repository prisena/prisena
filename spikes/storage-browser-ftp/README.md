# FTP/FTPS read-only browsing: library-selection prototype (WP11a-0) and Driver harness (WP11a)

The restored harness runs the stand-alone prototype with its own lockfile.
The owner selected the hand-written TLS route under ADR-0236. Run
`./run.sh --driver prototype --record /absolute/path` for the reference
matrix. Set `CARGO_TARGET_DIR` to a scratch directory and
`PRISENA_FTP_FIXTURE_RUN_ID` to a unique lowercase run name to scope the
Docker names and the `work-<id>` directory. Setup reserves that directory and
labels its containers and fixture volume. Teardown uses the same ownership
record. Use the same run name for separate `up` and `down` commands.
The application Driver restoration is tracked in #1245. The
formal Driver instructions and dated results below refer to their archived
source cohort.
[ADR-0236](../../docs/decisions/0236-browse-ftps-through-a-hand-written-tls-only-client.md) ·
[Current reference run](../../docs/research/sftp-ftps-reference-fixtures-20261123.md) ·
[Pinned archive](https://github.com/prisena/prisena/tree/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-ftp) ·
[Original prototype research](../../docs/research/storage-browser-ftp-library-spike-20261029.md)

## Host Storage Access

Run `./run.sh --driver storage-access --with-nosize --remove-images --record /absolute/path`
to test the locked FTPS Storage Access feature. Use a unique fixture run ID
and an isolated Cargo target as for the prototype. This selection uses the
four stock containers for six explicit and implicit TLS profiles. It checks
credential-free first contact while the Vault is locked, positive and
changed certificate pins, read-only MLST and MLSD, raw names, an entry cap,
and Pure-FTPd's server-reported truncation. vsftpd provides the negative
machine-listing case. The same run uses Core Settings to verify a saved
Mount's first contact, certificate confirmation, locked and unlocked
Path Checks and Explorer browsing, and the reported directory or refusal.
The copy matrix opens the fixed Parquet fixture through a fresh control
connection and checks the complete bytes, SHA-256 and length basis. The
JSON record includes the implementation hashes, fixture digest, original
container cohort and cleanup.

On 2026-11-24, the six Host and saved-path profiles passed at
`9c8cb6d3100ce0cc498d258f7efa4be3ac112692`. The paired macOS 27.0.1
smoke used `build-configs/loopback-development.json` and Worker Build ID
`2f8f2c329e303e15`. The Host and Worker SHA-256 digests were
`95fad980d9d71f2cae2feb5e92237cbb5cb7a491f696f323740f337b6ab568fe` and
`c12e8097acc2056c2a4fd74637795c90b155be6216b41bc57eebfc380cd412d1`.

Computer Use saved the explicit Pure-FTPd password through the native
Vault sheet, verified the local Connection Check and matched the
first-contact fingerprint with the Vault locked. Escape canceled
certificate confirmation. After explicit Trust, Check Path prompted to
unlock. Cancel kept the Vault locked. Unlocking produced an authenticated
directory result with 14 names. The implicit ProFTPD Connection showed its
TLS mode in both sheets and returned 13 names with two omissions.
Return left the certificate sheet open during the smoke. The combined
native acceptance tracks that keyboard case.
[PR #1253](https://github.com/prisena/prisena/pull/1253) ·
[Combined acceptance](https://github.com/prisena/prisena/issues/1248)

### Explorer verification on 2026-11-24

All six stock modes passed the Host, saved Path Check and Explorer checks at
`3e2108546d660990d6b3c4eb90da241f9338c214`. The Path Check test held
both slots for one Binding and verified the capacity result before opening
the directory. Loopback TLS tests checked early window delivery, trailing
omissions on interruption, the window byte quote, canceled transfer cleanup
and hard revocation during an admitted ABOR.

The macOS 27.0.1 pair used `build-configs/loopback-development.json` and
Worker Build ID `2f8f2c329e303e15`. Host and Worker SHA-256 digests were
`29d318a7d17d1c53b285a29c98115ec0b3615084327b7e014a8866824927ae38` and
`174a158198fa6fbccfe605d2f832d4f8f33d2a11585e6036ead4b10fb65e073b`.

Computer Use opened a saved explicit Pure-FTPd Mount with the Vault locked.
Explorer observed the fixture certificate and paused for review. Its
fingerprint matched the fixture. Opening the trusted Mount prompted for
Vault unlock. Cancel preserved the locked state and the current Window.
After unlocking and connecting, Explorer showed 14 server-reported names
and expanded `subdir` to `inner.txt`. Editing the Mount from `/small`
to `/skips` retained the 14 names with a configuration-changed status.
Reconnect showed five names from `/skips`.

On implicit ProFTPD, the native password and certificate sheets named the
implicit TLS mode and the certificate fingerprint matched the fixture.
After confirmation and reconnect, Explorer showed 13 names and two client
omissions with a normal 226 transfer end.
[PR #1254](https://github.com/prisena/prisena/pull/1254)

### Captured copy fixture verification on 2026-11-24

At `d69bdb61f8e48ded0f48f4d47576a0de8cf2a1a7`, all six stock profiles
passed their Host, Path Check and Explorer cases on macOS 27.0.1. On servers
supporting MLSD, Explorer published a Parquet candidate and accepted the
selected regular file for Open Copy. The copy matrix passed seven cases.
For both vsftpd 3.0.5 modes, the Host refused the copy before reading the
body because the server lacked MLST. The two stock Pure-FTPd 1.0.54 profiles
and both ProFTPD 1.3.9c modes matched binary `SIZE` and the fixed Parquet
bytes. The separate no-SIZE Pure-FTPd fixture matched the same bytes using
the authenticated stream end. Their content digest was
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
The earlier full run at `a928178024fd986a956aa222210ae6aa2f9f7723` verified
cleanup of every test container and its fixture volume.

The scripted loopback peers verified a resumed control leaf, a refused
full handshake, EPSV refusal, a bare TCP end, a 451 completion, a changed
source, cancellation and hard revocation. An exhausted source allowance
stopped before `RETR`. An oversized transfer counted the approved prefix
and refused the extra byte. The detached copy's disk quota is covered by
the shared Host lifetime tests.
[PR #1256](https://github.com/prisena/prisena/pull/1256)

### Native Open Copy verification on 2026-11-25

The `loopback-development.json` bundle at
`2c8ee01b8be41df63b89af6d58a047f18c5c8285` ran on macOS 27.0.1 with
Format Worker Build ID `2f8f2c329e303e15`. The Host and bundled Worker
SHA-256 digests were
`a40918466a985bb03d81d761404291a43908679b65fd58e52a9ec8154314a961` and
`423c89022ae7c19c99574fb7df076136144413d5386b970b41a9fc8d2439c610`.

Computer Use observed first-contact refusal for explicit ProFTPD 1.3.9c,
confirmed its leaf fingerprint against the fixture, and opened the
346,300-byte Parquet fixture through Explorer's **Open Copy**. The document
reported **Copy · FTPS**, the recorded fixture SHA-256 as its Revision, and
an exact length reported before transfer.

The Vault was locked and the original Root closed. After the ProFTPD
container stopped and its endpoint refused TCP, Preview fetched rows
50–99 of 6,000. Page #1 showed 128 values and opened its 140 bytes in the
hex view. `SELECT COUNT(*) AS trips, SUM(trip_distance) AS miles FROM data`
returned 6,000 and 271,740.
[PR #1256](https://github.com/prisena/prisena/pull/1256)

## Driving the formal Driver (WP11a)

`./run.sh` now drives the formal prisena-core Driver by default
(`--driver formal`); `--driver prototype` keeps the WP11a-0 routes and
`--driver both` runs them all. The formal route builds prisena-core's unit-test
binary (release, locked) and runs two ignored tests in it,
`workspace_browser::driver::ftp::harness::{container_matrix,
container_perf_pass}`, with `PRISENA_FTP_HARNESS_CONFIG`/`_OUT` pointing at
this run's throwaway `work/` files (the password stays in its secret file).
`ftp-spike relay` runs the `[::1]` truncation relay as a separate process for
the FIN-without-`close_notify` cases. The formal matrix covers, per server:
`/small` against the seeded manifest, TLS 1.2, a no-resumption negative
control, implicit FTPS, forced PASV with the wrong advertised host, `/skips`
(ProFTPD `HideFiles` and a dangling symlink, without line-splitting names),
`/n100k` (Pure-FTPd's truncation notice), five cancellations in `/n1m` and
the relay; once, CA/name/pin trust failures and the TLS-disabled listener.
vsftpd has no MLSD, so the formal Driver reports it NotQualified; the same
internal control/data/TLS path then sends LIST only to show the data channel
against `require_ssl_reuse=YES` and to settle five LIST cancellations. Driver
performance passes run one process per pass under `/usr/bin/time -l`.
Results land in `work/driver-matrix.json` and `work/driver-perf.json` and,
with `--record`, in `results/`.

## What is compared

Both routes share one rustls configuration (explicit ring provider, roots or
an exact leaf pin, per-Session resumption cache) and one bounded MLSD parser,
so differences come from the transport and state machine:

| Route | Code | Dependencies |
| --- | --- | --- |
| Hand-written minimal read-only FTPS client | `src/client.rs` (+ `reply.rs`, `mlsd.rs`, `tls.rs`, `evidence.rs`, `limits.rs`) | tokio 1.53.1, tokio-rustls 0.26.4, rustls 0.23.43 (`ring`, `std`, `tls12`), rustls-pki-types 1.15.1, ring 0.17.14 — the identities and features the Host graph already resolves |
| suppaftp 12.2.1 | `src/supp.rs` | `tokio-rustls-ring` (+ `deprecated` for implicit FTPS) |

`cargo tree --no-default-features` is the hand-written route alone;
`--features suppaftp-route` adds the library. `harness` (rcgen, serde) is
spike-only.

The hand-written client is type-stated: a `Session` exists only after a
verified TLS control connection plus `PBSZ 0`/`PROT P`, and only
`Session::connect` sends `USER`/`PASS`, after that point. There is no
plaintext login API and no fallback from a refused `AUTH TLS`. Data
connections use EPSV first, PASV only when EPSV is not implemented, and
always the control peer's address. The data TLS handshake runs concurrently
with the wait for the preliminary reply. Listings stream through one fixed
64 KiB buffer; lines, facts and names are bounded before any allocation and
names stay raw bytes. Cancellation closes the data connection first, sends
`ABOR`, reads its replies and then requires a `NOOP`→200 sentinel before the
control state counts as known; otherwise the connection is retired.

## Evidence in this directory

- `cargo test` (39 tests; 29 with `--no-default-features`): bounded
  reply/MLSD parsing, completion classification and a scripted
  in-process FTPS server (`src/fake_server.rs`) for deterministic cases —
  refused `AUTH TLS` with no fallback, plaintext injected after 234, refused
  `PROT P`, untrusted CA / wrong name / pins, EPSV refusal with a foreign PASV
  host, FIN without `close_notify`, 451/426 after a clean data end (B06),
  Pure-FTPd truncation text, malformed/oversized lines, cancellation orders,
  an unanswered ABOR, entry budgets, TLS-before-150 ordering, session reuse —
  for both routes where the library exposes the behaviour.
- `./run.sh --driver prototype`: the WP11a-0 container matrix and
  performance passes against vsftpd 3.0.5, Pure-FTPd 1.0.54 and ProFTPD
  1.3.9c. The recorded run is
  [`results/20261029-macos-arm64.json`](https://github.com/prisena/prisena/blob/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-ftp/results/20261029-macos-arm64.json).
- `./run.sh` (formal Driver): the same cohort driven through prisena-core's
  `NamespaceDriver`/`NamespaceOperation` with a registry-backed test
  authority. The recorded run is
  [`results/20261029-formal-driver-macos-arm64.json`](https://github.com/prisena/prisena/blob/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-ftp/results/20261029-formal-driver-macos-arm64.json);
  the Driver's own unit tests and scripted fake server live beside it in
  prisena-core.
- WP11b re-ran `./run.sh` after adding the certificate seam
  (`FtpsTrust::Unpinned` and the leaf reporter): the formal matrix's trust
  cases now also run an unpinned first contact, a pin of another certificate
  (what a rotation or renewal looks like to the Driver) and the exact pin
  against Pure-FTPd, each recording the reported decision and the facts read
  from the server's real leaf. The recorded run is
  [`results/20261031-wp11b-formal-driver-macos-arm64.json`](https://github.com/prisena/prisena/blob/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-ftp/results/20261031-wp11b-formal-driver-macos-arm64.json):
  every earlier matrix case keeps its WP11a terminal, first contact and the
  mismatched pin stop as TrustChanged before `USER`/`PASS`, and the exact pin
  reports Matched and lists. This is protocol-library evidence for the Driver
  seam, not application acceptance; certificate rotation at one address is
  covered by the scripted application tests.
- The WP11b review fixes re-ran `./run.sh` (2026-10-31) with three
  additions. The formal matrix now also records the certificate seam on every
  server and TLS mode (`certificate_seam`: first contact, the exact pin, and
  the exact pin without resumption on TLS 1.3 and 1.2, so data connections
  perform full handshakes) and the Mounted Root Check's MLST probe
  (`mlst_root_probe`: a directory, a file, a symbolic link to a directory, a
  missing path, a child of a directory the user cannot search, and that
  unreadable directory itself, on Pure-FTPd and ProFTPD; vsftpd once).
  `harness/seed.sh` adds the mode-000 `/locked` directory with one child for
  them. ProFTPD now writes every command to `commands.log` /
  `commands-implicit.log` (`PASS` as `PASS (hidden)`), which LOCAL_ACCEPTANCE
  FTPS step 3 reads. The recorded run is
  [`results/20261031-wp11b-review-fixes-macos-arm64.json`](https://github.com/prisena/prisena/blob/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-ftp/results/20261031-wp11b-review-fixes-macos-arm64.json):
  all 40 earlier matrix cases keep their terminals; every first contact stops
  before `USER`/`PASS`; data connections never report (each case shows one
  control `Matched`, where the earlier code reported data handshakes too);
  ProFTPD refuses full-handshake data connections with 425, as before; MLST
  types the directory, the file and the symbolic link (both servers report
  the link as a link), answers 550 for the missing path and the unsearchable
  child, types the unreadable directory and then MLSD answers 550; vsftpd
  stays not qualified (no MLST/MLSD). No container or volume was left
  behind. This is still protocol-library evidence, not application
  acceptance.

Evidence classes are kept apart in the research note: protocol text,
client implementation (source reading), server negotiation (what the
containers did) and prototype measurement. A passing container run is
protocol-library evidence for this finite cohort only; it is not native
application acceptance.

## Captured-copy transport (WP12c; scoped container evidence)

`FtpCaptureTransport<C>` implements `captured_copy::CaptureTransport` in
`driver/ftp/retrieve.rs`, a separate Host operation under
[ADR-0242](../../docs/decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md).
WP12f must reuse the installed browsing Driver and its permit source;
it must not construct a new Driver for capture. First obtain a move-only
`FtpOperationPermit` through `driver.acquire_operation_permit`, then pass
it to `FtpCaptureTransport::new(Arc::clone(&driver), permit)`. The constructor
rejects another pool's token. Prepare consumes it once, and capture holds
it through cleanup; an unexited resolver takes it into paid quarantine
and releases it on actual exit. Drop the adapter after the kernel returns,
including an early refusal that never called prepare. The caller still
holds the capture's other reservations through settlement and quarantine.
There is no application Open wiring in WP12c.

The transport shares the control connection, per-operation LeafVerifier,
session cache, metered sockets, bounded MLST time/decimal parsers and
ABOR/NOOP/QUIT settlement with browsing. It sends TYPE I, observes MLST
and SIZE when offered, admits the sink before EPSV, then sends one RETR
from zero. It requires actual data-session resumption and the control
leaf, an authenticated TLS end before the final 226/250, and matching
final MLST/SIZE facts. MLST's approximate size is compared independently
of exact SIZE; the entire bounded unique fact is hashed for comparison,
including empty values and values above the listing identity ceiling.
Every sink write is awaited once, to completion. Missing MLST modify is
refused under ADR-0242 items 4/7; there is no MDTM fallback. The Driver's
[README](https://github.com/prisena/prisena/blob/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/crates/prisena-core/src/workspace_browser/driver/ftp/README.md)
records the capture failure-code mapping and its a0 basis.

`harness/run.py capture` runs the ignored formal-Driver test
`workspace_browser::driver::ftp::harness::capture_cases::container_capture_matrix`.
The coordinator's final [WP12c capture record](https://github.com/prisena/prisena/blob/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-ftp/results/wp12c-capture.json)
passes all 17 cases below. Its source hashes bind it to #947; later transport
changes and owner native acceptance are tracked separately in the
[WP12 verification record](../../docs/research/storage-browser-sftp-ftps-reading-verification-20261101.md).

| Scenario | Servers | Assertion / acceptance ID |
| --- | --- | --- |
| `capture-ok`, `capture-ok-tls12` | Pure-FTPd, Pure-FTPd raised, ProFTPD; TLS 1.2 also runs on the opt-in no-SIZE variant | One attempt/acquisition and one resumed, pinned data channel; TYPE I, SIZE when offered, authenticated end, equal before/after facts, SHA-256 equals the 1 MiB zero fixture; B-R2 |
| `capture-change` | The same servers, plus the no-SIZE variant | After the first accepted write a fixed helper changes only `change.bin`'s mtime; final observation fails as `sourceChangedDuringCapture`; B-R3 |
| `capture-cancel` | The same servers, plus the no-SIZE variant | Stop after the first accepted bytes; close data, attempt ABOR, then NOOP/QUIT while the reply stream permits, otherwise retire; bounded cleanup, released sockets/permits, no delivered copy; B-R13 |
| `capture-no-size` | Pure-FTPd no-SIZE fixture variant | FEAT omits SIZE, the command is disabled, MLST still supplies size/modify, and the length basis is `StreamEnd`; B-R30 |
| `capture-not-qualified` | vsftpd | No MLST/MLSD profile; refused before a data connection, never promoted by RETR; B-R2 boundary |

The no-SIZE server is an **opt-in, capture-only test variant** (`--with-nosize`), built after the ordinary
Pure-FTPd binary from the same SHA-512-checked 1.0.54 archive: two checked
source substitutions remove the SIZE feature and replace its dispatcher
with 502. A normal `up` builds only the original binary and starts the original four
containers. Browsing/prototype matrices and the relay use those four even
when the extra capture server is enabled. The extra listener uses
loopback port 2126 and passive ports 30070–30079. It is not evidence that
an unmodified Pure-FTPd lacks SIZE.

`seed.sh` creates `/capture/{ok,change,cancel}.bin` (1 MiB of zeros each).
FTP servers keep the fixture volume read-only. `capture-change.sh` uses a
network-disabled helper container against that volume, changes only the
fixed change fixture's mtime, and resets it between cases; it never
receives a password, pin or copy location. Progress only notifies an
asynchronous worker; its Docker call and reset run on blocking workers
and are joined. A test-only final-observation gate waits after all writes
and completion, so the mutation precedes the actual final MLST/SIZE
without blocking the progress callback. The transfer is still between
the real server and the formal capture transport. Reports contain only
counts, statuses, checks and hash equality, with no unique value or secret.

Capture narrows the measured Driver read buffer (64 KiB in this profile)
to `max_write_bytes`, including policies below 64 KiB. The new encrypted
input bound is **D8**, adopted under the owner's 2026-10-31 delegation and
revisable by WP-P measurement: `CIPHERTEXT_ALLOWANCE_FACTOR = 2` permits,
after the actual data handshake, at most twice the admitted body limit
plus the capture's handshake allowance. Excess ciphertext is `protocol`
at `ftps.cipherBudget`: it exceeded a protocol input bound, rather than
establishing a truncated authenticated stream or excess plaintext length.
One application look-ahead byte detects growth at SIZE/the stream cap
and is never accepted by the sink.

The fake-server unit tests additionally cover missing close_notify,
426/451 after EOF, excess/short data, cap and missing-fact refusals,
MLST/unique/SIZE changes, data-certificate substitution and full-handshake
refusal, CR/LF/IAC paths, attempt refusal before hostname resolution,
stops during FEAT/TYPE/MLST/SIZE, missing completion, idle timeout,
first contact without a vault read, shared browsing/capture permits and
an unexited resolver retaining its permit
(B-R3, B-R6, B-R7, B-R10, B-R11, B-R13, B-R18, B-R30).

Run only in the coordinator's exclusive container slot, from this directory:

```sh
./run.sh --driver formal --with-nosize --record results/<wp12c-run>.json
# Capture alone on an opt-in cohort; down must also run if capture fails:
python3 -I harness/run.py up --with-nosize
python3 -I harness/run.py capture
python3 -I harness/run.py down
```

`./run.sh` includes the capture matrix and tears down in `finally`.
The standalone matrix writes `work/driver-capture.json`; the combined
`--record` includes it under `driver_capture`. A failed/timed-out capture
is recorded; perf and cleanup continue, and `results.json` plus `--record`
are written before a nonzero exit. Offline orchestration checks run with
`python3 -B -I -m unittest discover -s harness -p test_run.py`; every
external operation in those checks is mocked. These are protocol-library
checks only; copy-store, Host lifecycle and owner native acceptance stay
with WP12a/WP12f/WP12h.

### Cancellation verdict and reply evidence

The coordinator's `wp12c-review.json` run passed browsing and 16/17 capture
cases. `proftpd:capture-cancel` was `canceled`, released its resources and
used one cleanup call / 52 bytes. The original verdict nevertheless required
exactly three calls. ADR-0236 item 7 permits retirement when the control
reply stream cannot be synchronized; a canceled transfer is never a
completed capture, and a retired connection must not be forced to send NOOP
or QUIT. The call count is now evidence, not a fixed success requirement.

The verdict still requires the canceled failure code, one acquisition and
attempt, one data connection, data closure before control cleanup, an ABOR
attempt (or an actual cleanup-authority refusal), NOOP after an answered
ABOR, QUIT after synchronization (or its authority refusal), all sockets
retired, returned permits, no live/quarantined resources or audit fault, and
calls/bytes within the frozen cleanup allowance. The Python wrapper also
requires known zero established server connections; an unavailable server
observation is unknown, not zero.

Each capture case now records `cleanup`: its phase, attempted commands,
ABOR/sentinel reply codes and sanitized errors, synchronization and QUIT
status, data/control closure and control bytes received/sent. No reply text,
credential, pin or object identity is recorded. The previous capture report
did not retain its reply sequence, so its 52-byte aggregate alone is not a
claimed control trace. Its browsing report did record ProFTPD's
`ABOR -> 226; NOOP -> 426, 200; QUIT -> 221` sequence.

Fake-server regression tests exercise that recorded browsing order and a
control TLS close after ABOR without any FTP reply. The latter independently
reproduces the capture aggregate exactly: ABOR's TLS record is 28 bytes and
the server close_notify is 24 bytes, leaving a canceled, released operation
with one call / 52 bytes. This is a compatible reproduction, not a recovered
trace of the original capture. The final `wp12c-capture.json` record supplies
the repaired verdict and a fresh ProFTPD capture sequence:
`ABOR -> 226; NOOP -> 226, 200; QUIT -> 221`, with three cleanup calls and
284 bytes. All 17 cases passed and the observed established server
connections returned to zero. This remains protocol-library evidence for
that recorded source, not native application acceptance.

## Container harness

`harness/run.py` (driven by `run.sh`) builds three images from
`alpine:3.24@sha256:be2656061b536c1883c4034790e21d0a09c5aaaf51968b89368a3c0371ea2c9a`:

- vsftpd 3.0.5-r3 (Alpine package): explicit FTPS on 21, implicit on 990,
  TLS 1.2/1.3, `require_ssl_reuse=YES`, plus a TLS-disabled listener used
  only to observe a refused `AUTH TLS`.
- Pure-FTPd 1.0.54 rebuilt from the upstream release (SHA-512 checked
  against Alpine's APKBUILD). Alpine's package is `--with-minimal` and
  answers MLSD with `500 Unknown command`. Two instances: the default
  `-L 2000:5` listing limit and a raised `-L 2000000:5`. No implicit TLS.
- ProFTPD 1.3.9c-r0 with mod_tls (session reuse required, its default):
  explicit on 21, implicit (`UseImplicitSSL`) on 990, `HideFiles ^secret`
  in `/small`.

All ports are published on `127.0.0.1` only. Every server advertises the
deliberately wrong but local PASV address `127.0.0.2`, which routes to `lo0`
and has no listener, so a client that trusts the advertised host fails
locally instead of reaching any other network. One fixture volume is seeded
once and mounted read-only into every server: `/small` (16 entries with
spaces, `;`, a leading space, a trailing space, tab, LF, invalid UTF-8, CJK,
a 255-byte name, a dot file, a mode-000 file, a directory and live/dangling
symlinks), `/skips` (two visible files, a `secret-` file ProFTPD hides,
a dangling symlink and a directory), `/n100k` and `/n1m` (100,000 and
1,000,000 empty files with 60-byte names). The seed prints the ground-truth
manifest of `/small` on stdout and that of `/skips` on stderr.

The TLS-truncation cases run through `src/relay.rs`: the client connects to
the relay on `[::1]`, so EPSV ports resolve against `[::1]` too and the relay
also owns them, forwarding to `127.0.0.1`. It drops only an alert-sized final
record (TLS 1.2 type 21, or a 19-byte TLS 1.3 record) when the server closes
or stays quiet after it, and sends the client a bare FIN. The matrix runs it
for explicit FTPS over TLS 1.3 and TLS 1.2 and for implicit FTPS.

Per server the matrix also covers: the `/small` listing compared with the
seeded ground truth (both routes, plus the library's own `mlsd()`), TLS 1.3
and TLS 1.2 session reuse with a no-resumption negative control, implicit
FTPS, forced PASV with the advertised host, the 100k listing (Pure-FTPd's
truncation notice), five cancellations in a large listing per route, and,
once, CA/name/pin trust failures and the TLS-disabled listener.

## Run and clean up

Requirements: Rust 1.98.1, Docker Desktop, Python 3, network access for the
first crate download and for the image builds (APK packages and the
Pure-FTPd tarball).

```sh
./check.sh                       # offline: fmt, tests and Clippy, both feature modes
./run.sh                         # up, formal Driver + capture matrices + perf, down
./run.sh --driver prototype     # the WP11a-0 routes, as recorded on 2026-10-29
./run.sh --remove-images --record results/<name>.json
python3 -I harness/run.py up     # or step by step: up, driver | capture | matrix, perf, down
python3 -I harness/run.py down --remove-images
```

The FTP password is generated per run (`secrets.token_urlsafe`) into the
ignored `work/secrets/` and reaches containers through a read-only bind
mount; the CA, leaf certificate and key are generated per run into
`work/tls/`. `down` (and `all`, in a `finally` block) removes the containers,
the fixture volume and those secret/certificate directories, and reports any
leftover container or volume. The recorded result holds no password, key or
certificate. Directory removal is not secure erasure.

The recorded result binds itself to the code that produced it.
`environment.source_sha256` hashes the prototype manifests, Rust sources,
runner and harness files relative to the spike. In a formal Driver run it
also hashes the root lockfile and the Driver inputs and uses repository-relative
paths. `environment.containers` gives the observed image identity and
loopback port map for each started server.

Each performance pass is a separate process under `/usr/bin/time -l`:
`peak_heap_delta_bytes` comes from a counting global allocator reset after
login, `max_rss_bytes` from `time -l`. Client sockets are counted from
`/dev/fd` before and after each pass; server-side ESTABLISHED connections are
read from `/proc/net/tcp*` inside each container after the matrix and after
the passes.

## Limits of this evidence

macOS 27 arm64 with Docker Desktop 29 (Linux arm64 VM, port forwarding on the
loopback path); OpenSSL 3.5 servers with one ECDSA P-256 certificate; TLS 1.3
and 1.2 only; no IPv6 server, NAT, active mode, CCC, RSA certificates,
Windows or other server products. Timings include Docker Desktop's port
forwarding. Pinned APK versions may disappear from the Alpine mirror after
updates; the Pure-FTPd tarball is checked by hash. Nothing here verifies the
macOS application, vault/native credential entry, the Browser core or a
production Slice/BrowserPolicy.


## WP13-M production-Slice measurement mode

`python3 -I -B harness/run.py slice-all --record /absolute/result.json` builds
the release formal Driver harness, starts the ordinary cohort, and runs only
raised Pure-FTPd/ProFTPD `/n1m` production-Slice passes at server-egress delay
25/50/100 ms. It then uses the same unconditional `down` and fails if cleanup
or a required observation is unknown. The already-cached SFTP harness image
provides `tc` through `--pull=never` sidecars attached only to each owned fixture
network namespace; it never changes the host network. Every requested delay
and its removal require actual qdisc read-back.

The child selection is `PRISENA_FTP_HARNESS_PERF_MODE=production-slice` on
`container_perf_pass`; default `complete` retains the older widened mode.
Production mode derives Slice/protocol/cleanup from `proposed_v1` and uses a
500-row batch demand. Limits and deadline stops remain measured results.
TestAuthority supplies the existing harness authority, so these are Driver
production-limit bounds without application scheduler/class rates or resident
projection. They are neither native acceptance nor full-directory authority.
Allocate the coordinator's exclusive Cargo/fixture slot before running.
