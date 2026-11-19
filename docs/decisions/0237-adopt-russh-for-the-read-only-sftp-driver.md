# ADR-0237: Adopt russh 0.65.0 as the SSH transport of the read-only SFTP Driver

> **Conditional connection reuse, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) lets the SFTP operations of one Connection Revision and trust epoch share a connection within a Storage Session, but only after the SFTP stage shows that item 8's russh mitigations still hold: one channel per connection (R2, R3), a replacement before any key re-exchange (R4), and a bounded answer to the leaked session entry that R1 handles by ending each connection with its operation. Until then R1 stays as written. The transport pin, authentication methods and host-key rules are unchanged. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

- **Date:** 2026-10-30
- **Status:** Accepted. On 2026-10-29 the owner chose route B for the
  storage browser's D6 gate (comment on the
  [Storage Browser map #912](https://github.com/prisena/prisena/issues/912)):
  russh as the SSH transport and a Prisena-owned bounded SFTP v3 browse
  codec, with the recommended authentication and trust rules. This record
  pins the dependency that choice adopts and the boundary it implies. The
  owner did not separately confirm the one prerelease package russh pins
  (`ssh-key 0.7.0-rc.11`); it is recorded below as a known risk.
- **Scope:** `prisena-core`'s crate-private
  `workspace_browser/driver/sftp` module (WP10a). No application path calls
  it: the Connection variant, vault envelope, host-key trust record, UI and
  integration belong to WP10b/WP7, reads to WP12.
- **Related:** [ADR-0235](0235-freeze-storage-browser-observation-contract.md)
  (observation contract), [ADR-0152](0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
  (credential vault), [ADR-0161](0161-upgrade-the-published-engine-and-toolchains.md);
  [WP10a verification](../research/storage-browser-sftp-driver-verification-20261029.md),
  [library spike](../research/storage-browser-sftp-library-spike-20261029.md),
  [SFTP/SSH constraints](../research/storage-browser-sftp-ssh-20261029.md).

## Context

The Host links no SSH implementation. The WP10a-0 spike (#916) measured
russh-sftp, openssh-sftp-client over russh, libssh2 through `ssh2`, the
system `ssh` process and an owned SFTP v3 codec over russh against OpenSSH
10.3p1. The owner chose the last. The spike used russh 0.64.1; 0.65.0 was
published on 2026-10-25. russh's defaults pull in `aws-lc-rs`, `flate2` and
`rsa` (the RUSTSEC-2023-0071 prerelease `rsa` crate), offer `ssh-rsa`
(SHA-1), and its client has known gaps (R1–R7 below).

## Decision

1. `prisena-core` depends on `russh = "=0.65.0"` with default features
   disabled and only `ring`, which reuses the Host's existing
   `ring 0.17.14`. `rsa`, `aws-lc-rs`, `flate2`, `des` and `dsa` are not
   built. The lockfile adds 68 crates.io packages and moves `ctutils` 0.4.2
   to 0.4.7 (RUSTSEC-2026-0385); nothing is patched, forked or vendored.
2. 0.65.0, not 0.64.1: both behaved identically in every harness scenario;
   0.65.0 fixes the window accounting error that can stall a whole session
   (#789), refuses `maximum_packet_size = 0` and bounds `EXT_INFO`.
3. The SFTP v3 browse subset is Prisena code with explicit bounds; no
   third-party SFTP crate, libssh2 or system `ssh` is used.
4. Authentication (v1): only Ed25519 and ECDSA (P-256/384/521) private keys
   in OpenSSH format, optionally passphrase-protected with bcrypt-pbkdf of at
   most 128 rounds, and passwords. RSA, DSA, security-key and certificate
   keys and other formats are refused locally before any connection. No
   ssh-agent, `~/.ssh/config`, known_hosts, key discovery or
   keyboard-interactive; material comes only from the vault source. A key is
   decrypted only for its authentication, on a task that owns its copies and
   stays paid until it ends.
5. Trust: the server host key is compared with the Binding's pinned SHA-256
   key before authentication. First contact, a changed key and certificates
   stop as TrustChanged and are reported for explicit confirmation; announced
   host keys are never trusted. Any key re-exchange ends the session (russh
   does not re-check the host key on rekey), and one operation's connection
   ends below russh's own rekey thresholds (768 MiB, 50 minutes).
6. Algorithms: key exchange `mlkem768x25519-sha256`, `curve25519-sha256`
   (both spellings) with strict kex; host keys `ssh-ed25519` and
   `ecdsa-sha2-nistp256/384/521`; ciphers `chacha20-poly1305@openssh.com`,
   `aes256-gcm@openssh.com`, `aes128-gcm@openssh.com`; MACs
   `hmac-sha2-512-etm` and `hmac-sha2-256-etm`; no compression. An endpoint
   offering only RSA host keys is NotQualified.
7. Input, memory and cleanup bounds: the SSH stream never reads past its
   allowance (handshake 64 KiB, then the outstanding replies' reservations
   plus a 64 KiB control allowance within the Slice's source bytes); more
   input ends the connection as ProtocolInput. Each request in flight
   reserves, in the Slice's retained bytes, what its reply holds once it has
   arrived, and a reply is decoded only after its decoded size is measured
   and fits. In cleanup the stream holds every byte read and written
   together, the transport's own automatic replies included, to each
   ticket's bytes within the Slice's cleanup allowance, and is paused while
   no ticket is live (from the start of cleanup and between tickets); no
   cleanup message is sent after its ticket's deadline; past a bound the
   connection ends at once and nothing more is sent on it. Work that has not
   exited stays paid.
8. russh R1–R7 are handled in the Driver (the
   [verification record](../research/storage-browser-sftp-driver-verification-20261029.md)
   keeps the source locations and upstream drafts):
   - R1 a client-first CLOSE's confirmation is invisible and leaks the
     session entry: channels retire EOF-first, a forced CLOSE only follows
     server silence, and each connection ends with its operation;
   - R2 one unconsumed channel stalls the connection, R3 the receive window
     is reopened on arrival: one browse channel per connection, its read-ahead
     replies fit the russh channel queue, and reads are bounded as in 7;
   - R4 rekey does not re-check the host key: rekey ends the session;
   - R5 RSA needs the advisory `rsa` crate: not built, RSA keys refused;
   - R6 permissive defaults: explicit lists, defaults disabled;
   - R7 key decoding leaves non-zeroized copies: ssh-key's decoder, only for
     the authentication call, on an owned task.

## Consequences

- **Known risk: `ssh-key 0.7.0-rc.11` is a release candidate**, pinned
  exactly (`=0.7.0-rc.11`) by russh 0.65.0's manifest. It parses and
  decrypts user keys and parses host keys, so it is security-relevant input
  code. The owner's D6 choice named russh, not this prerelease. It is the
  only prerelease package in the adopted graph and its first upgrade check.
- **Upgrade gate.** Changing the russh pin (or anything it pins) requires,
  recorded in a verification note: the lockfile diff reviewed with the
  manifest; whether ssh-key is still a prerelease (prefer a russh release on
  a stable ssh-key); an OSV query of every added or changed package; license
  review and `THIRD_PARTY_NOTICES.md`; `cargo test` for the sftp module,
  `bun run format-host:check`; and a complete passing
  `spikes/storage-browser-sftp/run.sh --driver` (it exits non-zero on any
  failed semantic check). A russh change touching R1–R4 is re-read at source.
- Residual limits: a server-initiated rekey fails the operation (Protocol);
  replies split into very small SSH packets may exhaust the input allowance
  (ProtocolInput); traffic a server induces during cleanup (keepalives and
  russh's automatic replies) counts against the cleanup bytes, so a busy
  server's connection may end locally without DISCONNECT; the R1 session
  entry lives until the connection ends;
  ssh-key's PEM decoder and russh's authentication buffers may hold
  transient copies (R7).
- Not qualified: RSA-only host-key endpoints, keyboard-interactive, other
  servers than OpenSSH 10.3p1 (server qualification Unknown), application
  use (NotQualified until WP10b/WP7). Limits are prototype values pending D8.

## Alternatives considered

- russh-sftp (lossy names and handles: colliding, unaddressable names and a
  leaked server handle), openssh-sftp-client over russh (allocation by the
  server's declared lengths), libssh2 through `ssh2` (uncapped READDIR
  replies, a 100% CPU hang releasing a handle, malformed replies read as the
  end, a C dependency) and the system `ssh` process (ambient configuration
  that D6 forbids): measured in the spike and not chosen by the owner.
- russh 0.64.1: identical behavior without the 0.65.0 fixes.
- Enabling `rsa` for RSA host keys or user keys: refused while the
  RUSTSEC-2023-0071 prerelease `rsa` crate is required; OpenSSH serves
  Ed25519/ECDSA host keys by default.

## Revisit when

- russh releases a version on a stable ssh-key, or fixes R1–R4 upstream;
- an advisory affects the adopted graph;
- an endpoint class needs RSA host keys, keyboard-interactive or another
  authentication method;
- D8 sets the Browser policy values that replace the prototype limits.
