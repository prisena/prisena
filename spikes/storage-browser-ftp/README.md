# FTP/FTPS read-only browsing: library-selection prototype (WP11a-0)

Status: **prototype evidence, 2026-10-29; library choice pending owner (D7).**
This excluded crate is not part of the application workspace, lockfile,
dependency policy or Host. It adds no application network, credential,
browsing or reading authority. The findings, the recommendation and the
adoption work are in
[the research note](../../docs/research/storage-browser-ftp-library-spike-20261029.md).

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
- `./run.sh`: the container matrix and performance passes against vsftpd
  3.0.5, Pure-FTPd 1.0.54 and ProFTPD 1.3.9c. The recorded run is
  [`results/20261029-macos-arm64.json`](results/20261029-macos-arm64.json).

Evidence classes are kept apart in the research note: protocol text,
client implementation (source reading), server negotiation (what the
containers did) and prototype measurement. A passing container run is
protocol-library evidence for this finite cohort only; it is not native
application acceptance.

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
symlinks), `/n100k` and `/n1m` (100,000 and 1,000,000 empty files with
60-byte names). The seed prints the ground-truth manifest of `/small`.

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
./run.sh                         # up, matrix, perf, down
./run.sh --remove-images --record results/<name>.json
python3 -I harness/run.py up     # or step by step: up, matrix, perf, down
python3 -I harness/run.py down --remove-images
```

The FTP password is generated per run (`secrets.token_urlsafe`) into the
ignored `work/secrets/` and reaches containers through a read-only bind
mount; the CA, leaf certificate and key are generated per run into
`work/tls/`. `down` (and `all`, in a `finally` block) removes the containers,
the fixture volume and those secret/certificate directories, and reports any
leftover container or volume. The recorded result holds no password, key or
certificate. Directory removal is not secure erasure.

The recorded result binds itself to the code that produced it:
`environment.source_sha256` holds the SHA-256 of the manifests, every
`src/**/*.rs`, `run.sh`, `check.sh` and every harness file at run time.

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
