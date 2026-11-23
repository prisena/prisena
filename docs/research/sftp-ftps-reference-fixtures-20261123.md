# SFTP and FTPS reference fixtures on 2026-11-23

The restored standalone harnesses use the source and independent lockfiles
from `71f2d41a173ad21a4ddeb5007a9e8af71e400bbb`. Both ran on macOS 27.0.1
arm64 with Docker 29.3.1 linux/arm64 and Rust 1.98.1. Docker built the archive's
recipes against their pinned Alpine 3.24 base. The results establish the
reference cohorts for the SFTP and FTPS Driver work.
[Fixture issue](https://github.com/prisena/prisena/issues/1243) ·
[SFTP restoration](https://github.com/prisena/prisena/issues/1244) ·
[FTPS restoration](https://github.com/prisena/prisena/issues/1245)

## OpenSSH and FTPS reference runs

The release SFTP owned-codec lane passed `--lane-b --only behaviors` with
OpenSSH 10.3p1 and OpenSSL 3.5.9. Its four container ports 2222–2225 mapped to
127.0.0.1 ports 63979, 63980, 63978 and 63981 respectively. The raw names,
deep and non-UTF-8 listing cases, `REALPATH`, `LSTAT` status mapping and
OpenSSH limit values matched the archived reference. The runner resolved a
relative `CARGO_TARGET_DIR` from the invoking directory before building.
[Pinned SFTP result](https://github.com/prisena/prisena/blob/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-sftp/results/russh-0.65.0/behaviors-mini.json)

The FTPS `--driver prototype` run completed the functional matrix and 35
performance passes on four containers. It compared listing counts, terminal
states and data TLS facts for 22 applicable archived cases across Hand-written
and suppaftp routes. The client socket count was zero before and after the
matrix, and all four servers reported zero established connections after the
matrix and performance passes. The scoped FTPS receipt verifies every
published control and passive binding against the expected 127.0.0.1 map.
[Pinned FTPS result](https://github.com/prisena/prisena/blob/71f2d41a173ad21a4ddeb5007a9e8af71e400bbb/spikes/storage-browser-ftp/results/20261029-macos-arm64.json)

| Server | Observed control ports | Reference image SHA-256 |
| --- | --- | --- |
| OpenSSH 10.3p1 | 63979, 63980, 63978, 63981 | `e74933afba9aa1bdd3792b82184e54ebcf85e17a58ac539bfffb7cb3bbe3dd2a` |
| vsftpd 3.0.5 | 2121, 2125, 2990 | `e4daa6942bc1f0fe961fab5013009e1b27bc1129a18106b9936a7aa653469d17` |
| Pure-FTPd 1.0.54, ordinary and raised | 2122, 2123 | `2a412b47aea429da117a6aa0e952b7771feb1d39e291f932ba79c2eeff05dc21` |
| ProFTPD 1.3.9c | 2124, 2991 | `e70fbeeb494b0493e4806356d2d0862aaa0ca244ca430ef6f029b3cffc0f8348` |

## Ownership and scoped helper checks

During the four-container FTPS run, a second launch reusing the run ID was
rejected. A separate run ID refused occupied ports. Both attempts preserved
the first run's four containers and synthetic sign-in material. Teardown
confirmed absence of the owning containers, volume and disposable image tags.

At `b5ad87511dab36294ca13744b016ded0093cae8e`, a fresh scoped FTPS run repeated
the functional matrix. The capture helper changed and restored the fixed
fixture's modification time. The layout helper counted requests from the
owned ProFTPD container. Both refused a different owner before operating. The
per-run lock covers setup, teardown and the final report write. The scoped
container and volume inspections were empty after teardown.

The independent locked Rust suites passed 12 SFTP and 39 FTPS tests. The
runner suites passed seven SFTP and 20 FTPS tests, including refusal to start a
new same-ID run during final report publication.
[SFTP runner](../../spikes/storage-browser-sftp/README.md) ·
[FTPS runner](../../spikes/storage-browser-ftp/README.md)
