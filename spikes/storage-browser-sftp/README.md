# Storage browser SFTP library spike (WP10a-0)

Status: isolated library-selection prototype, 2026-10-29, awaiting the owner's
choice under decision gate D6. Synthetic credentials and a disposable local
container only. The application workspace, root `Cargo.toml`/`Cargo.lock`,
settings, vault and native UI are unchanged. Nothing here adopts a dependency.

The findings, comparison table and recommendation are in the research note
[storage-browser-sftp-library-spike-20261029.md](../../docs/research/storage-browser-sftp-library-spike-20261029.md).
This README covers what the prototype is, how to run it, and what its
evidence does and does not show.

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
  algorithm, and the `evil*` accounts are forced (sshd `ForceCommand`) into
  `evil_sftp.py`, a hostile SFTP subsystem behind the real sshd/transport.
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
./run.sh --keep-image --only evil      # one group: auth|behaviors|list|cancel|channels|evil|cleanup|hostkey|systemssh
python3 -I summarize.py
```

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
