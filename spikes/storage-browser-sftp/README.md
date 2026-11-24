# Storage browser SFTP library spike (WP10a-0) and Driver harness (WP10a)

The restored container harness runs the independent WP10a-0 prototype from
its own lockfile. Route B uses the owner's selected russh transport and an
owned SFTP v3 codec. Run `./run.sh --lane-b --only behaviors --results /absolute/path`
against the disposable OpenSSH container. Set `CARGO_TARGET_DIR` to a scratch
directory and `PRISENA_FTP_FIXTURE_RUN_ID` to a unique lowercase run name to
scope the image tag and container name. Cleanup finds the launch's labeled
container and disposable image. `--keep-image` retains the reusable tag.
The application Driver restoration is
tracked in #1244. The formal Driver instructions and dated results below
refer to their archived source cohort.
[Restart fixture issue](https://github.com/prisena/prisena/issues/1243) ·
[Current reference run](../../docs/research/sftp-ftps-reference-fixtures-20261123.md) ·
[Pinned archive](https://github.com/prisena/prisena/tree/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-sftp)

## Host Storage Access

Run `./run.sh --storage-access --results /absolute/path` to drive the Host
SFTP backend with the same owned OpenSSH fixture. This mode builds
`prisena-storage-access` with `--locked --features sftp`. The ignored test
checks first-contact and changed-key refusal, password and Ed25519
authentication, raw names and `LSTAT`, partial directory output, Vault Lock
and the four-attempt limit across Connection Revisions. The same mode builds
`prisena-core` with SFTP and exercises Settings, native trust authority and
Explorer projection on the fixture. It also checks bounded captured copies
from the same server. The runner records source digests, endpoint bindings
and fixture cleanup.
[SFTP restart](https://github.com/prisena/prisena/issues/1244)

The 2026-11-23 run used `35d6fb495f0f05d2ce4570d45a703d9ae89d730f` with
OpenSSH 10.3p1 and OpenSSL 3.5.9. The image SHA-256 was
`a37c1ff9994590f7274c00204be896601ac3f1cbb30a3c046d9b62a1a0cc8695`.
The four port mappings used 127.0.0.1 ports 54096, 54097, 54094 and 54095.
The ignored test passed with 62 recorded input hashes and verified cleanup.
It reproduced the same non-definitive result for absent, non-directory and
symlink-loop paths. The combined Storage Access suite passed 65 tests,
including handshake cancellation, revocation and deadline, scope cutoff for
physical reads and writes, and Vault Lock and Unlock around an old scope.

On 2026-11-24 the same harness passed both Host tests at
`7a4f3c0ac494af687b80ff1255e69b686e66f92d`. It used OpenSSH 10.3p1 with
OpenSSL 3.5.9 on macOS 27.0.1 and fixture image
`sha256:177e0969c818013aa94640d86a7643c5fdea0b40ed259d3cf83df9f0eb662836`.
The Explorer test confirmed an observed key, preserved raw names, retained
more than 500 rows of the 100,000-entry fixture at the request ceiling, and
reported `EndpointUnavailable` after a held five-second SSH handshake.
Both tests released their fixture sockets and container. The separate
macOS smoke used the same runtime commit and `loopback-development.json`.
Computer Use exercised the Vault password sheet, local Connection Check,
first-contact refusal, matching host-key fingerprint, Escape cancellation,
explicit Trust, Check Path and four Explorer rows. The Cancel button was
the highlighted default in the trust sheet. The Format Worker Build ID was
`2f8f2c329e303e15`. The Host and bundled Worker SHA-256 digests were
`d2c46c80665442d166cc10921b17727092edca4586b341f4b31a4ee282a6531c` and
`c257aad3507f48f3d8f4091c68ea5760cd5caa30823f2b3a1feba7a47eb77d16`.
[PR #1251](https://github.com/prisena/prisena/pull/1251)

### Captured copy verification on 2026-11-24

The three Host fixture tests passed at `94412535ebbd272630975f564706d34277e9c6ab`
on macOS 27.0.1 with OpenSSH 10.3p1 and OpenSSL 3.5.9. The image digest was
`sha256:1328e2cd9d238b1cf12841e26297eb9d8c7c3e6f81cdf840ad7b03eb36824d86`.
The Explorer published a Parquet candidate for the raw non-UTF-8 filename.
The copy test compared exact bytes and SHA-256 against the Parquet fixture
and a pipelined 1,631,500-byte file. It refused an oversized sparse file before
reading the body, detected a modification-time change, and checked Vault Lock,
cancellation, revocation and quota release. The harness confirmed zero retained
containers after cleanup.

The paired `loopback-development.json` bundle at
`c9100b705365ddc9420c1c0d001859ac4927de11` ran on the same Mac. Its Format
Worker Build ID was `2f8f2c329e303e15`. The Host and bundled Worker SHA-256
digests were `adb9f3b8a9c35b83b9ebed5227222a7744cdf417367280a9531388e0a6d38b64`
and `c6a28be28d99477a88c3bc59c995133db00eb7055afc61b6bcb87d8df7bb90e7`.
Computer Use confirmed first-contact host-key refusal and verified the
fingerprint before trusting the disposable fixture. Open Copy published a
346,300-byte copy with Revision
`sha256:78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
An invalid Parquet copy failed while the Worker stayed ready. Copy Again then
opened a second Session with the same content Revision. Canceling the native
Vault unlock left those two Sessions intact. After closing the original Root,
Copy Again refused to start a third copy. Both Sessions stayed open.

With the Vault locked and the OpenSSH container gone, Preview fetched rows
50–99 of 6,000. Page #1 showed 128 values and its 140 bytes opened in the hex
view. `SELECT COUNT(*) AS trips, SUM(trip_distance) AS miles FROM data`
returned 6,000 and 271,740. The Worker launch regression admits descriptor
copies and Host Range Channels and continues to reject direct remote access.
[PR #1255](https://github.com/prisena/prisena/pull/1255)

The trust-sheet probe at `d0a159043caf97bbbc3b7019da5a4911a925fb8d` found
that Escape canceled the sheet. Return left it open without trusting the key.
[Combined native verification](https://github.com/prisena/prisena/issues/1248)

The prototype's findings are in
[storage-browser-sftp-library-spike-20261029.md](../../docs/research/storage-browser-sftp-library-spike-20261029.md);
the formal Driver's evidence, the russh 0.64.1/0.65.0 re-test and the russh
issue list are in
[storage-browser-sftp-driver-verification-20261029.md](../../docs/research/storage-browser-sftp-driver-verification-20261029.md).
This README covers what the prototype and harness are, how to run them, and
what their evidence does and does not show.

## Formal Driver harness (WP10a)

`./run.sh --driver` builds the same container (plus an `rsa-sha2`-only sshd on
port 2224 and `tc` for netem), release-builds the `prisena-core` unit-test
binary and runs its ignored `workspace_browser::driver::sftp::harness`
scenarios, one process each under `/usr/bin/time -l`, into `results/driver/`
(`driver_result.py` merges the scenario's JSON line with the process peak).
The scenarios use the formal `SftpDriver` with the real russh transport and a
registering test authority; `harness_channels` uses the formal transport and
engine directly to show two independent channels on one connection. Each
scenario prints its semantic `checks` with its result and then asserts them;
`driver_result.py` exits 1 for a missing result, a failed check or a failed
process, and `run.sh --driver` records every result and then exits 1 if any
scenario failed. `summarize_driver.py` exits 1 likewise, checking each
result's process exit, test result and checks. A container probe that fails
or returns incomplete data is recorded as `probeOk: false` and never counts
as an idle server. Every settled outcome is checked for valid,
once-completed tickets, owners released only by actual exit, and fixed costs
equal to the requests sent. `./run.sh --driver --fail-check --results DIR`
self-tests the failure path: every scenario then adds one failing check and
the run must exit 1.

| Scenario | What it shows |
| --- | --- |
| `auth` | first contact refused and reported with the out-of-band fingerprint; Ed25519/ECDSA keys with passphrase and password succeed; wrong/withheld passphrase fails locally; RSA user key refused at `prepare` with zero connections; a 128-round key decryption stopped mid-way stays paid (task, secret bytes, permit) until it ends; `ssh-rsa`-only and `rsa-sha2`-only endpoints refused at negotiation; decoy `~/.ssh` and agent socket unused |
| `behaviors` | B21 (OpenSSH skips lstat failures, EOF still ServerReported, never Qualified), raw non-UTF-8 names round-trip, B22 (NO_SUCH_FILE from ENOENT/ENOTDIR/ELOOP is Indeterminate, never absence) |
| `list-<dir>-ra<n>` | one pass over 100k/1M entries: time, first batch, peak RSS, read-ahead window, server handles/processes after |
| `evil-<user>` | hostile subsystem: 512 MiB NAME, 0xFFFFFFF0 names, non-UTF-8 handle, EOF overtaking an earlier READDIR (B06), a held first READDIR overtaken by every later reply (`evilskew`: the window stays at the read-ahead) |
| `cancel-<mode>` | B12: cancel under netem delay (`slow`), with every cleanup ticket refused (`exhausted`), with the server process stopped (`stalled`), with 64-byte tickets (`tight-bytes`: late replies are charged to their own dispatches per ADR-0238, no cleanup message fits, so nothing is sent and the channel retires locally) and with 200 ms tickets on a stopped server (`tight-deadline`: no message after a deadline) |
| `cleanup` | handles, channels, tasks and descriptors back to zero |
| `channels` | browse and another SFTP channel keep separate protocol state and retirement |
| `capture-ok` | WP12b captured copy (ADR-0242): a 96 MiB file through one pinned connection and one attempt, its SHA-256 equal to the server's `sha256sum`, one revalidation at 64 MiB, 32 × 32 KiB READs within the window and channel queue, CLOSE OK and EOF-first retirement; a directory, a symlink and a dangling symlink refused before OPEN; a 5-byte file; a changed pin refused before authentication |
| `capture-change-<kind>` | B-R3/B-R4: the file changes once 16 MiB were copied: `append`, `truncate`, `touch` (mtime) and `rename` (another file renamed over the name) fail as `sourceChangedDuringCapture`; `rewrite-restore` (same size in place, mtime restored) is not detected, as ADR-0242 item 5 records |
| `capture-cancel-<mode>` | B-R12: a stop after 8 MiB under 25 ms netem delay (`slow`: every late reply collected, CLOSE OK, EOF-first retirement) or with the session's sftp-server stopped (`stalled`: no CLOSE status, EOF sent, no forced CLOSE, settled within the cleanup grace) |
| `capture-rekey` | B-R22: a fourth sshd (port 2225, the main host keys, `RekeyLimit 1M`) re-keys after 1 MiB; the client refuses the re-exchange and the capture fails as `protocol`, with no copy. A `RekeyLimit` inside a `Match` block parsed (`sshd -T`), but a first run with that setup copied 16 MiB without any re-key (russh calls `kex_done` for every re-exchange, so a re-key would have ended it) |
| `capture-throughput-<delay>-if<n>` | M2 (part): one 96 MiB copy with 8/16/32/64 READs of 32 KiB in flight under 0/25/50 ms server-egress netem delay (64 with a 4 MiB window and 160-message queue, not the D8 transport) |
| `hostkey-change` | rotated host keys stop the connection before authentication (last: destructive) |

A delay scenario (`capture-cancel-slow`, `capture-throughput-<delay>`) runs
only once `run.sh` has applied its netem qdisc with `tc qdisc replace` and
read it back with `tc qdisc show`; the scenario reads the qdisc again before
(and, for throughput, after) the copy and fails unless it is exactly that
delay (no netem qdisc for 0 ms). When netem cannot be applied, read back or
removed, the result is written as unavailable with `passed: false` and the
run exits 1.

The `capture-*` scenarios drive the WP12b transport through the WP12a0
kernel, whose sink still keeps the copy in memory (the owner-only copy store
arrives with the rest of WP12a): their peak RSS includes the copy and says
nothing about the final design. They are protocol-library evidence against
OpenSSH 10.3p1 on loopback, not native application acceptance.

sshd discards a subsystem's stderr, and OpenSSH cannot be made to flood
SSH_MSG_IGNORE, so the input allowance is proven by unit tests instead: a
raw TCP peer flooding SSH_MSG_IGNORE against the real russh client, and an
in-memory server flooding stderr while READDIRs wait.

`--lane-b` builds only the prototype's owned-codec lane and `--results DIR`
redirects output; `results/russh-0.64.1/` and `results/russh-0.65.0/` hold the
WP10a re-test of both russh versions (`python3 -I compare_versions.py
results/russh-0.64.1 results/russh-0.65.0`). The 0.64.1 run used a scratch
copy of this crate whose manifest and lockfile differed only in the russh pin.

## Archived session-long server for the owner smoke

The following WP10b commands were run from the pinned archive. The current
session-long native fixture is part of the F6 acceptance work.
[Archived `serve.sh`](https://github.com/prisena/prisena/blob/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-sftp/serve.sh) ·
[Historical native smoke](../../docs/LOCAL_ACCEPTANCE.md#storage-browser-owner-session--all-pending-work-packages) ·
[F6 acceptance](https://github.com/prisena/prisena/issues/1248)

```sh
./serve.sh up [--port N]         # 127.0.0.1:2222 unless --port; prints the paths and host-key fingerprints
./serve.sh check                 # one scripted SFTP session with the unprotected test key
./serve.sh rotate                # replace the host keys (WP10b step 7) and print the new fingerprints
./serve.sh status
./serve.sh down [--remove-image] # container, volume and work/; reports leftovers
```

It uses its own names: container `prisena-sftp-owner`, volume
`prisena-sftp-owner-data` and image `prisena-sftp-owner:openssh-10.3p1`, so it
never meets a `run.sh` run (container `prisena-sftp-spike-<pid>`, image
`prisena-sftp-spike:openssh-10.3p1`, ephemeral ports). `up` refuses to start
while the container exists or the port is taken. Every `up` generates
synthetic secrets into the Git-ignored `work/`: a passphrase-protected
Ed25519 client key and its passphrase, an unprotected Ed25519 key for `check`,
an RSA key, a link to the protected key and a file over 16 KiB for the
refusal cases, the shared password and fresh host keys. `/data` is a Docker
volume seeded once by `fixtures.py`, and the entrypoint can run again on
`docker start`: it keeps existing accounts and the host keys already in
`/etc/ssh/keys`. So `docker stop` / `docker start` keep the fixtures, the
accounts and a rotated key; a fresh `run.sh` container behaves as before.

Verified on 2026-11-01 (macOS 27.0.1 arm64, Docker 29.3.1, OpenSSH_10.3p1
client): `up` took 10 s including seeding; `check` listed `/data/small` and
`/data/lookup`; the passphrase-protected key and the password each opened an
SFTP session (sshd logged `Accepted publickey` and `Accepted password`);
`docker stop` / `docker start` kept the Ed25519 host key and the 100,000- and
1,000,000-entry directories; after `rotate` the new key served and survived a
second stop/start; `docker pause` made a key scan time out after 3 s and
`docker unpause` restored service; `down --remove-image` left no container,
volume, image, `work/` or listener on port 2222. This is harness behavior,
not native application acceptance.

## What is compared

| Lane | Transport | SFTP engine | Cargo feature |
| --- | --- | --- | --- |
| B (owned codec) | russh 0.65.0, `ring` backend, `rsa` | `src/mini/`: bounded SFTP v3 browse/read codec written for this spike | always built |
| A | russh 0.65.0 | russh-sftp 3.0.1 `RawSftpSession` | `russh-sftp-candidate` |
| E | russh 0.65.0 | openssh-sftp-client 0.15.10 engine over a russh channel stream | `openssh-sftp-candidate` |
| C | libssh2 1.11.1_DEV via ssh2 0.9.6 (vendored OpenSSL) | libssh2 SFTP | `ssh2-candidate` |

The process-based `openssh` crate (system `ssh`, ControlMaster) is not built;
it is assessed from its source and from `ssh -G -F /dev/null` output, which
`run.sh` records without connecting anywhere. All three features are on by
default so `cargo build --locked` covers every lane. Every lane uses the same
host-key pinning (`src/trust.rs`) and the same bounded listing consumer
(`src/tally.rs`), which keeps a 500-entry window and an order-independent hash
of all raw names, so the engines' memory is measured rather than the result's.

## Layout

- `src/transport.rs`: russh client with an explicit algorithm list (no
  `ssh-rsa`/SHA-1, no compression), a host-key callback that refuses first
  contact and reports the SHA-256 fingerprint, and in-memory credentials
  (OpenSSH private key text plus passphrase, or password). It never calls
  russh's opt-in ambient helpers (`load_secret_key`, `known_hosts`, agent).
- `src/mini/`: candidate B. `wire.rs` checks every length, count and string
  before using it and keeps names and handles as raw bytes; `mod.rs` owns one
  channel with no background task, attributes replies by request id, tracks
  handles by local incarnation, delivers READDIR batches in request order
  under bounded read-ahead, and settles cancellation as "collect every reply,
  CLOSE, wait for STATUS". `tests.rs` drives it against a scripted in-memory
  server (out-of-order EOF, cancel, handle reuse, oversize and unknown replies,
  dropped futures).
- `src/cand_*.rs`: the other lanes. `src/scenarios.rs`: one JSON report per
  scenario. `src/alloc_track.rs`: a counting global allocator (largest single
  Rust allocation request, peak live bytes). `src/measure.rs`: RSS, CPU,
  descriptors, threads, tokio tasks.
- `harness/`: Alpine 3.24 (index digest pinned) with OpenSSH 10.3p1
  (`openssh-server`/`openssh-sftp-server` `=10.3_p1-r1`) and Python 3.14 for
  fixtures, probes and the hostile subsystem. Port 2222 is the normal endpoint
  (`sftp-server -l INFO`), port 2223 offers only the `ssh-rsa` host-key
  algorithm, port 2225 (driver runs) re-keys every session after 1 MiB
  (`RekeyLimit 1M`, for `capture-rekey`), and the `evil*` accounts are
  forced (sshd `ForceCommand`) into `evil_sftp.py`, a hostile SFTP subsystem
  behind the real sshd/transport.
- `run.sh`: one-shot run. `summarize.py`: listing table from `results/`.
- `results/`: the committed JSON/text output of the recorded run.

## Run

Requires Docker Desktop, Rust 1.98.1 (the repository toolchain), the macOS
`ssh-keygen`, `nc`, `perl` and Python 3. Network is used only for the first
image pull and crate download.

```sh
cd spikes/storage-browser-sftp
cargo test --release --locked          # codec unit tests, no container
./run.sh                               # every scenario; about 8 minutes
./run.sh --keep-image --only evil      # one group: auth|behaviors|list|cancel|channels|evil|cleanup|hostkey|systemssh (--driver also: capture)
python3 -I summarize.py
./run.sh --driver                      # the formal WP10a Driver; also needs the repository's Cargo workspace
python3 -I summarize_driver.py
```

The driver mode additionally grants the container `CAP_NET_ADMIN` (only for
`tc qdisc … netem` on its own interface) and publishes a third port, 2224
(`rsa-sha2-*` host key only), and a fourth, 2225 (the main host keys with
`RekeyLimit 1M`), again on `127.0.0.1` only.

`run.sh` generates every secret for the run into a fresh `mktemp -d`
directory (mode 700): the shared test password, the key passphrase, three
passphrase-protected OpenSSH-format client keys (Ed25519, ECDSA P-256,
RSA-3072), three host keys plus the weak RSA host key, and a decoy home. The
container gets only the public keys, host keys and password through a
read-only bind mount. On exit the trap removes the container (`docker rm -f
-v`), the image (unless `--keep-image`) and the temporary directory. No secret
is written under the repository; `results/` holds no key material (host-key
fingerprints of per-run keys are compared in memory and reported as booleans).

The container publishes ports on `127.0.0.1` only (ephemeral host ports,
checked before use), mounts `/data` as a 1 GiB tmpfs (the 100,000- and
1,000,000-entry directories are created in about two seconds and vanish with
the container) and adds `CAP_SYS_PTRACE` so the in-container probe can read
the sftp-server processes' `/proc/<pid>/fd` links (sshd marks session
processes non-dumpable). Each scenario process has a 300-second alarm; a
failed scenario is recorded as `<name>.failed.json` and the run continues.

## Scenarios

| Scenario | What it does | Evidence |
| --- | --- | --- |
| `auth` | first contact, pinned connect, each in-memory credential (russh and ssh2), wrong passphrase, weak-algorithm endpoint with hardened and with library-default lists; decoy `HOME/.ssh` and a counting decoy agent socket | measured |
| `behaviors` | readable-but-not-searchable directory (every lstat fails), a 4000-byte directory path where sftp-server truncates `dir/name` in its PATH_MAX buffer, raw non-UTF-8 names, LSTAT status for ENOENT/ENOTDIR/ELOOP/EACCES, `limits@openssh.com`; russh-sftp: 130 open handles, dropped READDIR future | measured; ground truth from in-container readdir(3) |
| `list` | one full pass of 100k and 1M entries per engine and read-ahead, client peak RSS and allocation, server handles/processes after disconnect | measured |
| `cancel` | cancel after 5,000 entries with 8 READDIRs in flight; drop a listing future mid-pass and settle afterwards | measured |
| `channels` | browse and 64 MiB read on separate channels of one connection; SIGSTOP one channel's sftp-server and retire it while the sibling keeps working (russh and libssh2); 256 unconsumed READs on one channel versus a sibling REALPATH | measured |
| `evil` | hostile subsystem: 512 MiB NAME declaration, 0xFFFFFFF0 name count, non-UTF-8 handle bytes, EOF overtaking an earlier READDIR; every engine | measured |
| `cleanup` | tokio tasks, threads, descriptors and sshd/sftp-server processes before, during and after; graceful versus client-first channel close | measured |
| `hostkey-change` | rotate the server's host keys and reconnect with the old pin (russh and ssh2) | measured |
| `system-ssh-defaults` | `ssh -V` and the effective defaults of `ssh -G -F /dev/null` (no connection; home directory shown as `~`) | measured |

The committed `results/` come from one complete `./run.sh` on 2026-10-29,
followed by `./run.sh --only auth` after the decoy-home path was replaced by
booleans in the report; `environment.json` and `fixtures.json` are rewritten
by every invocation, so they describe that last one. The image ID differs per
build because the `apk` layer is rebuilt; its inputs (base digest and exact
package versions) are pinned in `harness/Dockerfile`.

## Evidence boundaries

- This is protocol-library evidence against one OpenSSH 10.3p1 server on
  Docker Desktop's loopback forwarding (sub-millisecond RTT) on an Apple
  Silicon Mac. It is not native application acceptance, not a WAN or
  high-RTT measurement, and not a claim about other SFTP servers.
- Timings are single runs with warm caches; the server's per-entry lstat
  and `ls -l` formatting dominate large listings. Use them to compare lanes
  under identical conditions, not as BrowserPolicy (D8) numbers.
- Allocation evidence covers Rust allocations only. libssh2/OpenSSL use
  `malloc` directly, so the libssh2 lane is judged by resident set and CPU.
- The hostile subsystem exercises client bounds through a real transport; it
  is not a fuzzing campaign. The owned codec's unit tests are design
  evidence for its ordering and settling rules.
- Source-reading claims in the research note name the file and the crate
  version read; they are not re-verified for later versions.


## WP13-M production-Slice measurement mode

`SB_LIST_MODE=production-slice ./run.sh --driver --only list --keep-image`
keeps the actual `BrowserPolicy::proposed_v1` Slice and cleanup allowances,
narrows protocol input/read-ahead to that policy, and consumes batches of at
most 500. It defaults to `d1m` and read-ahead 4; `SB_LIST_NETEM_MS="25 50 100"`
selects server-egress delays with mandatory qdisc read-back and removal.
Typed limits/deadlines are measured outcomes, not claims of complete traversal.
The default `complete` mode retains its widened traversal identity.

This ignored Driver harness still uses TestAuthority. It does not implement the
application scheduler/class rate, resident projection, native credential flow
or WebView. Record its results as a production-Slice Driver bound, separately
from application/native acceptance and from the historical complete passes.
The coordinator must allocate the exclusive shared build/fixture slot first.
